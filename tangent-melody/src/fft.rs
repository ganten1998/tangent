//! **One small FFT, for the analysis and the renderers alike.**
//!
//! Iterative radix-2, in place, `f32` data with twiddles computed once in
//! `f64` and rounded once. The in-tree one in `tangent/src/stretch.rs` builds
//! each stage's twiddles by recurrence, which is fine for a stretcher and
//! measurably worse for a cepstrum: the error of a running product grows
//! with the transform size, and the true-envelope iteration and the YIN
//! difference function both read small values out of large transforms.
//!
//! The shape is a plan ([`Fft`]) made once per size and reused per frame,
//! because the analysis runs thousands of frames of one size and an
//! allocation per frame is the cost that shows up in a profile first.
//!
//! **Scaling**: [`Fft::forward`] is unscaled and [`Fft::inverse`] divides by
//! `n`, so `inverse(forward(x)) == x` up to rounding. The real helpers keep
//! the same convention.
//!
//! **Ownership**: the contract's file. The render lane may make it faster
//! (a packed real transform, a radix-4 pass) behind exactly these
//! signatures and this scaling; nobody changes either without a contract
//! deviation, since the analysis lane reads the same functions.

use std::f64::consts::TAU;

/// **A transform of one size**, planned once: twiddles and the bit-reversal
/// table. `Send + Sync`, so one plan can serve a crew of workers.
#[derive(Debug, Clone)]
pub struct Fft {
    n: usize,
    /// `cos(-TAU * k / n)` for `k` in `0..n / 2`.
    cos: Vec<f32>,
    /// `sin(-TAU * k / n)` for `k` in `0..n / 2`: the forward sign.
    sin: Vec<f32>,
    /// Where index `i` goes in the bit-reversal permutation.
    rev: Vec<u32>,
}

impl Fft {
    /// The largest size a plan is made for: 2^24 points is a 5.8-minute
    /// window at 48 kHz, far past any frame this crate transforms, and the
    /// bit-reversal table stays a `u32`.
    pub const MAX: usize = 1 << 24;

    /// **A plan for `n` points**, or `None` when `n` is not a power of two
    /// from 2 to [`Self::MAX`]. `None` rather than a panic: a size is often
    /// derived from a sample rate, and a caller should be able to fall back.
    #[must_use]
    pub fn new(n: usize) -> Option<Self> {
        if !(2..=Self::MAX).contains(&n) || !n.is_power_of_two() {
            return None;
        }
        let half = n / 2;
        let mut cos = Vec::with_capacity(half);
        let mut sin = Vec::with_capacity(half);
        for k in 0..half {
            let a = -TAU * k as f64 / n as f64;
            cos.push(a.cos() as f32);
            sin.push(a.sin() as f32);
        }
        let bits = n.trailing_zeros();
        let rev = (0..n)
            .map(|i| (i.reverse_bits() >> (usize::BITS - bits)) as u32)
            .collect();
        Some(Self { n, cos, sin, rev })
    }

    /// The transform size, in points.
    #[must_use]
    pub fn size(&self) -> usize {
        self.n
    }

    /// **Forward transform, in place**, unscaled. `re` and `im` must each be
    /// exactly [`Self::size`] long; anything else is a caller's bug and
    /// panics.
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        self.run(re, im, false);
    }

    /// **Inverse transform, in place**, scaled by `1 / n`. The same length
    /// rule as [`Self::forward`].
    pub fn inverse(&self, re: &mut [f32], im: &mut [f32]) {
        self.run(re, im, true);
        let scale = 1.0 / self.n as f32;
        for v in re.iter_mut().chain(im.iter_mut()) {
            *v *= scale;
        }
    }

    /// **The spectrum of a real frame.** `input`, `re` and `im` are each
    /// [`Self::size`] long. On return `re`/`im` hold the whole (Hermitian)
    /// spectrum, of which bins `0..=n / 2` are the independent half; the
    /// rest mirrors it, so a caller may read either.
    pub fn real_forward(&self, input: &[f32], re: &mut [f32], im: &mut [f32]) {
        assert_eq!(input.len(), self.n, "fft: input is not the plan's size");
        re.copy_from_slice(input);
        im.fill(0.0);
        self.forward(re, im);
    }

    /// **A real frame back from its spectrum.** Reads bins `0..=n / 2` of
    /// `re`/`im` (the imaginary parts of DC and Nyquist are taken as zero),
    /// overwrites the upper half with their mirror and uses both slices as
    /// scratch, and writes [`Self::size`] samples to `out`. Scaled so that
    /// `real_inverse` of `real_forward(x)` is `x` up to rounding.
    pub fn real_inverse(&self, re: &mut [f32], im: &mut [f32], out: &mut [f32]) {
        let n = self.n;
        assert_eq!(re.len(), n, "fft: re is not the plan's size");
        assert_eq!(im.len(), n, "fft: im is not the plan's size");
        assert_eq!(out.len(), n, "fft: out is not the plan's size");
        im[0] = 0.0;
        im[n / 2] = 0.0;
        for k in 1..n / 2 {
            re[n - k] = re[k];
            im[n - k] = -im[k];
        }
        self.inverse(re, im);
        out.copy_from_slice(re);
    }

    fn run(&self, re: &mut [f32], im: &mut [f32], inverse: bool) {
        let n = self.n;
        assert_eq!(re.len(), n, "fft: re is not the plan's size");
        assert_eq!(im.len(), n, "fft: im is not the plan's size");
        for i in 0..n {
            let j = self.rev[i] as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sign = if inverse { -1.0 } else { 1.0 };
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for base in (0..n).step_by(len) {
                for k in 0..half {
                    let wr = self.cos[k * step];
                    let wi = sign * self.sin[k * step];
                    let (a, b) = (base + k, base + k + half);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len <<= 1;
        }
    }
}

/// **A periodic Hann window** of `n` points: `0.5 - 0.5 cos(TAU i / n)`.
/// Periodic rather than symmetric because every user here overlaps it (a
/// periodic Hann at 50 % or 75 % overlap sums to a constant, which is what
/// lets overlap-add put a signal back together unchanged).
#[must_use]
pub fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain O(n^2) DFT in f64: the reference.
    fn dft(re: &[f32], im: &[f32]) -> (Vec<f64>, Vec<f64>) {
        let n = re.len();
        let mut or = vec![0.0; n];
        let mut oi = vec![0.0; n];
        for k in 0..n {
            for t in 0..n {
                let a = -TAU * (k * t) as f64 / n as f64;
                let (c, s) = (a.cos(), a.sin());
                or[k] += f64::from(re[t]) * c - f64::from(im[t]) * s;
                oi[k] += f64::from(re[t]) * s + f64::from(im[t]) * c;
            }
        }
        (or, oi)
    }

    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (s >> 8) as f32 / (1u32 << 23) as f32 - 1.0
            })
            .collect()
    }

    #[test]
    fn only_powers_of_two_get_a_plan() {
        for n in [0, 1, 3, 12, 1000] {
            assert!(Fft::new(n).is_none(), "{n}");
        }
        for n in [2, 4, 1024, 65_536] {
            assert_eq!(Fft::new(n).map(|f| f.size()), Some(n));
        }
    }

    #[test]
    fn the_forward_transform_is_the_dft() {
        for n in [2, 8, 64, 256] {
            let fft = Fft::new(n).unwrap();
            let (mut re, mut im) = (noise(n, 1), noise(n, 2));
            let (wr, wi) = dft(&re, &im);
            fft.forward(&mut re, &mut im);
            for k in 0..n {
                assert!((f64::from(re[k]) - wr[k]).abs() < 1e-3 * n as f64, "n {n} bin {k} re");
                assert!((f64::from(im[k]) - wi[k]).abs() < 1e-3 * n as f64, "n {n} bin {k} im");
            }
        }
    }

    #[test]
    fn the_inverse_undoes_the_forward() {
        let n = 4096;
        let fft = Fft::new(n).unwrap();
        let (x, y) = (noise(n, 3), noise(n, 4));
        let (mut re, mut im) = (x.clone(), y.clone());
        fft.forward(&mut re, &mut im);
        fft.inverse(&mut re, &mut im);
        for i in 0..n {
            assert!((re[i] - x[i]).abs() < 1e-5 && (im[i] - y[i]).abs() < 1e-5, "{i}");
        }
    }

    #[test]
    fn the_real_helpers_agree_with_the_complex_transform_and_round_trip() {
        let n = 512;
        let fft = Fft::new(n).unwrap();
        let x = noise(n, 5);
        let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
        fft.real_forward(&x, &mut re, &mut im);
        let (wr, wi) = dft(&x, &vec![0.0; n]);
        for k in 0..=n / 2 {
            assert!((f64::from(re[k]) - wr[k]).abs() < 1e-2, "re {k}");
            assert!((f64::from(im[k]) - wi[k]).abs() < 1e-2, "im {k}");
        }
        // Scribble on the upper half: the inverse must read only 0..=n/2.
        for k in n / 2 + 1..n {
            re[k] = 99.0;
            im[k] = -99.0;
        }
        let mut out = vec![0.0; n];
        fft.real_inverse(&mut re, &mut im, &mut out);
        for i in 0..n {
            assert!((out[i] - x[i]).abs() < 1e-5, "{i}");
        }
    }

    #[test]
    fn a_periodic_hann_at_half_overlap_sums_to_one() {
        let n = 1024;
        let w = hann(n);
        assert_eq!(w[0], 0.0);
        for i in 0..n / 2 {
            assert!((w[i] + w[i + n / 2] - 1.0).abs() < 1e-6, "{i}");
        }
    }
}
