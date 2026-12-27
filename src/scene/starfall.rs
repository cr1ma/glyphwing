//! Night sky: stars twinkle, comets fall diagonally and burn up, leaving fading embers behind.

use super::fast;
use super::mosaic::{Mosaic, Theme, COLD, LOOP};
use super::sky::{noise, Stars};
use super::{rnd, Frame, Look, Scene};
use std::f64::consts::TAU;

const SKY: u8 = 0;
const FIRE: u8 = 1;
const ICE: u8 = 2;

#[rustfmt::skip]
static THEMES: [Theme; 3] = [
    Theme {
        ramp: [
            (0.0, [9, 11, 30]), (0.16, [20, 26, 66]), (0.32, [42, 56, 124]), (0.5, [84, 108, 190]),
            (0.68, [142, 170, 236]), (0.84, [200, 218, 255]), (1.0, [250, 252, 255]),
        ],
        dark: [40, 56, 120], halo: [13, 15, 42], grid_tile: [80, 95, 170], grid_ink: [130, 150, 225], tint: COLD,
    },
    Theme::extra([
        (0.0, [34, 8, 8]), (0.16, [92, 18, 8]), (0.32, [168, 40, 10]), (0.5, [232, 84, 14]),
        (0.68, [255, 146, 36]), (0.84, [255, 208, 100]), (1.0, [255, 250, 226]),
    ], [168, 74, 8], [1.0, 0.82, 0.6]),
    Theme::extra([
        (0.0, [6, 20, 34]), (0.16, [8, 48, 80]), (0.32, [12, 92, 132]), (0.5, [24, 154, 186]),
        (0.68, [80, 212, 226]), (0.84, [168, 242, 244]), (1.0, [240, 255, 255]),
    ], [10, 100, 120], [0.7, 0.9, 1.0]),
];

/// Flight of a comet or a shooting star, once per loop.
struct Comet {
    id: i32,
    hue: u8,
    /// Start and duration as fractions of the loop.
    start: f64,
    span: f64,
    /// Origin, direction (unit vector) and distance in cells.
    from: (f64, f64),
    dir: (f64, f64),
    way: f64,
    /// Head radius and tail length.
    r: f64,
    tail: f64,
    lum: f64,
    /// Flares up and fades in the middle of the sky instead of crossing it.
    brief: bool,
    /// Tail shape at every half cell from the head.
    shape: Vec<Slice>,
}

/// A slice of the tail: fraction of the length, its root, half-width and heat on the axis.
struct Slice {
    f: f64,
    root: f64,
    half: f64,
    heat: f64,
}

fn slices(r: f64, tail: f64) -> Vec<Slice> {
    (0..=(tail * 2.0) as i32 + 1)
        .map(|i| {
            let f = (i as f64 * 0.5 / tail).min(1.0);
            Slice { f, root: f.sqrt(), half: r * (1.0 - f).powf(0.6), heat: (1.0 - f).powf(1.25) }
        })
        .collect()
}

pub struct Starfall {
    mosaic: Mosaic,
    /// The Milky Way: never changes.
    haze: Vec<f32>,
    stars: Stars,
    comets: Vec<Comet>,
    /// Scratch: current bend and half-width of the tail.
    bent: Vec<(f64, f64)>,
}

impl Starfall {
    pub fn new(cw: usize, ch: usize) -> Self {
        let (w, h) = (cw as f64, ch as f64);
        // The band of the Milky Way runs across the comets' course. Distance from its axis, relative to its width.
        let band = |x: f64, y: f64| {
            let (u, v) = (x / w - 0.5, y / h - 0.5);
            let bend = 0.07 * (u * 7.0 + 1.0).sin();
            ((v * 0.8 - u * 0.62 + bend) / 0.24).abs()
        };
        let mut haze = vec![0.0; cw * ch];
        for (k, v) in haze.iter_mut().enumerate() {
            let (x, y) = ((k % cw) as f64, (k / cw) as f64);
            let cloud = noise(x / 7.0, y / 7.0, 5) * 0.6 + noise(x / 3.0, y / 3.0, 6) * 0.4;
            let f = (1.0 - band(x, y)).max(0.0);
            *v = ((f.powf(0.8) * (cloud * 1.5 - 0.42)).max(0.0) * 0.2 * (0.6 + 0.8 * rnd(k as i32, 9))) as f32;
        }
        // There are more stars along the Milky Way.
        let stars = Stars::new((cw, ch), cw * ch / 38, |x, y| 1.0 - 0.6 * band(x, y).min(1.0));

        let mut comets = vec![];
        // All fall in almost the same direction: from the upper right to the lower left.
        let dir = |i: i32| {
            let a = 0.66 + 0.16 * (rnd(i, 31) - 0.5);
            (-a.cos(), a.sin())
        };
        let reach = w.hypot(h) / 2.0;
        let (big, small) = (8, 11);
        for i in 0..big + small {
            let main = i < big;
            let (n, of) = if main { (i, big) } else { (i - big, small) };
            let q = |j: i32| rnd(i + 3, j);
            let r = if main { 2.3 + 1.7 * q(11) } else { 1.0 + 0.7 * q(11) };
            let tail = r * (17.0 + 7.0 * q(12));
            let dir = dir(i);
            // Middle of the path: near comets take turns in different parts of the screen.
            let lane = ((n as f64 * 0.382 + 0.2 * q(13)) % 1.0 - 0.5) * 1.35 * reach;
            let mid = (w / 2.0 - dir.1 * lane, h / 2.0 + dir.0 * lane);
            let way = 2.0 * reach + tail + 8.0;
            comets.push(Comet {
                id: i,
                hue: if n % 4 == 2 { ICE } else { FIRE },
                start: (n as f64 + 0.5 * q(14)) / of as f64 + if main { 0.0 } else { 0.07 },
                span: way / ((if main { 27.0 } else { 40.0 }) + 10.0 * q(15)) / LOOP,
                from: (mid.0 - dir.0 * (reach + 4.0), mid.1 - dir.1 * (reach + 4.0)),
                dir,
                way,
                r,
                tail,
                lum: if main { 1.0 } else { 0.8 },
                brief: false,
                shape: slices(r, tail),
            });
        }
        let quick = 40;
        for n in 0..quick {
            let (i, q) = (n + 100, |j: i32| rnd(n + 100, j));
            let way = 26.0 + 30.0 * q(12);
            let dir = dir(i);
            comets.push(Comet {
                id: i,
                hue: SKY,
                start: (n as f64 + q(14)) / quick as f64,
                span: (0.7 + 0.5 * q(15)) / LOOP,
                from: (w * (0.12 + 0.98 * q(16)), h * (0.75 * q(17) - 0.05)),
                dir,
                way,
                r: 0.7,
                tail: 16.0 + 12.0 * q(18),
                shape: slices(0.7, 16.0 + 12.0 * q(18)),
                lum: 0.8 + 0.2 * q(19),
                brief: true,
            });
        }
        Starfall { mosaic: Mosaic::with(cw, ch, &THEMES), haze, stars, comets, bent: vec![] }
    }
}

/// The `x` for which `lo <= a + b * x <= hi`.
fn between(a: f64, b: f64, lo: f64, hi: f64) -> (f64, f64) {
    let (p, q) = ((lo - a) / b, (hi - a) / b);
    (p.min(q), p.max(q))
}

impl Comet {
    fn paint(&self, p: f64, m: &mut Mosaic, bent: &mut Vec<(f64, f64)>) {
        let u = (p - self.start).rem_euclid(1.0) / self.span;
        if u >= 1.0 {
            return;
        }
        let (dx, dy) = self.dir;
        let (hx, hy) = (self.from.0 + dx * self.way * u, self.from.1 + dy * self.way * u);
        let lum = self.lum * if self.brief { (u * TAU / 2.0).sin() } else { 1.0 };
        let (r, tail) = (self.r, self.tail);
        let wide = r * 1.9 + 0.5;
        // The flame flutters: waves run backwards along the tail.
        let (fast, slow) = (p * 75.0 * TAU, p * 41.0 * TAU);
        bent.clear();
        bent.extend(self.shape.iter().enumerate().map(|(i, c)| {
            let s = i as f64 * 0.5;
            let flick = (s * 0.8 - fast).sin();
            (
                ((s * 0.55 - fast).sin() * 0.3 + (s * 0.23 - slow).sin() * 0.4) * r * c.root,
                c.half * (0.92 + 0.3 * flick * c.f),
            )
        }));
        let ey = hy - dy * tail;
        let top = (hy.min(ey) - wide - 1.0).max(0.0) as usize;
        let bottom = ((hy.max(ey) + wide + 2.0).max(0.0) as usize).min(m.ch);
        for y in top..bottom {
            let cy = y as f64 + 0.5 - hy;
            // Cells of the row inside the tail: `s` back from the head, `q` across.
            let (a, b) = between(-cy * dy, -dx, -r - 1.0, tail);
            let (c, d) = between(cy * dx, -dy, -wide, wide);
            let from = (hx + a.max(c) - 0.5).max(0.0) as usize;
            let to = ((hx + b.min(d) + 0.5).max(0.0) as usize).min(m.cw);
            for x in from..to {
                let cx = x as f64 + 0.5 - hx;
                let (s, q) = (-(cx * dx + cy * dy), cy * dx - cx * dy);
                let k = y * m.cw + x;
                let i = ((s * 2.0 + 0.5).max(0.0) as usize).min(self.shape.len() - 1);
                let (Slice { f, heat, .. }, (sway, half)) = (&self.shape[i], bent[i]);
                let own = rnd(k as i32, self.id + 50); // each cell has its own while the comet flies past
                let head = r + 0.5 - (s * s + q * q).sqrt();
                let side = (q + sway).abs();
                let cover = (half - side + 0.5).clamp(0.0, 1.0);
                // Further from the head the tail cools down and crumbles into embers.
                let hold = ((own - f * 1.05) * 5.0 + 1.0).clamp(0.0, 1.0);
                let inner = 1.0 - side / (half + 0.6);
                let heat = heat * (0.62 + 0.38 * inner.max(0.0)) * (0.84 + 0.16 * own);
                let flame = if s > 0.0 { cover * hold * heat } else { 0.0 };
                // Sparks fly wider than the flame.
                let spark = if own > 0.88 && s > 0.0 && q.abs() < r * (0.7 + 1.2 * f) {
                    (1.0 - f) * (own - 0.88) * 6.0
                } else {
                    0.0
                };
                let v = flame.max(spark).max(head.clamp(0.0, 1.0) * (0.86 + 0.14 * own)) * lum;
                if v > 0.04 {
                    m.light(k, v as f32, self.hue);
                }
            }
        }
    }
}

impl Scene for Starfall {
    fn look(&self) -> Look {
        self.mosaic.look()
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        fast::wide(|| self.fill(t, out));
    }
}

impl Starfall {
    #[inline(always)]
    fn fill(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        let m = &mut self.mosaic;
        m.lit.copy_from_slice(&self.haze);
        m.hue.fill(SKY);
        self.stars.draw(p, m, SKY);
        for c in &self.comets {
            c.paint(p, m, &mut self.bent);
        }
        m.emit_hued(t, out);
    }
}
