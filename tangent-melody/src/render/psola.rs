//! **Epoch-synchronous TD-PSOLA**, pitch only (Moulines and Charpentier
//! 1990): two-period Hann grains centred on the analysis marks, laid at
//! synthesis marks spaced by the shifted period, each grain taken from the
//! nearest analysis mark so the length is kept. Implemented from the paper;
//! the `tdpsola` crate is MPL and is not read.
//!
//! The synthesis marks come from the same phase curve the vocoder turns its
//! harmonics by ([`super::bend`]). An analysis mark is where the voice has
//! made a whole number of turns; a synthesis mark is where the voice and
//! the bend together have. So the grains fall back onto their own marks
//! where the bend returns to a whole turn, and the handover at a run's edge
//! needs nothing from this file.
//!
//! A grain keeps its formants because it is not resampled, only moved, and
//! it is moved by a fraction of a sample where that is where its mark
//! falls: a mark rounded to the sample would be a jitter of ten cents on a
//! high note.

use std::f64::consts::{PI, TAU};

use super::bend::Bend;
use super::epochs::Marks;
use super::Segment;
use crate::detmath;

/// Half the taps of the fractional delay.
pub(crate) const REACH: usize = 16;
/// The delay's corner, as a share of the band.
const CUT: f64 = 0.96;

/// Where a grain is centred, in periods after its mark. Against a voice that
/// really sings the shifted pitch, the harmonics are 2.65 dB off (root mean
/// square, three vowels, 87 to 340 Hz) with grains centred on the closure,
/// 2.4 a tenth later, 2.5 at two tenths and 3.0 at three.
const AFTER: f64 = 0.1;

/// How far outside a run its grains read, in source frames.
#[must_use]
pub fn margin(marks: &Marks, bend: &Bend) -> usize {
    let widest = marks.at.windows(2).fold(0.0f64, |w, p| w.max(p[1] - p[0]));
    let longest = TAU / bend.lowest_omega();
    (3.0 * widest.max(longest)) as usize + REACH + 2
}

/// **The voice's own phase**, in turns: whole numbers on the marks and
/// straight lines between them.
struct Turns<'a> {
    at: &'a [f64],
    /// The interval the last question fell in; questions come in order.
    near: usize,
}

impl Turns<'_> {
    /// The phase at `t`, and the period there.
    fn at(&mut self, t: f64) -> (f64, f64) {
        let last = self.at.len() - 2;
        while self.near < last && self.at[self.near + 1] <= t {
            self.near += 1;
        }
        while self.near > 0 && self.at[self.near] > t {
            self.near -= 1;
        }
        let period = self.at[self.near + 1] - self.at[self.near];
        (self.near as f64 + (t - self.at[self.near]) / period, period)
    }
}

/// **Render one run**: every channel of `src` over `bend`'s frames, on the
/// same marks.
#[must_use]
pub fn shift(src: &Segment, marks: &Marks, bend: &Bend) -> Vec<Vec<f32>> {
    let len = bend.end - bend.start;
    let mut out = vec![vec![0.0f32; len]; src.channels.len()];
    if marks.at.len() < 3 {
        return out;
    }
    // The window's middle belongs a little after the closure, where the
    // ring it has to hold is, and the spacing is the marks' own wherever in
    // the period it is counted from.
    let n = marks.at.len();
    let centres: Vec<f64> = (0..n)
        .map(|k| marks.at[k] + AFTER * (marks.at[(k + 1).min(n - 1)] - marks.at[k.min(n - 2)]))
        .collect();
    let mut turns = Turns { at: &centres, near: 0 };
    // The render's phase in turns, its slope and the voice's period. It
    // rises with t: the bend's slope is never as far down as the voice's own
    // turns are up, wherever the marks passed their check.
    let mut phase = |t: f64| {
        let (own, period) = turns.at(t);
        let b = bend.at(t);
        (own + b.theta / TAU, (1.0 / period + b.slope / TAU).max(0.05 / period), period)
    };
    let mut q = bend.start as f64;
    q -= phase(q).2;
    let mut want = phase(q).0.ceil();
    let mut window = Vec::new();
    loop {
        // The next instant the render has made a whole turn: Newton, on a
        // curve that is straight but for its corners.
        let mut spacing = 1.0;
        for _ in 0..12 {
            let (p, slope, period) = phase(q);
            spacing = 1.0 / slope;
            let by = (want - p) * spacing;
            q += by.clamp(-2.0 * period, 2.0 * period);
            if by.abs() < 1e-6 {
                break;
            }
        }
        // The first and last marks have no neighbour to take a width from.
        let k = nearest(&centres, q).clamp(1, centres.len() - 2);
        let (left, right) = (centres[k] - centres[k - 1], centres[k + 1] - centres[k]);
        if q - left > bend.end as f64 {
            break;
        }
        // Overlapped at the voice's own spacing the windows sum to one.
        // Closer together they add up to more, by the ratio in amplitude;
        // its root is the same power from more or fewer harmonics.
        let gain = 1.0 / bend.at(q).ratio.sqrt();
        lay_grain(src, bend.start, (centres[k], q), (left, right), gain, &mut window, &mut out);
        want += 1.0;
        q += spacing;
    }
    out
}

fn nearest(at: &[f64], t: f64) -> usize {
    let k = at.partition_point(|m| *m < t);
    if k > 0 && (k == at.len() || t - at[k - 1] <= at[k] - t) { k - 1 } else { k }
}

/// Add the grain around `from`, windowed `left` and `right` of it, at `to`.
fn lay_grain(
    src: &Segment,
    start: usize,
    (from, to): (f64, f64),
    (left, right): (f64, f64),
    gain: f64,
    window: &mut Vec<f32>,
    out: &mut [Vec<f32>],
) {
    let len = out.first().map_or(0, Vec::len);
    let first = ((to - left).ceil() as i64).max(start as i64);
    let last = ((to + right).floor() as i64).min((start + len) as i64 - 1);
    if last < first {
        return;
    }
    window.clear();
    window.extend((first..=last).map(|n| {
        let x = n as f64 - to;
        let x = if x < 0.0 { x / left } else { x / right };
        (gain * (0.5 + 0.5 * detmath::cos(PI * x))) as f32
    }));
    // Output frame n reads source time n + (from - to): one fraction for
    // the whole grain, so one set of taps.
    let by = from - to;
    let whole = by.floor();
    let taps = delay(by - whole);
    let at = first + whole as i64 + 1 - REACH as i64 - src.base;
    for (x, y) in src.channels.iter().zip(out) {
        let y = &mut y[(first - start as i64) as usize..=(last - start as i64) as usize];
        for (i, (y, w)) in y.iter_mut().zip(window.iter()).enumerate() {
            let Some(x) = usize::try_from(at + i as i64).ok().and_then(|k| x.get(k..k + 2 * REACH)) else { continue };
            // Eight sums side by side: the order of the additions is part of
            // the answer, so it is written down and not the compiler's.
            let mut acc = [0.0f32; 8];
            for (x, t) in x.chunks_exact(8).zip(taps.chunks_exact(8)) {
                for ((a, x), t) in acc.iter_mut().zip(x).zip(t) {
                    *a += x * t;
                }
            }
            *y += w * acc.iter().sum::<f32>();
        }
    }
}

/// **The taps that read `part` of a sample after the `REACH - 1`-th** of
/// their span: a windowed sinc, or the sample itself where nothing is asked.
pub(crate) fn delay(part: f64) -> [f32; 2 * REACH] {
    let mut taps = [0.0f32; 2 * REACH];
    if !(1e-6..=1.0 - 1e-6).contains(&part) {
        taps[REACH - 1 + usize::from(part > 0.5)] = 1.0;
        return taps;
    }
    let mut exact = [0.0f64; 2 * REACH];
    for (i, t) in exact.iter_mut().enumerate() {
        let x = i as f64 - (REACH as f64 - 1.0) - part;
        let a = PI * CUT * x;
        let sinc = if a.abs() < 1e-9 { 1.0 } else { detmath::sin(a) / a };
        *t = sinc * (0.5 + 0.5 * detmath::cos(PI * x / (REACH as f64 + 0.5)));
    }
    let sum: f64 = exact.iter().sum();
    for (t, e) in taps.iter_mut().zip(exact) {
        *t = (e / sum) as f32;
    }
    taps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The taps read a sine between its samples to a few parts in a hundred
    /// thousand up to three quarters of the band, and a whole sample as the
    /// sample itself.
    #[test]
    fn the_delay_reads_between_samples() {
        for part in [0.0, 0.013, 0.25, 0.5, 0.77, 0.999] {
            let taps = delay(part);
            for w in [0.01f64, 0.4, 1.1, 0.75 * PI] {
                let at = REACH as f64 - 1.0 + part;
                let got: f64 = taps.iter().enumerate().map(|(i, t)| f64::from(*t) * (w * i as f64 + 0.3).sin()).sum();
                let want = (w * at + 0.3).sin();
                assert!((got - want).abs() < 2e-3, "{part} of a sample at {w}: {got} for {want}");
            }
        }
        assert_eq!(delay(0.0)[REACH - 1], 1.0);
        assert_eq!(delay(1.0 - 1e-9)[REACH], 1.0);
    }

    /// A mark is found by nearness, the earlier of two equals.
    #[test]
    fn the_nearest_mark() {
        let at = [10.0, 20.0, 40.0];
        for (t, k) in [(0.0, 0), (14.9, 0), (15.0, 0), (15.1, 1), (30.0, 1), (31.0, 2), (99.0, 2)] {
            assert_eq!(nearest(&at, t), k, "{t}");
        }
    }
}
