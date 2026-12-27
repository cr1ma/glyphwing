//! Scenes. A scene knows nothing about Direct3D: it fills a grid of cells, and `render.rs` draws it.
//!
//! To add a scene: a new file next to `butterflies.rs`, an implementation of [`Scene`] and a line in [`SCENES`].
//! What the current scenes share lives in `mosaic.rs` (tiles, pollen, diagonal flight),
//! `sky.rs` (starry sky) and `fast.rs` (fast math).

mod aurora;
mod butterflies;
mod city;
pub mod fast;
mod galaxy;
mod jellyfish;
mod koi;
mod mosaic;
mod sky;
mod starfall;

pub type Rgb = [u8; 3];

/// A cell with nothing drawn in it.
pub const EMPTY: [u8; 2] = [0, 255];
/// A cell that emits no light.
pub const DARK: [u8; 4] = [0, 0, 0, 255];

/// What one atlas row looks like: a tile and a glyph on top of it (color and opacity).
pub struct Row {
    /// Which glyph set of [`Look::glyphs`] the row uses.
    pub set: usize,
    pub tile: (Rgb, f64),
    pub ink: (Rgb, f64),
}

/// A glyph set: columns of the atlas, 255 at most.
pub struct Glyphs {
    pub chars: Vec<char>,
    /// Font size as a fraction of the cell.
    pub size: f64,
    /// Center the glyph in the tile (without the gap) rather than in the whole cell.
    pub in_tile: bool,
}

/// The unchanging look of a scene.
pub struct Look {
    /// Glyph sets. The background grid is drawn with the first one.
    pub glyphs: Vec<Glyphs>,
    /// Atlas rows, 255 at most.
    pub rows: Vec<Row>,
    /// Colors of the background and of the light spot on it.
    pub base: Rgb,
    pub halo: Rgb,
    /// Colors of the barely visible background grid.
    pub grid_tile: Rgb,
    pub grid_ink: Rgb,
}

/// A frame: one entry per screen cell, row by row.
pub struct Frame {
    /// `[glyph, atlas row]` or [`EMPTY`].
    pub cells: Vec<[u8; 2]>,
    /// The color a cell contributes to the glow.
    pub light: Vec<[u8; 4]>,
}

impl Frame {
    pub fn new(cw: usize, ch: usize) -> Frame {
        Frame { cells: vec![EMPTY; cw * ch], light: vec![DARK; cw * ch] }
    }
}

pub trait Scene {
    fn look(&self) -> Look;
    /// Fills all cells of the frame for the moment `t` (seconds, growing without limit).
    fn draw(&mut self, t: f64, out: &mut Frame);
}

/// A scene in the menu and settings.
pub struct Entry {
    /// Name used in `glyphwing.ini`.
    pub name: &'static str,
    pub title: &'static str,
    /// Constructor for a grid of `cw` x `ch` cells.
    make: fn(usize, usize) -> Box<dyn Scene>,
}

/// The first scene is the default.
#[rustfmt::skip]
pub const SCENES: &[Entry] = &[
    Entry { name: "butterflies", title: "Butterflies", make: |cw, ch| Box::new(butterflies::Butterflies::new(cw, ch)) },
    Entry { name: "jellyfish", title: "Jellyfish", make: |cw, ch| Box::new(jellyfish::Jellyfish::new(cw, ch)) },
    Entry { name: "starfall", title: "Starfall", make: |cw, ch| Box::new(starfall::Starfall::new(cw, ch)) },
    Entry { name: "aurora", title: "Northern lights", make: |cw, ch| Box::new(aurora::Aurora::new(cw, ch)) },
    Entry { name: "koi", title: "Koi pond", make: |cw, ch| Box::new(koi::Koi::new(cw, ch)) },
    Entry { name: "city", title: "Neon city", make: |cw, ch| Box::new(city::City::new(cw, ch)) },
    Entry { name: "galaxy", title: "Galaxy", make: |cw, ch| Box::new(galaxy::Galaxy::new(cw, ch)) },
];

/// Finds a scene by name; an unknown name yields the first one.
pub fn find(name: &str) -> &'static Entry {
    SCENES.iter().find(|s| s.name == name).unwrap_or(&SCENES[0])
}

pub fn create(name: &str, cw: usize, ch: usize) -> Box<dyn Scene> {
    (find(name).make)(cw, ch)
}

/// Repeatable pseudorandom number 0..1 from two integers.
#[inline(always)]
pub fn rnd(a: i32, b: i32) -> f64 {
    let mut h = a.wrapping_mul(374761393).wrapping_add(b.wrapping_mul(668265263)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f64 / 4294967296.0
}

/// A color on a gradient of `(position, color)` stops.
pub fn ramp(stops: &[(f64, Rgb)], x: f64) -> Rgb {
    let mut i = 1;
    while i < stops.len() - 1 && stops[i].0 < x {
        i += 1;
    }
    let (a, b) = (stops[i - 1], stops[i]);
    let k = ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    std::array::from_fn(|j| round_half_up(a.1[j] as f64 + (b.1[j] as f64 - a.1[j] as f64) * k) as u8)
}

/// Rounds to the nearest integer, halves up.
pub fn round_half_up(x: f64) -> f64 {
    (x + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loops_have_no_seam() {
        for (e, (cw, ch)) in SCENES.iter().flat_map(|e| [(e, (160, 90)), (e, (90, 160))]) {
            let (mut s, mut a, mut b) = ((e.make)(cw, ch), Frame::new(cw, ch), Frame::new(cw, ch));
            s.draw(0.0, &mut a);
            s.draw(30.0, &mut b);
            assert!(a.cells == b.cells && a.light == b.light, "{}", e.name);
            // The last frame before the seam barely differs from the first one: the picture does not jump.
            s.draw(30.0 - 1e-6, &mut b);
            let jumps = a.light.iter().zip(&b.light).filter(|(x, y)| (0..3).any(|c| x[c].abs_diff(y[c]) > 12)).count();
            assert!(jumps <= 3, "{} {cw}x{ch}: {jumps} cells jump", e.name);
        }
    }

    /// Any monitor: wide, old 4:3, small with high scaling, portrait, very large.
    #[test]
    fn any_screen_works() {
        for (cw, ch) in [(182, 76), (134, 100), (98, 55), (55, 98), (320, 180), (90, 160), (40, 30)] {
            for e in SCENES {
                let (mut s, mut f) = ((e.make)(cw, ch), Frame::new(cw, ch));
                let rows = s.look().rows.len();
                assert!(rows <= 255, "{}", e.name);
                for t in (0..60).map(|i| i as f64 * 0.5 + 0.13).chain([100000.3]) {
                    s.draw(t, &mut f);
                    assert!(f.cells.iter().all(|c| *c == EMPTY || (c[1] as usize) < rows), "{} {cw}x{ch}", e.name);
                }
            }
        }
    }

    /// A frame depends only on time, not on what was drawn before.
    #[test]
    fn frames_depend_only_on_time() {
        for e in SCENES {
            let (mut s, mut fresh, mut a, mut b) =
                ((e.make)(160, 90), (e.make)(160, 90), Frame::new(160, 90), Frame::new(160, 90));
            for t in [21.3, 4.7, 28.9, 12.4] {
                s.draw(t, &mut a);
            }
            fresh.draw(12.4, &mut b);
            assert!(a.cells == b.cells && a.light == b.light, "{}", e.name);
        }
    }

    /// Time to compute a frame: `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn frame_cost() {
        for e in SCENES {
            let (mut s, mut f) = ((e.make)(160, 90), Frame::new(160, 90));
            let start = std::time::Instant::now();
            for i in 0..3000 {
                s.draw(i as f64 * 0.01, &mut f);
            }
            println!("{}: {:.0} us per frame", e.name, start.elapsed().as_secs_f64() / 3000.0 * 1e6);
        }
    }
}
