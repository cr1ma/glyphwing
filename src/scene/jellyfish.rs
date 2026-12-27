//! Jellyfish with pulsing bells and tentacles made of glyphs drift diagonally across the screen.

use super::fast::{self, Job, Lane, Rows, MOST};
use super::mosaic::{half_seconds, lit_cells, shine, span, Mosaic, Path, Strip, Theme, COLD, LEVELS, LOOP, ROW};
use super::{ramp, rnd, round_half_up, Frame, Glyphs, Look, Row, Scene};
use std::f64::consts::TAU;

const COUNT: usize = 46;
/// Margin beyond the screen edges, in cells: long tentacles have to leave the screen completely.
const MARGIN: f64 = 84.0;
const THREAD: &str = "(){}:-~;)(";
/// Brightness steps of the tentacles.
const THREAD_LEVELS: usize = 8;

#[rustfmt::skip]
static THEME: Theme = Theme {
    ramp: [
        (0.0, [16, 7, 26]), (0.16, [52, 16, 74]), (0.32, [104, 22, 122]), (0.5, [176, 24, 158]),
        (0.68, [236, 44, 190]), (0.84, [255, 142, 222]), (1.0, [255, 240, 252]),
    ],
    dark: [120, 20, 100], halo: [26, 10, 44], grid_tile: [125, 85, 185], grid_ink: [180, 130, 230], tint: COLD,
};

struct Jelly {
    id: i32,
    /// Bell radius in cells.
    r: f64,
    /// Brightness.
    lum: f64,
    path: Path,
    threads: Vec<Thread>,
}

/// A tentacle. Everything that does not depend on time is computed in advance.
struct Thread {
    /// Offset across the body, from -0.74 to 0.74.
    side: f64,
    len: f64,
    /// Visible points: distance from the body, sine and cosine of the wave phase, brightness.
    s: Vec<f64>,
    sin: Vec<f64>,
    cos: Vec<f64>,
    glow: Vec<f32>,
}

impl Thread {
    fn new(id: i32, k: i32, n: i32, r: f64, lum: f64) -> Thread {
        let a = k as f64 / (n - 1) as f64 * 2.0 - 1.0;
        let len = 3.1 + 0.9 * rnd(id, k + 40) - 0.5 * a.abs();
        let step = 0.75 / r;
        let mut t = Thread { side: a * 0.74, len, s: vec![], sin: vec![], cos: vec![], glow: vec![] };
        let mut s = 0.0;
        while s < len {
            let f = s / len;
            // Towards the end the tentacle breaks up more and more often.
            if rnd(id * 17 + k, round_half_up(s / step) as i32) >= 0.12 + 0.5 * f {
                let (sin, cos) = (s * 2.6 + k as f64 * 1.3).sin_cos();
                t.s.push(s);
                t.sin.push(sin);
                t.cos.push(cos);
                t.glow.push(((1.0 - f) * (0.55 + 0.45 * (1.0 - a.abs())) * lum) as f32);
            }
            s += step;
        }
        t
    }
}

pub struct Jellyfish {
    /// From far to near: near ones cover far ones.
    swarm: Vec<Jelly>,
    mosaic: Mosaic,
    /// Tentacle brightness per cell.
    ink: Vec<f32>,
    /// Current tentacle glyph of every cell and the half-second it was computed for.
    thread: Vec<u8>,
    turn: usize,
    rows: Rows<7>,
    points: [[f64; MOST_POINTS]; 2],
}

impl Jellyfish {
    pub fn new(cw: usize, ch: usize) -> Self {
        let mut swarm: Vec<Jelly> = (0..COUNT)
            .map(|i| {
                let z = ((i as f64 + 0.5) / COUNT as f64).powf(1.25);
                let q = |n: i32| rnd(i as i32 + 11, n * 97 + 3);
                Jelly {
                    id: i as i32,
                    r: 2.6 + 6.6 * z,
                    lum: 0.54 + 0.46 * z.powf(0.6),
                    threads: vec![],
                    path: Path {
                        lane: 0.0,
                        phase: 0.0,
                        laps: 1.0, // the position is chosen below
                        beats: round_half_up(LOOP * (0.52 - 0.18 * z + 0.1 * q(3))),
                        beat_phase: q(4),
                        sway_n: 1.0 + (q(5) * 3.0).floor(),
                        sway_phase: q(6) * TAU,
                        sway_amp: 1.5 + 3.0 * q(7),
                    },
                }
            })
            .collect();
        // All swim at the same speed: find each a spot far from those already placed, largest first.
        for i in (0..COUNT).rev() {
            let (jelly, placed) = swarm[i..].split_first_mut().unwrap();
            let mut best = -1.0;
            for c in 0..40 {
                let (lane, phase) = (rnd(i as i32 * 41 + c, 71), rnd(i as i32 * 41 + c, 72));
                let near = placed
                    .iter()
                    .map(|f| {
                        let gap = (phase - f.path.phase).abs();
                        (lane - f.path.lane).hypot(gap.min(1.0 - gap) * 1.25) / (jelly.r + f.r)
                    })
                    .fold(1e9, f64::min);
                if near > best {
                    best = near;
                    jelly.path.lane = lane;
                    jelly.path.phase = phase;
                }
            }
        }
        for b in &mut swarm {
            let n = if b.r > 6.0 {
                7
            } else if b.r > 4.0 {
                5
            } else {
                3
            };
            b.threads = (0..n).map(|k| Thread::new(b.id, k, n, b.r, b.lum)).collect();
        }
        Jellyfish {
            swarm,
            mosaic: Mosaic::new(cw, ch, &THEME),
            ink: vec![0.0; cw * ch],
            thread: vec![0; cw * ch],
            turn: usize::MAX,
            rows: fast::rows(),
            points: [[0.0; MOST_POINTS]; 2],
        }
    }
}

/// A tentacle never has more points than this (radius up to 9.2).
const MOST_POINTS: usize = 64;

#[allow(clippy::too_many_arguments)] // separate buffers let the borrow checker see that they do not overlap
#[inline(always)]
fn paint<V: Lane>(
    b: &Jelly,
    p: f64,
    cw: usize,
    ch: usize,
    lit: &mut [f32],
    ink: &mut [f32],
    rows: &mut Rows<7>,
    points: &mut [[f64; MOST_POINTS]; 2],
) {
    let (id, r, lum) = (b.id, b.r, b.lum);
    let beat = b.path.beat(p);
    let at = b.path.pose(p, (cw, ch), MARGIN, ((beat - 0.9).sin() * 0.3 * r, 0.0));
    let far = r * 5.0;
    if at.x < -far || at.y < -far || at.x > cw as f64 + far || at.y > ch as f64 + far {
        return;
    }
    // squeeze = 1: the bell is contracted, the jellyfish pushes off.
    let (beat_sin, beat_cos) = beat.sin_cos();
    let squeeze = 0.5 + 0.5 * beat_sin;
    let (wide, tall) = (1.06 - 0.24 * squeeze, 0.86 + 0.2 * squeeze);

    // Tentacles: a wave runs backwards, fading towards the ends.
    for t in &b.threads {
        let n = t.s.len().min(MOST_POINTS);
        let (s, sin, cos) = (&t.s[..n], &t.sin[..n], &t.cos[..n]);
        let [xs, ys] = &mut *points;
        let (xs, ys) = (&mut xs[..n], &mut ys[..n]);
        for i in 0..n {
            let f = s[i] / t.len;
            let wave = sin[i] * beat_cos - cos[i] * beat_sin;
            let w = t.side * wide * (1.0 - 0.35 * f) + wave * (0.05 + 0.17 * f);
            let u = 0.02 - s[i];
            xs[i] = at.x + (u * at.ca - w * at.sa) * r;
            ys[i] = at.y + (u * at.sa + w * at.ca) * r;
        }
        for i in 0..n {
            let (x, y) = (xs[i], ys[i]);
            if x >= 0.0 && y >= 0.0 && x < cw as f64 && y < ch as f64 {
                let cell = &mut ink[y as usize * cw + x as usize];
                *cell = cell.max(t.glow[i]);
            }
        }
    }

    // The bell. First select the cells it may touch, then compute them all at once.
    let [cells, us, qs, outers, keeps, lights, inks] = &mut **rows;
    let mut n = 0;
    let (per_r, per_wide, per_tall, least) = (1.0 / r, 1.0 / wide, 1.0 / tall, r * tall.min(wide));
    let strip = Strip::new(&at, 1.05 * wide * r, (-0.4 * r, (tall + 0.1) * r), cw);
    let (mut us_row, mut qs_row, mut outer_row, mut near_row) = ([0.0; ROW], [0.0; ROW], [0.0; ROW], [0.0; ROW]);
    for y in span(at.y, r * 1.3, ch) {
        let dy = y as f64 + 0.5 - at.y;
        let xs = strip.row(y);
        let w = xs.len();
        let k = V::all;
        let mut i = 0;
        while i < w {
            let dx = fast::steps::<V>() + k((xs.start + i) as f64 + 0.5 - at.x);
            // `u` along the body (forward), `q` across it allowing for the squeeze, in fractions of the radius
            let u = (dx * k(at.ca) + k(dy * at.sa)) * k(per_r);
            let q = (k(dy * at.ca) - dx * k(at.sa)) * k(per_r * per_wide);
            let v = u.max(k(0.0)) * k(per_tall);
            let outer = (k(1.0) - (q * q + v * v).sqrt()) * k(least);
            // Beyond the outline there is neither glow nor shadow.
            let inside = V::both(q.abs().less(k(1.05)), V::both(u.less(k(tall + 0.1)), k(-0.4).less(u)));
            let edge = V::both(k(-1.6).less(outer), k(-0.5 / r - 0.0101).less(u + k(0.21) * q * q));
            u.store(&mut us_row, i);
            q.store(&mut qs_row, i);
            outer.store(&mut outer_row, i);
            V::pick(V::both(inside, edge), k(1.0), k(0.0)).store(&mut near_row, i);
            i += V::WIDTH;
        }
        for i in 0..w {
            let k = n % MOST;
            (cells[k], us[k], qs[k], outers[k]) = ((y * cw + xs.start + i) as f64, us_row[i], qs_row[i], outer_row[i]);
            n += near_row[i] as usize; // branchless: the CPU cannot predict the outcome
        }
    }
    let n = n.min(MOST);
    let k = V::all;
    let mut i = 0;
    while i < n {
        let (u, q, outer) = (V::load(us, i), V::load(qs, i), V::load(outers, i));
        let low = k(0.04) - k(0.21) * q * q + k(0.05) * fast::cos(q * k(15.0));
        let inner = (u - low) * k(r);
        let cover = (outer.min(inner) + k(0.45)).max(k(0.0)).min(k(1.0));
        let key = V::rnd(k(id as f64 * 31.0) + fast::round(q * k(r)), fast::round(u * k(r)));
        let (a, b) = (q * k(1.1), (u - k(0.42)) * k(1.3));
        let ring = ((a * a + b * b).sqrt() - k(0.3)) * k(10.0);
        // Inner pattern, sparks, fringe, bright edge: each one overrides the previous.
        let light =
            k(0.47 + 0.07 * squeeze) + k(0.16 / tall) * u.max(k(0.0)) + k(0.13) * fast::exp(k(0.0) - ring * ring);
        let light = V::pick(k(0.93).less(key), k(0.86), light);
        let light = V::pick(inner.less(k(1.0)), V::pick(k(0.45).less(key), k(0.88), k(0.6)), light);
        let light = V::pick(outer.less(k(1.0)), k(0.84) + k(0.14) * key, light);
        // A near jellyfish covers a far one, with a dark outline around the bell.
        let (empty, dense) = (cover.less(k(0.2)), k(0.5).less(cover));
        let shadow = V::pick(k(-0.5).less(inner), k(0.25), k(1.0));
        V::pick(empty, shadow, V::pick(dense, k(0.0), k(1.0))).store(keeps, i);
        V::pick(empty, k(0.0), light * (k(0.5) + k(0.5) * cover) * k(lum)).store(lights, i);
        V::pick(empty, k(1.0), V::pick(u.less(low + k(0.5)), k(0.0), k(1.0))).store(inks, i);
        i += V::WIDTH;
    }
    for i in 0..n {
        let cell = cells[i] as usize;
        lit[cell] = (lit[cell] * keeps[i] as f32).max(lights[i] as f32);
        ink[cell] *= inks[i] as f32;
    }
}

impl Scene for Jellyfish {
    fn look(&self) -> Look {
        let mut look = self.mosaic.look();
        look.glyphs.push(Glyphs { chars: THREAD.chars().collect(), size: 0.9, in_tile: false });
        look.rows.extend((0..THREAD_LEVELS).map(|l| {
            let k = l as f64 / (THREAD_LEVELS - 1) as f64;
            Row { set: 1, tile: ([0; 3], 0.0), ink: (ramp(&THEME.ramp, 0.62 + 0.3 * k), 0.16 + 0.84 * k) }
        }));
        look
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        Draw(self, t, out).run();
    }
}

struct Draw<'a>(&'a mut Jellyfish, f64, &'a mut Frame);

impl Job for Draw<'_> {
    #[inline(always)]
    fn go<V: Lane>(self) {
        self.0.fill::<V>(self.1, self.2);
    }
}

impl Jellyfish {
    #[inline(always)]
    fn fill<V: Lane>(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        let m = &mut self.mosaic;
        m.lit.fill(0.0);
        self.ink.fill(0.0);
        for b in &self.swarm {
            paint::<V>(b, p, m.cw, m.ch, &mut m.lit, &mut self.ink, &mut self.rows, &mut self.points);
        }
        m.add_pollen(p);
        m.emit(t, out);

        let turn = half_seconds(t);
        if self.turn != turn {
            self.turn = turn;
            let n = THREAD.len();
            for (k, g) in self.thread.iter_mut().enumerate() {
                *g = ((rnd(k as i32, 23) * n as f64 + (turn * (k % 3)) as f64) as usize % n) as u8;
            }
        }
        // Tentacles are visible where there is no bright tile.
        let color = m.colors[LEVELS / 2].map(|c| c as f64 * 0.3);
        let color = [color[0], color[1], color[2], 0.0];
        lit_cells(&self.ink, 0.05, |k, w| {
            if w > 0.05f32 as f64 && m.lit[k] < 0.2 {
                let level = ((w * (THREAD_LEVELS - 1) as f64 + 0.5) as usize).min(THREAD_LEVELS - 1);
                out.cells[k] = [self.thread[k], (LEVELS + level) as u8];
                out.light[k] = shine(&color, w);
            }
        });
    }
}
