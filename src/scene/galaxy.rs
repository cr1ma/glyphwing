//! A tilted spiral galaxy: arms of thousands of stars rotate slowly around a golden core.

use super::fast;
use super::mosaic::{Mosaic, Theme, COLD, LOOP};
use super::sky::{noise, Stars};
use super::{rnd, Frame, Look, Scene};
use std::f64::consts::{PI, TAU};

const BLUE: u8 = 0;
const VIOLET: u8 = 1;
const ROSE: u8 = 2;
const GOLD: u8 = 3;

#[rustfmt::skip]
static THEMES: [Theme; 4] = [
    Theme {
        ramp: [
            (0.0, [8, 14, 36]), (0.16, [18, 34, 80]), (0.32, [34, 66, 144]), (0.5, [64, 116, 214]),
            (0.68, [124, 176, 248]), (0.84, [192, 222, 255]), (1.0, [250, 253, 255]),
        ],
        dark: [30, 60, 130], halo: [16, 9, 32], grid_tile: [90, 85, 160], grid_ink: [140, 130, 215], tint: COLD,
    },
    Theme::extra([
        (0.0, [16, 10, 38]), (0.16, [40, 24, 88]), (0.32, [76, 44, 150]), (0.5, [124, 80, 214]),
        (0.68, [174, 136, 248]), (0.84, [216, 196, 255]), (1.0, [250, 244, 255]),
    ], [70, 40, 130], [0.7, 0.75, 0.9]),
    Theme::extra([
        (0.0, [36, 8, 28]), (0.16, [84, 18, 62]), (0.32, [146, 34, 98]), (0.5, [214, 66, 136]),
        (0.68, [250, 122, 172]), (0.84, [255, 188, 212]), (1.0, [255, 244, 248]),
    ], [130, 30, 80], [0.8, 0.7, 0.8]),
    Theme::extra([
        (0.0, [36, 16, 10]), (0.16, [88, 40, 16]), (0.32, [156, 78, 26]), (0.5, [222, 134, 50]),
        (0.68, [255, 190, 100]), (0.84, [255, 226, 168]), (1.0, [255, 252, 238]),
    ], [150, 84, 20], [0.75, 0.65, 0.5]),
];

/// An arm star in the plane of the galaxy. An identical one always flies opposite to it, so half a turn
/// per loop brings the picture back to the start.
struct Dot {
    x: f64,
    y: f64,
    lum: f32,
}

pub struct Galaxy {
    mosaic: Mosaic,
    dots: Vec<Dot>,
    /// Bright pink nebulae in the arms.
    clouds: Vec<Dot>,
    /// The still glow of the core and the palette of every cell.
    core: Vec<f32>,
    hue: Vec<u8>,
    stars: Stars,
    /// From the plane of the galaxy to the screen: matrix columns.
    to_x: (f64, f64),
    to_y: (f64, f64),
}

impl Galaxy {
    pub fn new(cw: usize, ch: usize) -> Self {
        let (w, h) = (cw as f64, ch as f64);
        // The galaxy stands upright on a tall screen and lies down on a wide one.
        let turn: f64 = if w >= h { -0.36 } else { -1.05 };
        let (sin, cos) = turn.sin_cos();
        let flat = 0.5;
        let size = w.hypot(h) * 0.47;
        let place = |a: f64, r: f64| (r * a.cos(), r * a.sin());
        let gauss = |i: i32| rnd(i, 21) + rnd(i, 22) + rnd(i, 23) - 1.5;
        // Arm angle at distance `r` (fraction of the radius): a logarithmic spiral.
        let spiral = |r: f64| (r / 0.06).ln() / 0.31;
        let count = (w * h * 0.14) as i32;
        let dots = (0..count)
            .map(|i| {
                let r = 0.05 + 0.95 * rnd(i, 24).powf(0.72);
                // A quarter of the stars is scattered between the arms.
                let loose = rnd(i, 25) < 0.26;
                let a = if loose { rnd(i, 26) * TAU } else { spiral(r) + gauss(i) * (0.8 - 0.3 * r) };
                let (x, y) = place(a, r * size);
                let fade = (1.0 - r).powf(0.55);
                Dot {
                    x,
                    y,
                    lum: ((0.09 + 0.36 * rnd(i, 27).powi(3)) * (0.35 + 0.75 * fade) * if loose { 0.7 } else { 1.0 })
                        as f32,
                }
            })
            .collect();
        let clouds = (0..34)
            .map(|i| {
                let r = 0.2 + 0.62 * rnd(i, 34);
                let (x, y) = place(spiral(r) + 0.12 * gauss(i + 900), r * size);
                Dot { x, y, lum: (0.35 + 0.3 * rnd(i, 35)) as f32 }
            })
            .collect();
        let (mut core, mut hue) = (vec![0.0; cw * ch], vec![BLUE; cw * ch]);
        for k in 0..cw * ch {
            let (x, y) = ((k % cw) as f64 + 0.5 - w / 2.0, (k / cw) as f64 + 0.5 - h / 2.0);
            let (u, v) = (x * cos + y * sin, y * cos - x * sin);
            let r = u.hypot(v / flat) / size;
            let bulge = u.hypot(v / 0.72) / size;
            core[k] = (1.0 * (-bulge * 20.0).exp()
                + 0.24 * (-r * 5.0).exp() * (0.7 + 0.6 * noise(x / 4.0 + 90.0, y / 4.0 + 90.0, 8)))
                as f32;
            let at = r + 0.13 * (rnd(k as i32, 61) - 0.5);
            hue[k] = if at < 0.17 {
                GOLD
            } else if at < 0.27 {
                ROSE
            } else if at < 0.56 {
                VIOLET
            } else {
                BLUE
            };
        }
        Galaxy {
            mosaic: Mosaic::with(cw, ch, &THEMES),
            dots,
            clouds,
            core,
            hue,
            stars: Stars::new((cw, ch), cw * ch / 85, |_, _| 1.0),
            to_x: (cos, -sin * flat),
            to_y: (sin, cos * flat),
        }
    }
}

impl Scene for Galaxy {
    fn look(&self) -> Look {
        self.mosaic.look()
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        fast::wide(|| self.fill(t, out));
    }
}

impl Galaxy {
    #[inline(always)]
    fn fill(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        let m = &mut self.mosaic;
        let (cw, ch) = (m.cw, m.ch);
        m.lit.copy_from_slice(&self.core);
        m.hue.copy_from_slice(&self.hue);
        // The arms trail behind the rotation.
        let (sin, cos) = (-p * PI).sin_cos();
        let (ax, bx) = (self.to_x.0 * cos + self.to_x.1 * sin, self.to_x.1 * cos - self.to_x.0 * sin);
        let (ay, by) = (self.to_y.0 * cos + self.to_y.1 * sin, self.to_y.1 * cos - self.to_y.0 * sin);
        let (mx, my) = (cw as f64 / 2.0 - 0.5, ch as f64 / 2.0 - 0.5);
        let mut put = |d: &Dot, hue: Option<u8>| {
            let (dx, dy) = (d.x * ax + d.y * bx, d.x * ay + d.y * by);
            for (x, y) in [(mx + dx, my + dy), (mx - dx, my - dy)] {
                if x < 0.0 || y < 0.0 || x >= cw as f64 - 1.0 || y >= ch as f64 - 1.0 {
                    continue;
                }
                // Light is split between four cells, so the stars drift instead of jumping.
                let (i, j) = (x as usize, y as usize);
                let (u, v) = ((x - i as f64) as f32, (y - j as f64) as f32);
                let k = j * cw + i;
                for (k, part) in
                    [(k, (1.0 - u) * (1.0 - v)), (k + 1, u * (1.0 - v)), (k + cw, (1.0 - u) * v), (k + cw + 1, u * v)]
                {
                    m.lit[k] += d.lum * part;
                    if let (Some(h), true) = (hue, part > 0.12) {
                        m.hue[k] = h;
                    }
                }
            }
        };
        for d in &self.dots {
            put(d, None)
        }
        for d in &self.clouds {
            put(d, Some(ROSE))
        }
        for v in &mut m.lit {
            *v = v.min(1.0)
        }
        self.stars.draw(p, m, BLUE);
        m.emit_hued(t, out);
    }
}
