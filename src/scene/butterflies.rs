//! Glowing butterflies fly diagonally across the screen.

use super::fast::{self, Job, Lane, Rows, MOST};
use super::mosaic::{span, Mosaic, Path, Strip, Theme, COLD, LOOP, ROW};
use super::{rnd, round_half_up, Frame, Look, Scene};
use std::f64::consts::TAU;

const COUNT: usize = 58;
/// Margin beyond the screen edges, in cells.
const MARGIN: f64 = 30.0;

#[rustfmt::skip]
static THEME: Theme = Theme {
    ramp: [
        (0.0, [8, 9, 28]), (0.16, [24, 24, 84]), (0.32, [38, 48, 168]), (0.5, [22, 92, 232]),
        (0.68, [44, 140, 255]), (0.84, [128, 196, 255]), (1.0, [240, 248, 255]),
    ],
    dark: [20, 50, 130], halo: [10, 16, 48], grid_tile: [70, 95, 190], grid_ink: [110, 140, 235], tint: COLD,
};

/// Constant properties of one butterfly.
struct Butterfly {
    id: i32,
    /// Wingspan in cells.
    r: f64,
    /// Brightness.
    lum: f64,
    path: Path,
}

pub struct Butterflies {
    flock: Vec<Butterfly>,
    mosaic: Mosaic,
    rows: Rows<4>,
}

impl Butterflies {
    pub fn new(cw: usize, ch: usize) -> Self {
        let flock = (0..COUNT)
            .map(|i| {
                let z = ((i as f64 + 0.5) / COUNT as f64).powf(1.25);
                let q = |n: i32| rnd(i as i32 + 11, n * 97 + 3);
                Butterfly {
                    id: i as i32,
                    r: 2.6 + 7.6 * z,
                    lum: 0.56 + 0.44 * z.powf(0.6),
                    path: Path {
                        lane: (i as f64 * 0.618034 + 0.13) % 1.0,
                        phase: (i as f64 * 0.7548777 + q(1) * 0.12) % 1.0,
                        laps: if z > 0.55 && q(2) > 0.55 { 2.0 } else { 1.0 },
                        beats: round_half_up(LOOP * (1.25 - 0.6 * z + 0.2 * q(3))),
                        beat_phase: q(4),
                        sway_n: 1.0 + (q(5) * 3.0).floor(),
                        sway_phase: q(6) * TAU,
                        sway_amp: 1.5 + 3.0 * q(7),
                    },
                }
            })
            .collect();
        Butterflies { flock, mosaic: Mosaic::new(cw, ch, &THEME), rows: fast::rows() }
    }
}

/// What a cell contains: zero is nothing, one is a wing.
const BODY: f64 = 2.0;
const FEELER: f64 = 3.0;

/// Paints the cells covered by wings. Where butterflies overlap, the brightest one wins.
#[inline(always)]
fn paint<V: Lane>(b: &Butterfly, p: f64, cw: usize, ch: usize, lit: &mut [f32], rows: &mut Rows<4>) {
    let (id, r, lum) = (b.id, b.r, b.lum);
    let beat = b.path.beat(p);
    let at = b.path.pose(p, (cw, ch), MARGIN, ((beat + 1.0).sin() * 0.05 * r, beat.sin() * 0.07 * r));
    let m = r * 1.25;
    if at.x < -m || at.y < -m || at.x > cw as f64 + m || at.y > ch as f64 + m {
        return;
    }

    // A flap: the wings get narrower across the body.
    let open = 0.5 + 0.5 * (beat + 0.5 * beat.sin()).cos();
    let fold = 0.16 + 0.84 * open;
    // How far past the wing its blurred edge can still be seen.
    let blur = (0.45 + 0.55 * fold) * r;
    let reach = 0.24 / blur;
    let (fore_max, hind_max) = ((1.06 + reach).min(1.12).powi(2), (0.84 + reach).min(1.12).powi(2));

    // Small ones have no feelers.
    let feelers_end = if r > 4.0 { 0.85 } else { 0.0 };

    // First the body, the feelers and a selection of cells the wings may touch.
    let [cells, us, vs, lights] = &mut **rows;
    let mut n = 0;
    let (per_r, per_fold) = (1.0 / r, 1.0 / fold);
    // Across the body a butterfly is no wider than its open wings or feelers.
    let side = (1.13 * fold * r).max(0.22 * r + 0.5);
    let strip = Strip::new(&at, side, (-1.13 * r, 1.13 * r), cw);
    let (mut u, mut v, mut kind) = ([0.0; ROW], [0.0; ROW], [0.0; ROW]);
    for y in span(at.y, m, ch) {
        let dy = y as f64 + 0.5 - at.y;
        let xs = strip.row(y);
        let w = xs.len();
        let k = V::all;
        let mut i = 0;
        while i < w {
            let dx = fast::steps::<V>() + k((xs.start + i) as f64 + 0.5 - at.x);
            // `along` the body (forward) and `across` it, in fractions of the wingspan
            let along = (dx * k(at.ca) + k(dy * at.sa)) * k(per_r);
            let across = (k(dy * at.ca) - dx * k(at.sa)) * k(per_r);
            let aside = across.abs();
            let body = V::both((aside * k(r)).less(k(0.55)), V::both(along.less(k(0.32)), k(-0.5).less(along)));
            let feeler = V::both(
                V::both(k(0.3).less(along), along.less(k(feelers_end))),
                ((aside - (k(0.05) + k(0.3) * (along - k(0.3)))).abs() * k(r)).less(k(0.45)),
            );
            // Coarse selection by lobes: there are no wings past their ends or near the body axis.
            let wide = across * k(per_fold);
            let (dist2, a) = (along * along + wide * wide, wide.abs());
            let most = V::pick((k(0.05) * a).less(along), k(fore_max), k(hind_max));
            let wing = V::both(dist2.less(most), V::both((k(0.1819) * along).less(a), (k(-0.2676) * along).less(a)));
            along.store(&mut u, i);
            wide.store(&mut v, i);
            V::pick(body, k(BODY), V::pick(feeler, k(FEELER), V::pick(wing, k(1.0), k(0.0)))).store(&mut kind, i);
            i += V::WIDTH;
        }
        for i in 0..w {
            let cell = y * cw + xs.start + i;
            if kind[i] > 1.0 {
                let light = if kind[i] == BODY {
                    0.2
                } else if u[i] > 0.74 {
                    0.5
                } else {
                    0.17
                };
                lit[cell] = lit[cell].max((light * lum) as f32);
                continue;
            }
            let k = n % MOST;
            (cells[k], us[k], vs[k]) = (cell as f64, u[i], v[i]);
            n += kind[i] as usize; // branchless: the CPU cannot predict the outcome
        }
    }

    // Fore and hind wing: two lobes in polar coordinates.
    let n = n.min(MOST);
    let k = V::all;
    let mut i = 0;
    while i < n {
        let (u, v) = (V::load(us, i), V::load(vs, i));
        let th = fast::angle(v.abs(), u);
        let fore = th.less(k(1.52));
        let d = (th - V::pick(fore, k(0.84), k(2.2))) * V::pick(fore, k(1.0 / 0.66), k(1.0 / 0.68));
        let edge = V::pick(fore, k(1.06), k(0.84)) * fast::pow((k(1.0) - d * d).max(k(1e-30)), 0.42);
        let dist = (u * u + v * v).sqrt();
        let cover = ((edge - dist) * k(blur) + k(0.35)).max(k(0.0)).min(k(1.0));
        let part = dist / edge;
        let light =
            k(0.57) + k(0.2) * part + k(0.05) * fast::cos(d * k(13.0)) - V::pick(part.less(k(0.24)), k(0.13), k(0.0));
        // The rim: violet, with white sparks.
        let left = k(0.0).less(v);
        let wing = k(id as f64 * 31.0) + V::pick(left, k(7.0), k(0.0)) + V::pick(fore, k(3.0), k(0.0));
        let spark = V::rnd(wing, fast::round(d * k(5.0)));
        let rim = V::pick(V::both(k(0.66).less(spark), k(0.72).less(part)), k(0.97), k(0.4));
        let light = V::pick(((edge - dist) * k(r)).less(k(1.15)), rim, light);
        let shade = V::pick(left, k(0.66 + 0.34 * open), k(0.86 + 0.14 * open));
        let light = light * shade * (k(0.35) + k(0.65) * cover) * k(lum);
        let hidden = cover.less(k(0.12));
        let light = V::pick(d.abs().less(k(1.0)), V::pick(hidden, k(0.0), light), k(0.0));
        light.store(lights, i);
        i += V::WIDTH;
    }
    for i in 0..n {
        let cell = &mut lit[cells[i] as usize];
        *cell = cell.max(lights[i] as f32);
    }
}

impl Scene for Butterflies {
    fn look(&self) -> Look {
        self.mosaic.look()
    }

    fn draw(&mut self, t: f64, out: &mut Frame) {
        Draw(self, t, out).run();
    }
}

struct Draw<'a>(&'a mut Butterflies, f64, &'a mut Frame);

impl Job for Draw<'_> {
    #[inline(always)]
    fn go<V: Lane>(self) {
        self.0.fill::<V>(self.1, self.2);
    }
}

impl Butterflies {
    #[inline(always)]
    fn fill<V: Lane>(&mut self, t: f64, out: &mut Frame) {
        let t = t.rem_euclid(LOOP);
        let p = t / LOOP;
        let m = &mut self.mosaic;
        m.lit.fill(0.0);
        for b in &self.flock {
            paint::<V>(b, p, m.cw, m.ch, &mut m.lit, &mut self.rows);
        }
        m.add_pollen(p);
        m.emit(t, out);
    }
}
