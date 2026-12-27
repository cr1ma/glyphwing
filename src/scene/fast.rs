//! Math for hot loops. The same code works either on four numbers at once (AVX2 and FMA) or on one at a
//! time on older CPUs. The error is around 1e-11, which is invisible in the picture.

use std::arch::x86_64::*;
use std::f64::consts::{FRAC_1_PI, FRAC_PI_2, FRAC_PI_4, LN_2, LOG2_E, PI, SQRT_2};
use std::ops::{Add, Div, Mul, Sub};

/// Adding and subtracting this rounds to an integer and leaves that integer in the low bits.
const ROUND: f64 = 6755399441055744.0;
const TWO_52: f64 = 4503599627370496.0;

/// Scratch space of `N` rows of `MOST` numbers, reused so that arrays are not zeroed for every creature.
pub type Rows<const N: usize> = Box<[[f64; MOST]; N]>;
/// One creature never covers more cells than this (radius up to 10.2). A power of two: indices are masked.
pub const MOST: usize = 512;

pub fn rows<const N: usize>() -> Rows<N> {
    Box::new([[0.0; MOST]; N])
}

/// One or several numbers that undergo the same operations.
pub trait Lane: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> + Div<Output = Self> {
    const WIDTH: usize;
    /// Result of a comparison.
    type Mask: Copy;
    fn all(x: f64) -> Self;
    fn load(from: &[f64], at: usize) -> Self;
    fn store(self, to: &mut [f64], at: usize);
    /// `self * m + a`
    fn mul_add(self, m: Self, a: Self) -> Self;
    fn sqrt(self) -> Self;
    fn abs(self) -> Self;
    fn floor(self) -> Self;
    fn min(self, o: Self) -> Self;
    fn max(self, o: Self) -> Self;
    fn less(self, o: Self) -> Self::Mask;
    fn both(a: Self::Mask, b: Self::Mask) -> Self::Mask;
    fn pick(m: Self::Mask, yes: Self, no: Self) -> Self;
    /// Flips the sign where the integer in the low bits of `n` is odd.
    fn flip_odd(self, n: Self) -> Self;
    /// Two to the power of the integer in the low bits.
    fn power_of_two(self) -> Self;
    /// Mantissa from 1 to 2 and the exponent.
    fn split(self) -> (Self, Self);
    /// [`super::rnd`] of integers.
    fn rnd(a: Self, b: Self) -> Self;
}

#[rustfmt::skip] // one line per operation reads as a table
impl Lane for f64 {
    const WIDTH: usize = 1;
    type Mask = bool;
    #[inline(always)] fn all(x: f64) -> f64 { x }
    #[inline(always)] fn load(from: &[f64], at: usize) -> f64 { from[at] }
    #[inline(always)] fn store(self, to: &mut [f64], at: usize) { to[at] = self }
    #[inline(always)] fn mul_add(self, m: f64, a: f64) -> f64 { self * m + a }
    #[inline(always)] fn sqrt(self) -> f64 { f64::sqrt(self) }
    #[inline(always)] fn abs(self) -> f64 { f64::abs(self) }
    #[inline(always)] fn floor(self) -> f64 { f64::floor(self) }
    #[inline(always)] fn min(self, o: f64) -> f64 { if self < o { self } else { o } }
    #[inline(always)] fn max(self, o: f64) -> f64 { if self > o { self } else { o } }
    #[inline(always)] fn less(self, o: f64) -> bool { self < o }
    #[inline(always)] fn both(a: bool, b: bool) -> bool { a & b }
    #[inline(always)] fn pick(m: bool, yes: f64, no: f64) -> f64 { if m { yes } else { no } }
    #[inline(always)] fn flip_odd(self, n: f64) -> f64 { f64::from_bits(self.to_bits() ^ (n.to_bits() << 63)) }
    #[inline(always)] fn power_of_two(self) -> f64 { f64::from_bits(self.to_bits().wrapping_add(1023) << 52) }
    #[inline(always)] fn split(self) -> (f64, f64) {
        let b = self.to_bits();
        (f64::from_bits(b & 0x000F_FFFF_FFFF_FFFF | 0x3FF0_0000_0000_0000), (b >> 52) as f64 - 1023.0)
    }
    #[inline(always)] fn rnd(a: f64, b: f64) -> f64 { super::rnd(a as i32, b as i32) }
}

/// Four numbers. Only created inside [`Job::run`], once the CPU is known to support AVX2 and FMA,
/// which is what makes the intrinsics below safe to call.
#[derive(Clone, Copy)]
pub struct Four(__m256d);

#[rustfmt::skip]
macro_rules! op {
    ($trait:ident, $name:ident, $f:ident) => {
        impl $trait for Four {
            type Output = Four;
            #[inline(always)] fn $name(self, o: Four) -> Four { Four(unsafe { $f(self.0, o.0) }) }
        }
    };
}
op!(Add, add, _mm256_add_pd);
op!(Sub, sub, _mm256_sub_pd);
op!(Mul, mul, _mm256_mul_pd);
op!(Div, div, _mm256_div_pd);

#[rustfmt::skip]
impl Lane for Four {
    const WIDTH: usize = 4;
    type Mask = __m256d;
    #[inline(always)] fn all(x: f64) -> Four { Four(unsafe { _mm256_set1_pd(x) }) }
    #[inline(always)] fn load(from: &[f64], at: usize) -> Four { Four(unsafe { _mm256_loadu_pd(from[at..at + 4].as_ptr()) }) }
    #[inline(always)] fn store(self, to: &mut [f64], at: usize) { unsafe { _mm256_storeu_pd(to[at..at + 4].as_mut_ptr(), self.0) } }
    #[inline(always)] fn mul_add(self, m: Four, a: Four) -> Four { Four(unsafe { _mm256_fmadd_pd(self.0, m.0, a.0) }) }
    #[inline(always)] fn sqrt(self) -> Four { Four(unsafe { _mm256_sqrt_pd(self.0) }) }
    #[inline(always)] fn abs(self) -> Four { Four(unsafe { _mm256_andnot_pd(_mm256_set1_pd(-0.0), self.0) }) }
    #[inline(always)] fn floor(self) -> Four { Four(unsafe { _mm256_floor_pd(self.0) }) }
    #[inline(always)] fn min(self, o: Four) -> Four { Four(unsafe { _mm256_min_pd(self.0, o.0) }) }
    #[inline(always)] fn max(self, o: Four) -> Four { Four(unsafe { _mm256_max_pd(self.0, o.0) }) }
    #[inline(always)] fn less(self, o: Four) -> __m256d { unsafe { _mm256_cmp_pd::<_CMP_LT_OQ>(self.0, o.0) } }
    #[inline(always)] fn both(a: __m256d, b: __m256d) -> __m256d { unsafe { _mm256_and_pd(a, b) } }
    #[inline(always)] fn pick(m: __m256d, yes: Four, no: Four) -> Four { Four(unsafe { _mm256_blendv_pd(no.0, yes.0, m) }) }
    #[inline(always)] fn flip_odd(self, n: Four) -> Four {
        Four(unsafe { _mm256_xor_pd(self.0, _mm256_castsi256_pd(_mm256_slli_epi64::<63>(_mm256_castpd_si256(n.0)))) })
    }
    #[inline(always)] fn power_of_two(self) -> Four {
        Four(unsafe { _mm256_castsi256_pd(_mm256_slli_epi64::<52>(_mm256_add_epi64(_mm256_castpd_si256(self.0), _mm256_set1_epi64x(1023)))) })
    }
    #[inline(always)] fn split(self) -> (Four, Four) {
        unsafe {
            let b = _mm256_castpd_si256(self.0);
            let m = _mm256_or_si256(_mm256_and_si256(b, _mm256_set1_epi64x(0x000F_FFFF_FFFF_FFFF)), _mm256_set1_epi64x(0x3FF0_0000_0000_0000));
            let e = _mm256_or_si256(_mm256_srli_epi64::<52>(b), _mm256_castpd_si256(_mm256_set1_pd(TWO_52)));
            (Four(_mm256_castsi256_pd(m)), Four(_mm256_castsi256_pd(e)) - Four::all(TWO_52 + 1023.0))
        }
    }
    #[inline(always)] fn rnd(a: Four, b: Four) -> Four {
        unsafe {
            let (a, b) = (_mm256_cvtpd_epi32(a.0), _mm256_cvtpd_epi32(b.0));
            let h = _mm_add_epi32(_mm_mullo_epi32(a, _mm_set1_epi32(374761393)), _mm_mullo_epi32(b, _mm_set1_epi32(668265263)));
            let h = _mm_mullo_epi32(_mm_xor_si128(h, _mm_srli_epi32::<13>(h)), _mm_set1_epi32(1274126177));
            let h = _mm_xor_si128(h, _mm_srli_epi32::<16>(h));
            // Converting an unsigned integer: shift into the signed range and back.
            let x = _mm256_cvtepi32_pd(_mm_xor_si128(h, _mm_set1_epi32(i32::MIN)));
            (Four(x) + Four::all(2147483648.0)) * Four::all(1.0 / 4294967296.0)
        }
    }
}

/// 0, 1, 2, 3: numbers of neighboring cells.
#[inline(always)]
pub fn steps<V: Lane>() -> V {
    V::load(&[0.0, 1.0, 2.0, 3.0], 0)
}

/// Work that can be done on any kind of number. Everything hot inside has to be `#[inline(always)]`.
pub trait Job {
    fn go<V: Lane>(self);

    /// Does the work in the fastest way the CPU supports.
    #[inline(always)]
    fn run(self)
    where
        Self: Sized,
    {
        #[target_feature(enable = "avx2,fma")]
        unsafe fn wide<J: Job>(job: J) {
            job.go::<Four>()
        }
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: the CPU has just been checked for both features.
            unsafe { wide(self) }
        } else {
            self.go::<f64>()
        }
    }
}

/// Runs ordinary code with AVX2 and FMA allowed when they are available: the compiler vectorizes
/// simple loops by itself.
#[inline(always)]
pub fn wide(work: impl FnOnce()) {
    struct Plain<F>(F);
    impl<F: FnOnce()> Job for Plain<F> {
        #[inline(always)]
        fn go<V: Lane>(self) {
            (self.0)()
        }
    }
    Plain(work).run()
}

#[inline(always)]
fn poly<V: Lane, const N: usize>(x: V, c: [f64; N]) -> V {
    let mut r = V::all(c[N - 1]);
    let mut i = N - 1;
    while i > 0 {
        i -= 1;
        r = r.mul_add(x, V::all(c[i]));
    }
    r
}

/// Cosine for arguments up to the thousands.
#[inline(always)]
pub fn cos<V: Lane>(x: V) -> V {
    let n = x.mul_add(V::all(FRAC_1_PI), V::all(ROUND));
    let r = x - (n - V::all(ROUND)) * V::all(PI);
    poly(
        r * r,
        [
            1.0,
            -1.0 / 2.0,
            1.0 / 24.0,
            -1.0 / 720.0,
            1.0 / 40320.0,
            -1.0 / 3628800.0,
            1.0 / 479001600.0,
            -1.0 / 87178291200.0,
            1.0 / 20922789888000.0,
            -1.0 / 6402373705728000.0,
        ],
    )
    .flip_odd(n)
}

/// `e^x` for `x` from -700 to 700.
#[inline(always)]
pub fn exp<V: Lane>(x: V) -> V {
    let n = x.mul_add(V::all(LOG2_E), V::all(ROUND));
    let r = x - (n - V::all(ROUND)) * V::all(LN_2);
    poly(
        r,
        [
            1.0,
            1.0,
            1.0 / 2.0,
            1.0 / 6.0,
            1.0 / 24.0,
            1.0 / 120.0,
            1.0 / 720.0,
            1.0 / 5040.0,
            1.0 / 40320.0,
            1.0 / 362880.0,
            1.0 / 3628800.0,
        ],
    ) * n.power_of_two()
}

/// `x` to the power of `p`, `x` greater than zero.
#[inline(always)]
pub fn pow<V: Lane>(x: V, p: f64) -> V {
    let (m, e) = x.split();
    let one = V::all(1.0);
    let big = V::all(SQRT_2).less(m);
    let (m, e) = (V::pick(big, m * V::all(0.5), m), V::pick(big, e + one, e));
    let s = (m - one) / (m + one);
    let ln = (s + s) * poly(s * s, [1.0, 1.0 / 3.0, 1.0 / 5.0, 1.0 / 7.0, 1.0 / 9.0, 1.0 / 11.0, 1.0 / 13.0]);
    exp(e.mul_add(V::all(LN_2), ln) * V::all(p))
}

/// Angle of the point `(x, y)` with `y >= 0`, from 0 to pi.
#[inline(always)]
pub fn angle<V: Lane>(y: V, x: V) -> V {
    let (a, zero) = (x.abs(), V::all(0.0));
    let (low, high) = (y.less(V::all(0.41421356) * a), (V::all(2.41421356) * a).less(y));
    let top = V::pick(low, y, V::pick(high, zero - a, y - a));
    let bottom = V::pick(low, a, V::pick(high, y, y + a));
    let base = V::pick(low, zero, V::pick(high, V::all(FRAC_PI_2), V::all(FRAC_PI_4)));
    let t = top / bottom;
    let r = base
        + t * poly(
            t * t,
            [
                1.0,
                -1.0 / 3.0,
                1.0 / 5.0,
                -1.0 / 7.0,
                1.0 / 9.0,
                -1.0 / 11.0,
                1.0 / 13.0,
                -1.0 / 15.0,
                1.0 / 17.0,
                -1.0 / 19.0,
                1.0 / 21.0,
                -1.0 / 23.0,
                1.0 / 25.0,
                -1.0 / 27.0,
            ],
        );
    V::pick(x.less(zero), V::all(PI) - r, r)
}

/// Rounds to the nearest integer, halves up.
#[inline(always)]
pub fn round<V: Lane>(x: V) -> V {
    (x + V::all(0.5)).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Check;
    impl Job for Check {
        #[inline(always)]
        fn go<V: Lane>(self) {
            let check = |name: &str, x: f64, got: V, want: f64| {
                let mut o = [0.0; 4];
                got.store(&mut o, 0);
                assert!((o[0] - want).abs() < 1e-10, "{name} {x}: {} instead of {want}", o[0]);
            };
            for i in -20000..20000 {
                let x = i as f64 * 0.00731;
                let v = V::all(x);
                check("cos", x, cos(v), x.cos());
                check("exp", x, exp(V::all(-x.abs())), (-x.abs()).exp());
                check("round", x, round(v), super::super::round_half_up(x));
                check(
                    "rnd",
                    x,
                    V::rnd(round(v), V::all(7.0)),
                    super::super::rnd(super::super::round_half_up(x) as i32, 7),
                );
                let q = (i as f64 + 20000.5) / 40001.0;
                check("pow", q, pow(V::all(q), 0.42), q.powf(0.42));
                for y in [0.0, 0.01, 0.5, 1.0, 40.0] {
                    if x != 0.0 {
                        check("angle", x, angle(V::all(y), v), y.atan2(x));
                    }
                }
            }
        }
    }

    #[test]
    fn match_the_library() {
        Check.go::<f64>();
        Check.run();
    }
}
