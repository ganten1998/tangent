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
//! **What is written is what can be played.** A time edit moves one edge and
//! its neighbours give way ([`ClipEdits::set_start`], [`ClipEdits::set_end`],
//! [`ClipEdits::move_notes`]), and every one of them keeps the targets inside
//! what a plan may render: a rest, and a note past its opening, plays at half
//! to twice its own speed and never outside that. So a drag stops where the
//! sound would stop, and [`crate::plan::compose`] never has to move a note
//! somewhere other than where the row says (a macro on top of it can ask for
//! more, and is held to the same limits there). Two notes sung without a gap
//! share one edge: nothing lies between them to stretch, so moving one side
//! moves the other. The one solver for both is [`settle`].
//!
//! Ownership: the model lane.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::analysis::{rescale, Analysis, Range};
use crate::scale::{KeyScale, Mode};
use crate::shape;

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

/// The shortest note a slice or a drag may leave, seconds (the `ME_MIN_DUR_S`
/// rule of the note editor). A note already shorter keeps its own length.
pub const MIN_NOTE_S: f64 = 0.05;
/// How much of a moved note's opening, from its vowel, plays at its own
/// speed, seconds; the consonant before the vowel always does.
pub const HEAD_S: f64 = 0.040;
/// The furthest a manual shift reaches either way, cents: four octaves, past
/// anything a renderer can make sing, so a held key cannot run away.
pub const MAX_SHIFT_C: i32 = 4800;

/// The latest frame the time arithmetic works with: exact in an `f64`, and
/// far enough under an `i64` that no sum of a clip's edges can overflow.
const FRAME_MAX: u64 = 1 << 53;

/// A frame as the signed number the time arithmetic is done in.
pub(crate) fn signed(frame: u64) -> i64 {
    frame.min(FRAME_MAX) as i64
}

/// **A percentage as the macros may use it**: held to `0..=1`, and anything
/// that is not a number is no macro at all.
pub(crate) fn pct(p: f32) -> f32 {
    if p.is_nan() { 0.0 } else { p.clamp(0.0, 1.0) }
}

/// **One edge in time that wants to be somewhere**: a note's start or end, or
/// a point inside it. See [`settle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Edge {
    /// Where it would like to land, frames.
    pub want: i64,
    /// Who chooses first: tier 0 before tier 1, and so on.
    pub tier: u8,
    /// The least and the most frames between the edge before it and this one
    /// (for the first edge, the least is counted from the file's first frame
    /// and there is no most).
    pub room: (i64, i64),
}

/// **Every edge as near to where it wants to be as the others allow.**
///
/// The edges are a chain, each held between its `room` of the one before it.
/// Tier by tier, and in time order inside a tier, each edge takes the nearest
/// place to its `want` that leaves every edge already placed where it is and
/// still has room for all those between. Such a place always exists: edges
/// already placed were placed under the same rule. So the answer keeps every
/// `room` exactly, whatever was asked, and an edge that asked for something
/// possible gets it to the frame.
pub(crate) fn settle(edges: &[Edge]) -> Vec<i64> {
    let (least, most) = reach(edges);
    let mut to: Vec<Option<i64>> = vec![None; edges.len()];
    let last_tier = edges.iter().map(|e| e.tier).max().unwrap_or(0);
    for tier in 0..=last_tier {
        // The nearest placed edge to the right of each, before this tier.
        let mut right = vec![None; edges.len()];
        let mut near = None;
        for i in (0..edges.len()).rev() {
            right[i] = near;
            if let Some(at) = to[i] {
                near = Some((i, at));
            }
        }
        let mut left: Option<(usize, i64)> = None;
        for (i, e) in edges.iter().enumerate() {
            if to[i].is_none() && e.tier == tier {
                let (mut lo, mut hi) = (least[i], i64::MAX);
                if let Some((l, at)) = left {
                    lo = lo.max(at + least[i] - least[l]);
                    hi = hi.min(at + most[i] - most[l]);
                }
                if let Some((r, at)) = right[i] {
                    lo = lo.max(at - (most[r] - most[i]));
                    hi = hi.min(at - (least[r] - least[i]));
                }
                to[i] = Some(e.want.max(lo).min(hi));
            }
            if let Some(at) = to[i] {
                left = Some((i, at));
            }
        }
    }
    to.into_iter().zip(edges).map(|(at, e)| at.unwrap_or(e.want)).collect()
}

/// The least and the most frames from the file's start to each edge: the
/// running sums of the rooms, so the room between any two edges is one
/// subtraction.
fn reach(edges: &[Edge]) -> (Vec<i64>, Vec<i64>) {
    let mut sum = (0i64, 0i64);
    edges
        .iter()
        .map(|e| {
            sum = (sum.0 + e.room.0, sum.1 + e.room.1);
            sum
        })
        .unzip()
}

/// **How far a stretch of `len` frames may give**: half to twice its length,
/// the limits a time stretch still sounds like the take inside.
pub(crate) fn give(len: i64) -> (i64, i64) {
    ((len + 1) / 2, 2 * len)
}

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

impl NoteRow {
    /// Whether the user left this row as its snapshot is.
    fn is_untouched(&self) -> bool {
        self.shift_c == 0 && self.flags == 0 && self.ovr.is_none() && self.keeps_time()
    }

    /// Whether the note is asked to be where it was sung.
    pub(crate) fn keeps_time(&self) -> bool {
        self.t_start == self.start && self.t_end == self.end
    }

    /// **Where the part that is never stretched ends**, source frames: the
    /// consonant and the first [`HEAD_S`] of the vowel (no more than half the
    /// vowel, so a short note can still give).
    pub(crate) fn head_end(&self, rate: u32) -> u64 {
        let vowel_len = self.end.saturating_sub(self.vowel);
        self.vowel + frames_of(HEAD_S, rate).min(vowel_len / 2)
    }

    /// The least and the most frames between the end of the head and the end
    /// of a note that ends at `end`.
    pub(crate) fn rest_room(&self, end: u64, rate: u32) -> (i64, i64) {
        let head = signed(self.head_end(rate)) - signed(self.start);
        let len = signed(end) - signed(self.start);
        let (least, most) = give(len - head);
        let floor = signed(frames_of(MIN_NOTE_S, rate)).min(len) - head;
        (least.max(floor), most)
    }

    /// The least and the most frames the whole note may take.
    fn room(&self, rate: u32) -> (i64, i64) {
        let head = signed(self.head_end(rate)) - signed(self.start);
        let (least, most) = self.rest_room(self.end, rate);
        (head + least, head + most)
    }

    /// Where source frame `at` of this note is asked to land: the head at its
    /// own speed, the rest spread evenly to the end's target.
    fn landing(&self, at: u64, rate: u32) -> i64 {
        let head = self.head_end(rate);
        if at <= head {
            return signed(self.t_start) + signed(at) - signed(self.start);
        }
        let from = signed(self.t_start) + signed(head) - signed(self.start);
        let along = (at - head) as f64 / self.end.saturating_sub(head).max(1) as f64;
        from + ((signed(self.t_end) - from) as f64 * along).round() as i64
    }

    /// The row array the type's doc gives.
    fn to_value(&self) -> Value {
        let mut row = vec![
            json!(self.start),
            json!(self.vowel),
            json!(self.end),
            json!(self.centre_mc),
            json!(self.shift_c),
            json!(self.flags),
            json!(self.t_start),
            json!(self.t_end),
        ];
        let own = self.ovr.unwrap_or_default();
        let mut o = Map::new();
        for (word, p) in [("center", own.center), ("correct", own.correct), ("quantize", own.quantize)] {
            if let Some(p) = p {
                o.insert(word.into(), json!(f64::from(pct(p))));
            }
        }
        if !o.is_empty() {
            row.push(Value::Object(o));
        }
        Value::Array(row)
    }

    /// The inverse, or `None` for a row that is not one: a wrong count, a
    /// number that is not an integer of its field's size, parts out of order,
    /// an override that is not a number.
    fn from_value(v: &Value) -> Option<Self> {
        let row = v.as_array()?;
        if !(8..=9).contains(&row.len()) {
            return None;
        }
        let small = |i: usize| i32::try_from(row[i].as_i64()?).ok();
        let ovr = match row.get(8) {
            None => None,
            Some(own) => {
                let own = own.as_object()?;
                let of = |word: &str| own.get(word).map_or(Some(None), |p| p.as_f64().map(|p| Some(pct_of(p))));
                let o = Overrides { center: of("center")?, correct: of("correct")?, quantize: of("quantize")? };
                (o != Overrides::default()).then_some(o)
            }
        };
        let r = Self {
            start: row[0].as_u64()?,
            vowel: row[1].as_u64()?,
            end: row[2].as_u64()?,
            centre_mc: small(3)?,
            shift_c: small(4)?,
            flags: u32::try_from(row[5].as_u64()?).ok()?,
            t_start: row[6].as_u64()?,
            t_end: row[7].as_u64()?,
            ovr,
        };
        (r.start <= r.vowel && r.vowel < r.end && r.t_start < r.t_end).then_some(r)
    }
}

/// `s` seconds in frames at `rate`.
fn frames_of(s: f64, rate: u32) -> u64 {
    (s * f64::from(rate)).round() as u64
}

/// A centre in cents as the document keeps it.
fn milli(centre_c: f32) -> i32 {
    (f64::from(centre_c) * 1000.0).round() as i32
}

/// A percentage read from JSON: held to `0..=1` before it is narrowed, so a
/// huge number is a full macro and not an infinity.
fn pct_of(p: f64) -> f32 {
    pct(p.clamp(0.0, 1.0) as f32)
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
    #[must_use]
    pub fn snapshot_from(analysis: &Analysis) -> Self {
        let notes = analysis
            .notes
            .iter()
            .map(|d| NoteRow {
                start: d.start,
                vowel: d.vowel,
                end: d.end,
                centre_mc: milli(d.centre_c),
                shift_c: 0,
                flags: 0,
                t_start: d.start,
                t_end: d.end,
                ovr: None,
            })
            .collect();
        Self { v: EDITS_V, rate: analysis.rate, algo: crate::ALGO, notes, baked: false }
    }

    /// **The same edits counted in frames at `rate`**: what the host reads a
    /// document's rows through when its decode runs at another rate than the
    /// one they were written at (the `warp_rate` rule). An untouched row stays
    /// untouched. Rounding does not come back, so a clip that was only read
    /// this way is not written back.
    #[must_use]
    pub fn at_rate(&self, rate: u32) -> Self {
        let mut out = self.clone();
        if rate == self.rate || self.rate == 0 || rate == 0 {
            return out;
        }
        out.rate = rate;
        for r in &mut out.notes {
            for f in [&mut r.start, &mut r.vowel, &mut r.end, &mut r.t_start, &mut r.t_end] {
                *f = rescale(*f, self.rate, rate);
            }
        }
        out
    }

    /// The rows named by `notes`, each once, those out of range left out.
    fn picked(&self, notes: &[usize]) -> Vec<bool> {
        let mut on = vec![false; self.notes.len()];
        for &i in notes {
            if let Some(x) = on.get_mut(i) {
                *x = true;
            }
        }
        on
    }

    /// Apply `f` to every row named by `notes`, and say whether any changed.
    fn each(&mut self, notes: &[usize], f: impl Fn(&mut NoteRow)) -> bool {
        let on = self.picked(notes);
        let mut changed = false;
        for (r, _) in self.notes.iter_mut().zip(on).filter(|(_, on)| *on) {
            let before = r.clone();
            f(r);
            changed |= *r != before;
        }
        changed
    }

    /// **Every row's two time targets as a chain of edges**, `2 i` the start
    /// of row `i` and `2 i + 1` its end, wanting to stay, all in tier 0.
    fn edges(&self) -> Vec<Edge> {
        let mut out = Vec::with_capacity(2 * self.notes.len());
        let mut prev_end = None;
        for r in &self.notes {
            // The rest before the note gives like any other stretch. Before
            // the first one it can only be squeezed: a note that moves later
            // than its lead-in can follow leaves silence at the file's start.
            let rest = signed(r.start).saturating_sub(prev_end.unwrap_or(0)).max(0);
            out.push(Edge { want: signed(r.t_start), tier: 0, room: give(rest) });
            out.push(Edge { want: signed(r.t_end), tier: 0, room: r.room(self.rate) });
            prev_end = Some(signed(r.end));
        }
        out
    }

    /// Settle `edges` ([`Self::edges`] with some of them asked to move) into
    /// the rows, and say whether any target moved.
    fn land(&mut self, edges: &[Edge]) -> bool {
        let to = settle(edges);
        let mut changed = false;
        for (r, at) in self.notes.iter_mut().zip(to.chunks_exact(2)) {
            let (t_start, t_end) = (at[0] as u64, at[1] as u64);
            changed |= (r.t_start, r.t_end) != (t_start, t_end);
            (r.t_start, r.t_end) = (t_start, t_end);
        }
        changed
    }

    /// The centre of `[vowel, end)`, or `parent` where the curve has none
    /// there (a half that is all consonant keeps the note's own centre).
    fn centre_over(&self, analysis: &Analysis, vowel: u64, end: u64, parent: i32) -> i32 {
        let c = shape::centre(analysis, rescale(vowel, self.rate, analysis.rate), rescale(end, self.rate, analysis.rate));
        if c.is_finite() { milli(c) } else { parent }
    }

    /// **Slice note `i` at source frame `at`**: one row becomes two, each
    /// half's centre re-estimated from the curve ([`crate::shape::centre`]),
    /// each keeping the shift, flags and overrides. No-op (`false`) for a
    /// cut within [`MIN_NOTE_S`] of either end.
    ///
    /// The right half's vowel is the cut, unless the cut falls in the
    /// consonant: then the vowel goes with the right half, and the left, which
    /// has none, is anchored by its start. The time targets are cut where the
    /// note's own time edit puts that frame, so a slice alone moves nothing.
    /// (Each half has an opening of its own that is not stretched, so slicing
    /// a note already stretched as far as it goes pulls its end in by a few
    /// milliseconds.)
    pub fn slice(&mut self, analysis: &Analysis, i: usize, at: u64) -> bool {
        let shortest = frames_of(MIN_NOTE_S, self.rate).max(1);
        let Some(whole) = self.notes.get(i).cloned() else {
            return false;
        };
        if at < whole.start.saturating_add(shortest) || at.saturating_add(shortest) > whole.end {
            return false;
        }
        let in_consonant = whole.vowel >= at;
        let (left_vowel, right_vowel) = if in_consonant { (whole.start, whole.vowel) } else { (whole.vowel, at) };
        let cut = whole.landing(at, self.rate);
        let t_cut = cut.max(0) as u64;
        let left = NoteRow {
            vowel: left_vowel,
            end: at,
            centre_mc: self.centre_over(analysis, left_vowel, at, whole.centre_mc),
            t_end: t_cut,
            ..whole.clone()
        };
        let right = NoteRow {
            start: at,
            vowel: right_vowel,
            centre_mc: self.centre_over(analysis, right_vowel, whole.end, whole.centre_mc),
            t_start: t_cut,
            ..whole
        };
        self.notes.splice(i..=i, [left, right]);
        let mut edges = self.edges();
        for e in &mut edges[2 * i + 1..=2 * i + 2] {
            e.tier = 1;
        }
        self.land(&edges);
        true
    }

    /// **Join note `i` with note `i + 1`**: one row spanning both, centre
    /// re-estimated, the left note's shift, flags and overrides kept. A join
    /// that puts a sliced note back together puts its detected vowel and
    /// centre back with it.
    pub fn join(&mut self, analysis: &Analysis, i: usize) -> bool {
        let (Some(left), Some(right)) = (self.notes.get(i).cloned(), self.notes.get(i.saturating_add(1)).cloned()) else {
            return false;
        };
        let mut whole = NoteRow { end: right.end, t_end: right.t_end, ..left };
        let here = |f: u64| rescale(f, analysis.rate, self.rate);
        match analysis.notes.iter().find(|d| here(d.start) == whole.start && here(d.end) == whole.end) {
            Some(d) => {
                whole.vowel = here(d.vowel);
                whole.centre_mc = milli(d.centre_c);
            }
            None => whole.centre_mc = self.centre_over(analysis, whole.vowel, whole.end, whole.centre_mc),
        }
        self.notes.splice(i..=i + 1, [whole]);
        let edges = self.edges();
        self.land(&edges);
        true
    }

    /// **Move note `i`'s start target to `t`** (source frames), or as near as
    /// the module header's limits allow. The neighbour absorbs (D8): the rest
    /// before the note is squeezed or stretched, then the previous note's end
    /// gives way (earlier when the start comes at it, later when the start
    /// leaves it further behind than the rest can stretch). That note's start
    /// stays, so it never ripples further, and neither note goes below
    /// [`MIN_NOTE_S`].
    pub fn set_start(&mut self, i: usize, t: u64) -> bool {
        if i >= self.notes.len() {
            return false;
        }
        let mut edges = self.edges();
        (edges[2 * i].want, edges[2 * i].tier) = (signed(t), 1);
        if i > 0 {
            edges[2 * i - 1].tier = 2;
        }
        self.land(&edges)
    }

    /// **Move note `i`'s end target to `t`**: the mirror of
    /// [`Self::set_start`], the next note's start absorbing and its end
    /// staying.
    pub fn set_end(&mut self, i: usize, t: u64) -> bool {
        if i >= self.notes.len() {
            return false;
        }
        let mut edges = self.edges();
        (edges[2 * i + 1].want, edges[2 * i + 1].tier) = (signed(t), 1);
        if let Some(next) = edges.get_mut(2 * i + 2) {
            next.tier = 2;
        }
        self.land(&edges)
    }

    /// **Move the listed notes by `delta` source frames together**, starts and
    /// ends, lengths kept: the drag in the window. When some note could not go
    /// that far, none goes further than it can, so the notes keep their
    /// distances. The unlisted neighbours absorb as in [`Self::set_start`],
    /// each with the edge that faces a moved note, and one that sits between
    /// two moved notes gives at both of its edges.
    ///
    /// What a neighbour gave stays given, so a drag applies its whole distance
    /// to the edits as they were when it began, never a step at a time.
    pub fn move_notes(&mut self, notes: &[usize], delta: i64) -> bool {
        let on = self.picked(notes);
        if !on.contains(&true) {
            return false;
        }
        let listed = |k: usize| on.get(k) == Some(&true);
        let mut edges = self.edges();
        let (least, most) = reach(&edges);
        let mut faces = vec![false; edges.len()];
        for k in (0..on.len()).filter(|&k| !listed(k)) {
            faces[2 * k] = k > 0 && listed(k - 1);
            faces[2 * k + 1] = listed(k + 1);
        }
        // How far the group may go: wherever a moved edge and one that stays
        // follow each other, with nothing but absorbing edges between, the
        // room between them is the limit.
        let (mut back, mut on_by) = (i64::MIN, i64::MAX);
        let mut prev: Option<usize> = None;
        for x in (0..edges.len()).filter(|&x| !faces[x]) {
            let moves = listed(x / 2);
            match prev {
                None if moves => back = back.max(least[x] - edges[x].want),
                Some(y) if listed(y / 2) != moves => {
                    let (lo, hi) = (least[x] - least[y], most[x] - most[y]);
                    let now = edges[x].want - edges[y].want;
                    let (a, b) = if moves { (lo - now, hi - now) } else { (now - hi, now - lo) };
                    (back, on_by) = (back.max(a), on_by.min(b));
                }
                _ => {}
            }
            prev = Some(x);
        }
        let d = delta.max(back.min(0)).min(on_by.max(0)).clamp(-(FRAME_MAX as i64), FRAME_MAX as i64);
        for (x, e) in edges.iter_mut().enumerate() {
            if faces[x] {
                e.tier = 1;
            } else if listed(x / 2) {
                e.want += d;
            }
        }
        self.land(&edges)
    }

    /// **Add `delta_c` cents to the shift of every note in `notes`**, each
    /// once, held to [`MAX_SHIFT_C`] either way for the group as a whole, so
    /// the intervals between the notes stay what they were.
    pub fn shift(&mut self, notes: &[usize], delta_c: i32) -> bool {
        let on = self.picked(notes);
        let shifts = || self.notes.iter().zip(&on).filter(|(_, on)| **on).map(|(r, _)| i64::from(r.shift_c));
        let (Some(low), Some(high)) = (shifts().min(), shifts().max()) else {
            return false;
        };
        let max = i64::from(MAX_SHIFT_C);
        let d = i64::from(delta_c).min((max - high).max(0)).max((-max - low).min(0)) as i32;
        self.each(notes, |r| r.shift_c += d)
    }

    /// **Mark (or unmark) the notes as not notes** (D13).
    pub fn mark_not_note(&mut self, notes: &[usize], on: bool) -> bool {
        self.each(notes, |r| if on { r.flags |= NOT_A_NOTE } else { r.flags &= !NOT_A_NOTE })
    }

    /// **Set one macro's override on the notes**: `Some(p)` (`0..=1`) for
    /// these notes alone, `None` to follow the track again. A row whose
    /// overrides all become `None` drops its `ovr`. A percentage that is not a
    /// finite number is refused.
    pub fn set_override(&mut self, notes: &[usize], which: Macro, p: Option<f32>) -> bool {
        if p.is_some_and(|p| !p.is_finite()) {
            return false;
        }
        self.each(notes, |r| {
            let mut own = r.ovr.unwrap_or_default();
            let field = match which {
                Macro::Center => &mut own.center,
                Macro::Correct => &mut own.correct,
                Macro::Quantize => &mut own.quantize,
            };
            *field = p.map(pct);
            r.ovr = (own != Overrides::default()).then_some(own);
        })
    }

    /// **Return the notes to their snapshot**: shift 0, flags 0, targets
    /// back on `start`/`end`, no overrides. The slices stay (a slice is
    /// undone by a join or by undo). A neighbour that had moved into the room
    /// a cleared note needs gives it back, and no more than that.
    pub fn clear(&mut self, notes: &[usize]) -> bool {
        let on = self.picked(notes);
        let user = self.each(notes, |r| {
            (r.shift_c, r.flags, r.ovr) = (0, 0, None);
        });
        let mut edges = self.edges();
        for (k, r) in self.notes.iter().enumerate() {
            for (e, home) in edges[2 * k..=2 * k + 1].iter_mut().zip([r.start, r.end]) {
                if on[k] {
                    e.want = signed(home);
                } else {
                    e.tier = 1;
                }
            }
        }
        // Nothing listed means nothing to do, and not a repair of the rest.
        let time = on.contains(&true) && self.land(&edges);
        user || time
    }

    /// **Whether nothing the user did is left**: every row untouched, not
    /// baked. The app may then drop `extra["melody"]` (the clip plays the
    /// decoded `Arc` itself again, R1). A slice or a join alone changes no
    /// sound, so it does not count as a touch.
    #[must_use]
    pub fn is_untouched(&self) -> bool {
        !self.baked && self.notes.iter().all(NoteRow::is_untouched)
    }

    /// **As JSON**, the shape the type's doc gives, always at [`EDITS_V`]:
    /// what this build writes is what this build's rows mean.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({
            "v": EDITS_V,
            "rate": self.rate,
            "algo": self.algo,
            "notes": self.notes.iter().map(NoteRow::to_value).collect::<Vec<_>>(),
            "baked": self.baked,
        })
    }

    /// **From JSON**, or `None` for anything unreadable: a larger `"v"`, a
    /// rate of zero, a malformed row, rows out of order or overlapping in
    /// source or in target. The clip then plays unedited, and the value is
    /// kept untouched in `extra` for the build that wrote it.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let number = |word: &str| u32::try_from(o.get(word)?.as_u64()?).ok();
        if number("v")? > EDITS_V {
            return None;
        }
        let rate = number("rate").filter(|r| *r > 0)?;
        let algo = number("algo")?;
        let notes = o.get("notes")?.as_array()?.iter().map(NoteRow::from_value).collect::<Option<Vec<_>>>()?;
        if notes.windows(2).any(|w| w[1].start < w[0].end || w[1].t_start < w[0].t_end) {
            return None;
        }
        let baked = o.get("baked").map_or(Some(false), Value::as_bool)?;
        Some(Self { v: EDITS_V, rate, algo, notes, baked })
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
    /// The options alone change no sound.
    #[must_use]
    pub fn is_neutral(&self) -> bool {
        self.center == 0.0 && self.correct == 0.0 && self.quantize == 0.0
    }

    /// **As JSON**, the shape the type's doc gives, every key written.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let grid = json!({
            "exp": self.grid.exp,
            "triplet": self.grid.triplet,
            "swing_pct": if self.grid.swing_pct.is_finite() { self.grid.swing_pct } else { 0.0 },
        });
        json!({
            "center": f64::from(pct(self.center)),
            "correct": f64::from(pct(self.correct)),
            "quantize": f64::from(pct(self.quantize)),
            "grid": grid,
            "anchor": match self.anchor {
                Anchor::Vowel => "vowel",
                Anchor::Consonant => "consonant",
            },
            "keep_dur": self.keep_dur,
            "vibrato": match self.vibrato {
                VibratoMode::Keep => "keep",
                VibratoMode::Flatten => "flatten",
            },
            "range": range_word(self.range),
            "key": self.key.map(|k| json!({"tonic": k.tonic % 12, "mode": k.mode.word()})),
        })
    }

    /// **From JSON**: a missing key, or one holding something this build
    /// cannot read, takes its default (a newer build's extra keys are
    /// ignored), and a percentage is held to `0..=1`. `None` only for a value
    /// that is not an object.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let word = |k: &str| o.get(k).and_then(Value::as_str);
        let percent = |k: &str| o.get(k).and_then(Value::as_f64).map_or(0.0, pct_of);
        let mut m = Self {
            center: percent("center"),
            correct: percent("correct"),
            quantize: percent("quantize"),
            ..Self::default()
        };
        if let Some(g) = o.get("grid") {
            let exp = g.get("exp").and_then(Value::as_i64).and_then(|e| i8::try_from(e).ok());
            m.grid = GridSnap {
                exp: exp.unwrap_or(m.grid.exp),
                triplet: g.get("triplet").and_then(Value::as_bool).unwrap_or(m.grid.triplet),
                swing_pct: g.get("swing_pct").and_then(Value::as_f64).unwrap_or(m.grid.swing_pct),
            };
        }
        if word("anchor") == Some("consonant") {
            m.anchor = Anchor::Consonant;
        }
        if word("vibrato") == Some("flatten") {
            m.vibrato = VibratoMode::Flatten;
        }
        m.keep_dur = o.get("keep_dur").and_then(Value::as_bool).unwrap_or(m.keep_dur);
        m.range = word("range").and_then(|w| Range::ALL.into_iter().find(|r| range_word(*r) == w)).unwrap_or_default();
        m.key = o.get("key").and_then(|k| {
            let tonic = (k.get("tonic")?.as_u64()? % 12) as u8;
            // A mode this build does not know reads as chromatic, which
            // snaps to every semitone, exactly as no key does.
            let mode = k.get("mode").and_then(Value::as_str).and_then(Mode::from_word).unwrap_or_default();
            Some(KeyScale { tonic, mode })
        });
        Some(m)
    }
}

/// How the document spells a range.
fn range_word(r: Range) -> &'static str {
    match r {
        Range::Voice => "voice",
        Range::Bass => "bass",
        Range::Instrument => "instrument",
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
    /// false.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tracks.values().all(|m| *m == TrackMacros::default())
    }

    /// **As JSON**, the shape the type's doc gives, always at [`DOC_V`]. A
    /// track at its defaults is left out, here and by [`Self::from_value`],
    /// so a track that was opened and left alone writes nothing.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let plain = TrackMacros::default().to_value();
        let tracks: Map<String, Value> =
            self.tracks.iter().map(|(id, m)| (id.clone(), m.to_value())).filter(|(_, v)| *v != plain).collect();
        json!({"v": DOC_V, "tracks": tracks})
    }

    /// **From JSON**, or `None` for anything unreadable: a larger `"v"`, or a
    /// track whose entry is not an object.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        if o.get("v")?.as_u64()? > u64::from(DOC_V) {
            return None;
        }
        let mut tracks = BTreeMap::new();
        if let Some(t) = o.get("tracks") {
            for (id, v) in t.as_object()? {
                let m = TrackMacros::from_value(v)?;
                if m != TrackMacros::default() {
                    tracks.insert(id.clone(), m);
                }
            }
        }
        Some(Self { v: DOC_V, tracks })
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
