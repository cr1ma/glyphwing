//! A rainy city at night: windows, neon signs, cars and reflections in the wet street.

use super::fast;
use super::mosaic::{Mosaic, Theme, COLD, LOOP};
use super::{rnd, Frame, Look, Scene};
use std::f64::consts::TAU;

const RAIN: u8 = 0;
const LAMP: u8 = 1;
const CYAN: u8 = 2;
const PINK: u8 = 3;

#[rustfmt::skip]
static THEMES: [Theme; 4] = [
    Theme {
        ramp: [
            (0.0, [13, 13, 34]), (0.16, [26, 28, 64]), (0.32, [46, 54, 108]), (0.5, [82, 98, 164]),
            (0.68, [132, 154, 212]), (0.84, [190, 208, 244]), (1.0, [246, 250, 255]),
        ],
        dark: [50, 60, 110], halo: [30, 10, 44], grid_tile: [100, 80, 160], grid_ink: [160, 110, 210], tint: COLD,
    },
    Theme::extra([
        (0.0, [34, 20, 12]), (0.16, [84, 48, 18]), (0.32, [146, 88, 28]), (0.5, [208, 138, 50]),
        (0.68, [248, 190, 96]), (0.84, [255, 224, 160]), (1.0, [255, 250, 232]),
    ], [140, 80, 20], [0.8, 0.65, 0.45]),
    Theme::extra([
        (0.0, [4, 26, 38]), (0.16, [4, 60, 82]), (0.32, [4, 108, 138]), (0.5, [10, 172, 204]),
        (0.68, [64, 224, 246]), (0.84, [160, 244, 255]), (1.0, [238, 255, 255]),
    ], [0, 100, 120], [0.8, 0.9, 1.0]),
    Theme::extra([
        (0.0, [38, 6, 32]), (0.16, [90, 10, 68]), (0.32, [154, 14, 108]), (0.5, [226, 28, 146]),
        (0.68, [255, 82, 178]), (0.84, [255, 164, 214]), (1.0, [255, 240, 250]),
    ], [140, 10, 80], [0.95, 0.7, 0.9]),
];

/// A window that goes dark now and then.
struct Window {
    k: usize,
    lum: f32,
    hue: u8,
    freq: f64,
    phase: f64,
}

/// A sign: a rectangle of cells with a wave running through it.
struct Sign {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    hue: u8,
    freq: f64,
    phase: f64,
    bars: bool,
}

struct Drop {
    x: f64,
    start: f64,
    laps: f64,
    len: f64,
    lum: f64,
}

struct Car {
    y: usize,
    way: f64,
    start: f64,
    laps: f64,
}

pub struct City {
    mosaic: Mosaic,
    /// Buildings and windows that never change.
    lit: Vec<f32>,
    hue: Vec<u8>,
    windows: Vec<Window>,
    signs: Vec<Sign>,
    drops: Vec<Drop>,
    cars: Vec<Car>,
    /// Red lights on the roofs.
    beacons: Vec<(usize, f64)>,
    /// First row of the wet street.
    street: usize,
    /// Random unevenness of the reflection, per cell.
    grain: Vec<f32>,
}

impl City {
    pub fn new(cw: usize, ch: usize) -> Self {
        let street = (ch as f64 * 0.82) as usize;
        let (mut lit, mut hue) = (vec![0.0f32; cw * ch], vec![RAIN; cw * ch]);
        let (mut windows, mut signs, mut beacons) = (vec![], vec![], vec![]);
        // Distant buildings are lighter in the haze, near ones are almost black.
        for (layer, (body, low, high, wide, glow)) in
            [(0.12, 0.42, 0.80, 9.0, 0.24), (0.075, 0.30, 0.64, 12.0, 0.46), (0.0, 0.16, 0.46, 17.0, 0.72)]
                .into_iter()
                .enumerate()
        {
            let mut x = -(rnd(layer as i32, 90) * wide) as i32;
            let mut n = 0;
            while x < cw as i32 {
                let id = layer as i32 * 1000 + n;
                let q = |j: i32| rnd(id, j);
                let w = (wide * (0.6 + 0.8 * q(1))) as i32;
                // Buildings get taller towards the city center.
                let mid = 1.0 - ((x as f64 + w as f64 / 2.0) / cw as f64 - 0.5).abs() * 0.9;
                let tall = ((low + (high - low) * q(2)) * mid * ch as f64) as usize;
                let top = street.saturating_sub(tall).max(2);
                let inside = |x: i32| (0..cw as i32).contains(&x);
                // Every building has its own window spacing.
                let (every_x, every_y) = (2 + (q(3) * 2.0) as i32, 2 + (q(4) * 2.0) as usize);
                let (share, cold) = (0.22 + 0.4 * q(5), q(6) < 0.25);
                let step = if q(7) < 0.4 && w > 7 { 3 + (q(8) * 4.0) as usize } else { 0 }; // a setback on the roof
                for cx in (x..x + w).filter(|&x| inside(x)) {
                    let edge = cx == x || cx == x + w - 1;
                    let from = if step > 0 && (cx < x + 2 || cx >= x + w - 2) { top + step } else { top };
                    for y in from..street {
                        let k = y * cw + cx as usize;
                        let roof = y == from;
                        // Only the roof and the edges of near buildings are visible.
                        lit[k] = if layer == 2 {
                            if roof {
                                0.13
                            } else if edge {
                                0.06
                            } else {
                                0.0
                            }
                        } else {
                            body + if roof { 0.05 } else { 0.0 } + 0.03 * rnd(k as i32, 12) as f32
                        };
                        hue[k] = RAIN;
                        let (i, j) = (cx - x, y - from);
                        let on = !edge
                            && !roof
                            && i % every_x == 1
                            && j % every_y == every_y - 1
                            && y + 3 < street
                            && rnd(k as i32, 13) < share;
                        if on {
                            let v = (glow * (0.6 + 0.6 * rnd(k as i32, 14))) as f32;
                            let h = if cold {
                                CYAN
                            } else if rnd(k as i32, 15) < 0.07 {
                                PINK
                            } else {
                                LAMP
                            };
                            if rnd(k as i32, 16) < 0.12 {
                                windows.push(Window {
                                    k,
                                    lum: v,
                                    hue: h,
                                    freq: 1.0 + (rnd(k as i32, 17) * 3.0).floor(),
                                    phase: rnd(k as i32, 18),
                                });
                            } else {
                                (lit[k], hue[k]) = (v, h);
                            }
                        }
                    }
                }
                // Blinking windows hidden by a nearer building are no longer needed.
                windows.retain(|s: &Window| {
                    let (sx, sy) = ((s.k % cw) as i32, s.k / cw);
                    !(sx >= x
                        && sx < x + w
                        && sy >= top
                        && (hue[s.k] != RAIN || lit[s.k] < 0.01)
                        && s.lum < glow as f32 * 0.55)
                });
                if layer > 0 && w > 6 && inside(x) && inside(x + w) {
                    let mut add = |s: Sign| {
                        let apart = |o: &Sign| {
                            s.x > o.x + o.w + 2 || o.x > s.x + s.w + 2 || s.y > o.y + o.h + 2 || o.y > s.y + s.h + 2
                        };
                        if signs.iter().all(apart) {
                            signs.push(s)
                        }
                    };
                    let color = if q(20) < 0.5 { CYAN } else { PINK };
                    if q(21) < 0.62 && tall > 16 {
                        // A vertical sign on the facade.
                        let h = (6.0 + q(22) * 9.0).min(tall as f64 * 0.6) as usize;
                        add(Sign {
                            x: (x + 1 + (q(23) * (w - 4) as f64) as i32) as usize,
                            y: top + 2 + step + (q(24) * 4.0) as usize,
                            w: 2,
                            h,
                            hue: color,
                            freq: 4.0 + (q(25) * 8.0).floor(),
                            phase: q(26),
                            bars: false,
                        });
                    } else if q(27) < 0.7 && w > 10 && tall > 14 {
                        // A screen on the roof.
                        add(Sign {
                            x: (x + 2) as usize,
                            y: top.saturating_sub(5),
                            w: (w - 4) as usize,
                            h: 4,
                            hue: color,
                            freq: 5.0 + (q(25) * 5.0).floor(),
                            phase: q(26),
                            bars: true,
                        });
                    }
                }
                if layer < 2 && q(28) < 0.4 && inside(x + w / 2) {
                    let up = 3 + (q(29) * 4.0) as usize;
                    for y in top.saturating_sub(up)..top {
                        lit[y * cw + (x + w / 2) as usize] = 0.12
                    }
                    beacons.push((top.saturating_sub(up) * cw + (x + w / 2) as usize, q(30)));
                }
                x += w + if layer == 2 { 1 + (q(31) * 5.0) as i32 } else { (q(31) * 2.0) as i32 };
                n += 1;
            }
        }
        let drops = (0..(cw * ch / 62) as i32)
            .map(|i| {
                let near = rnd(i, 51);
                Drop {
                    x: rnd(i, 52) * (cw as f64 + 24.0),
                    start: rnd(i, 53),
                    len: 3.0 + 5.0 * near,
                    lum: 0.16 + 0.34 * near * near,
                    laps: (LOOP * (42.0 + 40.0 * near) / (ch as f64 + 10.0)).round(),
                }
            })
            .collect();
        let cars = (0..9)
            .map(|i| Car {
                y: street + i as usize % 2,
                way: if i % 2 == 0 { 1.0 } else { -1.0 },
                start: rnd(i, 61),
                laps: 2.0 + (rnd(i, 62) * 3.0).floor(),
            })
            .collect();
        City {
            mosaic: Mosaic::with(cw, ch, &THEMES),
            lit,
            hue,
            windows,
            signs,
            drops,
            cars,
            beacons,
            street,
            grain: (0..cw * ch).map(|k| rnd(k as i32, 63) as f32).collect(),
        }
    }
}

impl Scene for City {
    fn look(&self) -> Look {
        self.mosaic.look()
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        fast::wide(|| self.fill(t, out));
    }
}

impl City {
    #[inline(always)]
    fn fill(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        let m = &mut self.mosaic;
        let (cw, ch, street) = (m.cw, m.ch, self.street);
        m.lit.copy_from_slice(&self.lit);
        m.hue.copy_from_slice(&self.hue);
        for w in &self.windows {
            // Lights go on and off smoothly but quickly.
            let on = (((p * w.freq + w.phase) * TAU).sin() * 9.0 + 3.0).clamp(0.0, 1.0) as f32;
            m.light(w.k, w.lum * on, w.hue);
        }
        for &(k, phase) in &self.beacons {
            let v = ((p * 20.0 + phase) * TAU).sin().max(0.0);
            m.lit[k] = (0.15 + 0.8 * v) as f32;
            m.hue[k] = PINK;
        }
        for s in &self.signs {
            // A sign breathes and winks occasionally.
            let turn = (p * s.freq + s.phase) * TAU;
            let blink = 1.0 - 4.2 * ((turn * 3.0).sin() * turn.cos() - 0.86).max(0.0);
            for y in s.y..(s.y + s.h).min(street) {
                for x in s.x..(s.x + s.w).min(cw) {
                    let (i, j) = ((x - s.x) as f64, (y - s.y) as f64);
                    let v = if s.bars {
                        // Equalizer bars.
                        let level = 0.55 + 0.45 * (i * 1.3 + turn * 2.0).sin() * (i * 0.7 - turn).cos();
                        if (s.h as f64 - j) / s.h as f64 <= level + 0.12 {
                            0.9 - 0.1 * j
                        } else {
                            0.1
                        }
                    } else {
                        0.74 + 0.2 * (j * 0.8 - turn * 2.0).sin()
                    };
                    let k = y * cw + x;
                    m.lit[k] = (v * blink) as f32;
                    m.hue[k] = s.hue;
                }
            }
        }
        // The wet street reflects the city: compressed, with ripples and gaps.
        for y in street..ch {
            let deep = (y - street) as f64;
            let from = (street as f64 - 1.0 - deep * 3.0).max(0.0) as usize;
            let shift = ((deep * 2.3 + p * 24.0 * TAU).sin() * (0.7 + deep * 0.1)).round() as isize;
            let dim = 0.66 - 0.022 * deep as f32;
            for x in 0..cw {
                let s = from * cw + (x as isize + shift).clamp(0, cw as isize - 1) as usize;
                let k = y * cw + x;
                // Light runs down the puddles: take the brighter of two neighboring rows.
                let (a, b) = (m.lit[s], m.lit[s - cw.min(s)]);
                let (v, h) = if a >= b { (a, m.hue[s]) } else { (b, m.hue[s - cw.min(s)]) };
                m.lit[k] = v * dim * (0.45 + 0.55 * self.grain[k]);
                m.hue[k] = h;
            }
        }
        for c in &self.cars {
            let span = cw as f64 + 30.0;
            let u = (p * c.laps + c.start).rem_euclid(1.0) * span - 15.0;
            let x = if c.way > 0.0 { u } else { cw as f64 - u };
            // Headlights in front, a red trail behind.
            for i in -9..=3 {
                let at = x + i as f64 * c.way;
                if at < 0.0 || at >= cw as f64 {
                    continue;
                }
                let k = c.y * cw + at as usize;
                let (v, h) = if i >= 0 { (0.95 - 0.2 * i as f64, LAMP) } else { (0.75 + 0.075 * i as f64, PINK) };
                m.light(k, v as f32, h);
            }
        }
        for d in &self.drops {
            let y = (p * d.laps + d.start).rem_euclid(1.0) * (ch as f64 + 10.0);
            for i in 0..=d.len as i32 {
                let (cy, f) = (y - i as f64, 1.0 - i as f64 / (d.len + 1.0));
                let cx = d.x - cy * 0.16; // wind
                if cy < 0.0 || cy >= ch as f64 || cx < 0.0 || cx >= cw as f64 {
                    continue;
                }
                let k = cy as usize * cw + cx as usize;
                if m.lit[k] < 0.5 {
                    m.light(k, (d.lum * f) as f32, RAIN);
                }
            }
        }
        m.emit_hued(t, out);
    }
}
