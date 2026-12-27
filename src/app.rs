//! Main thread: wallpaper windows, tray icon, system events and the decision to draw or stand still.

use crate::desktop::{self, Host, Monitor};
use crate::occlusion;
use crate::player::{Orders, Player, Surface};
use crate::settings::{self, Settings};
use crate::taskbar::Taskbar;
use crate::tray::{self, Action, Tray};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("GlyphwingControl");
/// Requests a state check ahead of schedule.
const CHECK: u32 = WM_APP + 2;
const CHECK_EVERY_MS: u32 = 500;
/// How far Windows may shift a check, so that the CPU is not woken up just for it.
const CHECK_SLACK_MS: u32 = 100;
/// Monitors are re-read on Windows events and, just in case, once every this many checks.
const MONITORS_EVERY: u32 = 40;
/// This many checks after a start or rebuild everything is loaded and spare memory can be returned.
const SETTLED_AFTER: u32 = 8;

struct App {
    settings: Settings,
    host: Option<Host>,
    monitors: Vec<Monitor>,
    surfaces: Vec<HWND>,
    /// Old windows live until the next check, which gives the render thread time to let go of them.
    retired: Vec<HWND>,
    playing: Vec<bool>,
    paused: bool,
    player: Player,
    tray: Tray,
    taskbar: Taskbar,
    /// Checks since the monitors were last re-read.
    monitors_age: u32,
    /// Checks left until spare memory is returned.
    settling: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static CONTROL: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    // System events can arrive at any moment, so all they do is set flags.
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static SCREEN_OFF: Cell<bool> = const { Cell::new(false) };
    static REBUILD: Cell<bool> = const { Cell::new(false) };
    static MONITORS_DIRTY: Cell<bool> = const { Cell::new(true) };
    /// The icon has to be added or updated. Cleared only once the taskbar has accepted it.
    static TRAY_DIRTY: Cell<bool> = const { Cell::new(true) };
}

/// An already running instance of the program.
fn running() -> Option<HWND> {
    unsafe { FindWindowW(CLASS, None).ok().filter(|h| !h.is_invalid()) }
}

/// Asks the running instance to exit and waits for it.
pub fn quit_running() {
    if let Some(h) = running() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let start = Instant::now();
        while running().is_some() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

pub fn run(settings: Settings) -> Result<()> {
    if running().is_some() {
        return Ok(());
    }
    unsafe {
        let module = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(control_proc),
            hInstance: module.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc);
        desktop::register_surface_class();
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));

        // An ordinary hidden window rather than HWND_MESSAGE, which would not receive broadcast messages.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Glyphwing"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        CONTROL.set(hwnd);
        let player = Player::start(Orders { fps: settings.fps, scene: settings.scene.clone(), ..Default::default() })?;
        APP.set(Some(App {
            settings,
            player,
            tray: Tray::new(hwnd),
            taskbar: Taskbar::default(),
            host: None,
            monitors: vec![],
            surfaces: vec![],
            retired: vec![],
            playing: vec![],
            paused: false,
            monitors_age: 0,
            settling: SETTLED_AFTER,
        }));

        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterPowerSettingNotification(hwnd.into(), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        // Foreground changes, dragging and minimizing: pause and resume without delay.
        for (from, to) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ] {
            SetWinEventHook(from, to, None, Some(window_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        SetCoalescableTimer(Some(hwnd), 1, CHECK_EVERY_MS, None, CHECK_SLACK_MS);
        check_soon();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn check_soon() {
    unsafe {
        let _ = PostMessageW(Some(CONTROL.get()), CHECK, WPARAM(0), LPARAM(0));
    }
}

unsafe extern "system" fn window_event(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    check_soon();
}

/// Brief access to the state. Does nothing if it is busy (the message came from inside a system call).
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

unsafe extern "system" fn control_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with(|a| {
                a.check();
                a.settle()
            });
        }
        CHECK => {
            with(App::check);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            MONITORS_DIRTY.set(true);
            check_soon();
        }
        WM_WTSSESSION_CHANGE => {
            match wp.0 as u32 {
                WTS_SESSION_LOCK => LOCKED.set(true),
                WTS_SESSION_UNLOCK => LOCKED.set(false),
                _ => {}
            }
            check_soon();
        }
        WM_POWERBROADCAST => {
            match wp.0 as u32 {
                PBT_POWERSETTINGCHANGE if lp.0 != 0 => {
                    // SAFETY: with this event Windows passes a pointer that is valid while the message is handled.
                    let s = &*(lp.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                        SCREEN_OFF.set(s.Data[0] == 0);
                    }
                }
                PBT_APMRESUMEAUTOMATIC => REBUILD.set(true),
                _ => {}
            }
            check_soon();
            return LRESULT(1);
        }
        tray::MESSAGE => {
            if matches!(lp.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) {
                // The menu runs its own message loop, so the state must not stay borrowed meanwhile.
                if let Some((paused, settings)) = with(|a| (a.paused, a.settings.clone())) {
                    match tray::menu(h, paused, &settings) {
                        Some(Action::Exit) => {
                            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        Some(a) => {
                            with(|app| app.apply(a));
                        }
                        None => {}
                    }
                }
            }
        }
        WM_CLOSE => {
            if let Some(app) = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take())) {
                app.close();
            }
            let _ = DestroyWindow(h);
        }
        WM_ENDSESSION if wp.0 != 0 => {
            with(|a| a.player.stop());
        }
        WM_DESTROY => PostQuitMessage(0),
        m if m == TASKBAR_CREATED.get() && m != 0 => {
            TRAY_DIRTY.set(true);
            check_soon();
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

/// Everything that requires the windows to be recreated. The work area is not part of it.
fn same_layout(a: &[Monitor], b: &[Monitor]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.rect, a.dpi, a.hz) == (b.rect, b.dpi, b.hz))
}

impl App {
    /// Brings the windows in line with the desktop and decides where to draw.
    fn check(&mut self) {
        if TRAY_DIRTY.get() && self.tray.show(self.paused) {
            TRAY_DIRTY.set(false);
        }
        if let Err(e) = self.taskbar.sync(self.settings.clear_taskbar) {
            self.settings.clear_taskbar = false;
            complain(&format!(
                "Could not make the taskbar transparent.\n{} (0x{:08X})\n\n\
                This needs Windows 11 and glyphwing_taskbar.dll next to the program.",
                e.message(),
                e.0
            ));
        }
        for h in self.retired.drain(..) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
        if !self.settings.wallpaper {
            if !self.surfaces.is_empty() {
                self.retired.append(&mut self.surfaces);
                self.playing.clear();
                self.settling = SETTLED_AFTER;
                self.host = None; // the windows are created anew when switched back on
                self.player.update(|o| {
                    o.surfaces.clear();
                    o.playing.clear();
                    o.generation += 1
                });
            }
            return;
        }
        self.monitors_age += 1;
        let fresh = MONITORS_DIRTY.replace(false) || self.monitors_age >= MONITORS_EVERY || REBUILD.get();
        let monitors = if fresh {
            self.monitors_age = 0;
            desktop::monitors()
        } else {
            self.monitors.clone()
        };
        let host = desktop::find_host(false);
        let alive = self.surfaces.iter().all(|&h| unsafe { IsWindow(Some(h)) }.as_bool());
        let same = alive && host.is_some() && host == self.host && same_layout(&monitors, &self.monitors);
        self.monitors = monitors;
        if !same || REBUILD.get() {
            self.rebuild();
        } else if let Some(host) = &self.host {
            desktop::keep_order(host, &self.surfaces);
        }

        let idle = self.paused || LOCKED.get() || SCREEN_OFF.get();
        let playing: Vec<bool> = if idle {
            vec![false; self.surfaces.len()]
        } else {
            occlusion::covered(&self.monitors).into_iter().map(|c| !c).collect()
        };
        if playing != self.playing {
            self.playing = playing.clone();
            self.player.update(|o| o.playing = playing);
        }
    }

    /// Startup loads tens of megabytes of driver and shell code that is not needed afterwards.
    /// Once everything is ready, hand it back to the system. What frames need stays in memory.
    fn settle(&mut self) {
        if self.settling > 0 {
            self.settling -= 1;
            if self.settling == 0 {
                unsafe {
                    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                }
            }
        }
    }

    fn rebuild(&mut self) {
        REBUILD.set(false);
        self.settling = SETTLED_AFTER;
        self.retired.append(&mut self.surfaces);
        self.host = desktop::find_host(true);
        let mut orders = vec![];
        if let Some(host) = &self.host {
            for m in &self.monitors {
                match desktop::create_surface(host, m) {
                    Ok(h) => {
                        self.surfaces.push(h);
                        orders.push(Surface { hwnd: h.0 as isize, monitor: *m });
                    }
                    Err(_) => {
                        self.host = None;
                        break;
                    } // Explorer is still starting, retry on the next check
                }
            }
        }
        if self.host.is_none() {
            self.retired.append(&mut self.surfaces);
            orders.clear();
        }
        self.player.update(|o| {
            o.surfaces = orders;
            o.generation += 1
        });
    }

    fn apply(&mut self, a: Action) {
        match a {
            Action::ToggleWallpaper => {
                self.settings.wallpaper = !self.settings.wallpaper;
                self.save();
                self.check();
            }
            Action::ToggleTaskbar => {
                self.settings.clear_taskbar = !self.settings.clear_taskbar;
                self.taskbar.retry();
                self.save();
                self.check();
            }
            Action::TogglePause => {
                self.paused = !self.paused;
                TRAY_DIRTY.set(true);
                self.check();
            }
            Action::Fps(n) => {
                self.settings.fps = n;
                self.player.update(|o| o.fps = n);
                self.save();
            }
            Action::Scene(name) => {
                self.settling = SETTLED_AFTER;
                self.settings.scene = name.into();
                self.player.update(|o| o.scene = name.into());
                self.save();
            }
            Action::ToggleAutostart => {
                if let Err(e) = settings::set_autostart(!settings::autostart()) {
                    complain(&format!("Could not change the autostart setting: {e}"));
                }
            }
            Action::Exit => {}
        }
    }

    fn save(&self) {
        if let Err(e) = self.settings.save() {
            complain(&format!("Could not save the settings next to the program: {e}"));
        }
    }

    /// Removes the windows. The regular wallpaper is still underneath, it was never changed.
    fn close(mut self) {
        let _ = self.taskbar.sync(false);
        self.player.stop();
        for h in self.surfaces.drain(..).chain(self.retired.drain(..)) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// Shows a message on a separate thread: the wallpaper must not wait for it to be closed.
fn complain(text: &str) {
    let text = windows::core::HSTRING::from(text);
    std::thread::spawn(move || unsafe { MessageBoxW(None, &text, w!("Glyphwing"), MB_ICONWARNING | MB_SETFOREGROUND) });
}

/// Waits for a condition while still answering messages: wallpaper windows share Explorer's input queue.
pub fn wait_pumping(done: impl Fn() -> bool, limit: Duration) {
    let start = Instant::now();
    let mut msg = MSG::default();
    while !done() && start.elapsed() < limit {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) != BOOL(0) {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
