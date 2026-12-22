//! **Glottal epochs (pitch marks) for TD-PSOLA.**
//!
//! One mark a period, on the same part of the period every time. Two things
//! are wanted of a mark and no single measurement gives both: that it sits
//! where the glottis closes, so a grain cut around it holds one whole ring
//! of the vocal tract, and that its distance to the next mark is the period
//! to a few microseconds, because whatever error is in it is in the pitch
//! that comes out. So the two are measured apart and then reconciled:
//!
//! 1. **Polarity** first (every method in the literature assumes the
//!    positive one): the sign of the skew of the linear-prediction residual.
//!    The residual of a voice has its spikes on one side. Everything after
//!    works on the upright signal, so an inverted copy gives the same marks,
//!    exactly.
//! 2. **Which cycle**: the mean-based signal of Drugman et al. (2012), the
//!    voice smoothed by a Blackman window 1.75 LOCAL periods long, turns
//!    once a period and has one minimum in it. The pitch is known, so the
//!    minima are walked outward from the deepest, each looked for one period
//!    from the last. Where there is none the walk steps by the pitch alone
//!    and says so.
//! 3. **Where in the cycle**: the residual's peak after the minimum, as the
//!    median over the neighbouring cycles, for single peaks are noisy.
//! 4. **How far apart**: the lag at which a period and a half around one
//!    mark best matches the same around the next (normalised correlation,
//!    read between samples).
//! 5. The marks that fit 3 loosely and 4 closely, by least squares.
//!
//! The work is done near 16 kHz whatever the source's rate: the correlation
//! is read far finer than a sample there, and the marks of a take do not
//! depend on the rate it was decoded at.
//!
//! **One stretch of voicing at a time** ([`around`]), read from the source
//! as it is needed: moving one note finds the marks of that note's phrase
//! and of nothing else. The stretch is the analysis's, never the plan's, so
//! the marks do not move with an edit. Two stretches may be found at
//! opposite polarities, which nobody can hear: each is only ever compared
//! with itself.
//!
//! **What cannot be trusted is said** ([`Marks::reliable`]): where two
//! neighbouring periods do not match, or their distance is not the pitch,
//! the renderer uses the vocoder instead, which needs no marks.
//!
//! Ownership: the render lane.

use std::f64::consts::{LN_2, PI, TAU};

use super::bend::{sung, Bend};
use crate::analysis::Analysis;
use crate::detmath;

/// **The marks of one decode**, or of one stretch of voicing in it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    /// Glottal closure instants, fractional source frames, ascending.
    pub at: Vec<f64>,
    /// +1.0 or -1.0: the polarity the marks were found at (over a whole
    /// decode, the one most of it was).
    pub polarity: f32,
    /// Source-frame spans `[start, end)` where the marks pass the
    /// consistency check.
    pub reliable: Vec<(u64, u64)>,
}

/// The rate the marks are found at is the source's divided down to this or a
/// little more, hertz.
const WORK_HZ: u32 = 16_000;
/// Two periods match when their correlation is at least this.
const MATCH: f64 = 0.7;
/// The distance between two marks is a period when it is this close to the
/// pitch's, as a share of it.
const PERIOD: f64 = 0.2;
/// How many periods of the correlation's spacing the residual's peak is
/// weighed against.
const LOOSE: f64 = 10.0;
/// The mean-based signal's window, in periods.
const MEAN_PERIODS: f64 = 1.75;
/// How far past its voicing a stretch is marked, in periods, for the grains
/// at its ends.
const PAST: f64 = 2.5;
/// How much of a run may fail the check and still be rendered on its marks.
const FORGIVEN: f64 = 0.04;

/// Grains are two periods long. Laid further apart than that they no longer
/// touch, and the voice is a row of clicks with silence between; short of an
/// octave down is where that begins.
const LOWEST_RATIO: f64 = 0.55;

impl Marks {
    /// **Whether the marks can carry a run**: all but a sliver of it, not
    /// counting two periods at each end, passes the consistency check. (The
    /// ends are where a voice starts and stops; the fades are there.) And
    /// the shift is one grains can make: see [`LOWEST_RATIO`].
    #[must_use]
    pub fn cover(&self, bend: &Bend) -> bool {
        if bend.lowest_ratio() < LOWEST_RATIO {
            return false;
        }
        let edge = 2.0 * TAU / bend.lowest_omega();
        let (lo, hi) = (bend.start as f64 + edge, bend.end as f64 - edge);
        let n = self.at.len();
        if n < 4 || self.at[1] > bend.start as f64 || self.at[n - 2] < bend.end as f64 {
            return false;
        }
        if hi <= lo {
            // A run too short to have a middle: any part that passes.
            let (a, b) = (bend.start as u64, bend.end as u64);
            return self.reliable.iter().any(|r| r.0 < b && r.1 > a);
        }
        let held: f64 = self.reliable.iter().map(|r| ((r.1 as f64).min(hi) - (r.0 as f64).max(lo)).max(0.0)).sum();
        held >= (1.0 - FORGIVEN) * (hi - lo)
    }
}

/// **Find the marks** in a mono fold of the decode `analysis` describes.
#[must_use]
pub fn find(mono: &[f32], rate: u32, analysis: &Analysis) -> Marks {
    let read = |n: i64| usize::try_from(n).ok().and_then(|n| mono.get(n)).copied().unwrap_or(0.0);
    let mut all = Marks::default();
    let mut upright = 0i64;
    let mut hop = 0;
    while let Some((a, b)) = stretch(analysis, hop) {
        let found = Ears::new(&read, rate, analysis, (a, b)).marks();
        upright += if found.polarity < 0.0 { -((b - a + 1) as i64) } else { (b - a + 1) as i64 };
        // A stretch is walked a little past its ends; two close together
        // must not both keep that.
        let after = all.at.last().copied().unwrap_or(f64::NEG_INFINITY);
        let gap = found.at.windows(2).next().map_or(0.0, |p| 0.5 * (p[1] - p[0]));
        all.at.extend(found.at.iter().copied().filter(|t| *t > after + gap));
        all.reliable.extend(found.reliable);
        hop = b + 1;
    }
    all.polarity = if upright < 0 { -1.0 } else { 1.0 };
    all
}

/// **The marks of the stretch of voicing around `hop`**, `read` answering
/// for the source's mid at any frame (zero outside it).
#[must_use]
pub fn around(read: &dyn Fn(i64) -> f32, rate: u32, analysis: &Analysis, hop: usize) -> Option<Marks> {
    let (a, b) = stretch(analysis, hop)?;
    Some(Ears::new(read, rate, analysis, (a, b)).marks())
}

/// The first unbroken stretch of voiced hops that ends at or after `hop`,
/// inclusive.
fn stretch(analysis: &Analysis, hop: usize) -> Option<(usize, usize)> {
    let mut a = (hop..analysis.hops()).find(|h| sung(analysis, *h).is_some())?;
    let mut b = a;
    while a > 0 && sung(analysis, a - 1).is_some() {
        a -= 1;
    }
    while sung(analysis, b + 1).is_some() {
        b += 1;
    }
    Some((a, b))
}

/// **One stretch of voicing at the working rate**, upright. Times are in
/// working samples from the file's start; the buffers begin at `base`.
struct Ears<'a> {
    analysis: &'a Analysis,
    /// The voiced hops, inclusive.
    hops: (usize, usize),
    /// Source frames per working sample.
    step: usize,
    /// Working samples per hop, and per second.
    hop: f64,
    rate: f64,
    base: i64,
    x: Vec<f32>,
    /// The linear-prediction residual.
    residual: Vec<f32>,
    polarity: f64,
}

impl<'a> Ears<'a> {
    fn new(read: &dyn Fn(i64) -> f32, rate: u32, analysis: &'a Analysis, hops: (usize, usize)) -> Self {
        let step = (rate / WORK_HZ).max(1) as usize;
        let hop = analysis.hop_frames() / step as f64;
        let work = f64::from(rate) / step as f64;
        let mut ears =
            Self { analysis, hops, step, hop, rate: work, base: 0, x: Vec::new(), residual: Vec::new(), polarity: 1.0 };
        let (lo, hi) = ears.span();
        // Room for the walk past the ends, and a window more past that.
        let first = (lo - (PAST + 2.0) * ears.period(lo)).floor() as i64;
        let past = (hi + (PAST + 2.0) * ears.period(hi)).ceil() as i64;
        ears.base = first;
        ears.x = decimate(read, step, first, (past - first).max(0) as usize);
        ears.residual = residual(&ears.x, work);
        let skew: f64 = ears
            .residual
            .chunks(hop.ceil().max(1.0) as usize)
            .map(|r| {
                // A hop's worth at a time, each one vote of at most its own
                // spikiness: neither the loudest vowel nor one damaged
                // sample speaks for the phrase.
                let e: f64 = r.iter().map(|v| f64::from(*v)).map(|v| v * v).sum();
                let c: f64 = r.iter().map(|v| f64::from(*v)).map(|v| v * v * v).sum();
                if e > 0.0 { c / (e * e.sqrt()) } else { 0.0 }
            })
            .sum();
        if skew < 0.0 {
            ears.polarity = -1.0;
            for v in ears.x.iter_mut().chain(&mut ears.residual) {
                *v = -*v;
            }
        }
        ears
    }

    /// The voicing's edges.
    fn span(&self) -> (f64, f64) {
        ((self.hops.0 as f64 - 0.5) * self.hop, (self.hops.1 as f64 + 0.5) * self.hop)
    }

    /// The period at a time, held past the ends of the voicing.
    fn period(&self, t: f64) -> f64 {
        let (a, b) = self.hops;
        let x = (t / self.hop).clamp(a as f64, b as f64);
        let h = (x as usize).min(b);
        let c0 = sung(self.analysis, h).unwrap_or(6900.0);
        let c1 = sung(self.analysis, (h + 1).min(b)).unwrap_or(c0);
        let c = c0 + (c1 - c0) * (x - h as f64);
        self.rate / (crate::A4_HZ * detmath::exp((c - 6900.0) / 1200.0 * LN_2))
    }

    fn sample(&self, t: i64) -> f64 {
        usize::try_from(t - self.base).ok().and_then(|t| self.x.get(t)).map_or(0.0, |v| f64::from(*v))
    }

    fn marks(&self) -> Marks {
        let mut marks = Marks { polarity: self.polarity as f32, ..Marks::default() };
        let cycles = self.walk();
        if cycles.len() < 2 {
            return marks;
        }
        let near = self.landmarks(&cycles);
        let gaps: Vec<Gap> = near.windows(2).map(|p| self.gap(p[0], p[1])).collect();
        let at = settle(&near, &gaps);
        let step = self.step as f64;
        for (i, g) in gaps.iter().enumerate() {
            let period = self.period(0.5 * (at[i] + at[i + 1]));
            let span = ((at[i] * step).max(0.0) as u64, (at[i + 1] * step).max(0.0) as u64);
            if g.alike >= MATCH && (at[i + 1] - at[i] - period).abs() <= PERIOD * period {
                match marks.reliable.last_mut() {
                    Some(r) if r.1 == span.0 => r.1 = span.1,
                    _ => marks.reliable.push(span),
                }
            }
        }
        marks.at = at.iter().map(|t| t * step).collect();
        marks
    }

    /// **One minimum of the mean-based signal per period**, from the deepest
    /// one outward, to a little past the voicing's ends.
    fn walk(&self) -> Vec<Cycle> {
        let (lo, hi) = self.span();
        let (from, to) = (lo - PAST * self.period(lo), hi + PAST * self.period(hi));
        let base = from.floor() as i64 - 1;
        let count = (to.ceil() as i64 + 2 - base).max(1) as usize;
        let mean: Vec<f64> = (0..count).map(|i| self.mean(base + i as i64)).collect();
        let index = |t: f64| ((t - base as f64).round().max(0.0) as usize).min(count - 1);
        let deepest = |a: usize, b: usize| (a..=b).min_by(|p, q| mean[*p].total_cmp(&mean[*q])).unwrap_or(a);
        let exact = |k: usize| {
            let between = if k > 0 && k + 1 < count { top(-mean[k - 1], -mean[k], -mean[k + 1]) } else { 0.0 };
            base as f64 + k as f64 + between
        };
        let start = deepest(index(lo), index(hi));
        if mean[start] >= 0.0 {
            // Silence, or nothing that turns.
            return Vec::new();
        }
        let mut found = vec![Cycle { at: exact(start), guessed: false }];
        for way in [1.0, -1.0] {
            let mut t = exact(start);
            // How far from where the pitch puts it a minimum is looked for,
            // in periods. After a guess the walk does not know its place in
            // the cycle any more, and looks through the whole of the next
            // one: with no more than this it could guess on for a second,
            // the minimum always just outside.
            let mut within = 0.3;
            loop {
                let p = self.period(t + way * 0.5 * self.period(t));
                let expected = t + way * p;
                if expected < from || expected > to {
                    break;
                }
                let (l, r) = (index(expected - within * p), index(expected + within * p));
                let k = deepest(l, r);
                let guessed = k == l || k == r || mean[k] >= 0.0;
                t = if guessed { expected } else { exact(k) };
                within = if guessed { 0.5 } else { 0.3 };
                found.push(Cycle { at: t, guessed });
            }
        }
        found.sort_by(|a, b| a.at.total_cmp(&b.at));
        found
    }

    /// The mean-based signal at sample `t`: the voice under a Blackman
    /// window 1.75 periods long.
    fn mean(&self, t: i64) -> f64 {
        let half = 0.5 * MEAN_PERIODS * self.period(t as f64);
        // The window's cosine by recurrence: this is asked at every sample.
        let (c1, s1) = (detmath::cos(PI / half), detmath::sin(PI / half));
        let (mut c, mut s) = (c1, s1);
        let (mut sum, mut weight) = (self.sample(t), 1.0);
        for i in 1..=half as i64 {
            let w = 0.42 + 0.5 * c + 0.08 * (2.0 * c * c - 1.0);
            sum += w * (self.sample(t - i) + self.sample(t + i));
            weight += 2.0 * w;
            (c, s) = (c * c1 - s * s1, c * s1 + s * c1);
        }
        sum / weight
    }

    /// **Where the closures are, roughly**: each cycle's minimum, moved by
    /// how far after it the residual's peak usually comes hereabouts.
    fn landmarks(&self, cycles: &[Cycle]) -> Vec<f64> {
        let r = &self.residual;
        let after: Vec<Option<f64>> = cycles
            .iter()
            .map(|c| {
                let p = self.period(c.at);
                let from = c.at - self.base as f64;
                let lo = (from - 0.1 * p).max(1.0) as usize;
                let hi = ((from + 0.4 * p).max(0.0) as usize).min(r.len().saturating_sub(2));
                if c.guessed || hi <= lo {
                    return None;
                }
                let k = (lo..=hi).max_by(|a, b| r[*a].total_cmp(&r[*b]))?;
                let k = k as f64 + top(f64::from(r[k - 1]), f64::from(r[k]), f64::from(r[k + 1]));
                Some((k - from) / p)
            })
            .collect();
        let mut some: Vec<f64> = Vec::new();
        cycles
            .iter()
            .enumerate()
            .map(|(i, c)| {
                some.clear();
                some.extend(after[i.saturating_sub(12)..(i + 13).min(after.len())].iter().flatten());
                some.sort_by(f64::total_cmp);
                c.at + some.get(some.len() / 2).copied().unwrap_or(0.1) * self.period(c.at)
            })
            .collect()
    }

    /// **The distance between two neighbouring periods**, by how the voice
    /// around one matches the voice around the next.
    fn gap(&self, a: f64, b: f64) -> Gap {
        let period = self.period(0.5 * (a + b));
        let (ca, cb) = (a.round() as i64, b.round() as i64);
        let reach = (0.75 * period).ceil() as i64;
        let far = (0.2 * period).ceil().max(2.0) as i64;
        let window: Vec<f64> =
            (-reach..=reach).map(|i| 0.5 + 0.5 * detmath::cos(PI * i as f64 / (reach + 1) as f64)).collect();
        let first: Vec<f64> = (-reach..=reach).zip(&window).map(|(i, w)| self.sample(ca + i) * w).collect();
        let own: f64 = (-reach..=reach).zip(&first).map(|(i, f)| f * self.sample(ca + i)).sum();
        let second: Vec<f64> = (-reach - far - 1..=reach + far + 1).map(|i| self.sample(cb + i)).collect();
        let scores: Vec<f64> = second
            .windows(first.len())
            .map(|y| {
                let (mut cross, mut energy) = (0.0, 0.0);
                for ((f, w), y) in first.iter().zip(&window).zip(y) {
                    cross += f * y;
                    energy += w * y * y;
                }
                if own * energy > 0.0 { cross / (own * energy).sqrt() } else { 0.0 }
            })
            .collect();
        let k = (1..scores.len() - 1).max_by(|p, q| scores[*p].total_cmp(&scores[*q])).unwrap_or(1);
        if scores[k] > 0.0 && scores[k] >= scores[k - 1] && scores[k] >= scores[k + 1] {
            let lag = (k as i64 - far - 1) as f64 + top(scores[k - 1], scores[k], scores[k + 1]);
            Gap { length: (cb - ca) as f64 + lag, alike: scores[k] }
        } else {
            Gap { length: period, alike: 0.0 }
        }
    }
}

/// One period, by its minimum of the mean-based signal, and whether there
/// was none and the pitch placed it.
#[derive(Debug, Clone, Copy)]
struct Cycle {
    at: f64,
    guessed: bool,
}

/// The distance from one mark to the next, and how alike the two periods
/// are, 0 to 1.
#[derive(Debug, Clone, Copy)]
struct Gap {
    length: f64,
    alike: f64,
}

/// Where between samples the top of three points is, from the middle one.
fn top(a: f64, b: f64, c: f64) -> f64 {
    let curve = a - 2.0 * b + c;
    if curve < 0.0 { (0.5 * (a - c) / curve).clamp(-0.5, 0.5) } else { 0.0 }
}

/// **The marks nearest `near` whose spacing is `gaps`**: the least squares
/// of both, the spacing weighed [`LOOSE`] squared times as much where the
/// periods match. A tridiagonal system, solved in one sweep down and one up.
fn settle(near: &[f64], gaps: &[Gap]) -> Vec<f64> {
    let n = near.len();
    let hold: Vec<f64> = gaps.iter().map(|g| LOOSE * g.alike.max(0.1)).map(|h| h * h).collect();
    let mut diag = vec![1.0; n];
    let mut at = near.to_vec();
    for (i, (h, g)) in hold.iter().zip(gaps).enumerate() {
        diag[i] += h;
        diag[i + 1] += h;
        at[i] -= h * g.length;
        at[i + 1] += h * g.length;
    }
    for i in 1..n {
        let f = hold[i - 1] / diag[i - 1];
        diag[i] -= f * hold[i - 1];
        at[i] += f * at[i - 1];
    }
    at[n - 1] /= diag[n - 1];
    for i in (0..n - 1).rev() {
        at[i] = (at[i] + hold[i] * at[i + 1]) / diag[i];
    }
    at
}

/// **`count` working samples from `first` on**: the low-passed source at
/// every `step`-th frame, by a windowed sinc centred on the frame it answers
/// for, so nothing is delayed.
fn decimate(read: &dyn Fn(i64) -> f32, step: usize, first: i64, count: usize) -> Vec<f32> {
    let from = first * step as i64;
    if step <= 1 {
        return (0..count as i64).map(|i| read(from + i)).collect();
    }
    let reach = 10 * step;
    // The corner sits at 0.9 of the new Nyquist.
    let cut = 0.9 / step as f64;
    let half: Vec<f64> = (0..=reach)
        .map(|i| {
            let a = PI * cut * i as f64;
            let sinc = if i == 0 { 1.0 } else { detmath::sin(a) / a };
            sinc * (0.5 + 0.5 * detmath::cos(PI * i as f64 / (reach + 1) as f64))
        })
        .collect();
    let sum = half[0] + 2.0 * half[1..].iter().sum::<f64>();
    // The taps laid out both ways round their middle.
    let taps: Vec<f32> = (0..=2 * reach).map(|i| (half[i.abs_diff(reach)] / sum) as f32).collect();
    let source: Vec<f32> = (0..(count * step + 2 * reach) as i64).map(|i| read(from - reach as i64 + i)).collect();
    source
        .windows(taps.len())
        .step_by(step)
        .take(count)
        .map(|w| w.iter().zip(&taps).map(|(w, t)| w * t).sum())
        .collect()
}

/// **The linear-prediction residual**: what is left of the voice when its
/// own recent past has predicted it, which is mostly the closures. Frames of
/// 25 ms every 10, faded from one frame's predictor into the next's.
fn residual(x: &[f32], rate: f64) -> Vec<f32> {
    let hop = (0.010 * rate).round().max(1.0) as usize;
    let half = (0.0125 * rate).round().max(1.0) as usize;
    let order = (rate / 1000.0).round() as usize + 2;
    let window: Vec<f64> =
        (0..2 * half).map(|i| 0.5 - 0.5 * detmath::cos(TAU * (i as f64 + 0.5) / (2 * half) as f64)).collect();
    let mut out = vec![0.0f32; x.len()];
    let mut frame = vec![0.0f64; 2 * half];
    let mut lags = vec![0.0f64; order + 1];
    for centre in (0..x.len() + hop).step_by(hop) {
        for (i, (f, w)) in frame.iter_mut().zip(&window).enumerate() {
            *f = (centre + i).checked_sub(half).and_then(|k| x.get(k)).map_or(0.0, |v| f64::from(*v)) * w;
        }
        for (l, r) in lags.iter_mut().enumerate() {
            *r = frame.get(l..).unwrap_or_default().iter().zip(&frame).map(|(a, b)| a * b).sum();
        }
        if lags[0] <= 0.0 {
            continue;
        }
        // A little white noise, 90 dB down, keeps the predictor honest on a
        // voice whose top was filtered away.
        lags[0] *= 1.0 + 1e-9;
        let a = predictor(&lags);
        for k in centre.saturating_sub(hop)..(centre + hop).min(x.len()) {
            let fade = 1.0 - k.abs_diff(centre) as f64 / hop as f64;
            let guess: f64 = a.iter().zip(1..=k).map(|(a, i)| a * f64::from(x[k - i])).sum();
            out[k] += (fade * (f64::from(x[k]) - guess)) as f32;
        }
    }
    out
}

/// The predictor of a signal with these autocorrelations (Levinson and
/// Durbin): `x[n]` is near the sum of `a[i] * x[n - 1 - i]`.
fn predictor(lags: &[f64]) -> Vec<f64> {
    let order = lags.len() - 1;
    let mut a = vec![0.0; order];
    let mut before = vec![0.0; order];
    let mut error = lags[0];
    for i in 0..order {
        let k = (lags[i + 1] - (0..i).map(|j| a[j] * lags[i - j]).sum::<f64>()) / error;
        before[..i].copy_from_slice(&a[..i]);
        for j in 0..i {
            a[j] = before[j] - k * before[i - 1 - j];
        }
        a[i] = k;
        error *= 1.0 - k * k;
        if error <= 0.0 {
            break;
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Landmarks that wobble by a twentieth of a period, over a spacing that
    /// is exact: the marks keep the spacing to a two-hundredth and stay
    /// where the landmarks are.
    #[test]
    fn the_marks_take_their_place_from_one_and_their_spacing_from_the_other() {
        let n = 60;
        let near: Vec<f64> = (0..n).map(|i| 100.0 * f64::from(i) + if i % 3 == 0 { 5.0 } else { -2.5 }).collect();
        let gaps = vec![Gap { length: 100.0, alike: 0.95 }; n as usize - 1];
        let at = settle(&near, &gaps);
        for (i, t) in at.iter().enumerate() {
            assert!((t - 100.0 * i as f64).abs() < 1.5, "mark {i} is at {t}");
        }
        for (i, p) in at.windows(2).enumerate() {
            assert!((p[1] - p[0] - 100.0).abs() < 0.5, "gap {i} is {}", p[1] - p[0]);
        }
    }

    /// **A cycle that is lost is found again.** Take 0.42 of a period out of
    /// the middle of a held note, which is what the waveform does to the walk
    /// where a sung vowel turns quickly: fifteen periods later the marks are
    /// back on the same place of the pulse. Without the wider look after a
    /// guess the walk guesses through the rest of the note, 0.4 of a period
    /// off (on one real take, for 1.1 s, and the phrase fell to the vocoder).
    #[test]
    fn the_walk_finds_its_place_again_after_a_slip() {
        let spec = crate::synth::VoiceSpec::new(48_000).note(crate::synth::SynthNote::new(6000.0, 1.0));
        let (x, t) = crate::synth::sing(&spec);
        let period = 48_000.0 / crate::hz_of_cents(6000.0);
        let half = t.epochs.len() / 2;
        let (cut, out) = ((t.epochs[half] + 0.5 * period) as usize, (0.42 * period) as usize);
        let mut slipped = [&x[..cut], &x[cut + out..]].concat();
        slipped.resize(x.len(), 0.0);
        let m = find(&slipped, 48_000, &t.to_analysis(48_000));
        let from = |p: f64| m.at.iter().map(|t| t - p).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap();
        let before = t.epochs[half - 40..half - 20].iter().map(|p| from(*p)).sum::<f64>() / 20.0;
        for p in &t.epochs[half + 15..half + 60] {
            let by = (from(p - out as f64) - before).abs();
            assert!(by < 0.05 * period, "the mark near {p:.0} is {:.2} of a period off its place", by / period);
        }
    }

    /// The predictor of a two-pole ring is its two coefficients.
    #[test]
    fn the_predictor_finds_a_resonance() {
        let (r, w) = (0.95f64, 0.6f64);
        let (a1, a2) = (2.0 * r * w.cos(), -r * r);
        let mut x = vec![0.0f64; 4000];
        for i in 0..x.len() {
            let drive = if i == 0 { 1.0 } else { 0.0 };
            x[i] = drive + if i > 0 { a1 * x[i - 1] } else { 0.0 } + if i > 1 { a2 * x[i - 2] } else { 0.0 };
        }
        let lags: Vec<f64> = (0..5).map(|l| x[l..].iter().zip(&x).map(|(a, b)| a * b).sum()).collect();
        let a = predictor(&lags);
        for (got, want) in a.iter().zip([a1, a2, 0.0, 0.0]) {
            assert!((got - want).abs() < 1e-6, "{a:?}");
        }
    }
}
