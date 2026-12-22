//! Twice the rate and back, with next to no delay: the recursive halfband
//! pair the amp oversamples through.
//!
//! Tangent's other oversampler (`units::drive`) is a linear-phase FIR pair
//! and costs 18 frames of delay, which is nothing under a finger that is
//! already on a pedal and something under one that is playing through an amp.
//! This one is the other textbook halfband: two chains of first-order
//! allpasses side by side, whose sum passes the bottom half of the band and
//! cancels the top half (Regalia, Mitra and Vaidyanathan, "The digital
//! all-pass filter: a versatile signal processing building block", 1988).
//! It bends phase near the top of the band, where a guitar has nothing, and
//! in return delays the rest by a frame or three. The coefficients are the
//! elliptic design's closed form through its nome (Valenzuela and
//! Constantinides, "Digital signal processing schemes for efficient
//! interpolation and decimation", 1983), so there is no table to trust.

use super::valve::Two;

/// `N` allpass coefficients for a halfband whose transition is `width` of the
/// higher rate wide, centred on a quarter of it. In ascending order; the two
/// branches take them alternately.
pub(crate) fn design<const N: usize>(width: f64) -> [f64; N] {
    use std::f64::consts::PI;
    let k = ((1.0 - 2.0 * width) * PI / 4.0).tan().powi(2);
    let kk = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - kk) / (1.0 + kk);
    let q = e + 2.0 * e.powi(5) + 15.0 * e.powi(9) + 150.0 * e.powi(13);
    let order = (2 * N + 1) as f64;
    std::array::from_fn(|i| {
        let c = (i + 1) as f64;
        let (mut num, mut den) = (0.0, 0.5);
        for m in 0..12 {
            let sign = if m % 2 == 0 { 1.0 } else { -1.0 };
            let mf = f64::from(m);
            num += sign * q.powf(mf * (mf + 1.0)) * ((2.0 * mf + 1.0) * c * PI / order).sin();
            if m > 0 {
                den += sign * q.powf(mf * mf) * (2.0 * mf * c * PI / order).cos();
            }
        }
        let w = q.powf(0.25) * num / den;
        let w2 = w * w;
        let x = ((1.0 - w2 * k) * (1.0 - w2 / k)).sqrt() / (1.0 + w2);
        (1.0 - x) / (1.0 + x)
    })
}

/// How late a trip up and back through a pair of these leaves a low note, in
/// samples of the LOWER rate. An allpass section `(a + z)/(1 + a z)` holds a
/// low note `(1 - a)/(1 + a)` of its own samples, and every section is passed
/// once, half on the way up and half on the way back.
pub(crate) fn round_trip<const N: usize>(a: &[f64; N]) -> f64 {
    a.iter().map(|a| (1.0 - a) / (1.0 + a)).sum()
}

/// One direction's two branches for both channels. `M` sections a branch.
/// The four lanes are left and right of the first branch, then of the second.
#[derive(Clone, Copy)]
pub(crate) struct Branches<const M: usize> {
    a: [[f32; 4]; M],
    /// What stood at each joint of the chains one sample ago. A section's
    /// output is the next one's input, so the joints are all the memory.
    z: [[f32; 4]; M],
    last: [f32; 4],
}

impl<const M: usize> Branches<M> {
    /// `a` is [`design`]'s, twice `M` long.
    pub(crate) fn new(a: &[f64]) -> Self {
        Self {
            a: std::array::from_fn(|k| {
                let (e, o) = (a[2 * k] as f32, a[2 * k + 1] as f32);
                [e, e, o, o]
            }),
            z: [[0.0; 4]; M],
            last: [0.0; 4],
        }
    }

    #[inline(always)]
    fn run(&mut self, x: [f32; 4]) -> [f32; 4] {
        let mut v = x;
        for k in 0..M {
            let joint = if k + 1 < M { self.z[k + 1] } else { self.last };
            let mut y = [0.0f32; 4];
            for l in 0..4 {
                y[l] = self.a[k][l] * (v[l] - joint[l]) + self.z[k][l];
            }
            self.z[k] = v;
            v = y;
        }
        self.last = v;
        v
    }

    /// One sample at the lower rate becomes two at the higher.
    #[inline(always)]
    pub(crate) fn up(&mut self, x: Two) -> [Two; 2] {
        let (l, r) = (x.0[0] as f32, x.0[1] as f32);
        let y = self.run([l, r, l, r]);
        [
            Two([f64::from(y[0]), f64::from(y[1])]),
            Two([f64::from(y[2]), f64::from(y[3])]),
        ]
    }

    /// Two samples at the higher rate become one at the lower.
    #[inline(always)]
    pub(crate) fn down(&mut self, x: [Two; 2]) -> Two {
        let y = self.run([x[1].0[0] as f32, x[1].0[1] as f32, x[0].0[0] as f32, x[0].0[1] as f32]);
        Two([0.5 * f64::from(y[0] + y[2]), 0.5 * f64::from(y[1] + y[3])])
    }

    pub(crate) fn clear(&mut self) {
        self.z = [[0.0; 4]; M];
        self.last = [0.0; 4];
    }

    /// Joints worth nothing are nothing; see [`Two::flush`].
    pub(crate) fn flush(&mut self) {
        for v in self.z.iter_mut().flatten().chain(&mut self.last) {
            if v.abs() < 1.0e-20 {
                *v = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The halfband's gain at a fraction of the higher rate, in dB.
    fn gain_db(a: &[f64], f: f64) -> f64 {
        let w = std::f64::consts::TAU * f;
        let (mut p0, mut p1) = (0.0_f64, -w);
        for (i, a) in a.iter().enumerate() {
            // The phase of (a + z^-2)/(1 + a z^-2).
            let (s, c) = (2.0 * w).sin_cos();
            let p = (-s).atan2(a + c) - (-a * s).atan2(1.0 + a * c);
            if i % 2 == 0 {
                p0 += p;
            } else {
                p1 += p;
            }
        }
        20.0 * (0.5 * (p0 - p1)).cos().abs().max(1.0e-12).log10()
    }

    /// **The first pair passes the band whole and stops everything over it**:
    /// 21 kHz of a 44.1 kHz session goes by untouched and from 23 kHz up
    /// nothing is left to fold. The second, which only the circuit's own
    /// highest harmonics reach, stops what would land under 18 kHz by 55 dB
    /// and the rest by 45, on top of what the speaker's side of the amp has
    /// already taken off them.
    #[test]
    fn the_pairs_pass_the_band_and_stop_the_top() {
        let a: [f64; 8] = design(super::super::amp::OUTER_WIDTH);
        for f in [0.001, 0.1, 0.2, 0.238] {
            let g = gain_db(&a, f);
            assert!(g.abs() < 0.01, "{g:.3} dB at {f} of the rate");
        }
        for f in [0.2608, 0.27, 0.3, 0.35, 0.4, 0.45, 0.4999] {
            let g = gain_db(&a, f);
            assert!(g < -79.0, "only {g:.1} dB down at {f} of the rate");
        }
        let b: [f64; 2] = design(super::super::amp::INNER_WIDTH);
        for (f, floor) in [(0.36, -45.0), (0.4, -55.0), (0.45, -55.0), (0.4999, -55.0)] {
            let g = gain_db(&b, f);
            assert!(g < floor, "the inner pair is only {g:.1} dB down at {f}");
        }
        for f in [0.01, 0.05, 0.113] {
            let g = gain_db(&b, f);
            assert!(g.abs() < 0.01, "the inner pair is {g:.3} dB at {f}");
        }
    }

    /// **Up and down again is the note and nothing else**, late by what
    /// [`round_trip`] says.
    #[test]
    fn a_round_trip_is_a_delay() {
        let a: [f64; 8] = design(super::super::amp::OUTER_WIDTH);
        let (mut up, mut down) = (Branches::<4>::new(&a), Branches::<4>::new(&a));
        let w = std::f64::consts::TAU * 1_000.0 / 48_000.0;
        let late = 0.5 * round_trip(&a) * 2.0;
        for i in 0..4_000 {
            let y = down.down(up.up(Two::both((w * f64::from(i)).sin()))).0[0];
            if i > 1_000 {
                let want = (w * (f64::from(i) - late)).sin();
                assert!((y - want).abs() < 2.0e-3, "sample {i}: {y:.5}, wanted {want:.5}");
            }
        }
    }
}
