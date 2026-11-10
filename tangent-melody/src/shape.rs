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
//! **The centre** is the voicing-times-level weighted mean of the curve over
//! the note's stable core, attack and release excluded, with a weighted
//! median for a core too short to average (Shonle and Horan 1980;
//! d'Alessandro and Castellengo 1994). [`centre`] is real now, so the
//! analysis has a centre to call before the model lane refines it.
//!
//! Ownership: the model lane.

use crate::analysis::Analysis;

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

/// **Take the note in `[start, end)` apart** (source frames).
#[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
#[must_use]
pub fn decompose(_analysis: &Analysis, _start: u64, _end: u64) -> NoteShape {
    // MERGE-ME(melody/model): centre via `centre`, then fit one sinusoid at
    // 4-7 Hz to (f - c) over the core (valid only if it explains enough of
    // the variance and spans at least ~1.5 cycles), subtract it, and low-pass
    // what remains (e.g. a 4th-order Butterworth at 2 Hz run forward and
    // back, which passes ~0.4 % at 4 Hz) to get `drift`. R3: with q = 1 the
    // residual drift is <= 3 c RMS and vibrato rate/extent survive within
    // 0.2 Hz / 10 % at 4, 5.5 and 7 Hz.
    todo!()
}

/// **The centre of the note in `[start, end)`**, cents of MIDI, or `NaN`
/// when no hop in it is voiced. Real now; the model lane may refine it (end
/// weighting in the median, the slow curve instead of the raw one) without
/// changing what it answers on a steady note.
///
/// The weight of a hop is its voicing probability times its linear level,
/// so a quiet breathy tail cannot pull the centre the way the sung body
/// does.
#[must_use]
pub fn centre(analysis: &Analysis, start: u64, end: u64) -> f32 {
    let hops = analysis.hops_in(start, end);
    if hops.is_empty() {
        return f32::NAN;
    }
    let per_hop = |s: f64| (s / analysis.hop_s).round() as usize;
    let (attack, release, min_core) = (per_hop(ATTACK_S), per_hop(RELEASE_S), per_hop(MIN_CORE_S));
    let weighed = |h: usize| -> Option<(f32, f32)> {
        let f = *analysis.f0_cents.get(h)?;
        if !f.is_finite() {
            return None;
        }
        let p = f32::from(*analysis.voiced.get(h).unwrap_or(&255)) / 255.0;
        let db = *analysis.energy_db.get(h).unwrap_or(&0);
        let level = if db == i8::MIN { 0.0 } else { 10f32.powf(f32::from(db) / 20.0) };
        let w = p * level;
        (w > 0.0).then_some((f, w))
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
