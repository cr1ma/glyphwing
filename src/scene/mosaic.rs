//! Shared by all scenes made of glowing cells: glyph tiles, twinkling pollen, diagonal flight.

use super::{ramp, rnd, Frame, Glyphs, Look, Rgb, Row, DARK, EMPTY};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_4, TAU};

/// Everything repeats seamlessly after this many seconds.
pub const LOOP: f64 = 30.0;
/// Number of brightness levels.
pub const LEVELS: usize = 28;
const GLYPHS: &str = "01+*#%&@$=?<>/{}[]xo:;";

/// Scene colors.
pub struct Theme {
    pub ramp: [(f64, Rgb); 7],
    /// The glyph on the brightest tiles.
    pub dark: Rgb,
    pub halo: Rgb,
    pub grid_tile: Rgb,
    pub grid_ink: Rgb,
    /// Correction of the color that tiles contribute to the glow.
    pub tint: [f64; 3],
}

impl Theme {
    /// An additional palette. Only the first palette of a scene defines the background.
    pub const fn extra(ramp: [(f64, Rgb); 7], dark: Rgb, tint: [f64; 3]) -> Theme {
        Theme { ramp, dark, halo: [0; 3], grid_tile: [0; 3], grid_ink: [0; 3], tint }
    }
}

/// Correction for cold scenes: the glow is bluer than the tiles.
pub const COLD: [f64; 3] = [0.7, 0.85, 1.0];

/// A speck of pollen: cell, twinkling frequency and phase.
struct Pollen {
    cell: usize,
    freq: f64,
    phase: f64,
}

/// Brightness of every screen cell and everything needed to turn it into a tile.
pub struct Mosaic {
    pub cw: usize,
    pub ch: usize,
    pub lit: Vec<f32>,
    pub colors: Vec<Rgb>,
    /// The same colors corrected for the glow.
    glow: Vec<[f64; 4]>,
    /// Palettes: each has its own atlas rows. The background comes from the first one.
    themes: &'static [Theme],
    /// Precomputed light and atlas row for every palette and each of the `SHADES` brightness steps.
    shades: Vec<([u8; 4], u8)>,
    /// Palette of every cell, only needed by scenes with several palettes.
    pub hue: Vec<u8>,
    pollen: Vec<Pollen>,
    /// Current glyph of every cell and the half-second it was computed for.
    glyph: Vec<u8>,
    turn: usize,
}

/// Brightness steps in the precomputed table.
const SHADES: usize = 256;

/// Cells checked at a time: most of the screen is empty, and empty cells are skipped in batches.
const BATCH: usize = 16;

impl Mosaic {
    pub fn new(cw: usize, ch: usize, theme: &'static Theme) -> Mosaic {
        Mosaic::with(cw, ch, std::slice::from_ref(theme))
    }

    /// Several palettes on one screen, nine at most.
    pub fn with(cw: usize, ch: usize, themes: &'static [Theme]) -> Mosaic {
        let cells = cw * ch;
        let colors: Vec<Rgb> =
            themes.iter().flat_map(|t| (0..LEVELS).map(|l| ramp(&t.ramp, l as f64 / (LEVELS - 1) as f64))).collect();
        let glow: Vec<[f64; 4]> = colors
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let tint = themes[i / LEVELS].tint;
                [c[0] as f64 * tint[0], c[1] as f64 * tint[1], c[2] as f64 * tint[2], 0.0]
            })
            .collect();
        Mosaic {
            cw,
            ch,
            themes,
            shades: (0..if themes.len() > 1 { themes.len() * SHADES } else { 0 })
                .map(|i| {
                    let v = (i % SHADES) as f64 / (SHADES - 1) as f64;
                    let row = i / SHADES * LEVELS + (v * (LEVELS - 1) as f64 + 0.5) as usize;
                    (shine(&glow[row], (v * 1.3).min(1.0)), row as u8)
                })
                .collect(),
            glow,
            hue: vec![0; if themes.len() > 1 { cells } else { 0 }],
            colors,
            lit: vec![0.0; cells],
            pollen: (0..cells.div_ceil(260) as i32)
                .map(|i| Pollen {
                    cell: (rnd(i, 2) * ch as f64) as usize * cw + (rnd(i, 1) * cw as f64) as usize,
                    freq: 2.0 + (rnd(i, 5) * 5.0).floor(),
                    phase: rnd(i, 6),
                })
                .collect(),
            glyph: vec![0; cells],
            turn: usize::MAX,
        }
    }

    /// Tile styles: glyph set 0, `LEVELS` rows per palette. A scene may append its own.
    pub fn look(&self) -> Look {
        let rows = self
            .colors
            .iter()
            .enumerate()
            .map(|(i, &color)| {
                let (theme, k) = (&self.themes[i / LEVELS], (i % LEVELS) as f64 / (LEVELS - 1) as f64);
                Row {
                    set: 0,
                    tile: (color, 0.35 + 0.6 * k),
                    ink: if k > 0.86 {
                        (theme.dark, 0.9)
                    } else {
                        (ramp(&theme.ramp, (k + 0.3).min(1.0)), 0.45 + 0.4 * k)
                    },
                }
            })
            .collect();
        let theme = &self.themes[0];
        Look {
            glyphs: vec![Glyphs { chars: GLYPHS.chars().collect(), size: 0.74, in_tile: true }],
            rows,
            base: [4, 5, 11],
            halo: theme.halo,
            grid_tile: theme.grid_tile,
            grid_ink: theme.grid_ink,
        }
    }

    /// Twinkling pollen, `p` is the completed fraction of the loop.
    pub fn add_pollen(&mut self, p: f64) {
        for s in &self.pollen {
            let a = ((p * s.freq + s.phase) * TAU).sin();
            if a > 0.6 {
                self.lit[s.cell] = self.lit[s.cell].max(((a - 0.6) * 0.6) as f32);
            }
        }
    }

    /// Lights a cell if the new brightness exceeds the old one.
    #[inline(always)]
    pub fn light(&mut self, k: usize, v: f32, hue: u8) {
        if v > self.lit[k] {
            self.lit[k] = v;
            self.hue[k] = hue;
        }
    }

    /// Writes the tiles into the frame. `t` is within one loop.
    #[inline(always)]
    pub fn emit(&mut self, t: f64, out: &mut Frame) {
        self.turn_glyphs(t);
        out.cells.fill(EMPTY);
        out.light.fill(DARK);
        lit_cells(&self.lit, 0.04, |k, v| {
            let level = ((v * (LEVELS - 1) as f64 + 0.5) as usize).min(LEVELS - 1);
            out.cells[k] = [self.glyph[k], level as u8];
            out.light[k] = shine(&self.glow[level], (v * 1.3).min(1.0));
        });
    }

    /// The same for a scene with several palettes, whose numbers are in `hue`.
    #[allow(clippy::manual_clamp)] // see the SAFETY note below
    #[inline(always)]
    pub fn emit_hued(&mut self, t: f64, out: &mut Frame) {
        self.turn_glyphs(t);
        // Half the screen may be lit, hence no branches and precomputed colors.
        let cells = self.lit.iter().zip(&self.hue).zip(&self.glyph);
        for (((&v, &hue), &glyph), (cell, light)) in cells.zip(out.cells.iter_mut().zip(&mut out.light)) {
            // SAFETY: within 0..SHADES. `max` before `min` also turns NaN into zero, which `clamp` would not.
            let shade = unsafe { (v.max(0.0).min(1.0) * (SHADES - 1) as f32 + 0.5).to_int_unchecked::<i32>() } as usize;
            let (color, row) = self.shades[hue as usize * SHADES + shade];
            let on = v >= 0.04;
            *cell = if on { [glyph, row] } else { EMPTY };
            *light = if on { color } else { DARK };
        }
    }

    /// Changes the glyphs every half-second.
    fn turn_glyphs(&mut self, t: f64) {
        let turn = half_seconds(t);
        if self.turn != turn {
            self.turn = turn;
            let n = GLYPHS.len();
            for (k, g) in self.glyph.iter_mut().enumerate() {
                let h = rnd(k as i32, 17);
                let part = h * 50.0 - (h * 50.0) as i32 as f64; // fractional part without the slow remainder
                let changes = part > 0.6;
                *g = ((h * n as f64 + if changes { turn as f64 * 5.0 } else { 0.0 }) as usize % n) as u8;
            }
        }
    }
}

/// Light of a cell: the color multiplied by the brightness.
#[inline(always)]
pub fn shine(c: &[f64; 4], f: f64) -> [u8; 4] {
    // SAFETY: colors are 0..=255 and the brightness is 0..=1.
    let l: [i32; 4] = std::array::from_fn(|i| unsafe { (c[i] * f + 0.5).to_int_unchecked() });
    [l[0] as u8, l[1] as u8, l[2] as u8, 255]
}

/// Calls `f` for the cells that are at least as bright as `from`.
#[inline(always)]
pub fn lit_cells(cells: &[f32], from: f32, mut f: impl FnMut(usize, f64)) {
    for (b, batch) in cells.chunks(BATCH).enumerate() {
        if batch.iter().fold(false, |any, &v| any | (v >= from)) {
            // Indices first, work second: this avoids branches the CPU cannot predict.
            let (mut lit, mut n) = ([0; BATCH], 0);
            for (i, &v) in batch.iter().enumerate() {
                lit[n % BATCH] = i;
                n += (v >= from) as usize;
            }
            for &i in &lit[..n] {
                f(b * BATCH + i, batch[i] as f64);
            }
        }
    }
}

/// Glyphs change every half-second.
pub fn half_seconds(t: f64) -> usize {
    (t * 2.0).floor() as usize
}

/// Cells touched by the segment `c - m ..= c + m`, limited to `0..n`.
pub fn span(c: f64, m: f64, n: usize) -> std::ops::Range<usize> {
    (c - m).floor().max(0.0) as usize..((c + m).floor() + 1.0).clamp(0.0, n as f64) as usize
}

/// Longest row of cells one creature covers, with a reserve (radius up to 10.2).
pub const ROW: usize = 32;

/// A strip across the screen that contains a creature: `side` to both sides of the body axis,
/// from `tail` to `head` along it.
pub struct Strip {
    x: f64,
    y: f64,
    down: f64,
    across: f64,
    first: f64,
    last: f64,
    left: f64,
    right: f64,
    cw: f64,
}

impl Strip {
    #[inline(always)]
    pub fn new(at: &Pose, side: f64, (tail, head): (f64, f64), cw: usize) -> Strip {
        let (per_ca, per_sa) = (1.0 / at.ca, -1.0 / at.sa);
        Strip {
            x: at.x,
            y: at.y,
            cw: cw as f64,
            down: at.sa * per_ca,
            first: tail * per_ca,
            last: head * per_ca,
            across: at.ca * per_sa,
            left: -side * per_sa,
            right: side * per_sa,
        }
    }

    /// Cells of row `y` inside the strip, with a margin of one cell. The course is always to the upper
    /// right, so a row crosses the strip in a single segment.
    #[inline(always)]
    pub fn row(&self, y: usize) -> std::ops::Range<usize> {
        let dy = y as f64 + 0.5 - self.y;
        let from = (self.first - dy * self.down).max(self.left - dy * self.across);
        let to = (self.last - dy * self.down).min(self.right - dy * self.across);
        let from = (self.x + from - 1.5).max(0.0).min(self.cw) as usize;
        let to = (self.x + to + 1.5).max(0.0).min(self.cw) as usize;
        from..to.min(from + ROW)
    }
}

/// Path of one creature: from the lower left to the upper right, swaying. Periodic over [`LOOP`].
pub struct Path {
    pub lane: f64,
    pub phase: f64,
    pub laps: f64,
    pub beats: f64,
    pub beat_phase: f64,
    pub sway_n: f64,
    pub sway_phase: f64,
    pub sway_amp: f64,
}

/// Center in cells, cosine and sine of the course.
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub ca: f64,
    pub sa: f64,
}

impl Path {
    pub fn beat(&self, p: f64) -> f64 {
        (p * self.beats + self.beat_phase) * TAU
    }

    /// `margin` extends the path past the screen edges; `push` jolts along and across the course
    /// in time with the movement.
    pub fn pose(&self, p: f64, (cw, ch): (usize, usize), margin: f64, push: (f64, f64)) -> Pose {
        let (w, h) = (cw as f64, ch as f64);
        let across = (w + h) * FRAC_1_SQRT_2;
        let sway = p * self.sway_n * TAU + self.sway_phase;
        let along = ((self.phase + p * self.laps) % 1.0 - 0.5) * (across + margin) + push.0;
        let side = (self.lane - 0.5) * (across + 8.0) + sway.sin() * self.sway_amp + push.1;
        let (sa, ca) = (-FRAC_PI_4 + 0.22 * sway.cos()).sin_cos();
        Pose { x: w / 2.0 + (along + side) * FRAC_1_SQRT_2, y: h / 2.0 + (side - along) * FRAC_1_SQRT_2, ca, sa }
    }
}
