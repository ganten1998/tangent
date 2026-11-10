//! **Where a note should be: the nearest semitone, or the nearest degree.**
//!
//! The default target is the nearest chromatic semitone at A4 = 440 Hz (the
//! owner's ruling). A track may choose a key and mode, auto-suggested from
//! the detected notes; then the centering macro and note drags snap to the
//! scale's degrees instead. A key of [`Mode::Chromatic`] is the default with
//! a name on it, and answers exactly what no key answers.
//!
//! Ownership: the model lane. The tables below ([`Mode::steps`],
//! [`Mode::word`]) are real now: the editor draws in-key rows from them and
//! the document spells modes with them, so their meaning is the contract's.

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
    /// Real now.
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

    /// **How the document spells it**: lowercase, append-only. Real now.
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

    /// The mode a document word names, if any. Real now.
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
    /// **Whether pitch class `pc` (0 = C) is a degree of this key.** Real
    /// now: the editor shades the pitch column's in-key rows with it.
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
#[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
#[must_use]
pub fn target_c(_centre_c: f32, _key: Option<&KeyScale>) -> f32 {
    // MERGE-ME(melody/model): round to the nearest semitone (ties up); with a
    // non-chromatic key, search the degrees in the octaves around it for the
    // nearest (ties up). NaN in, NaN out.
    todo!()
}

/// **Which keys these notes are in**, best first, with a score in `0..=1`
/// (higher is likelier). `notes` are `(centre_c, duration_s, weight)`; the
/// weight is the caller's (confidence, level). Always returns at least one
/// key for a non-empty input, never [`Mode::Chromatic`].
#[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
#[must_use]
pub fn suggest(_notes: &[(f32, f32, f32)]) -> Vec<(KeyScale, f32)> {
    // MERGE-ME(melody/model): a duration x weight pitch-class histogram,
    // correlated against key profiles for the modes in `Mode::ALL` (minus
    // Chromatic) at all 12 tonics (Krumhansl-Schmuckler style; final-note
    // and longest-note bias allowed), scores normalised to 0..=1, sorted.
    // Empty in, empty out.
    todo!()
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
