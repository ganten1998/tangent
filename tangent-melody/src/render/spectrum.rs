//! **A real transform, fast.**
//!
//! `Fft::real_forward` spends a whole complex transform on a real frame, in
//! a plain radix-2 loop. The vocoder takes two transforms per channel per
//! period and the envelope several more, and they are most of its time, so
//! it has its own: radix-4, self-sorting, every inner loop a straight run
//! the compiler can vectorise, and the even and odd samples riding as the
//! real and imaginary parts of one transform of half the size.
//!
//! Two CHANNELS are never packed together that way, though it would cost
//! the same: rounding would leak each into the other, and a source panned
//! hard to one side has to leave the other side at zero.
//!
//! The crate's `fft.rs` is left as it is: the analysis reads the same
//! functions, and other rounding there would be another analysis.

use crate::detmath;

/// `cos` and `sin` of the forward twiddle `-TAU k / n`.
fn turn(k: usize, n: usize) -> (f32, f32) {
    let a = -std::f64::consts::TAU * k as f64 / n as f64;
    (detmath::cos(a) as f32, detmath::sin(a) as f32)
}

/// One pass of the transform: `[cos, sin]` of the three twiddles of each
/// butterfly, or none for the last radix-2 pass.
#[derive(Debug, Clone)]
struct Pass {
    /// How many butterflies share a twiddle.
    stride: usize,
    twiddles: Vec<[(f32, f32); 3]>,
}

/// **A complex transform of `n` points**, forward, unscaled (Stockham's
/// self-sorting form).
#[derive(Debug, Clone)]
struct Complex {
    n: usize,
    passes: Vec<Pass>,
    /// Whether a radix-2 pass is left over at the end.
    odd: bool,
}

impl Complex {
    fn new(n: usize) -> Self {
        let mut passes = Vec::new();
        let (mut len, mut stride) = (n, 1);
        while len >= 4 {
            let twiddles = (0..len / 4).map(|p| [turn(p, len), turn(2 * p, len), turn(3 * p, len)]).collect();
            passes.push(Pass { stride, twiddles });
            len /= 4;
            stride *= 4;
        }
        Self { n, passes, odd: len == 2 }
    }

    /// `re` and `im` hold the input and the answer; the other pair is room
    /// to work in. All are `n` long.
    fn run(&self, re: &mut [f32], im: &mut [f32], wr: &mut [f32], wi: &mut [f32]) {
        let n = self.n;
        let (mut xr, mut xi, mut yr, mut yi) = (&mut re[..n], &mut im[..n], &mut wr[..n], &mut wi[..n]);
        let mut swapped = false;
        for pass in &self.passes {
            if pass.stride == 1 {
                first_pass(&pass.twiddles, (xr, xi), (yr, yi));
            } else {
                later_pass(pass, (xr, xi), (yr, yi));
            }
            std::mem::swap(&mut xr, &mut yr);
            std::mem::swap(&mut xi, &mut yi);
            swapped = !swapped;
        }
        if self.odd {
            for (x, y) in [(&*xr, &mut *yr), (&*xi, &mut *yi)] {
                let (a, b) = x.split_at(n / 2);
                let (sum, diff) = y.split_at_mut(n / 2);
                for (((s, d), a), b) in sum.iter_mut().zip(diff).zip(a).zip(b) {
                    *s = a + b;
                    *d = a - b;
                }
            }
            std::mem::swap(&mut xr, &mut yr);
            std::mem::swap(&mut xi, &mut yi);
            swapped = !swapped;
        }
        if swapped {
            // The answer is in the work room: bring it home.
            yr.copy_from_slice(xr);
            yi.copy_from_slice(xi);
        }
    }
}

/// The four inputs of a pass, a quarter of the frame each.
fn quarters(x: &[f32]) -> [&[f32]; 4] {
    let q = x.len() / 4;
    let (a, rest) = x.split_at(q);
    let (b, rest) = rest.split_at(q);
    let (c, d) = rest.split_at(q);
    [a, b, c, d]
}

/// The first pass has a twiddle to every butterfly.
fn first_pass(twiddles: &[[(f32, f32); 3]], (xr, xi): (&[f32], &[f32]), (yr, yi): (&mut [f32], &mut [f32])) {
    let ([ar, br, cr, dr], [ai, bi, ci, di]) = (quarters(xr), quarters(xi));
    let out = yr.chunks_exact_mut(4).zip(yi.chunks_exact_mut(4));
    for (p, ((or, oi), [w1, w2, w3])) in out.zip(twiddles).enumerate() {
        let (sr, si) = (ar[p] + cr[p], ai[p] + ci[p]);
        let (tr, ti) = (ar[p] - cr[p], ai[p] - ci[p]);
        let (ur, ui) = (br[p] + dr[p], bi[p] + di[p]);
        // j (b - d).
        let (vr, vi) = (di[p] - bi[p], br[p] - dr[p]);
        or[0] = sr + ur;
        oi[0] = si + ui;
        let (r, i) = (tr - vr, ti - vi);
        or[1] = r * w1.0 - i * w1.1;
        oi[1] = r * w1.1 + i * w1.0;
        let (r, i) = (sr - ur, si - ui);
        or[2] = r * w2.0 - i * w2.1;
        oi[2] = r * w2.1 + i * w2.0;
        let (r, i) = (tr + vr, ti + vi);
        or[3] = r * w3.0 - i * w3.1;
        oi[3] = r * w3.1 + i * w3.0;
    }
}

/// The later passes share each twiddle along a run of `stride`.
fn later_pass(pass: &Pass, (xr, xi): (&[f32], &[f32]), (yr, yi): (&mut [f32], &mut [f32])) {
    let s = pass.stride;
    let (xr, xi) = (quarters(xr), quarters(xi));
    let out = yr.chunks_exact_mut(4 * s).zip(yi.chunks_exact_mut(4 * s));
    for (p, ((or, oi), [w1, w2, w3])) in out.zip(&pass.twiddles).enumerate() {
        let [ar, br, cr, dr] = xr.map(|x| &x[p * s..(p + 1) * s]);
        let [ai, bi, ci, di] = xi.map(|x| &x[p * s..(p + 1) * s]);
        let (or0, rest) = or.split_at_mut(s);
        let (or1, rest) = rest.split_at_mut(s);
        let (or2, or3) = rest.split_at_mut(s);
        let (oi0, rest) = oi.split_at_mut(s);
        let (oi1, rest) = rest.split_at_mut(s);
        let (oi2, oi3) = rest.split_at_mut(s);
        let (or3, oi3) = (&mut or3[..s], &mut oi3[..s]);
        for q in 0..s {
            let (sr, si) = (ar[q] + cr[q], ai[q] + ci[q]);
            let (tr, ti) = (ar[q] - cr[q], ai[q] - ci[q]);
            let (ur, ui) = (br[q] + dr[q], bi[q] + di[q]);
            let (vr, vi) = (di[q] - bi[q], br[q] - dr[q]);
            or0[q] = sr + ur;
            oi0[q] = si + ui;
            let (r, i) = (tr - vr, ti - vi);
            or1[q] = r * w1.0 - i * w1.1;
            oi1[q] = r * w1.1 + i * w1.0;
            let (r, i) = (sr - ur, si - ui);
            or2[q] = r * w2.0 - i * w2.1;
            oi2[q] = r * w2.1 + i * w2.0;
            let (r, i) = (tr + vr, ti + vi);
            or3[q] = r * w3.0 - i * w3.1;
            oi3[q] = r * w3.1 + i * w3.0;
        }
    }
}

/// A plan for real frames of `n` points, a power of two from 4 up, and the
/// room it works in.
#[derive(Debug, Clone)]
pub struct RealFft {
    half: Complex,
    /// `cos` and `sin` of `-TAU k / n` for `k` in `0..=n / 2`: the split's
    /// twiddles.
    cos: Vec<f32>,
    sin: Vec<f32>,
    wr: Vec<f32>,
    wi: Vec<f32>,
}

impl RealFft {
    /// `None` for a size that is not a power of two from 4 to 2^24.
    #[must_use]
    pub fn new(n: usize) -> Option<Self> {
        if !n.is_power_of_two() || !(4..=1 << 24).contains(&n) {
            return None;
        }
        let half = Complex::new(n / 2);
        let (cos, sin) = (0..=n / 2).map(|k| turn(k, n)).unzip();
        Some(Self { half, cos, sin, wr: vec![0.0; n / 2], wi: vec![0.0; n / 2] })
    }

    /// The frame size, in samples.
    #[must_use]
    pub fn size(&self) -> usize {
        2 * self.half.n
    }

    /// **Bins `0..=n / 2` of a real frame**, unscaled. `x` is `n` long, `re`
    /// and `im` hold at least `n / 2 + 1`.
    pub fn forward(&mut self, x: &[f32], re: &mut [f32], im: &mut [f32]) {
        let m = self.half.n;
        for ((pair, r), i) in x.chunks_exact(2).zip(&mut re[..m]).zip(&mut im[..m]) {
            *r = pair[0];
            *i = pair[1];
        }
        self.half.run(&mut re[..m], &mut im[..m], &mut self.wr, &mut self.wi);
        re[m] = re[0];
        im[m] = im[0];
        // Bins k and m - k come out of the same pair, in place.
        for k in 0..=m / 2 {
            let j = m - k;
            let (er, ei) = (0.5 * (re[k] + re[j]), 0.5 * (im[k] - im[j]));
            let (or, oi) = (0.5 * (im[k] + im[j]), -0.5 * (re[k] - re[j]));
            let (c, s) = (self.cos[k], self.sin[k]);
            let (tr, ti) = (or * c - oi * s, or * s + oi * c);
            re[k] = er + tr;
            im[k] = ei + ti;
            re[j] = er - tr;
            im[j] = ti - ei;
        }
    }

    /// **The real frame whose bins `0..=n / 2` are `re` and `im`**, scaled so
    /// that it undoes [`Self::forward`]. Both are used up.
    pub fn inverse(&mut self, re: &mut [f32], im: &mut [f32], x: &mut [f32]) {
        let m = self.half.n;
        im[0] = 0.0;
        im[m] = 0.0;
        for k in 0..=m / 2 {
            let j = m - k;
            let (er, ei) = (0.5 * (re[k] + re[j]), 0.5 * (im[k] - im[j]));
            let (tr, ti) = (0.5 * (re[k] - re[j]), 0.5 * (im[k] + im[j]));
            let (c, s) = (self.cos[k], -self.sin[k]);
            let (or, oi) = (tr * c - ti * s, tr * s + ti * c);
            re[k] = er - oi;
            im[k] = ei + or;
            re[j] = er + oi;
            im[j] = or - ei;
        }
        // Backwards is forwards with the parts exchanged.
        self.half.run(&mut im[..m], &mut re[..m], &mut self.wi, &mut self.wr);
        let scale = 1.0 / m as f32;
        for ((pair, r), i) in x.chunks_exact_mut(2).zip(&re[..m]).zip(&im[..m]) {
            pair[0] = r * scale;
            pair[1] = i * scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fft::Fft;

    #[test]
    fn it_is_the_crates_transform_and_undoes_itself() {
        for n in [4usize, 8, 16, 32, 512, 1024, 2048] {
            let mut s = 9u32;
            let x: Vec<f32> = (0..n)
                .map(|_| {
                    s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (s >> 8) as f32 / (1u32 << 23) as f32 - 1.0
                })
                .collect();
            let whole = Fft::new(n).unwrap();
            let (mut wr, mut wi) = (vec![0.0; n], vec![0.0; n]);
            whole.real_forward(&x, &mut wr, &mut wi);
            let mut real = RealFft::new(n).unwrap();
            let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
            real.forward(&x, &mut re, &mut im);
            for k in 0..=n / 2 {
                let slack = 1e-5 * n as f32;
                assert!((re[k] - wr[k]).abs() < slack && (im[k] - wi[k]).abs() < slack, "n {n} bin {k}");
            }
            let mut back = vec![0.0; n];
            real.inverse(&mut re, &mut im, &mut back);
            assert!(back.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-5), "n {n}");
        }
        assert!(RealFft::new(7).is_none() && RealFft::new(2).is_none() && RealFft::new(12).is_none());
    }
}
