//! **Transcendental functions that give the same bits on every machine.**
//!
//! `f64::exp`, `ln`, `sin` and `cos` come from the platform's C library, and
//! two libraries are free to round the last bit differently. The analysis
//! promises identical bits for identical audio on any machine, so every
//! transcendental it needs is computed here from additions, subtractions,
//! multiplications, divisions and exact bit manipulation, which IEEE 754
//! rounds the same way everywhere (and which this crate never fuses).
//!
//! Accurate to a few units in the last place over the ranges the crate uses,
//! which is far past what any caller needs. What matters is that each answer
//! is a fixed function of its input.

/// ln 2 split so that `k * LN2_HI` is exact for any exponent `k` (Cody and
/// Waite): the high part has its low 32 bits zero.
const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-1;
const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;
const LOG2_E: f64 = std::f64::consts::LOG2_E;
/// pi / 2 split the same way, for the trigonometric argument reduction.
const PIO2_HI: f64 = 1.570_796_326_734_125_614_17;
const PIO2_LO: f64 = 6.077_100_506_506_192_249_32e-11;
const TWO_OVER_PI: f64 = std::f64::consts::FRAC_2_PI;

/// `1 / n!` for `n` in `0..=18`, each a single correctly rounded division
/// of exact integers (18! is still exact in an `f64`).
const INV_FACT: [f64; 19] = inv_factorials();

const fn inv_factorials() -> [f64; 19] {
    let mut out = [0.0; 19];
    let mut fact = 1.0f64;
    let mut n = 0;
    while n < 19 {
        if n > 0 {
            fact *= n as f64;
        }
        out[n] = 1.0 / fact;
        n += 1;
    }
    out
}

/// `x * 2^k`, exact whenever the result is a normal number.
fn scale2(mut x: f64, mut k: i64) -> f64 {
    while k > 1000 {
        x *= f64::from_bits(((1023 + 1000) as u64) << 52);
        k -= 1000;
    }
    while k < -1000 {
        x *= f64::from_bits(((1023 - 1000) as u64) << 52);
        k += 1000;
    }
    x * f64::from_bits(((1023 + k) as u64) << 52)
}

/// **e to the `x`.**
pub(crate) fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.782_712_893_384 {
        return f64::INFINITY;
    }
    if x < -745.133_219_101_941_1 {
        return 0.0;
    }
    let k = (x * LOG2_E).round();
    let r = (x - k * LN2_HI) - k * LN2_LO;
    // |r| <= ln2 / 2, where the Taylor series to degree 13 is exact to well
    // under an ulp.
    let mut p = INV_FACT[13];
    let mut n = 13;
    while n > 0 {
        n -= 1;
        p = p * r + INV_FACT[n];
    }
    scale2(p, k as i64)
}

/// **The natural logarithm.** `NaN` below zero, minus infinity at zero.
pub(crate) fn ln(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() {
        return x;
    }
    let mut bits = x.to_bits();
    let mut e: i64 = 0;
    if bits >> 52 == 0 {
        // Subnormal: bring it into the normal range first.
        bits = (x * f64::from_bits(((1023 + 54) as u64) << 52)).to_bits();
        e = -54;
    }
    e += ((bits >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));
    if m > std::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    // ln m = 2 atanh(s), s = (m - 1) / (m + 1), |s| <= 0.172.
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let mut p = 1.0 / 23.0;
    let mut d = 23.0f64;
    while d > 3.0 {
        d -= 2.0;
        p = p * s2 + 1.0 / d;
    }
    let ln_m = 2.0 * s + 2.0 * s * s2 * p;
    let ef = e as f64;
    ef * LN2_HI + (ln_m + ef * LN2_LO)
}

/// The Taylor coefficient of `r^n` in sin (odd `n`) or cos (even `n`):
/// `(-1)^(n / 2) / n!`.
fn taylor(n: usize) -> f64 {
    if (n / 2) % 2 == 0 {
        INV_FACT[n]
    } else {
        -INV_FACT[n]
    }
}

/// sin on `[-pi/4, pi/4]`: `r + r^3 (c3 + r^2 (c5 + ...))` to `r^17`.
fn sin_k(r: f64) -> f64 {
    let r2 = r * r;
    let mut n = 17;
    let mut p = taylor(n);
    while n > 3 {
        n -= 2;
        p = p * r2 + taylor(n);
    }
    r + r * r2 * p
}

/// cos on `[-pi/4, pi/4]`: `1 - r^2/2 + r^4 (c4 + r^2 (c6 + ...))` to `r^18`.
fn cos_k(r: f64) -> f64 {
    let r2 = r * r;
    let mut n = 18;
    let mut p = taylor(n);
    while n > 4 {
        n -= 2;
        p = p * r2 + taylor(n);
    }
    1.0 - 0.5 * r2 + r2 * r2 * p
}

/// `x = n pi/2 + r`, `|r| <= pi/4`. Exact enough for `|x| < 2^20`, far past
/// any angle this crate forms.
fn reduce(x: f64) -> (f64, i64) {
    let n = (x * TWO_OVER_PI).round();
    ((x - n * PIO2_HI) - n * PIO2_LO, n as i64)
}

/// **sin x.**
pub(crate) fn sin(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let (r, n) = reduce(x);
    match n.rem_euclid(4) {
        0 => sin_k(r),
        1 => cos_k(r),
        2 => -sin_k(r),
        _ => -cos_k(r),
    }
}

/// **cos x.**
pub(crate) fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let (r, n) = reduce(x);
    match n.rem_euclid(4) {
        0 => cos_k(r),
        1 => -sin_k(r),
        2 => -cos_k(r),
        _ => sin_k(r),
    }
}

/// atan on `[-0.42, 0.42]`.
fn atan_k(x: f64) -> f64 {
    // atan x = 2 atan(h), h = x / (1 + sqrt(1 + x^2)), brings |h| under
    // 0.2, where the series h - h^3/3 + h^5/5 - ... to h^27 is exact.
    let h = x / (1.0 + (1.0 + x * x).sqrt());
    let h2 = h * h;
    // p = 1/3 - h^2 (1/5 - h^2 (1/7 - ...)), innermost 1/27.
    let mut d = 27.0f64;
    let mut p = 1.0 / d;
    while d > 3.0 {
        d -= 2.0;
        p = 1.0 / d - h2 * p;
    }
    2.0 * (h - h * h2 * p)
}

/// atan on `[0, 1]`: shifted by pi/4 above tan(pi/8).
fn atan_unit(t: f64) -> f64 {
    if t > 0.414_213_562_373_095_1 {
        std::f64::consts::FRAC_PI_4 + atan_k((t - 1.0) / (t + 1.0))
    } else {
        atan_k(t)
    }
}

/// **atan2(y, x)**, in `[-pi, pi]`.
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, PI};
    if y.is_nan() || x.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        return if y > 0.0 {
            FRAC_PI_2
        } else if y < 0.0 {
            -FRAC_PI_2
        } else {
            0.0
        };
    }
    let t = (y / x).abs();
    let a = if t > 1.0 { FRAC_PI_2 - atan_unit(1.0 / t) } else { atan_unit(t) };
    match (x > 0.0, y >= 0.0) {
        (true, true) => a,
        (true, false) => -a,
        (false, true) => PI - a,
        (false, false) => a - PI,
    }
}

/// `log2 x`.
pub(crate) fn log2(x: f64) -> f64 {
    ln(x) * LOG2_E
}

/// `10^(db / 20)`: a level in decibels as a linear gain.
pub(crate) fn db_to_gain(db: f64) -> f64 {
    exp(db * (std::f64::consts::LN_10 / 20.0))
}

/// `10 log10(x)`: a power ratio in decibels.
pub(crate) fn power_db(x: f64) -> f64 {
    ln(x) * (10.0 / std::f64::consts::LN_10)
}

/// **Hertz to cents of MIDI**, the deterministic twin of
/// [`crate::cents_of_hz`].
pub(crate) fn cents_of_hz(hz: f64) -> f64 {
    6900.0 + 1200.0 * log2(hz / crate::A4_HZ)
}

/// **The natural logarithm of a positive, normal `f32`**, good to about an
/// `f32`'s own precision and written so a loop of them vectorises: no
/// branches, no table. The renderers take one per spectrum bin. Zero,
/// subnormals and negatives answer nonsense (finite, never a panic), so a
/// caller adds a floor first.
#[inline]
pub(crate) fn ln_f32(x: f32) -> f32 {
    // The exponent that leaves the mantissa in [sqrt(1/2), sqrt(2)).
    let i = x.to_bits() as i32;
    let e = (i - 0x3f35_04f3) >> 23;
    let m = f32::from_bits((i - (e << 23)) as u32);
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let p = 2.0 + s2 * (0.666_666_7 + s2 * (0.4 + s2 * 0.285_714_3));
    e as f32 * std::f32::consts::LN_2 + s * p
}

/// **e to the `x`, in `f32`**, for the same loops. Clamped to the range a
/// normal `f32` can hold, so it never answers infinity.
#[inline]
pub(crate) fn exp_f32(x: f32) -> f32 {
    let x = x.clamp(-87.0, 88.0);
    let k = (x * std::f32::consts::LOG2_E).round();
    // ln 2 in two parts, the high one exact against any exponent here.
    let r = (x - k * 0.693_359_4) + k * 2.121_944_4e-4;
    let p = 1.0
        + r * (1.0
            + r * (0.5 + r * (0.166_666_67 + r * (0.041_666_668 + r * (0.008_333_334 + r * 0.001_388_889)))));
    p * f32::from_bits(((127 + k as i32) << 23) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, rel: f64) -> bool {
        (a - b).abs() <= rel * b.abs().max(1e-300)
    }

    #[test]
    fn exp_and_ln_agree_with_the_library_to_a_few_ulps() {
        let mut x = -700.0f64;
        while x < 700.0 {
            assert!(close(exp(x), x.exp(), 4e-16), "exp({x}) = {} vs {}", exp(x), x.exp());
            x += 0.731;
        }
        for &x in &[1e-310, 1e-300, 1e-12, 0.3, 0.5, 0.999_999, 1.0, 1.000_001, 2.0, 1234.5, 1e300] {
            assert!((ln(x) - x.ln()).abs() <= 4e-16 * x.ln().abs().max(1.0), "ln({x}) = {} vs {}", ln(x), x.ln());
        }
        assert_eq!(ln(1.0), 0.0);
        assert!(ln(-1.0).is_nan() && ln(0.0) == f64::NEG_INFINITY);
        assert_eq!(exp(0.0), 1.0);
        assert_eq!(exp(-1000.0), 0.0);
    }

    #[test]
    fn sin_cos_and_atan2_agree_with_the_library() {
        let mut x = -200.0f64;
        while x < 200.0 {
            assert!((sin(x) - x.sin()).abs() < 2e-15, "sin({x})");
            assert!((cos(x) - x.cos()).abs() < 2e-15, "cos({x})");
            x += 0.0917;
        }
        let mut a = -3.1f64;
        while a < 3.1 {
            for r in [0.001, 1.0, 1000.0] {
                let (y, x) = (r * a.sin(), r * a.cos());
                assert!((atan2(y, x) - y.atan2(x)).abs() < 4e-15, "atan2({y}, {x}) = {} vs {}", atan2(y, x), y.atan2(x));
            }
            a += 0.013;
        }
        assert_eq!(atan2(0.0, 0.0), 0.0);
        assert!((atan2(1.0, 0.0) - std::f64::consts::FRAC_PI_2).abs() < 1e-15);
        assert!((atan2(-1.0, 0.0) + std::f64::consts::FRAC_PI_2).abs() < 1e-15);
    }

    #[test]
    fn the_single_precision_pair_is_good_to_single_precision() {
        let mut x = 1.2e-38f32;
        while x < 3.0e38 {
            let (got, want) = (f64::from(ln_f32(x)), f64::from(x).ln());
            assert!((got - want).abs() <= 2e-6 * want.abs().max(1.0), "ln {x}: {got} against {want}");
            x *= 1.37;
        }
        let mut x = -86.0f32;
        while x < 87.0 {
            assert!(close(f64::from(exp_f32(x)), f64::from(x).exp(), 1e-6), "exp {x}");
            x += 0.173;
        }
        for wild in [f32::NEG_INFINITY, -1e9, 1e9, f32::INFINITY] {
            assert!(exp_f32(wild).is_finite(), "exp {wild}");
        }
        assert!(ln_f32(0.0).is_finite() && ln_f32(-1.0).is_finite());
    }

    #[test]
    fn the_cents_conversion_matches_the_crates() {
        for hz in [55.0, 110.0, 261.6, 440.0, 1400.0] {
            assert!((cents_of_hz(hz) - crate::cents_of_hz(hz)).abs() < 1e-9);
        }
    }
}
