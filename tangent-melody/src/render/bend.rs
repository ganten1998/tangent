//! **What a region asks for, as one phase curve**, shared by both backends
//! and by every channel.
//!
//! A region is cut into its voiced runs; an unvoiced hop is never touched.
//! Along a run the voice's fundamental turns at `w(t)` radians a frame and
//! the plan wants it at `r(t) w(t)`, so the render is the source with the
//! `h`-th harmonic turned on by `h * theta(t)`, where
//!
//! ```text
//! theta(t) = integral of (r - 1) w dt
//! ```
//!
//! One curve, a function of time and of nothing else, is what makes the
//! rest simple. All harmonics turn together, so the glottal pulse keeps its
//! shape instead of smearing the way a vocoder's free phases do. Every
//! channel turns by the same amount, so the stereo image cannot move. No
//! frame of either backend depends on the frame before it. And how a run
//! hands back to the source is a statement about `theta` alone: the two
//! signals are the same waveform exactly where `theta` is a whole number of
//! turns.
//!
//! **The handover.** `theta` is zero in the middle of the fade in, so the
//! fade in is always coherent. At the far end it is whatever the melody made
//! it. Where the voicing ends there, nothing is owed: the voice is dying and
//! the fade is a period long. Where the voice goes on past the region (the
//! next note of a legato line, left alone), half a turn of difference would
//! cancel the fundamental in the middle of a sung vowel, so the curve is
//! leaned to land on a whole turn. The lean is at most half a turn, and it
//! is spent where the ear is least able to find it: in the glides first, as
//! the square of how fast the pitch is already moving there, and in the held
//! part of a note only at the few cents nobody hears.

use std::f64::consts::{PI, TAU};

use crate::analysis::Analysis;
use crate::detmath;
use crate::plan::PitchRegion;

/// Points of the curve per analysis hop: 0.6 ms apart.
const PER_HOP: f64 = 8.0;
/// Deltas past this many cents are held to it: three octaves is past
/// anything a melody asks for, and keeps every ratio a sane number.
const MAX_DELTA_C: f32 = 3600.0;
/// Pitches outside this range, in hertz, are not a voice and not a period
/// either backend can use; such a hop counts as unvoiced.
const PITCH_HZ: (f64, f64) = (20.0, 4000.0);
/// The longest fade, seconds.
const MAX_FADE_S: f64 = 0.020;
/// And the most the two signals' fundamentals may drift apart from one end
/// of a fade to the other, in turns. Over flat shifts of an octave and more,
/// cut off in a held vowel, the deepest handover is -4.3 dB at 1.0, -3.4 at
/// 0.5, -2.5 here, -2.8 at 0.4 and -3.3 at 0.25, where the fade begins to be
/// a corner.
const MAX_DRIFT: f64 = 0.45;
/// But never a fade shorter than this many periods: it would show in the
/// step from one sample to the next (R4).
const MIN_FADE: f64 = 0.6;
/// How far the lean may pull a held pitch, against how far a glide, in
/// cents: the weights of the spending described in the header.
const HELD_TOLERANCE_C: f64 = 3.0;
/// The glide's share: cents of tolerance per cent-a-second of movement.
const GLIDE_TOLERANCE_S: f64 = 0.012;
/// A glide's tolerance stops growing here, cents.
const GLIDE_TOLERANCE_C: f64 = 60.0;
/// The last periods before the cut take this much more, cents: a plan whose
/// delta does not return to zero has no glide to spend in.
const CUT_TOLERANCE_C: f64 = 12.0;

/// **One voiced run of one region, ready to render.**
///
/// Times are source frames. The curves are sampled every `dt` frames from
/// `start`, the last point on `end`.
#[derive(Debug, Clone)]
pub struct Bend {
    /// The frames that may change: `[start, end)`.
    pub start: usize,
    pub end: usize,
    /// A voiced hop of the run: which stretch of voicing it lies in.
    pub hop: usize,
    /// The fades' lengths in frames, inside the run.
    pub fade_in: f64,
    pub fade_out: f64,
    dt: f64,
    /// `theta`, radians.
    theta: Vec<f64>,
    /// Its slope, radians a frame.
    slope: Vec<f64>,
    /// The sung fundamental, radians a frame.
    omega: Vec<f64>,
    /// The plan's frequency ratio.
    ratio: Vec<f64>,
}

/// The curves at one instant.
#[derive(Debug, Clone, Copy)]
pub struct At {
    pub theta: f64,
    pub slope: f64,
    pub omega: f64,
    pub ratio: f64,
}

impl Bend {
    /// **The curves at source frame `t`.** Past either end the pitch and the
    /// ratio hold and `theta` goes on at its last slope, so a window that
    /// hangs over an edge sees no corner there.
    #[must_use]
    pub fn at(&self, t: f64) -> At {
        let last = self.theta.len() - 1;
        let x = (t - self.start as f64) / self.dt;
        if x <= 0.0 || x >= last as f64 {
            let k = if x <= 0.0 { 0 } else { last };
            let past = (x - k as f64) * self.dt;
            return At {
                theta: self.theta[k] + self.slope[k] * past,
                slope: self.slope[k],
                omega: self.omega[k],
                ratio: self.ratio[k],
            };
        }
        let k = (x as usize).min(last - 1);
        let u = x - k as f64;
        let mix = |v: &[f64]| v[k] + (v[k + 1] - v[k]) * u;
        // A cubic through both ends with both slopes: theta and its slope
        // agree with each other between the points too.
        let (a, b) = (self.theta[k], self.theta[k + 1]);
        let (da, db) = (self.slope[k] * self.dt, self.slope[k + 1] * self.dt);
        let (c2, c3) = (3.0 * (b - a) - 2.0 * da - db, 2.0 * (a - b) + da + db);
        At {
            theta: a + u * (da + u * (c2 + u * c3)),
            slope: mix(&self.slope),
            omega: mix(&self.omega),
            ratio: mix(&self.ratio),
        }
    }

    /// The lowest pitch the run holds, radians a frame: what the longest
    /// window is sized by.
    #[must_use]
    pub fn lowest_omega(&self) -> f64 {
        self.omega.iter().fold(f64::INFINITY, |a, b| a.min(*b))
    }

    /// The furthest down the run is taken, as a ratio.
    #[must_use]
    pub fn lowest_ratio(&self) -> f64 {
        self.ratio.iter().fold(f64::INFINITY, |a, b| a.min(*b))
    }

    /// **How much of the render plays at frame `n`**, 0 at the run's edges
    /// and 1 between the fades. A raised cosine, whose two sides sum to one:
    /// the handover is between two copies of the same waveform.
    #[must_use]
    pub fn weight(&self, n: usize) -> f64 {
        let t = n as f64 + 0.5;
        let side = |x: f64| if x >= 1.0 { 1.0 } else { 0.5 - 0.5 * detmath::cos(PI * x.max(0.0)) };
        side((t - self.start as f64) / self.fade_in) * side((self.end as f64 - t) / self.fade_out)
    }
}

/// The pitch of a hop in cents, if the hop is one a voice can be read from.
pub(super) fn sung(analysis: &Analysis, hop: usize) -> Option<f64> {
    let c = f64::from(*analysis.f0_cents.get(hop)?);
    let hz = if c.is_finite() { crate::A4_HZ * exp2((c - 6900.0) / 1200.0) } else { 0.0 };
    (PITCH_HZ.0..=PITCH_HZ.1).contains(&hz).then_some(c)
}

fn exp2(x: f64) -> f64 {
    detmath::exp(x * std::f64::consts::LN_2)
}

/// **The runs of one region that change anything**, in order. A run whose
/// deltas are all zero is left out, and so are the zero hops at either end
/// of one: what the plan leaves alone keeps the source's bits.
#[must_use]
pub fn runs(analysis: &Analysis, region: &PitchRegion, frames: u64) -> Vec<Bend> {
    let hf = analysis.hop_frames();
    let (r0, r1) = (region.start, region.end.min(frames));
    // A hop shorter than a frame is no hop, and would make the grid below
    // enormous.
    if !(hf.is_finite() && hf >= 1.0) || r1 <= r0 || region.delta_c.is_empty() {
        return Vec::new();
    }
    let delta = |hop: usize| -> f64 {
        let i = (hop as u64).saturating_sub(region.hop0).min(region.delta_c.len() as u64 - 1);
        let d = region.delta_c[i as usize];
        if d.is_finite() { f64::from(d.clamp(-MAX_DELTA_C, MAX_DELTA_C)) } else { 0.0 }
    };
    let last_hop = analysis.hops().saturating_sub(1);
    let h0 = (r0 as f64 / hf) as usize;
    let h1 = ((r1 as f64 / hf).ceil() as usize).min(last_hop);
    let mut out = Vec::new();
    let mut hop = h0;
    while hop <= h1 {
        if sung(analysis, hop).is_none() {
            hop += 1;
            continue;
        }
        let a = hop;
        while hop < h1 && sung(analysis, hop + 1).is_some() {
            hop += 1;
        }
        out.extend(run(analysis, &delta, (a, hop), (r0, r1), frames));
        hop += 1;
    }
    out
}

/// The run of voiced hops `a..=b`, cut to the region.
fn run(analysis: &Analysis, delta: &dyn Fn(usize) -> f64, (a, b): (usize, usize), (r0, r1): (u64, u64), frames: u64) -> Option<Bend> {
    let hf = analysis.hop_frames();
    let first = (a..=b).find(|h| delta(*h) != 0.0)?;
    let last = (a..=b).rev().find(|h| delta(*h) != 0.0)?;
    // The voicing's own edge is half way to the unvoiced hop; a trimmed
    // edge is the zero hop itself, where the ratio is one.
    let lo = if first > a { (first - 1) as f64 } else { a as f64 - 0.5 } * hf;
    let hi = if last < b { (last + 1) as f64 } else { b as f64 + 0.5 } * hf;
    let start = lo.ceil().max(r0 as f64) as usize;
    let end = hi.ceil().min(r1 as f64) as usize;
    if end < start + 2 {
        return None;
    }
    // Whether the voice goes on, untouched, past each end. The file's own
    // ends are not a cut: there is nothing there to hand over to.
    let cut_in = first > a || (r0 as f64 > lo && r0 > 0);
    let cut_out = last < b || ((r1 as f64) < hi && r1 < frames);

    let len = (end - start) as f64;
    let steps = (len / (hf / PER_HOP)).ceil().max(1.0) as usize;
    let dt = len / steps as f64;
    let hz_to_w = TAU / f64::from(analysis.rate);
    // Pitch and delta at a frame: linear in cents between hops, the pitch
    // held where the next hop has none.
    let read = |t: f64| -> (f64, f64, f64) {
        let x = (t / hf).max(0.0);
        let h = x as usize;
        let u = x - h as f64;
        let pitch = match (sung(analysis, h), sung(analysis, h + 1)) {
            (Some(p), Some(q)) => p + (q - p) * u,
            (Some(p), None) | (None, Some(p)) => p,
            // Only half a hop past a voiced hop is ever read.
            (None, None) => 6900.0,
        };
        let (d0, d1) = (delta(h), delta(h + 1));
        let omega = hz_to_w * crate::A4_HZ * exp2((pitch - 6900.0) / 1200.0);
        (omega, exp2((d0 + (d1 - d0) * u) / 1200.0), (d1 - d0) / hf * f64::from(analysis.rate))
    };
    let mut bend = Bend {
        start,
        end,
        hop: first,
        fade_in: 1.0,
        fade_out: 1.0,
        dt,
        theta: Vec::with_capacity(steps + 1),
        slope: Vec::with_capacity(steps + 1),
        omega: Vec::with_capacity(steps + 1),
        ratio: Vec::with_capacity(steps + 1),
    };
    // How much lean each point can take (see the header).
    let mut tolerance = Vec::with_capacity(steps + 1);
    let mut theta = 0.0;
    for k in 0..=steps {
        let t = start as f64 + k as f64 * dt;
        let (omega, ratio, moving) = read(t);
        let slope = (ratio - 1.0) * omega;
        if k > 0 {
            // Simpson over the step, the middle point read off the curves.
            let (w, r, _) = read(t - 0.5 * dt);
            theta += dt / 6.0 * (bend.slope[k - 1] + 4.0 * (r - 1.0) * w + slope);
        }
        bend.theta.push(theta);
        bend.slope.push(slope);
        bend.omega.push(omega);
        bend.ratio.push(ratio);
        let near_cut = (end as f64 - t) * omega < 4.0 * TAU;
        let c = HELD_TOLERANCE_C
            + (moving.abs() * GLIDE_TOLERANCE_S).min(GLIDE_TOLERANCE_C)
            + if near_cut { CUT_TOLERANCE_C } else { 0.0 };
        tolerance.push(omega * omega * c * c);
    }

    // The fades: two periods where the voice goes on, one where it starts or
    // stops, and never more than half the run between them. The two signals
    // are in step in the middle of a fade and drift apart by |r - 1| turns a
    // period to either side, the overtones by as many times more, so a fade
    // between far pitches has to be over sooner.
    let longest = (MAX_FADE_S * f64::from(analysis.rate)).min(0.5 * len).max(1.0);
    let fade = |k: usize, within: &[f64], cut: bool| {
        let apart = within.iter().fold(0.0f64, |m, r| m.max((r - 1.0).abs()));
        let periods = if cut { 2.0 } else { 1.0 };
        (TAU / bend.omega[k] * (MAX_DRIFT / apart.max(1e-9)).clamp(MIN_FADE, periods)).min(longest).max(1.0)
    };
    // The ratios met within the longest fade there could be.
    let reach = ((longest / dt).ceil() as usize).min(steps);
    let (fade_in, fade_out) = (fade(0, &bend.ratio[..=reach], cut_in), fade(steps, &bend.ratio[steps - reach..], cut_out));
    (bend.fade_in, bend.fade_out) = (fade_in, fade_out);

    let t_in = start as f64 + 0.5 * bend.fade_in;
    let t_out = end as f64 - 0.5 * bend.fade_out;
    let leans = cut_out && t_out > t_in;
    // Twice: the fades' middles fall between two points of the curve, and
    // the second time settles what the first left there.
    for _ in 0..if leans { 2 } else { 1 } {
        if leans {
            lean(&mut bend, &mut tolerance, (t_in, t_out));
        }
        let zero = bend.at(t_in).theta;
        for th in &mut bend.theta {
            *th -= zero;
        }
    }
    Some(bend)
}

/// **Make `theta` turn a whole number of times from `t_in` to `t_out`**, the
/// difference spread in proportion to `tolerance`.
fn lean(bend: &mut Bend, tolerance: &mut [f64], (t_in, t_out): (f64, f64)) {
    // Nothing is spent before the fade in's middle or after the fade out's.
    for (k, w) in tolerance.iter_mut().enumerate() {
        let t = bend.start as f64 + k as f64 * bend.dt;
        if t < t_in || t > t_out {
            *w = 0.0;
        }
    }
    let area: f64 = tolerance.windows(2).map(|p| 0.5 * (p[0] + p[1]) * bend.dt).sum();
    if area <= 0.0 {
        return;
    }
    let owed = bend.at(t_out).theta - bend.at(t_in).theta;
    let owed = (owed / TAU).round() * TAU - owed;
    let mut spent = 0.0;
    for k in 0..tolerance.len() {
        if k > 0 {
            spent += 0.5 * (tolerance[k - 1] + tolerance[k]) * bend.dt / area * owed;
        }
        bend.theta[k] += spent;
        bend.slope[k] += tolerance[k] / area * owed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn steady(hz: f64, hops: usize, rate: u32) -> Analysis {
        let frames = (hops as f64 * 0.005 * f64::from(rate)) as u64;
        let mut a = Analysis::empty(rate, frames, 0);
        a.f0_cents = Arc::from(vec![crate::cents_of_hz(hz) as f32; hops]);
        a
    }

    fn region(a: &Analysis, hops: std::ops::Range<usize>, delta: impl Fn(usize) -> f32) -> PitchRegion {
        PitchRegion {
            start: a.frame_of(hops.start),
            end: a.frame_of(hops.end - 1),
            hop0: hops.start as u64,
            delta_c: hops.map(delta).collect::<Vec<_>>().into(),
        }
    }

    /// The phase is the integral it says it is, and both handovers of a cut
    /// run are on whole turns whatever the shift and the length. (Leaned once
    /// and not twice, the shortest of them is 0.015 of a turn off.)
    #[test]
    fn theta_is_the_integral_and_both_ends_are_whole_turns() {
        let a = steady(200.0, 400, 48_000);
        for cents in [-700.0f32, -311.0, -40.0, 25.0, 133.0, 400.0, 700.0] {
            for len in [30usize, 71, 200, 301] {
                let r = region(&a, 20..20 + len, |h| if h == 20 || h == 19 + len { 0.0 } else { cents });
                let b = runs(&a, &r, a.frames).remove(0);
                let (t_in, t_out) = (b.start as f64 + 0.5 * b.fade_in, b.end as f64 - 0.5 * b.fade_out);
                assert!(b.at(t_in).theta.abs() < 1e-9, "{cents} over {len}: the fade in is not coherent");
                let turns = b.at(t_out).theta / TAU;
                assert!((turns - turns.round()).abs() < 1e-2, "{cents} over {len}: {turns} turns at the fade out");
                let (l, r) = (t_in + 500.0, t_in + 1500.0);
                let slope = (b.at(r).theta - b.at(l).theta) / 1000.0;
                let mean = (0..1000).map(|i| b.at(l + 0.5 + f64::from(i)).slope).sum::<f64>() / 1000.0;
                assert!((slope - mean).abs() < 1e-6, "{cents} over {len}: theta {slope} against its slope {mean}");
            }
        }
    }

    /// A long held note is leaned by less than anybody hears, and a run that
    /// stops with the voicing is not leaned at all.
    #[test]
    fn the_lean_is_spent_in_the_glide() {
        let a = steady(200.0, 400, 48_000);
        let glide = |h: usize| {
            let x = (h.min(399 - h) as f32 / 12.0).min(1.0);
            300.0 * (0.5 - 0.5 * (std::f32::consts::PI * x).cos())
        };
        for end in [330usize, 341, 352, 363, 374] {
            let r = region(&a, 0..end, |h| if h < 20 { 300.0 } else { glide(h + 399 - end) });
            let b = runs(&a, &r, a.frames).remove(0);
            let held = b.at(48_000.0 * 0.6);
            let sung = held.slope / held.omega + 1.0;
            let off = 1200.0 * (sung / held.ratio).log2();
            assert!(off.abs() < 1.0, "ending at hop {end} the held note is {off} cents off");
        }
        let r = PitchRegion { end: a.frames, ..region(&a, 0..400, |_| 300.0) };
        let b = runs(&a, &r, a.frames).remove(0);
        assert!((b.at(20_000.0).slope / b.at(20_000.0).omega + 1.0 - b.at(20_000.0).ratio).abs() < 1e-12);
    }

    /// What the plan leaves at zero is not in any run.
    #[test]
    fn zero_hops_and_unvoiced_hops_are_left_out() {
        let mut a = steady(200.0, 200, 48_000);
        let zeros = region(&a, 0..200, |_| 0.0);
        assert!(runs(&a, &zeros, a.frames).is_empty());
        let one = region(&a, 0..200, |h| if h == 100 { 50.0 } else { 0.0 });
        let b = runs(&a, &one, a.frames);
        assert_eq!((b.len(), b[0].start, b[0].end), (1, 99 * 240, 101 * 240));
        let mut f0 = a.f0_cents.to_vec();
        f0[80..90].fill(f32::NAN);
        a.f0_cents = f0.into();
        let all = region(&a, 0..200, |_| 50.0);
        let b = runs(&a, &all, a.frames);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].end, b[1].start), (79 * 240 + 120, 89 * 240 + 120));
    }
}
