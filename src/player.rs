//! Render thread. Windows live on the main thread; here there is only Direct3D and waiting for the next frame.

use crate::desktop::Monitor;
use crate::gpu::{Gpu, Swap};
use crate::render::{Pipeline, Stage};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// Frames of a new scene to draw before releasing spare memory: the GPU has to finish uploading first.
const TRIM_AFTER: u32 = 20;

/// A wallpaper window to draw on.
#[derive(Clone)]
pub struct Surface {
    pub hwnd: isize,
    pub monitor: Monitor,
}

/// What the render thread should be doing. Changed by the main thread.
#[derive(Clone, Default)]
pub struct Orders {
    pub surfaces: Vec<Surface>,
    /// Grows every time the windows are replaced.
    pub generation: u32,
    /// One per window: draw or stand still.
    pub playing: Vec<bool>,
    pub fps: u32,
    pub scene: String,
    pub quit: bool,
}

pub struct Player {
    orders: Arc<Mutex<Orders>>,
    wake: Event,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy)]
struct Event(HANDLE);
// SAFETY: an event handle belongs to the process, any thread may signal it or wait on it.
unsafe impl Send for Event {}

impl Player {
    pub fn start(orders: Orders) -> Result<Player> {
        let wake = Event(unsafe { CreateEventW(None, false, true, None)? });
        let orders = Arc::new(Mutex::new(orders));
        let shared = orders.clone();
        let thread = std::thread::Builder::new()
            .name("render".into())
            .stack_size(256 << 10)
            .spawn(move || {
                let wake = wake;
                run(&shared, wake.0)
            })
            .expect("failed to start the render thread");
        Ok(Player { orders, wake, thread: Some(thread) })
    }

    pub fn update(&self, change: impl FnOnce(&mut Orders)) {
        change(&mut self.orders.lock().unwrap());
        unsafe {
            let _ = SetEvent(self.wake.0);
        }
    }

    pub fn stop(&mut self) {
        self.update(|o| o.quit = true);
        if let Some(t) = self.thread.take() {
            // Direct3D may talk to windows of the main thread, so keep answering messages while waiting.
            crate::app::wait_pumping(|| t.is_finished(), Duration::from_secs(3));
        }
    }
}

/// One window with its own swap chain and its own schedule.
struct Output {
    swap: Swap,
    stage: Stage,
    hz: u32,
    /// On the fastest of the screens: only that one can set the pace by itself.
    fastest: bool,
    due: Instant,
}

struct Canvas {
    gpu: Gpu,
    outputs: Vec<Output>,
    pipe: Pipeline,
}

impl Canvas {
    fn new(o: &Orders) -> Result<Canvas> {
        let gpu = Gpu::new()?;
        let pipe = Pipeline::new(&gpu)?;
        let top = o.surfaces.iter().map(|s| s.monitor.hz).max();
        let outputs = o
            .surfaces
            .iter()
            .map(|s| {
                Ok(Output {
                    swap: Swap::new(&gpu, HWND(s.hwnd as _), s.monitor.size())?,
                    stage: pipe.stage(&o.scene, s.monitor.size(), s.monitor.dpi)?,
                    hz: s.monitor.hz,
                    fastest: Some(s.monitor.hz) == top,
                    due: Instant::now(),
                })
            })
            .collect::<Result<_>>()?;
        Ok(Canvas { gpu, outputs, pipe })
    }
}

/// Animation time: runs only while something is being drawn.
struct Clock {
    passed: Duration,
    since: Option<Instant>,
}

impl Clock {
    fn run(&mut self, on: bool) {
        match (on, self.since) {
            (true, None) => self.since = Some(Instant::now()),
            (false, Some(s)) => {
                self.passed += s.elapsed();
                self.since = None
            }
            _ => {}
        }
    }
    fn now(&self) -> f64 {
        (self.passed + self.since.map_or(Duration::ZERO, |s| s.elapsed())).as_secs_f64()
    }
}

fn run(shared: &Mutex<Orders>, wake: HANDLE) {
    // The work takes a fraction of a millisecond but has to be on time: at 200 Hz dropped frames are noticeable.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    let timer = unsafe {
        CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0))
            .expect("failed to create a timer")
    };
    let mut clock = Clock { passed: Duration::ZERO, since: None };
    let mut canvas: Option<Canvas> = None;
    let mut built = (0, String::new());

    loop {
        let o = shared.lock().unwrap().clone();
        if o.quit {
            return;
        }
        if o.surfaces.is_empty() {
            canvas = None;
            clock.run(false);
            wait(&[wake], INFINITE);
            continue;
        }
        if canvas.is_none() || built != (o.generation, o.scene.clone()) {
            // Release the old one first: a window can have only one swap chain. A new scene also starts with a
            // clean device, which guarantees that the memory of the previous one is returned. The screen does
            // not flicker: the last old frame stays on it until the first new one.
            drop(canvas.take());
            match Canvas::new(&o) {
                Ok(c) => {
                    canvas = Some(c);
                    built = (o.generation, o.scene.clone());
                }
                Err(_) => {
                    wait(&[wake], 1000);
                    continue;
                } // the driver is restarting or the window is gone
            }
        }
        // A new window is drawn at least once, even when paused: otherwise there would be a blank in its place.
        let c = canvas.as_mut().unwrap();
        let mut ok = true;
        for out in &mut c.outputs {
            wait(&[out.swap.ready], 100);
            ok &= show(&c.pipe, out, clock.now()).is_ok();
        }
        if ok {
            ok = play(shared, wake, timer, c, &mut clock, &o);
        }
        if !ok {
            canvas = None; // the device is lost: recreate everything
            wait(&[wake], 500);
        }
    }
}

fn show(pipe: &Pipeline, out: &mut Output, t: f64) -> Result<()> {
    pipe.draw(&mut out.stage, t, &out.swap.rtv);
    out.swap.present()
}

/// Draws until the windows or the scene change. `false` if the device is lost.
fn play(
    shared: &Mutex<Orders>,
    wake: HANDLE,
    timer: HANDLE,
    c: &mut Canvas,
    clock: &mut Clock,
    start: &Orders,
) -> bool {
    let mut frames = 0;
    loop {
        let (playing, fps) = {
            let o = shared.lock().unwrap();
            if o.quit || o.generation != start.generation || o.scene != start.scene {
                return true;
            }
            (o.playing.clone(), o.fps.max(1))
        };
        let active = |i: usize| playing.get(i).copied().unwrap_or(false);
        let any = (0..c.outputs.len()).any(active);
        clock.run(any);
        if !any {
            wait(&[wake], INFINITE);
            continue;
        }

        // Wait for an order, the nearest deadline, or a screen ready to accept a frame that is already due.
        let now = Instant::now();
        let mut handles = vec![wake];
        let mut soonest: Option<Instant> = None;
        for (_, out) in c.outputs.iter().enumerate().filter(|(i, _)| active(*i)) {
            if out.due <= now {
                handles.push(out.swap.ready);
            } else {
                soonest = Some(soonest.map_or(out.due, |s| s.min(out.due)));
            }
        }
        if let Some(at) = soonest {
            let ticks = -((at - now).as_nanos() as i64 / 100).max(1);
            unsafe {
                let _ = SetWaitableTimer(timer, &ticks, 0, None, None, false);
            }
            handles.push(timer);
        }
        let Some(hit) = wait(&handles, 1000) else { continue };
        if handles[hit] == wake || handles[hit] == timer {
            continue;
        }

        let i = c.outputs.iter().position(|o| o.swap.ready == handles[hit]).unwrap();
        let out = &mut c.outputs[i];
        if show(&c.pipe, out, clock.now()).is_err() {
            return false;
        }
        if frames < TRIM_AFTER {
            frames += 1;
            if frames == TRIM_AFTER {
                c.gpu.trim();
            }
        }
        // At the refresh rate the screen itself sets the pace, below it we count deadlines. Windows releases
        // frames of all windows at the pace of the fastest monitor, so a slower one follows deadlines too.
        if fps < out.hz || !out.fastest {
            let step = Duration::from_secs_f64(1.0 / fps.min(out.hz) as f64);
            out.due += step;
            let now = Instant::now();
            if out.due + step < now {
                out.due = now;
            }
        }
    }
}

/// Index of the signaled object, or `None` on timeout.
fn wait(handles: &[HANDLE], ms: u32) -> Option<usize> {
    let r = unsafe { WaitForMultipleObjects(handles, false, ms) }.0 as usize;
    (r < handles.len()).then_some(r)
}
