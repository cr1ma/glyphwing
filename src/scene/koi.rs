//! Koi in a dark pond: they circle smoothly under water lilies, with glints and rings on the water.

use super::fast;
use super::mosaic::{Mosaic, Theme, COLD, LOOP};
use super::{rnd, Frame, Look, Scene};
use std::f64::consts::TAU;

const WATER: u8 = 0;
const RED: u8 = 1;
const WHITE: u8 = 2;
const LEAF: u8 = 3;
const LOTUS: u8 = 4;

#[rustfmt::skip]
static THEMES: [Theme; 5] = [
    Theme {
        ramp: [
            (0.0, [4, 22, 30]), (0.16, [8, 46, 58]), (0.32, [14, 82, 98]), (0.5, [30, 130, 146]),
            (0.68, [84, 184, 192]), (0.84, [160, 224, 226]), (1.0, [236, 252, 250]),
        ],
        dark: [10, 80, 90], halo: [4, 26, 32], grid_tile: [50, 120, 125], grid_ink: [80, 170, 170], tint: COLD,
    },
    Theme::extra([
        (0.0, [38, 10, 6]), (0.16, [96, 22, 8]), (0.32, [164, 40, 10]), (0.5, [226, 70, 16]),
        (0.68, [252, 118, 38]), (0.84, [255, 176, 92]), (1.0, [255, 232, 190]),
    ], [150, 50, 10], [0.7, 0.55, 0.4]),
    Theme::extra([
        (0.0, [26, 24, 24]), (0.16, [66, 60, 56]), (0.32, [120, 110, 102]), (0.5, [178, 166, 152]),
        (0.68, [222, 210, 194]), (0.84, [246, 238, 226]), (1.0, [255, 253, 248]),
    ], [130, 110, 90], [0.4, 0.42, 0.42]),
    Theme::extra([
        (0.0, [6, 26, 14]), (0.16, [12, 52, 26]), (0.32, [22, 86, 40]), (0.5, [44, 126, 56]),
        (0.68, [92, 172, 82]), (0.84, [156, 212, 128]), (1.0, [226, 246, 200]),
    ], [20, 80, 30], [0.3, 0.45, 0.3]),
    Theme::extra([
        (0.0, [40, 12, 30]), (0.16, [92, 28, 66]), (0.32, [156, 52, 106]), (0.5, [216, 92, 146]),
        (0.68, [246, 146, 186]), (0.84, [255, 200, 220]), (1.0, [255, 244, 248]),
    ], [150, 50, 90], [0.8, 0.6, 0.75]),
];

/// A spot of skin: position across the body in cells, brightness and palette.
struct Scale {
    side: f32,
    lum: f32,
    hue: u8,
}

struct Fish {
    len: f64,
    /// Cross-sections from nose to tail: position (fraction of the length) and spots.
    skin: Vec<(f64, Vec<Scale>)>,
    /// A closed path: center, amplitudes of the first and second harmonic, phases. Swum once per loop.
    center: (f64, f64),
    big: (f64, f64),
    small: (f64, f64),
    phase: [f64; 5],
    way: f64,
    beats: f64,
}

/// Knots along the spine, which is straight between them.
const KNOTS: usize = 11;

struct Ring {
    x: f64,
    y: f64,
    start: f64,
    size: f64,
}

pub struct Koi {
    mosaic: Mosaic,
    /// From deep to shallow: upper fish cover lower ones.
    shoal: Vec<Fish>,
    rings: Vec<Ring>,
    /// Water lilies on the surface: cell, brightness, palette.
    pads: Vec<(usize, f32, u8)>,
    /// Which fish is visible in a cell.
    owner: Vec<u8>,
    /// Sines and cosines of the waves by column and row.
    waves: [[Vec<[f32; 2]>; 2]; 4],
}

/// Waves on the water: horizontal and vertical step, turns per loop, strength.
const WAVES: [(f64, f64, f64, f32); 4] =
    [(0.13, 0.09, 3.0, 1.0), (-0.10, 0.17, 4.0, 0.9), (0.21, -0.13, -3.0, 0.7), (0.05, 0.31, -5.0, 0.5)];

/// Half the body width as a fraction of the length, `s` goes from nose to tail.
fn body(s: f64) -> f64 {
    let front = (1.0 - ((0.3 - s).max(0.0) / 0.3).powi(2)).max(0.0).sqrt();
    let back = 1.0 - ((s - 0.3).max(0.0) / 0.52).powf(1.35) * 0.78;
    0.112 * front.min(back.max(0.0))
}

impl Fish {
    fn new(i: i32, n: i32, (w, h): (f64, f64)) -> Fish {
        let q = |j: i32| rnd(i + 5, j);
        let z = (i as f64 + 0.5) / n as f64;
        let len = 15.0 + 15.0 * z;
        let lum = 0.55 + 0.45 * z;
        // Coat: red patches on white, white patches on red, or entirely red.
        let coat = i % 4;
        let blot = |s: f64, side: f64| super::sky::noise(s * 5.2 + q(1) * 50.0, side / len * 9.0 + 50.0, i + 200);
        let mut skin = vec![];
        let step = 0.62;
        for a in 0..(len / step) as i32 {
            let s = a as f64 * step / len;
            let half = body(s) * len;
            // The tail: a notched fan from 0.8 of the length to the end.
            let fan = ((s - 0.8) / 0.2).clamp(0.0, 1.0);
            let (tail, notch) = (len * (0.03 + 0.12 * fan), len * 0.075 * ((fan - 0.45).max(0.0) / 0.55));
            // Pectoral fins are swept back.
            let fin =
                if (0.27..0.44).contains(&s) { len * 0.11 * (1.0 - ((s - 0.38).abs() / 0.11)).max(0.0) } else { 0.0 };
            let reach = if s > 0.8 { half.max(tail) } else { half + fin };
            let mut row = vec![];
            let mut side = -(reach / step).floor() * step;
            while side <= reach {
                let y = side.abs();
                let (v, hue) = if y <= half + 0.2 && s < 0.86 {
                    let red = match coat {
                        0 | 2 => blot(s, side) > 0.5,
                        1 => blot(s, side) > 0.3,
                        _ => true,
                    };
                    // The back is lighter than the sides, with a highlight along the spine.
                    let round = 1.0 - (y / (half + 0.4)).powi(2) * 0.55;
                    let shine = if y < 0.4 && s > 0.12 && s < 0.7 { 0.12 } else { 0.0 };
                    let eye = (s - 0.1).abs() < 0.03 && y > half - 0.9 && len > 20.0;
                    let base = if red { 0.64 } else { 0.76 };
                    (
                        if eye {
                            0.12
                        } else {
                            base * round + shine + 0.08 * (rnd(a, (side * 4.0) as i32 + i * 7) - 0.5)
                        },
                        if red { RED } else { WHITE },
                    )
                } else if s >= 0.8 && y < notch {
                    side += step;
                    continue;
                } else {
                    // Transparent fins with rays.
                    (0.24 + 0.12 * ((y * 2.4 + s * 20.0).sin()), if coat == 3 { RED } else { WHITE })
                };
                row.push(Scale { side: side as f32, lum: (v * lum) as f32, hue });
                side += step;
            }
            skin.push((s, row));
        }
        let mut fish = Fish {
            len,
            skin,
            center: (0.0, 0.0),
            big: (0.0, 0.0),
            small: (0.0, 0.0),
            phase: [0.0; 5],
            way: 1.0,
            beats: (LOOP * (1.25 - 0.45 * z + 0.2 * q(14))).round(),
        };
        fish.route(i * 61, (w, h));
        fish
    }

    /// Lays out path number `seed`.
    fn route(&mut self, seed: i32, (w, h): (f64, f64)) {
        let q = |j: i32| rnd(seed + 5, j);
        // All swim at a similar speed: 7..11 cells per second, a path of about 270 cells.
        let (rx, ry) = (30.0 + 22.0 * q(2), 23.0 + 16.0 * q(3));
        self.center = (w * (1.1 * q(4) - 0.05), h * (1.1 * q(5) - 0.05));
        self.big = if w >= h { (rx, ry) } else { (ry, rx) };
        self.small = (2.0 + 4.0 * q(6), 2.0 + 4.0 * q(7));
        self.phase = [q(8), q(9), q(10), q(11), q(12)].map(|a| a * TAU);
        self.way = if q(13) < 0.5 { 1.0 } else { -1.0 };
    }

    /// Where the middle of the body is at the moment `p`.
    fn middle(&self, p: f64) -> (f64, f64) {
        let a = self.way * p * TAU;
        let [_, _, dx, dy] = self.path(a);
        let [x, y, ..] = self.path(a - self.way * self.len * 0.45 / dx.hypot(dy).max(1.0));
        (x, y)
    }

    /// Position and velocity (per radian) at a point of the path.
    fn path(&self, a: f64) -> [f64; 4] {
        let [p0, p1, p2, p3, _] = self.phase;
        let (s0, c0) = (a + p0).sin_cos();
        let (s1, c1) = (a + p0 + 0.4 * p1.sin()).sin_cos();
        let (s2, c2) = (2.0 * a + p2).sin_cos();
        let (s3, c3) = (2.0 * a + p3).sin_cos();
        [
            self.center.0 + self.big.0 * c0 + self.small.0 * c2,
            self.center.1 + self.big.1 * s1 + self.small.1 * s3,
            -self.big.0 * s0 - 2.0 * self.small.0 * s2,
            self.big.1 * c1 + 2.0 * self.small.1 * c3,
        ]
    }

    fn draw(&self, p: f64, id: u8, m: &mut Mosaic, owner: &mut [u8]) {
        // The spine retraces the path, so the body bends in turns by itself.
        let mut a = self.way * p * TAU;
        let gap = self.len / (KNOTS - 1) as f64;
        let mut knots = [[0.0; 4]; KNOTS];
        for (i, knot) in knots.iter_mut().enumerate() {
            let [x, y, dx, dy] = self.path(a);
            let speed = dx.hypot(dy).max(1.0);
            let (tx, ty) = (dx / speed * self.way, dy / speed * self.way);
            let s = i as f64 / (KNOTS - 1) as f64;
            // A wave from head to tail.
            let bend = self.len * (0.012 + 0.075 * s * s) * (s * 4.6 - p * self.beats * TAU + self.phase[4]).sin();
            *knot = [x - ty * bend, y + tx * bend, -ty, tx];
            a -= self.way * gap / speed;
        }
        let far = self.len * 1.2;
        let [x, y, ..] = knots[KNOTS / 2];
        if x < -far || y < -far || x > m.cw as f64 + far || y > m.ch as f64 + far {
            return;
        }
        let (w, h) = (m.cw as f32, m.ch as f32);
        for (at, row) in &self.skin {
            let f = at * (KNOTS - 1) as f64;
            let i = f as usize;
            let (f, a, b) = (f - i as f64, &knots[i], &knots[i + 1]);
            let [x, y, nx, ny]: [f32; 4] = std::array::from_fn(|j| (a[j] + (b[j] - a[j]) * f) as f32);
            for s in row {
                let (x, y) = (x + nx * s.side, y + ny * s.side);
                if x >= 0.0 && y >= 0.0 && x < w && y < h {
                    let k = y as usize * m.cw + x as usize;
                    let (lit, hue, owner) = (&mut m.lit[k], &mut m.hue[k], &mut owner[k]);
                    // Cover other fish, keep the brightest of our own spots. Branchless: the outcome is unpredictable.
                    let on = (*owner != id) | (s.lum > *lit);
                    *lit = if on { s.lum } else { *lit };
                    *hue = if on { s.hue } else { *hue };
                    *owner = id;
                }
            }
        }
    }
}

impl Koi {
    pub fn new(cw: usize, ch: usize) -> Self {
        let (w, h) = (cw as f64, ch as f64);
        let count = 13;
        // Water lilies keep to the corners, the middle of the pond is open.
        let mut top = vec![(0.0f32, WATER); cw * ch];
        let mut taken: Vec<(f64, f64, f64)> = vec![];
        for i in 0..24 {
            let q = |j: i32| rnd(i + 70, j);
            let corner = i % 3;
            let (cx, cy) = [(0.06, 0.93), (0.95, 0.12), (0.93, 0.95)][corner as usize];
            let (x, y) = (w * cx + (q(1) - 0.5) * 38.0, h * cy + (q(2) - 0.5) * 30.0);
            let (r, cut) = (3.6 + 4.0 * q(3), q(4) * TAU);
            if taken.iter().any(|t| (t.0 - x).hypot(t.1 - y) < t.2 + r + 0.5) {
                continue;
            }
            taken.push((x, y, r));
            for (cell, spot) in top.iter_mut().enumerate() {
                let (dx, dy) = ((cell % cw) as f64 + 0.5 - x, (cell / cw) as f64 + 0.5 - y);
                let d = dx.hypot(dy);
                if d > r {
                    continue;
                }
                let a = (dy.atan2(dx) - cut).rem_euclid(TAU);
                if a.min(TAU - a) < 0.3 && d > 0.8 {
                    continue;
                }
                let vein = (a * 7.0).cos().max(0.0).powi(6) * 0.12;
                let rim = if d > r - 1.0 { 0.12 } else { 0.0 };
                *spot = ((0.17 + 0.09 * (1.0 - d / r) + vein + rim + 0.06 * rnd(cell as i32, 33)) as f32, LEAF);
            }
            if taken.len() % 4 == 1 {
                let (x, y) = (x + 1.0, y - 1.0);
                for (cell, spot) in top.iter_mut().enumerate() {
                    let (dx, dy) = ((cell % cw) as f64 + 0.5 - x, (cell / cw) as f64 + 0.5 - y);
                    let (d, a) = (dx.hypot(dy), dy.atan2(dx));
                    let petal = 3.5 + 0.9 * (a * 6.0).cos();
                    if d < petal {
                        *spot = ((0.95 - 0.13 * d - 0.12 * (a * 6.0).cos().min(0.0).abs()) as f32, LOTUS);
                    }
                }
            }
        }
        // For every fish find the path that meets the others least often, starting with the largest.
        let mut shoal: Vec<Fish> = (0..count).map(|i| Fish::new(i, count, (w, h))).collect();
        for i in (0..shoal.len()).rev() {
            let (fish, placed) = shoal[i..].split_first_mut().unwrap();
            let mut best = (f64::MIN, 0);
            for seed in 0..60 {
                let seed = i as i32 * 61 + seed;
                fish.route(seed, (w, h));
                let score: f64 = (0..30)
                    .map(|k| {
                        let p = k as f64 / 30.0;
                        let (x, y) = fish.middle(p);
                        let near = placed
                            .iter()
                            .map(|o| {
                                let (a, b) = o.middle(p);
                                (x - a).hypot(y - b) / (fish.len + o.len)
                            })
                            .fold(1.0, f64::min);
                        // Leaving the screen is fine, but not for long.
                        let seen = x > 0.0 && y > 0.0 && x < w && y < h;
                        (near - 0.55).min(0.0) * 6.0 + near * 0.3 + if seen { 0.35 } else { 0.0 }
                    })
                    .sum();
                if score > best.0 {
                    best = (score, seed);
                }
            }
            fish.route(best.1, (w, h));
        }
        Koi {
            mosaic: Mosaic::with(cw, ch, &THEMES),
            shoal,
            rings: (0..14)
                .map(|i| Ring {
                    x: w * rnd(i, 81),
                    y: h * rnd(i, 82),
                    start: (i as f64 + rnd(i, 83)) / 14.0,
                    size: 7.0 + 9.0 * rnd(i, 84),
                })
                .collect(),
            pads: top.iter().enumerate().filter(|(_, v)| v.0 > 0.0).map(|(k, v)| (k, v.0, v.1)).collect(),
            owner: vec![255; cw * ch],
            waves: WAVES.map(|(a, b, ..)| {
                [(a, cw), (b, ch)].map(|(step, n)| {
                    (0..n)
                        .map(|i| {
                            let (s, c) = (i as f64 * step).sin_cos();
                            [s as f32, c as f32]
                        })
                        .collect()
                })
            }),
        }
    }
}

impl Scene for Koi {
    fn look(&self) -> Look {
        self.mosaic.look()
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        fast::wide(|| self.fill(t, out));
    }
}

impl Koi {
    #[inline(always)]
    fn fill(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        let m = &mut self.mosaic;
        let (cw, ch) = (m.cw, m.ch);
        m.hue.fill(WATER);
        self.owner.fill(255);
        // Glints: bright veins where waves of different directions cancel each other out.
        let turned: [([f32; 2], f32); 4] = std::array::from_fn(|i| {
            let (s, c) = (p * WAVES[i].2 * TAU).sin_cos();
            ([s as f32, c as f32], WAVES[i].3)
        });
        for y in 0..ch {
            let line = &mut m.lit[y * cw..][..cw];
            line.fill(0.0);
            for (w, &([ts, tc], size)) in self.waves.iter().zip(&turned) {
                let [s, c] = w[1][y];
                let (s, c) = ((s * tc + c * ts) * size, (c * tc - s * ts) * size);
                for (v, x) in line.iter_mut().zip(&w[0]) {
                    *v += x[0] * c + x[1] * s; // sine of a sum
                }
            }
            for v in line {
                *v = 0.125 - 0.27 * v.abs();
            }
        }
        for r in &self.rings {
            let u = (p - r.start).rem_euclid(1.0) * LOOP / 3.4;
            if u >= 1.0 {
                continue;
            }
            let (size, lum) = (u.sqrt() * r.size, 0.34 * (1.0 - u) * (u * 12.0).min(1.0));
            for y in super::mosaic::span(r.y, size + 1.0, ch) {
                for x in super::mosaic::span(r.x, size + 1.0, cw) {
                    let d = (x as f64 + 0.5 - r.x).hypot(y as f64 + 0.5 - r.y);
                    let v = (1.0 - (d - size).abs()).max(0.6 * (1.0 - (d - size * 0.55).abs())).max(0.0);
                    m.light(y * cw + x, (v * lum) as f32, WATER);
                }
            }
        }
        for (i, f) in self.shoal.iter().enumerate() {
            f.draw(p, i as u8, m, &mut self.owner);
        }
        for &(k, v, hue) in &self.pads {
            m.lit[k] = v;
            m.hue[k] = hue;
        }
        m.emit_hued(t, out);
    }
}
