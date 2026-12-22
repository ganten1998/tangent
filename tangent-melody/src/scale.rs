//! **Where a note should be: the nearest semitone, or the nearest degree.**
//!
//! The default target is the nearest chromatic semitone at A4 = 440 Hz (the
//! owner's ruling). A track may choose a key and mode, auto-suggested from
//! the detected notes; then the centering macro and note drags snap to the
//! scale's degrees instead. A key of [`Mode::Chromatic`] is the default with
//! a name on it, and answers exactly what no key answers.
//!
//! Ownership: the model lane. The editor draws in-key rows from the tables
//! below ([`Mode::steps`], [`Mode::word`]) and the document spells modes with
//! them, so what they say may not change.

/// **A scale's shape**, as semitones above the tonic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    /// Every semitone: the same targets as no key at all.
    #[default]
    Chromatic,
    Major,
    NaturalMinor,
    HarmonicMinor,
    /// The ascending (jazz) melodic minor, one set of degrees both ways.
    MelodicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    MajorPentatonic,
    MinorPentatonic,
    /// The six-note blues scale: minor pentatonic plus the flat fifth.
    Blues,
}

impl Mode {
    /// Every mode, in the order a menu offers them.
    pub const ALL: [Mode; 13] = [
        Mode::Chromatic,
        Mode::Major,
        Mode::NaturalMinor,
        Mode::HarmonicMinor,
        Mode::MelodicMinor,
        Mode::Dorian,
        Mode::Phrygian,
        Mode::Lydian,
        Mode::Mixolydian,
        Mode::Locrian,
        Mode::MajorPentatonic,
        Mode::MinorPentatonic,
        Mode::Blues,
    ];

    /// **The degrees, in semitones above the tonic**, ascending from 0.
    #[must_use]
    pub fn steps(self) -> &'static [u8] {
        match self {
            Mode::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Mode::Major => &[0, 2, 4, 5, 7, 9, 11],
            Mode::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
            Mode::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Mode::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Mode::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Mode::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Mode::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Mode::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Mode::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Mode::MajorPentatonic => &[0, 2, 4, 7, 9],
            Mode::MinorPentatonic => &[0, 3, 5, 7, 10],
            Mode::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    /// **How the document spells it**: lowercase, append-only.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Mode::Chromatic => "chromatic",
            Mode::Major => "major",
            Mode::NaturalMinor => "minor",
            Mode::HarmonicMinor => "harmonic-minor",
            Mode::MelodicMinor => "melodic-minor",
            Mode::Dorian => "dorian",
            Mode::Phrygian => "phrygian",
            Mode::Lydian => "lydian",
            Mode::Mixolydian => "mixolydian",
            Mode::Locrian => "locrian",
            Mode::MajorPentatonic => "major-pentatonic",
            Mode::MinorPentatonic => "minor-pentatonic",
            Mode::Blues => "blues",
        }
    }

    /// The mode a document word names, if any.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.word() == word)
    }
}

/// **A key**: a tonic pitch class (0 = C, 11 = B) and a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct KeyScale {
    pub tonic: u8,
    pub mode: Mode,
}

impl KeyScale {
    /// **Whether pitch class `pc` (0 = C) is a degree of this key.** The
    /// editor shades the pitch column's in-key rows with it.
    #[must_use]
    pub fn has(&self, pc: u8) -> bool {
        let rel = (pc % 12 + 12 - self.tonic % 12) % 12;
        self.mode.steps().contains(&rel)
    }
}

/// **The target for a note centred at `centre_c`** (cents of MIDI): the
/// nearest equal-tempered semitone at A4 = 440 Hz when `key` is `None` or
/// chromatic, otherwise the nearest degree of the key. Always a whole
/// multiple of 100. A centre exactly halfway between two targets goes to
/// the upper one (a fixed rule, so a note cannot flicker between two).
#[must_use]
pub fn target_c(centre_c: f32, key: Option<&KeyScale>) -> f32 {
    if !centre_c.is_finite() {
        return centre_c;
    }
    let c = f64::from(centre_c);
    let nearest = ((c + 50.0) / 100.0).floor();
    let Some(key) = key.filter(|k| k.mode != Mode::Chromatic) else {
        return (nearest * 100.0) as f32;
    };
    // No mode leaves a gap wider than three semitones, so the nearest degree
    // is within two of the nearest semitone. Upward, so that of two degrees as
    // near as each other the later, higher one is kept.
    let mut best = (f64::INFINITY, nearest);
    for step in -2..=2 {
        let semitone = nearest + f64::from(step);
        let away = (semitone * 100.0 - c).abs();
        if key.has(semitone.rem_euclid(12.0) as u8) && away <= best.0 {
            best = (away, semitone);
        }
    }
    (best.1 * 100.0) as f32
}

/// **Which keys these notes are in**, best first, with a score in `0..=1`
/// (higher is likelier). `notes` are `(centre_c, duration_s, weight)` in the
/// order they were sung; the weight is the caller's (confidence, level). Every
/// key of every mode but [`Mode::Chromatic`] is in the answer, so the caller
/// takes as many as it shows; empty only for an empty input.
///
/// The method is the key-profile one (Krumhansl and Schmuckler): how much time
/// the melody spends on each pitch class, correlated with how strongly each
/// key holds that class. A mode that shares all its notes with another differs
/// from it only in which of them is home, so what says home in a melody counts
/// beside the correlation: the last note, the longest one, and that far more
/// songs are in major or minor than in the other modes.
///
/// Everything is counted from the tonic of the key being asked about, so a
/// melody sung a semitone higher gives the same scores, to the bit, a semitone
/// higher.
#[must_use]
pub fn suggest(notes: &[(f32, f32, f32)]) -> Vec<(KeyScale, f32)> {
    if notes.is_empty() {
        return Vec::new();
    }
    let mut time = [0.0f64; 12];
    let mut longest = (0.0f64, None);
    let mut last = None;
    for &(centre_c, dur_s, weight) in notes {
        let heard = f64::from(dur_s) * f64::from(weight);
        if !(centre_c.is_finite() && heard.is_finite() && heard > 0.0) {
            continue;
        }
        let pc = (target_c(centre_c, None) / 100.0).rem_euclid(12.0) as usize % 12;
        time[pc] += heard;
        if heard > longest.0 {
            longest = (heard, Some(pc));
        }
        last = Some(pc);
    }
    let mut out: Vec<(KeyScale, f32)> = Vec::with_capacity((Mode::ALL.len() - 1) * 12);
    for mode in Mode::ALL.into_iter().filter(|m| *m != Mode::Chromatic) {
        let hold = profile(mode);
        let common = if matches!(mode, Mode::Major | Mode::NaturalMinor) { 1.0 } else { 0.0 };
        // From the last note's class up, so that keys that score the same come
        // in an order that moves with the melody too.
        for up in 0..12 {
            let tonic = (last.unwrap_or(0) + up) % 12;
            let from_tonic: [f64; 12] = std::array::from_fn(|i| time[(tonic + i) % 12]);
            let fit = 0.5 + 0.5 * correlation(&from_tonic, &hold);
            let is = |pc: Option<usize>| if pc == Some(tonic) { 1.0 } else { 0.0 };
            let score = 0.75 * fit + 0.12 * is(last) + 0.05 * is(longest.1) + 0.08 * common;
            out.push((KeyScale { tonic: tonic as u8, mode }, score as f32));
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// **How strongly a key holds each pitch class**, counted from its tonic: the
/// shape listeners gave in the probe-tone studies (Krumhansl and Kessler
/// 1982), as one rule for every mode. The tonic most, then the fifth, then the
/// third, then the other degrees, and what is outside the scale not at all.
fn profile(mode: Mode) -> [f64; 12] {
    let mut hold = [0.0; 12];
    for &s in mode.steps() {
        hold[usize::from(s)] = match s {
            0 => 4.0,
            7 => 3.0,
            3 | 4 => 2.2,
            _ => 1.2,
        };
    }
    hold
}

/// Pearson's correlation, and 0 where either side is flat.
fn correlation(x: &[f64; 12], y: &[f64; 12]) -> f64 {
    let mean = |v: &[f64; 12]| v.iter().sum::<f64>() / 12.0;
    let (mx, my) = (mean(x), mean(y));
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        let (a, b) = (a - mx, b - my);
        xy += a * b;
        xx += a * a;
        yy += b * b;
    }
    if xx > 0.0 && yy > 0.0 { (xy / (xx * yy).sqrt()).clamp(-1.0, 1.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_starts_on_its_tonic_and_climbs_inside_an_octave() {
        for m in Mode::ALL {
            let s = m.steps();
            assert_eq!(s[0], 0, "{m:?}");
            assert!(s.windows(2).all(|w| w[0] < w[1]) && s[s.len() - 1] < 12, "{m:?}");
            assert_eq!(Mode::from_word(m.word()), Some(m));
        }
    }

    #[test]
    fn a_key_knows_its_degrees() {
        let a_minor = KeyScale { tonic: 9, mode: Mode::NaturalMinor };
        let in_key: Vec<u8> = (0..12).filter(|pc| a_minor.has(*pc)).collect();
        assert_eq!(in_key, vec![0, 2, 4, 5, 7, 9, 11], "A minor is the white keys");
        assert!(KeyScale::default().has(1), "chromatic has everything");
    }
}
