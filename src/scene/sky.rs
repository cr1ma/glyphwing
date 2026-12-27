//! Stars and smooth noise, shared by the night sky scenes.

use super::mosaic::Mosaic;
use super::rnd;
use std::f64::consts::TAU;

/// A twinkling star. Bright ones flash rays at their peak.
struct Star {
    x: usize,
    y: usize,
    lum: f64,
    depth: f64,
    freq: f64,
    phase: f64,
    rays: bool,
}

pub struct Stars(Vec<Star>);

impl Stars {
    /// `count` places, each with a star with probability `odds(x, y)`.
    pub fn new((cw, ch): (usize, usize), count: usize, odds: impl Fn(f64, f64) -> f64) -> Stars {
        Stars(
            (0..count as i32)
                .filter_map(|i| {
                    let (x, y) = (rnd(i, 1) * cw as f64, rnd(i, 2) * ch as f64);
                    if rnd(i, 3) > odds(x, y) {
                        return None;
                    }
                    let big = rnd(i, 4).powi(5);
                    Some(Star {
                        x: x as usize,
                        y: y as usize,
                        lum: 0.1 + 0.3 * rnd(i, 5) + 0.6 * big,
                        depth: 0.25 + 0.5 * rnd(i, 6),
                        freq: 3.0 + (rnd(i, 7) * 10.0).floor(),
                        phase: rnd(i, 8),
                        rays: big > 0.55,
                    })
                })
                .collect(),
        )
    }

    /// `p` is the completed fraction of the loop.
    pub fn draw(&self, p: f64, m: &mut Mosaic, hue: u8) {
        for s in &self.0 {
            let beat = ((p * s.freq + s.phase) * TAU).sin();
            let v = s.lum * (1.0 - s.depth * (0.5 - 0.5 * beat));
            let k = s.y * m.cw + s.x;
            m.light(k, v as f32, hue);
            if s.rays && beat > 0.0 {
                let ray = (v * beat * 0.4) as f32;
                if s.x > 0 {
                    m.light(k - 1, ray, hue)
                }
                if s.x + 1 < m.cw {
                    m.light(k + 1, ray, hue)
                }
                if s.y > 0 {
                    m.light(k - m.cw, ray, hue)
                }
                if s.y + 1 < m.ch {
                    m.light(k + m.cw, ray, hue)
                }
            }
        }
    }
}

/// Smooth noise 0..1: random numbers at integer points with smooth transitions between them.
pub fn noise(x: f64, y: f64, seed: i32) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let ease = |f: f64| f * f * (3.0 - 2.0 * f);
    let (u, v) = (ease(x - i), ease(y - j));
    let at = |a: f64, b: f64| rnd((i + a) as i32 * 31 + seed, (j + b) as i32);
    (at(0.0, 0.0) * (1.0 - u) + at(1.0, 0.0) * u) * (1.0 - v) + (at(0.0, 1.0) * (1.0 - u) + at(1.0, 1.0) * u) * v
}
