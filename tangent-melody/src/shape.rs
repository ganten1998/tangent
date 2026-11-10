//! **What a note is: a centre, a vibrato, and a slow drift.**
//!
//! Per note, per hop, the curve is modelled as `f(t) = c + D(t) + v(t)`
//! (DESIGN-INPUTS 3.2): `c` the centre the ear hears the note at, `v` the
//! vibrato and fine fluctuation, `D` the slow drift that remains. The macros
//! act on exactly these parts: centering moves `c` to the target, correction
//! scales `D` toward zero, and vibrato is kept (D5) unless a track asks for
//! it flattened. That only works if `v` is taken out BEFORE `D` is smoothed:
//! a 3 Hz low-pass passes 8 to 24 % of a 4 to 5.5 Hz vibrato, so "correction
//! keeps vibrato" would fail by construction. Hence a per-note vibrato fit
//! ([`VibFit`], rate 4 to 7 Hz, after Saitou et al.) subtracted first.
//!
//! **The centre** is the voicing-times-level weighted mean of the slow curve
//! over the note's stable core, attack and release excluded, with a weighted
//! median for a core too short to average (Shonle and Horan 1980;
//! d'Alessandro and Castellengo 1994). The slow curve is the curve with the
//! note's fitted vibrato taken out, so a level that swings with the vibrato
//! (a formant the harmonics move through) cannot pull the centre toward the
//! louder phase; on a note with no vibrato it is the curve itself.
//!
//! Ownership: the model lane.

use std::ops::Range as Span;

use crate::analysis::Analysis;
use crate::detmath;

/// The attack a centre ignores, seconds (DESIGN-INPUTS 3.2's 40 ms).
pub const ATTACK_S: f64 = 0.040;
/// The release a centre ignores, seconds (30 ms).
pub const RELEASE_S: f64 = 0.030;
/// The shortest core worth averaging, seconds; shorter notes take the
/// weighted median of the whole note instead.
pub const MIN_CORE_S: f64 = 0.060;

/// **A note's vibrato**, fitted as one sinusoid: `extent_c * sin(TAU *
/// rate_hz * t + phase)`, `t` in seconds from the note's first hop (index 0
/// of [`Analysis::hops_in`] over the note).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VibFit {
    /// Cycles per second; a valid fit is in 4 to 7 Hz.
    pub rate_hz: f32,
    /// Peak deviation in cents (a "plus or minus 60 cent" vibrato is 60).
    pub extent_c: f32,
    /// Radians at `t = 0`.
    pub phase: f32,
    /// Whether the note has a vibrato worth the name; when false the other
    /// fields mean nothing and [`VibFit::at`] answers 0.
    pub valid: bool,
}

impl VibFit {
    /// **The fitted vibrato at `t_s`** seconds from the note's first hop:
    /// the one place the phase convention is written. Real now.
    #[must_use]
    pub fn at(&self, t_s: f32) -> f32 {
        if !self.valid {
            return 0.0;
        }
        self.extent_c * (std::f32::consts::TAU * self.rate_hz * t_s + self.phase).sin()
    }
}

/// **A note taken apart.**
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NoteShape {
    /// The centre, cents of MIDI.
    pub centre_c: f32,
    /// The vibrato.
    pub vib: VibFit,
    /// The slow drift `D` per hop over the note, cents relative to the
    /// centre, indexed from [`Analysis::hops_in`]`(start, end).start`.
    /// Unvoiced hops inside the note are interpolated, so the curve a
    /// correction scales has no holes.
    pub drift: Vec<f32>,
}

/// The vibrato rates a fit searches, hertz (Saitou et al.'s 4 to 7 Hz).
pub const VIB_MIN_HZ: f64 = 4.0;
pub const VIB_MAX_HZ: f64 = 7.0;
/// A vibrato must span this many cycles of the note's core to be fitted.
pub const VIB_MIN_CYCLES: f64 = 1.5;
/// ... explain this share of what the centre and a straight drift leave ...
pub const VIB_MIN_SHARE: f64 = 0.5;
/// ... and swing at least this far, cents, to be a vibrato worth the name.
pub const VIB_MIN_EXTENT_C: f64 = 10.0;
/// The drift's low-pass, hertz: a 4th-order Butterworth run forward and
/// back, which passes about 0.4 % of a 4 Hz vibrato the fit left behind.
pub const DRIFT_HZ: f64 = 2.0;
/// The coarse grid of the rate search, hertz, refined around its best.
const VIB_GRID_HZ: f64 = 0.02;

/// **Take the note in `[start, end)` apart** (source frames).
///
/// The centre first ([`centre`]); then one sinusoid fitted at 4 to 7 Hz to
/// the note's core, jointly with a straight line so a drift does not bias
/// it, by least squares over a grid of rates refined around the best; then,
/// if the vibrato is real, the centre again with the vibrato taken out (on
/// a steady note it is [`centre`] itself); and the drift is what is left of
/// the curve once the centre and the vibrato are taken out, unvoiced hops
/// bridged, low-passed at [`DRIFT_HZ`] forward and back.
#[must_use]
pub fn decompose(analysis: &Analysis, start: u64, end: u64) -> NoteShape {
    let hops = analysis.hops_in(start, end);
    let (centre_c, vib) = centre_and_vibrato(&analysis.f0_cents, &analysis.voiced, &analysis.energy_db, hops.clone(), analysis.hop_s);
    if hops.is_empty() || !centre_c.is_finite() {
        return NoteShape { centre_c, vib: VibFit::default(), drift: vec![0.0; hops.len()] };
    }
    let hop_s = analysis.hop_s;
    let t_of = |h: usize| ((h - hops.start) as f64 * hop_s) as f32;
    // What is left, per hop, with the holes bridged by straight lines (and
    // held flat past the first and last voiced hops).
    let rest: Vec<Option<f64>> = hops
        .clone()
        .map(|h| {
            let f = analysis.f0_cents[h];
            f.is_finite().then(|| f64::from(f) - f64::from(vib.at(t_of(h))) - f64::from(centre_c))
        })
        .collect();
    let filled = bridge(&rest);
    let drift = zero_phase_lowpass(&filled, DRIFT_HZ, 1.0 / hop_s).into_iter().map(|d| d as f32).collect();
    NoteShape { centre_c, vib, drift }
}

/// **The centre and the vibrato of the note over `hops`**: the plain centre,
/// a vibrato fitted around it, and, when the vibrato is real, the centre of
/// the curve with the vibrato taken out.
fn centre_and_vibrato(f0: &[f32], voiced: &[u8], energy: &[i8], hops: Span<usize>, hop_s: f64) -> (f32, VibFit) {
    let plain = centre_core(f0, voiced, energy, hops.clone(), hop_s, &|_, f| f);
    if !plain.is_finite() {
        return (plain, VibFit::default());
    }
    let vib = fit_vibrato(f0, hops.clone(), hop_s, plain);
    if !vib.valid {
        return (plain, vib);
    }
    let first = hops.start;
    let slow = centre_core(f0, voiced, energy, hops, hop_s, &|h, f| f - vib.at(((h - first) as f64 * hop_s) as f32));
    (if slow.is_finite() { slow } else { plain }, vib)
}

/// The core of the note in `hops`: attack and release left out, as in
/// [`centre`].
fn core_of(hops: &Span<usize>, hop_s: f64) -> Span<usize> {
    let per_hop = |s: f64| (s / hop_s).round() as usize;
    let (attack, release) = (per_hop(ATTACK_S), per_hop(RELEASE_S));
    if hops.len() > attack + release {
        hops.start + attack..hops.end - release
    } else {
        hops.clone()
    }
}

/// **One sinusoid at 4 to 7 Hz, fitted to the core with a straight line.**
fn fit_vibrato(f0: &[f32], hops: Span<usize>, hop_s: f64, centre_c: f32) -> VibFit {
    let core = core_of(&hops, hop_s);
    // Points as (hops from the note's first hop, cents about the centre).
    let pts: Vec<(usize, f64)> = core
        .clone()
        .filter_map(|h| {
            let f = *f0.get(h)?;
            f.is_finite().then(|| (h - hops.start, f64::from(f) - f64::from(centre_c)))
        })
        .collect();
    if pts.len() < 8 {
        return VibFit::default();
    }
    let span_s = core.len() as f64 * hop_s;
    let k_mid = pts.iter().map(|p| p.0 as f64).sum::<f64>() / pts.len() as f64;
    let reach = pts[pts.len() - 1].0 + 1;
    // The line alone, for the share the sinusoid explains.
    let line_rss = least_squares(&pts, k_mid, hop_s, None, reach).map_or(f64::INFINITY, |f| f.rss);
    if !(line_rss > 1e-6 * pts.len() as f64) {
        return VibFit::default();
    }
    let rss_at = |hz: f64| least_squares(&pts, k_mid, hop_s, Some(hz), reach).map_or(f64::INFINITY, |f| f.rss);
    let steps = ((VIB_MAX_HZ - VIB_MIN_HZ) / VIB_GRID_HZ).round() as usize;
    let mut best_hz = VIB_MIN_HZ;
    let mut best = f64::INFINITY;
    for i in 0..=steps {
        let hz = VIB_MIN_HZ + i as f64 * VIB_GRID_HZ;
        let r = rss_at(hz);
        if r < best {
            best = r;
            best_hz = hz;
        }
    }
    // Golden-section refinement within a grid step either side.
    let (mut a, mut b) = ((best_hz - VIB_GRID_HZ).max(VIB_MIN_HZ), (best_hz + VIB_GRID_HZ).min(VIB_MAX_HZ));
    let g = 0.5 * (5f64.sqrt() - 1.0);
    let (mut x1, mut x2) = (b - g * (b - a), a + g * (b - a));
    let (mut f1, mut f2) = (rss_at(x1), rss_at(x2));
    for _ in 0..24 {
        if f1 < f2 {
            b = x2;
            x2 = x1;
            f2 = f1;
            x1 = b - g * (b - a);
            f1 = rss_at(x1);
        } else {
            a = x1;
            x1 = x2;
            f1 = f2;
            x2 = a + g * (b - a);
            f2 = rss_at(x2);
        }
    }
    let hz = 0.5 * (a + b);
    let Some(fit) = least_squares(&pts, k_mid, hop_s, Some(hz), reach) else {
        return VibFit::default();
    };
    let (s, c) = (fit.coef[2], fit.coef[3]);
    let extent = (s * s + c * c).sqrt();
    let share = 1.0 - fit.rss / line_rss;
    let valid = span_s * hz >= VIB_MIN_CYCLES && share >= VIB_MIN_SHARE && extent >= VIB_MIN_EXTENT_C;
    // s sin(wt) + c cos(wt) = extent sin(wt + phase).
    VibFit { rate_hz: hz as f32, extent_c: extent as f32, phase: detmath::atan2(c, s) as f32, valid }
}

struct Fit {
    /// `[offset, slope, sin, cos]`.
    coef: [f64; 4],
    rss: f64,
}

/// Least squares of `y` on `[1, k - k_mid]`, plus `[sin, cos](w k hop_s)`
/// at `hz` when given, by the normal equations (well conditioned here: the
/// columns are near orthogonal over a cycle and a half or more). The sines
/// of hop `k` come from rotating by one hop's angle `reach` times, exact to
/// well under a part in a billion over a note and much cheaper than a sine
/// per point per rate tried.
fn least_squares(pts: &[(usize, f64)], k_mid: f64, hop_s: f64, hz: Option<f64>, reach: usize) -> Option<Fit> {
    let n = if hz.is_some() { 4 } else { 2 };
    let mut trig = vec![(0.0f64, 1.0f64); if hz.is_some() { reach } else { 0 }];
    if let Some(f) = hz {
        let step = std::f64::consts::TAU * f * hop_s;
        let (ds, dc) = (detmath::sin(step), detmath::cos(step));
        let (mut sn, mut cs) = (0.0f64, 1.0f64);
        for t in trig.iter_mut() {
            *t = (sn, cs);
            (sn, cs) = (sn * dc + cs * ds, cs * dc - sn * ds);
        }
    }
    let row = |k: usize| -> [f64; 4] {
        match trig.get(k) {
            Some(&(sn, cs)) => [1.0, k as f64 - k_mid, sn, cs],
            None => [1.0, k as f64 - k_mid, 0.0, 0.0],
        }
    };
    let mut ata = [[0.0f64; 4]; 4];
    let mut aty = [0.0f64; 4];
    for &(k, y) in pts {
        let r = row(k);
        for i in 0..n {
            aty[i] += r[i] * y;
            for j in 0..n {
                ata[i][j] += r[i] * r[j];
            }
        }
    }
    let coef = solve(ata, aty, n)?;
    let mut rss = 0.0;
    for &(k, y) in pts {
        let r = row(k);
        let mut e = y;
        for i in 0..n {
            e -= coef[i] * r[i];
        }
        rss += e * e;
    }
    Some(Fit { coef, rss })
}

/// Gaussian elimination with partial pivoting on the leading `n` x `n`.
fn solve(mut a: [[f64; 4]; 4], mut b: [f64; 4], n: usize) -> Option<[f64; 4]> {
    for col in 0..n {
        let mut piv = col;
        for r in col + 1..n {
            if a[r][col].abs() > a[piv][col].abs() {
                piv = r;
            }
        }
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..n {
            let k = a[r][col] / a[col][col];
            for c in col..n {
                a[r][c] -= k * a[col][c];
            }
            b[r] -= k * b[col];
        }
    }
    let mut x = [0.0f64; 4];
    for r in (0..n).rev() {
        let mut s = b[r];
        for c in r + 1..n {
            s -= a[r][c] * x[c];
        }
        x[r] = s / a[r][r];
    }
    Some(x)
}

/// Holes bridged by straight lines between their neighbours, held flat
/// before the first value and after the last; all zero when there is none.
fn bridge(xs: &[Option<f64>]) -> Vec<f64> {
    let known: Vec<usize> = (0..xs.len()).filter(|&i| xs[i].is_some()).collect();
    let (Some(&first), Some(&last)) = (known.first(), known.last()) else {
        return vec![0.0; xs.len()];
    };
    let at = |i: usize| xs[i].unwrap_or(0.0);
    let mut out = vec![0.0; xs.len()];
    for (i, o) in out.iter_mut().enumerate() {
        *o = if i <= first {
            at(first)
        } else if i >= last {
            at(last)
        } else if let Some(v) = xs[i] {
            v
        } else {
            let k = known.partition_point(|&j| j < i);
            let (a, b) = (known[k - 1], known[k]);
            let u = (i - a) as f64 / (b - a) as f64;
            at(a) + u * (at(b) - at(a))
        };
    }
    out
}

/// **A 4th-order Butterworth low-pass at `hz`, run forward and back** over
/// `x` sampled at `rate`: two biquads (the bilinear transform, prewarped),
/// the signal extended at each end by its point reflection so a straight
/// line passes through untouched, each pass started from the steady state
/// of its first sample.
fn zero_phase_lowpass(x: &[f64], hz: f64, rate: f64) -> Vec<f64> {
    use std::f64::consts::{PI, TAU};
    let n = x.len();
    if n < 2 {
        return x.to_vec();
    }
    let pad = ((3.0 * rate / hz).round() as usize).max(1);
    let mut ext = Vec::with_capacity(n + 2 * pad);
    for k in (1..=pad).rev() {
        ext.push(2.0 * x[0] - x[k.min(n - 1)]);
    }
    ext.extend_from_slice(x);
    for k in 1..=pad {
        ext.push(2.0 * x[n - 1] - x[(n - 1).saturating_sub(k)]);
    }
    let w0 = TAU * hz / rate;
    let (sw, cw) = (detmath::sin(w0), detmath::cos(w0));
    let mut sections = Vec::new();
    for q in [1.0 / (2.0 * detmath::cos(PI / 8.0)), 1.0 / (2.0 * detmath::cos(3.0 * PI / 8.0))] {
        let alpha = sw / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 - cw) / 2.0 / a0;
        sections.push([b0, 2.0 * b0, b0, -2.0 * cw / a0, (1.0 - alpha) / a0]);
    }
    let run = |sig: &mut Vec<f64>| {
        for &[b0, b1, b2, a1, a2] in &sections {
            // Transposed direct form II, in the steady state of sig[0].
            let u = sig[0];
            let mut s2 = (b2 - a2) * u;
            let mut s1 = (b1 - a1) * u + s2;
            for v in sig.iter_mut() {
                let xin = *v;
                let y = b0 * xin + s1;
                s1 = b1 * xin - a1 * y + s2;
                s2 = b2 * xin - a2 * y;
                *v = y;
            }
        }
    };
    run(&mut ext);
    ext.reverse();
    run(&mut ext);
    ext.reverse();
    ext[pad..pad + n].to_vec()
}

/// **The centre of the note in `[start, end)`**, cents of MIDI, or `NaN`
/// when no hop in it is voiced. Real now; the model lane may refine it (end
/// weighting in the median) without changing what it answers on a steady
/// note.
///
/// The weight of a hop is its voicing probability times its linear level,
/// so a quiet breathy tail cannot pull the centre the way the sung body
/// does. The mean is of the slow curve (the module header): on a note whose
/// fitted vibrato is real, the curve less that vibrato, because the level of
/// a sung vowel swings with the vibrato's phase and would otherwise weight
/// one side of it (the answer key's own curve centred 7 cents sharp through
/// a 60 cent vibrato before this). A steady note's answer is unchanged.
#[must_use]
pub fn centre(analysis: &Analysis, start: u64, end: u64) -> f32 {
    let hops = analysis.hops_in(start, end);
    centre_of(&analysis.f0_cents, &analysis.voiced, &analysis.energy_db, hops, analysis.hop_s)
}

/// [`centre`] over the curves themselves, for the analysis, which centres
/// each note as it is found, before there is an [`Analysis`] to ask.
pub(crate) fn centre_of(f0: &[f32], voiced: &[u8], energy: &[i8], hops: Span<usize>, hop_s: f64) -> f32 {
    centre_and_vibrato(f0, voiced, energy, hops, hop_s).0
}

/// The centre of `adjust(h, f0[h])` over `hops`: the weighted mean over the
/// core, or the weighted median of the whole note when the core is too short
/// (or carries no weight).
fn centre_core(f0: &[f32], voiced: &[u8], energy: &[i8], hops: Span<usize>, hop_s: f64, adjust: &dyn Fn(usize, f32) -> f32) -> f32 {
    if hops.is_empty() {
        return f32::NAN;
    }
    let per_hop = |s: f64| (s / hop_s).round() as usize;
    let (attack, release, min_core) = (per_hop(ATTACK_S), per_hop(RELEASE_S), per_hop(MIN_CORE_S));
    let weighed = |h: usize| -> Option<(f32, f32)> {
        let f = *f0.get(h)?;
        if !f.is_finite() {
            return None;
        }
        let p = f32::from(*voiced.get(h).unwrap_or(&255)) / 255.0;
        let w = p * level(*energy.get(h).unwrap_or(&0));
        (w > 0.0).then_some((adjust(h, f), w))
    };
    if hops.len() >= attack + release + min_core {
        let core = hops.start + attack..hops.end - release;
        let (mut sum, mut total) = (0.0f64, 0.0f64);
        for (f, w) in core.filter_map(weighed) {
            sum += f64::from(f) * f64::from(w);
            total += f64::from(w);
        }
        if total > 0.0 {
            return (sum / total) as f32;
        }
    }
    // A core too short to average (or one with no weight in it): the
    // weighted median of the whole note, which one wild hop cannot move.
    let mut pairs: Vec<(f32, f32)> = hops.filter_map(weighed).collect();
    if pairs.is_empty() {
        return f32::NAN;
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = pairs.iter().map(|p| f64::from(p.1)).sum::<f64>() / 2.0;
    let mut run = 0.0f64;
    for (f, w) in &pairs {
        run += f64::from(*w);
        if run >= half {
            return *f;
        }
    }
    pairs[pairs.len() - 1].0
}

/// A hop's level as a linear amplitude, from whole decibels: computed by
/// [`detmath`] rather than the platform's `powf`, so a centre is the same
/// bits on every machine.
fn level(db: i8) -> f32 {
    if db == i8::MIN {
        0.0
    } else {
        detmath::db_to_gain(f64::from(db)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// An analysis whose curve is `curve`, every hop voiced at -12 dB.
    fn with_curve(curve: Vec<f32>) -> Analysis {
        let n = curve.len();
        let mut a = Analysis::empty(48_000, (n as u64) * 240, 0);
        a.voiced = Arc::from(vec![255u8; n]);
        a.energy_db = Arc::from(vec![-12i8; n]);
        a.f0_cents = Arc::from(curve);
        a.done = true;
        a
    }

    #[test]
    fn a_steady_note_is_centred_where_it_is_sung_whatever_its_scoop() {
        // 400 ms at 6000 c, with a 60 ms scoop from 5800 at the front and a
        // fall at the back: both are outside the core.
        let mut curve = vec![6000.0f32; 80];
        for (i, f) in curve.iter_mut().take(8).enumerate() {
            *f = 5800.0 + 25.0 * i as f32;
        }
        for f in curve.iter_mut().skip(75) {
            *f = 5900.0;
        }
        let a = with_curve(curve);
        let c = centre(&a, 0, a.frames);
        assert!((c - 6000.0).abs() < 0.01, "{c}");
    }

    #[test]
    fn a_short_note_takes_the_median_and_one_wild_hop_cannot_move_it() {
        let mut curve = vec![6400.0f32; 10];
        curve[3] = 7600.0;
        curve[4] = f32::NAN;
        let a = with_curve(curve);
        assert_eq!(centre(&a, 0, a.frames), 6400.0);
    }

    #[test]
    fn an_unvoiced_note_has_no_centre() {
        let a = with_curve(vec![f32::NAN; 30]);
        assert!(centre(&a, 0, a.frames).is_nan());
        assert!(centre(&a, 10, 10).is_nan(), "an empty span");
    }

    #[test]
    fn the_vibrato_fit_has_one_phase_convention() {
        let v = VibFit { rate_hz: 5.0, extent_c: 60.0, phase: 0.0, valid: true };
        assert!(v.at(0.0).abs() < 1e-4);
        assert!((v.at(0.05) - 60.0).abs() < 1e-3, "a quarter cycle in");
        assert_eq!(VibFit { valid: false, ..v }.at(0.05), 0.0);
    }
}
