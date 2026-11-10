//! **What the user did: per-clip note edits and per-track macros.**
//!
//! Two homes in the document (D1), both riding code that already reads,
//! writes, hashes and undoes them, so no edit to `arrangement.rs`:
//!
//! - per clip, `ArrClip.extra["melody"]`: a [`ClipEdits`], absent while the
//!   clip is unedited;
//! - per document, `Arrangement.extra["melody"]`: a [`MelodyDoc`], one
//!   [`TrackMacros`] per `TrackId` (keyed by its `Display` string, never by
//!   row: rows reorder), written only when non-empty, since a template that
//!   always carried the key would read as edited.
//!
//! **Nothing destructive is stored.** The note rows are a SNAPSHOT of the
//! detection taken at the clip's first edit (so an edit never depends on a
//! later analysis version), the user's moves are offsets and targets beside
//! it, and the macros are three percentages. Everything audible is
//! recomputed from these by [`crate::plan::compose`], so any percentage back
//! at zero and any note returned to its snapshot gives the source bits back.
//!
//! **The JSON is a fixed point.** Undo and the unsaved asterisk compare
//! documents, so for every value `x` that `to_value` produced,
//! `to_value(from_value(x)) == x`, and for every model `m` that `from_value`
//! produced, `from_value(to_value(m)) == Some(m)`. Integers wherever the
//! design says integers (frames, milli-cents, cents, flags): they keep the
//! per-frame fingerprint walk cheap and cannot round.
//!
//! Ownership: the model lane. The types and signatures are the contract's;
//! the bodies marked "real now" are trivial and may be kept as they are.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::analysis::{Analysis, Range};
use crate::scale::KeyScale;

/// The version written as `"v"` in a clip's edits. A reader that meets a
/// larger one plays the clip unedited rather than guessing.
pub const EDITS_V: u32 = 1;
/// The version written as `"v"` in the document-level entry.
pub const DOC_V: u32 = 1;

/// [`NoteRow::flags`] bit: **not a note** (D13's Delete). The audio is left
/// alone and every macro skips it; the editor draws it as a ghost.
pub const NOT_A_NOTE: u32 = 1 << 0;
/// [`NoteRow::flags`] bit: **the target is locked** to `centre + shift`,
/// so centering does not re-aim it at a scale degree.
pub const TARGET_LOCKED: u32 = 1 << 1;

/// **Which macro**, for the per-note overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Macro {
    /// Pitch centering: move the note's centre toward its target.
    Center,
    /// Pitch correction: pull the slow drift toward the centre.
    Correct,
    /// Rhythm quantization: move the vowel onset toward the grid.
    Quantize,
}

/// **Per-note macro overrides** (the owner's ruling: a macro may apply to
/// the selected notes alone). `None` follows the track; `Some(p)` is this
/// note's own percentage, `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Overrides {
    pub center: Option<f32>,
    pub correct: Option<f32>,
    pub quantize: Option<f32>,
}

/// **One note of a clip's snapshot**, with the user's edits beside it.
/// Frames are SOURCE frames at [`ClipEdits::rate`].
///
/// JSON: an array of eight integers `[start, vowel, end, centre_mc, shift_c,
/// flags, t_start, t_end]`, and a ninth element, an object with any of
/// `"center"`, `"correct"`, `"quantize"` (numbers in `0..=1`), only when
/// [`Self::ovr`] is `Some`.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteRow {
    /// As detected (or as sliced): see [`crate::analysis::Detected`].
    pub start: u64,
    pub vowel: u64,
    pub end: u64,
    /// The detected centre in MILLI-cents of MIDI (an integer, so the
    /// document never rounds it).
    pub centre_mc: i32,
    /// The manual note shift `m_n`, cents (Up/Down write whole semitones,
    /// Alt a fine step, Cmd+Alt an octave).
    pub shift_c: i32,
    /// [`NOT_A_NOTE`], [`TARGET_LOCKED`]; unknown bits are kept.
    pub flags: u32,
    /// The user's start and end targets (lengthen, shorten, move), in the
    /// same source frames; equal to `start`/`end` while untouched. The
    /// Melody time anchors are derived from these and never stored.
    pub t_start: u64,
    pub t_end: u64,
    /// Per-note macro overrides, `None` when the note follows its track.
    pub ovr: Option<Overrides>,
}

/// **A clip's edits**: `ArrClip.extra["melody"]`.
///
/// JSON: `{"v": 1, "rate": 48000, "algo": 1, "notes": [row, ...], "baked":
/// false}` (rows as [`NoteRow`] says).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipEdits {
    /// [`EDITS_V`].
    pub v: u32,
    /// The rate the frames count at (the host rescales on read when the
    /// decode's rate differs, the `warp_rate` rule).
    pub rate: u32,
    /// The [`crate::ALGO`] the snapshot was taken with.
    pub algo: u32,
    /// The snapshot, sorted by `start`, not overlapping.
    pub notes: Vec<NoteRow>,
    /// Set on a glue or freeze OUTPUT (D14): the audio already carries the
    /// edit, so the track's macros must not apply a second time.
    pub baked: bool,
}

impl ClipEdits {
    /// **The snapshot at a clip's first edit**: one row per detected note,
    /// in the analysis's order and count (so an index chosen on the
    /// unedited detection names the same note afterwards), untouched.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn snapshot_from(_analysis: &Analysis) -> Self {
        // MERGE-ME(melody/model): v EDITS_V, rate and algo from the analysis
        // and crate::ALGO, a row per Detected with centre_mc = round(centre_c
        // * 1000), shift 0, flags 0, t_start/t_end = start/end, ovr None.
        todo!()
    }

    /// **Slice note `i` at source frame `at`**: one row becomes two, each
    /// half's centre re-estimated from the curve ([`crate::shape::centre`]),
    /// each keeping the shift, flags and overrides. No-op (`false`) for a
    /// cut within 0.05 s of either end (the `ME_MIN_DUR_S` rule).
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn slice(&mut self, _analysis: &Analysis, _i: usize, _at: u64) -> bool {
        // MERGE-ME(melody/model): split row i at `at` (the right half's
        // vowel = at unless the left's vowel is past it), re-centre both
        // halves, t_start/t_end split at the same point (mapped through the
        // row's time edit), return whether anything changed.
        todo!()
    }

    /// **Join note `i` with note `i + 1`**: one row spanning both, centre
    /// re-estimated, the left note's shift, flags and overrides kept.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn join(&mut self, _analysis: &Analysis, _i: usize) -> bool {
        // MERGE-ME(melody/model): merge rows i and i+1 (start/vowel of i, end
        // of i+1, t_start of i, t_end of i+1), re-centre, return changed.
        todo!()
    }

    /// **Move note `i`'s start target to `t`** (source frames). The
    /// neighbour absorbs (D8): a start moved earlier than the previous
    /// note's end target shortens that note, never ripples further, and
    /// neither note goes below the minimum length.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn set_start(&mut self, _i: usize, _t: u64) -> bool {
        // MERGE-ME(melody/model): clamp, write t_start, let the previous
        // row's t_end give way, return changed.
        todo!()
    }

    /// **Move note `i`'s end target to `t`**: the mirror of
    /// [`Self::set_start`], the next note absorbing.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn set_end(&mut self, _i: usize, _t: u64) -> bool {
        // MERGE-ME(melody/model): clamp, write t_end, let the next row's
        // t_start give way, return changed.
        todo!()
    }

    /// **Add `delta_c` cents to the shift of every note in `notes`.**
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn shift(&mut self, _notes: &[usize], _delta_c: i32) -> bool {
        // MERGE-ME(melody/model): shift_c += delta_c on each listed row
        // (indices out of range ignored), return changed.
        todo!()
    }

    /// **Mark (or unmark) the notes as not notes** (D13).
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn mark_not_note(&mut self, _notes: &[usize], _on: bool) -> bool {
        // MERGE-ME(melody/model): set or clear NOT_A_NOTE, return changed.
        todo!()
    }

    /// **Set one macro's override on the notes**: `Some(p)` (`0..=1`) for
    /// these notes alone, `None` to follow the track again. A row whose
    /// overrides all become `None` drops its `ovr`.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn set_override(&mut self, _notes: &[usize], _which: Macro, _pct: Option<f32>) -> bool {
        // MERGE-ME(melody/model): write the one field on each listed row,
        // collapse an all-None Overrides to None, return changed.
        todo!()
    }

    /// **Return the notes to their snapshot**: shift 0, flags 0, targets
    /// back on `start`/`end`, no overrides. The slices stay (a slice is
    /// undone by a join or by undo).
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    pub fn clear(&mut self, _notes: &[usize]) -> bool {
        // MERGE-ME(melody/model): reset each listed row's user fields,
        // return changed.
        todo!()
    }

    /// **Whether nothing the user did is left**: every row untouched, not
    /// baked. The app may then drop `extra["melody"]` (the clip plays the
    /// decoded `Arc` itself again, R1).
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn is_untouched(&self) -> bool {
        // MERGE-ME(melody/model): true iff !baked and every row has shift 0,
        // flags 0, t_start == start, t_end == end, ovr None. (A slice or a
        // join alone changes no sound, so it does not count as a touch.)
        todo!()
    }

    /// **As JSON**, the shape the type's doc gives.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn to_value(&self) -> Value {
        // MERGE-ME(melody/model): the object and row arrays above; the
        // override numbers written so the fixed-point law holds.
        todo!()
    }

    /// **From JSON**, or `None` for anything unreadable (a larger `"v"`, a
    /// malformed row): the clip then plays unedited, and the value is kept
    /// untouched in `extra` for the build that wrote it.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn from_value(_v: &Value) -> Option<Self> {
        // MERGE-ME(melody/model): the inverse of to_value; reject v >
        // EDITS_V, keep unknown flag bits.
        todo!()
    }
}

/// **How a track's rhythm macro aims**: its own grid, captured from the
/// editor's grid when its percentage first leaves zero (D3), so changing the
/// editing grid later does not silently move quantized audio.
///
/// JSON: `{"exp": -2, "triplet": false, "swing_pct": 0.0}`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSnap {
    /// The rung, as `quantize::Grid::new` takes it: below zero a note value
    /// of the bar, zero and above `2^exp` bars.
    pub exp: i8,
    /// Three in the space of two.
    pub triplet: bool,
    /// Where the off-beat of a swung pair sits, as a FRACTION of the pair
    /// (`Feel::swing_pct`'s unit, despite the name); `0.0`, or anything
    /// outside `0.5..=0.95`, is a straight grid.
    pub swing_pct: f64,
}

impl Default for GridSnap {
    fn default() -> Self {
        Self { exp: -2, triplet: false, swing_pct: 0.0 }
    }
}

/// **Which point of a note the rhythm macro moves to the grid** (D7).
/// JSON: `"vowel"` or `"consonant"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Anchor {
    /// The vowel onset: where a listener hears the beat.
    #[default]
    Vowel,
    /// The consonant's start.
    Consonant,
}

/// **What correction does to vibrato** (D5). JSON: `"keep"` or `"flatten"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VibratoMode {
    /// Correction flattens drift only; vibrato, scoops and overshoot stay.
    #[default]
    Keep,
    /// Correction flattens the vibrato too (`D` replaced by `D + v`).
    Flatten,
}

/// **One track's Melody settings**: the three macros and their options.
///
/// JSON (DESIGN-INPUTS 5.3): `{"center": 0.0, "correct": 0.0, "quantize":
/// 0.0, "grid": {..}, "anchor": "vowel", "keep_dur": true, "vibrato":
/// "keep", "range": "voice", "key": null}`, `range` one of `"voice"`,
/// `"bass"`, `"instrument"`, and `key` either `null` or `{"tonic": 9,
/// "mode": "minor"}` (modes as [`crate::scale::Mode::word`] spells them).
#[derive(Debug, Clone, PartialEq)]
pub struct TrackMacros {
    /// Pitch centering, `0..=1`.
    pub center: f32,
    /// Pitch correction, `0..=1`.
    pub correct: f32,
    /// Rhythm quantization, `0..=1`.
    pub quantize: f32,
    /// The rhythm macro's captured grid.
    pub grid: GridSnap,
    /// What the rhythm macro moves.
    pub anchor: Anchor,
    /// Whether quantized notes keep their durations (D7: yes).
    pub keep_dur: bool,
    /// Whether correction keeps vibrato.
    pub vibrato: VibratoMode,
    /// What the tracker listens for (D16).
    pub range: Range,
    /// An optional key: targets snap to its degrees. `None` is chromatic.
    pub key: Option<KeyScale>,
}

impl Default for TrackMacros {
    fn default() -> Self {
        Self {
            center: 0.0,
            correct: 0.0,
            quantize: 0.0,
            grid: GridSnap::default(),
            anchor: Anchor::Vowel,
            keep_dur: true,
            vibrato: VibratoMode::Keep,
            range: Range::Voice,
            key: None,
        }
    }
}

impl TrackMacros {
    /// **Whether the macros do nothing**: all three percentages at zero.
    /// The options alone change no sound. Real now.
    #[must_use]
    pub fn is_neutral(&self) -> bool {
        self.center == 0.0 && self.correct == 0.0 && self.quantize == 0.0
    }

    /// **As JSON**, the shape the type's doc gives.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn to_value(&self) -> Value {
        // MERGE-ME(melody/model): the object above, every key written.
        todo!()
    }

    /// **From JSON**: missing keys take their defaults (a newer build's
    /// extra keys are ignored); `None` only for a value that is not an
    /// object.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn from_value(_v: &Value) -> Option<Self> {
        // MERGE-ME(melody/model): the inverse of to_value, percentages
        // clamped to 0..=1, unknown words falling back to the default.
        todo!()
    }
}

/// **The document's Melody entry**: `Arrangement.extra["melody"]`.
///
/// JSON: `{"v": 1, "tracks": {"<TrackId>": {..TrackMacros..}, ...}}`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MelodyDoc {
    /// [`DOC_V`] (0 in a `Default` that was never read or written).
    pub v: u32,
    /// Per track, keyed by the `TrackId`'s `Display` string. An entry acts
    /// only while its track carries an unbypassed Melody (unit-bound by
    /// rule); removing the unit leaves it dormant, so undoing the removal
    /// restores everything.
    pub tracks: BTreeMap<String, TrackMacros>,
}

impl MelodyDoc {
    /// **Whether there is nothing worth writing**: no track, or every
    /// track at its defaults. The app writes the key only when this is
    /// false. Real now.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tracks.values().all(|m| *m == TrackMacros::default())
    }

    /// **As JSON**, the shape the type's doc gives.
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn to_value(&self) -> Value {
        // MERGE-ME(melody/model): {"v": DOC_V, "tracks": {..}}; tracks at
        // their defaults may be omitted, consistently, so the law holds.
        todo!()
    }

    /// **From JSON**, or `None` for anything unreadable (a larger `"v"`).
    #[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
    #[must_use]
    pub fn from_value(_v: &Value) -> Option<Self> {
        // MERGE-ME(melody/model): the inverse of to_value via
        // TrackMacros::from_value per entry; reject v > DOC_V.
        todo!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_neutral_and_chromatic() {
        let m = TrackMacros::default();
        assert!(m.is_neutral());
        assert_eq!(m.key, None);
        assert_eq!((m.anchor, m.vibrato, m.range, m.keep_dur), (Anchor::Vowel, VibratoMode::Keep, Range::Voice, true));
        assert!(MelodyDoc::default().is_empty());
        let mut d = MelodyDoc::default();
        d.tracks.insert("t3".into(), TrackMacros { correct: 0.5, ..TrackMacros::default() });
        assert!(!d.is_empty());
        assert_ne!(NOT_A_NOTE, TARGET_LOCKED);
    }
}
