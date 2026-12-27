//! Northern lights: curtains of light sway above a forest and are reflected in a lake.

use super::fast::{self, Job, Lane};
use super::mosaic::{Mosaic, Theme, COLD, LOOP};
use super::sky::{noise, Stars};
use super::{rnd, Frame, Look, Scene};
use std::f64::consts::TAU;

const NIGHT: u8 = 0;
/// Aurora palettes from bottom to top: `GREEN..GREEN + BANDS`.
const GREEN: u8 = 1;
const BANDS: f64 = 4.0;

/// Half the sky is lit at once, so the glow is at half strength.
const SOFT: [f64; 3] = [0.4, 0.5, 0.5];

#[rustfmt::skip]
static THEMES: [Theme; 5] = [
    Theme {
        ramp: [
            (0.0, [7, 16, 26]), (0.16, [16, 36, 56]), (0.32, [36, 72, 104]), (0.5, [78, 124, 164]),
            (0.68, [138, 184, 216]), (0.84, [200, 226, 246]), (1.0, [250, 254, 255]),
        ],
        dark: [30, 70, 100], halo: [5, 24, 34], grid_tile: [60, 120, 130], grid_ink: [90, 180, 175], tint: COLD,
    },
    Theme::extra([
        (0.0, [4, 28, 20]), (0.16, [6, 62, 38]), (0.32, [10, 110, 60]), (0.5, [28, 176, 88]),
        (0.68, [84, 232, 124]), (0.84, [168, 252, 170]), (1.0, [238, 255, 226]),
    ], [10, 100, 50], SOFT),
    Theme::extra([
        (0.0, [4, 26, 32]), (0.16, [6, 56, 66]), (0.32, [8, 100, 108]), (0.5, [18, 162, 158]),
        (0.68, [66, 220, 200]), (0.84, [156, 248, 226]), (1.0, [232, 255, 248]),
    ], [8, 96, 90], SOFT),
    Theme::extra([
        (0.0, [12, 18, 42]), (0.16, [26, 40, 92]), (0.32, [44, 66, 146]), (0.5, [76, 104, 204]),
        (0.68, [128, 150, 244]), (0.84, [190, 200, 255]), (1.0, [240, 244, 255]),
    ], [40, 50, 130], SOFT),
    Theme::extra([
        (0.0, [26, 10, 42]), (0.16, [60, 20, 90]), (0.32, [102, 34, 142]), (0.5, [154, 58, 194]),
        (0.68, [206, 104, 232]), (0.84, [236, 172, 250]), (1.0, [252, 236, 255]),
    ], [90, 30, 120], SOFT),
];

/// A curtain: height of the lower edge, wave amplitude, ray length (fractions of screen height) and brightness.
struct Curtain {
    base: f64,
    wave: f64,
    tall: f64,
    lum: f64,
    id: f64,
}

const CURTAINS: [Curtain; 3] = [
    Curtain { base: 0.34, wave: 0.07, tall: 0.30, lum: 0.42, id: 0.0 },
    Curtain { base: 0.47, wave: 0.09, tall: 0.42, lum: 0.62, id: 1.7 },
    Curtain { base: 0.61, wave: 0.08, tall: 0.52, lum: 0.80, id: 3.9 },
];

pub struct Aurora {
    mosaic: Mosaic,
    stars: Stars,
    /// The line between forest and water.
    shore: usize,
    /// Treetop in every column.
    ridge: Vec<usize>,
    /// Random offset into the palette, so that colors blend as grain rather than in bands.
    grain: Vec<f32>,
    /// For every curtain, by column: lower edge, one over ray length, brightness.
    edge: [[Vec<f64>; 3]; 3],
    /// One row: sum of the curtains, the brightest of them and the height above its edge.
    row: [Vec<f64>; 3],
}

impl Aurora {
    pub fn new(cw: usize, ch: usize) -> Self {
        let shore = (ch as f64 * 0.83) as usize;
        let ridge = (0..cw)
            .map(|x| {
                // The far shore is hilly, with fir trees of different heights on it.
                let x = x as f64;
                let hill = 1.0 + 5.0 * noise(x / 23.0, 0.0, 3);
                let tree = (-2..=2)
                    .map(|d| {
                        let slot = (x / 5.0).floor() + d as f64;
                        let top = 4.0 + 7.0 * rnd(slot as i32, 41);
                        let mid = (slot + 0.2 + 0.6 * rnd(slot as i32, 42)) * 5.0;
                        top - (x + 0.5 - mid).abs() * 2.6
                    })
                    .fold(0.0, f64::max);
                shore.saturating_sub((hill + tree) as usize)
            })
            .collect();
        let wide = cw.next_multiple_of(4);
        Aurora {
            mosaic: Mosaic::with(cw, ch, &THEMES),
            stars: Stars::new((cw, ch), cw * ch / 60, |_, y| if y < ch as f64 * 0.8 { 1.0 } else { 0.0 }),
            shore,
            ridge,
            grain: (0..cw * ch).map(|k| rnd(k as i32, 77) as f32).collect(),
            edge: std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; wide])),
            row: std::array::from_fn(|_| vec![0.0; wide]),
        }
    }
}

/// `cos(x)` with the phase given in whole turns per loop.
#[inline(always)]
fn wave<V: Lane>(x: V, turns: f64) -> V {
    fast::cos(x + V::all(turns * TAU))
}

struct Draw<'a>(&'a mut Aurora, f64);

impl Job for Draw<'_> {
    #[inline(always)]
    fn go<V: Lane>(self) {
        let Draw(Aurora { mosaic: m, edge, row: [sum, best, height], grain, shore, .. }, p) = self;
        let (cw, ch) = (m.cw, m.ch as f64);
        let k = V::all;
        let mut spans = [(0.0, 0.0); 3];
        for ((c, e), span) in CURTAINS.iter().zip(edge.iter_mut()).zip(&mut spans) {
            let mut i = 0;
            while i < cw {
                let x = (fast::steps::<V>() + k(i as f64)) * k(1.0 / ch) + k(c.id);
                // Folds: large waves travel towards each other, small ones tremble.
                let fold = wave(x * k(2.6), p)
                    + k(0.55) * wave(x * k(5.3) + k(c.id * 2.0), -2.0 * p)
                    + k(0.2) * wave(x * k(11.0), 3.0 * p);
                let base = k(ch) * (k(c.base) + k(c.wave * 0.6) * fold);
                // Rays: a dense comb that wanders along with the folds.
                let comb = x * k(46.0) + k(5.0) * wave(x * k(3.1), p) + k(2.4) * wave(x * k(7.7), -p);
                let ray = k(0.62) + k(0.22) * wave(comb, 2.0 * p) + k(0.16) * wave(comb * k(2.37), -3.0 * p);
                // Patches of light drift slowly along the curtain.
                let patch = k(0.56) + k(0.44) * wave(x * k(1.9) + k(1.3) * wave(x * k(0.8), p), -p + c.id);
                base.store(&mut e[0], i);
                let tall = k(ch * c.tall) * (k(0.62) + k(0.38) * wave(comb * k(0.61), p)) * (k(0.6) + k(0.4) * patch);
                (k(1.0) / tall).store(&mut e[1], i);
                (k(c.lum) * ray * patch).store(&mut e[2], i);
                i += V::WIDTH;
            }
            // Rows that contain the curtain at all.
            let (mut top, mut low) = (ch, 0.0f64);
            for (&b, &t) in e[0][..cw].iter().zip(&e[1]) {
                (top, low) = (top.min(b - 1.0 / t), low.max(b));
            }
            *span = (top - 1.0, low + 3.0);
        }
        let bottom = spans.iter().fold(0.0, |a: f64, s| a.max(s.1)).min(*shore as f64) as usize;
        for y in 0..bottom {
            let mut i = 0;
            while i < cw {
                let (mut s, mut b, mut h) = (k(0.0), k(0.0), k(0.0));
                for (e, span) in edge.iter().zip(&spans) {
                    if (y as f64) < span.0 || y as f64 > span.1 {
                        continue;
                    }
                    let d = V::load(&e[0], i) - k(y as f64 + 0.5);
                    let up = d * V::load(&e[1], i);
                    let fade = (k(1.0) - up).max(k(0.0));
                    // The lower edge is sharp, the rays fade upwards.
                    let v = V::load(&e[2], i)
                        * (d * k(0.45) + k(0.9)).max(k(0.0)).min(k(1.0))
                        * fade
                        * (k(0.35) + k(0.65) * fade); // roughly a power of 1.5
                    let brighter = b.less(v);
                    b = V::pick(brighter, v, b);
                    h = V::pick(brighter, up, h);
                    s = s + v;
                }
                s.store(sum, i);
                b.store(best, i);
                h.store(height, i);
                i += V::WIDTH;
            }
            let line = y * cw..(y + 1) * cw;
            let cells = m.lit[line.clone()].iter_mut().zip(&mut m.hue[line.clone()]).zip(&grain[line]);
            for (((lit, hue), &grain), (&sum, &height)) in cells.zip(sum.iter().zip(height.iter())) {
                let v = (sum * 0.9).min(0.86) as f32;
                let h = (height.max(0.0) as f32 * 4.4 + grain * 1.3 - 0.75).max(0.0).min(BANDS as f32 - 1.0);
                let on = v > *lit; // branchless: the curtain edge moves all the time
                *lit = if on { v } else { *lit };
                // SAFETY: `h` is within 0..BANDS, and `max` turns NaN into zero.
                *hue = if on { GREEN + unsafe { h.to_int_unchecked::<i32>() } as u8 } else { *hue };
            }
        }
    }
}

impl Scene for Aurora {
    fn look(&self) -> Look {
        self.mosaic.look()
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        fast::wide(|| self.fill(t, out));
    }
}

impl Aurora {
    #[inline(always)]
    fn fill(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        self.mosaic.lit.fill(0.0);
        self.mosaic.hue.fill(NIGHT);
        self.stars.draw(p, &mut self.mosaic, NIGHT);
        Draw(self, p).run();
        let m = &mut self.mosaic;
        let (cw, ch, shore) = (m.cw, m.ch, self.shore);
        for (x, &top) in self.ridge.iter().enumerate() {
            for y in top..shore {
                // The forest is slightly darker than the night, treetops catch a little light.
                m.lit[y * cw + x] = if y == top { 0.13 } else { 0.055 };
                m.hue[y * cw + x] = GREEN + 1;
            }
        }
        // The lake: a compressed, rippling reflection of the sky.
        for y in shore..ch {
            let deep = (y - shore) as f64;
            let from = (shore as f64 - 1.0 - deep * 3.4).max(0.0) as usize;
            let shift = ((deep * 1.9 + p * 12.0 * TAU).sin() * (0.6 + deep * 0.12)).round() as isize;
            let dim = 0.62 - 0.018 * deep as f32;
            for x in 0..cw {
                let s = from * cw + (x as isize + shift).clamp(0, cw as isize - 1) as usize;
                let k = y * cw + x;
                let v = m.lit[s] * dim * (0.55 + 0.45 * self.grain[k]);
                m.lit[k] = v;
                m.hue[k] = m.hue[s].max(1);
            }
        }
        m.emit_hued(t, out);
    }
}
