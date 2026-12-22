//! **The Melody window**: the notes of a track's audio, drawn where they were
//! sung and moved by hand.
//!
//! A panel like the others: it is given the song and a rectangle, it paints,
//! it reads the pointer, and it hands back what it asks for ([`Ask`]). It
//! never writes to the document and never touches the desk; `app_melody.rs`
//! does that, whichever surface the panel is on.
//!
//! In the order they are here:
//!
//! - **the gestures**, as functions on a clip's edits ([`drag_pitch`],
//!   [`move_by`], [`slice_at`] and the rest), with no window anywhere near
//!   them;
//! - **[`Scene`]**, what is known of one clip: its edits, its plan and where
//!   every note is drawn, worked out when one of its inputs changes and not
//!   once a frame;
//! - **[`Layout`], [`Stage`] and the hit test**;
//! - **the painting**, a pass over what is in view;
//! - **[`Panel`]**, the window's own state between frames, its keys, its
//!   pointer and the strip along its foot.
//!
//! **A gesture is a draft until it is let go.** What a drag, a held arrow or a
//! turning dial has done so far is worked out afresh from the edits as they
//! were when it began, and only drawn. The document hears of it once, at the
//! end, so it is one undo moment, and none at all when it ended where it
//! began.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range as Span;
use std::sync::{mpsc, Arc};

use egui::{Align2, Color32, FontId, Key, Modifiers, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use serde_json::Value;
use tangent_melody::analysis::{Analysis, Range};
use tangent_melody::model::{
    ClipEdits, GridSnap, Macro, MelodyDoc, NoteRow, TrackMacros, VibratoMode, NOT_A_NOTE, TARGET_LOCKED,
};
use tangent_melody::plan::{Drifts, Plan, TimeMap};
use tangent_melody::scale::{self, KeyScale, Mode};

use crate::arrangement::{ArrClip, Arrangement, ClipKind};
use crate::desk_id::TrackId;
use crate::face::{self, Dial, FaceStyle, SliderAsk};
use crate::melody::{self, ClipMap, Heard, Hearing, Held, Sounding};
use crate::midi_editor::{key_plate, panel_ink, plate_ink, roll_face, velocity_hue};
use crate::ports::ClipInfo;
use crate::quantize::Grid;
use crate::recorder_panel::wants_light_ink;
use crate::tempo::{MeterMap, TempoMap};

/// The strip along the top: the tracks, and the window's own switches.
pub const STRIP_H: f32 = 26.0;
/// The bar ruler under it, as high as the MIDI editor's.
const RULER_H: f32 = 15.0;
/// The pitch column.
pub const KEYS_W: f32 = 46.0;
/// The strip along the bottom.
pub const FOOT_H: f32 = 98.0;
/// The least of a lane worth drawing when tracks are stacked.
const LANE_MIN_H: f32 = 64.0;
/// The smallest window it can be worked in: the foot's controls in their two
/// rows, and an octave or so over them.
pub const WINDOW_MIN: Vec2 = Vec2::new(640.0, 320.0);
/// How big it opens before a hand has sized it.
pub const WINDOW_SIZE: Vec2 = Vec2::new(980.0, 560.0);

/// The least and the most time across the window, seconds: the MIDI editor's.
const ACROSS_S: (f64, f64) = (0.25, 600.0);
/// The least and the most semitones up it.
const KEYS_SHOWN: (f32, f32) = (6.0, 72.0);
/// How far the hand travels before a press is a drag, points. As far as egui
/// lets a click slip and no nearer (`InputOptions::max_click_dist`, which a
/// test holds it to): with less, one release was the end of a drag and the
/// second click of a pair, and a double click was a pitch put somewhere and
/// a cut.
const DEAD: f32 = 6.0;
/// How near to where it began a drag has come home, points. Less than
/// [`DEAD`], or a semitone was out of reach where a row is as low as that.
const HOME: f32 = 4.0;
/// How much of a note a clip must play for it to be one of the clip's,
/// seconds: a cut on a note's edge is a rounding away from it.
const SLIVER_S: f64 = 1.0e-3;
/// How much of a note's end is the end and not the note, points.
const EDGE: f32 = 6.0;
/// The finest pitch a hand asks for with Alt held, cents.
const FINE_C: i32 = 10;
/// The playhead, in the red every other timeline here draws it in.
const PLAYHEAD: Color32 = Color32::from_rgb(0xE8, 0x3A, 0x4E);

/// **How a thread of this window's says that nobody is waiting for it**,
/// called as the first thing it does. The binary sets it: how much a thread
/// matters is a word with the system, and this crate knows none. Unset, the
/// thread runs as any other does.
pub static QUIETLY: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

// ── words ──────────────────────────────────────────────────────────────────

const SHARPS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLATS: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

/// A pitch class by name.
#[must_use]
pub fn class_word(pc: u8, flats: bool) -> &'static str {
    (if flats { FLATS } else { SHARPS })[usize::from(pc % 12)]
}

/// **A pitch in words**: `A3`, and `A3 +12` for one that far off it.
#[must_use]
pub fn pitch_word(cents: f64, flats: bool) -> String {
    if !cents.is_finite() {
        return String::new();
    }
    let semitone = (cents / 100.0).round();
    let off = (cents - semitone * 100.0).round() as i32;
    let name = class_word(semitone.rem_euclid(12.0) as u8, flats);
    let octave = (semitone / 12.0).floor() as i32 - 1;
    if off == 0 { format!("{name}{octave}") } else { format!("{name}{octave} {off:+}") }
}

/// A key in words: `A minor`.
#[must_use]
pub fn key_word(key: Option<KeyScale>, flats: bool) -> String {
    key.map_or_else(|| "none".to_owned(), |k| format!("{} {}", class_word(k.tonic, flats), mode_word(k.mode)))
}

/// A place in the song as the ruler counts it: `5.2` for the second beat of
/// the fifth bar, `5.2.50` half a beat after it.
fn place_word(song: &Song<'_>, t: f64) -> String {
    let (bar, beat) = song.meter.bar_beat_at_quarter(song.tempo.beat_at_seconds(t.max(0.0)) + 1.0e-6);
    let hundredths = (beat.fract() * 100.0).floor() as i32;
    let on = format!("{}.{}", bar + 1, beat.floor() as i32 + 1);
    if hundredths == 0 { on } else { format!("{on}.{hundredths:02}") }
}

/// A mode as a person writes it. The document's word has a dash in it.
fn mode_word(mode: Mode) -> String {
    mode.word().replace('-', " ")
}

/// The rhythm grid in words, the way the MIDI editor's chip prints it.
#[must_use]
pub fn grid_word(g: &GridSnap, meter: &MeterMap) -> String {
    let sig = meter.sig_at_bar(0);
    let base = crate::arrangement_panel::grid_label_text(g.exp, sig.beats, sig.unit);
    if g.triplet {
        format!("{base}{}T", if base == crate::arrangement_panel::GRID_BAR { " " } else { "" })
    } else if g.swing_pct > 0.0 {
        format!("{base} sw")
    } else {
        base
    }
}

// ── the gestures ───────────────────────────────────────────────────────────

/// **The degree `steps` away from the one nearest `cents`**, cents. With no
/// key every semitone is a degree.
#[must_use]
pub fn step_from(cents: f32, steps: i32, key: Option<&KeyScale>) -> f32 {
    let mut at = (scale::target_c(cents, key) / 100.0).round() as i32;
    let key = key.filter(|k| k.mode != Mode::Chromatic);
    let Some(key) = key else {
        return (at + steps) as f32 * 100.0;
    };
    let way = steps.signum();
    for _ in 0..steps.abs() {
        at += way;
        while !key.has(at.rem_euclid(12) as u8) {
            at += way;
        }
    }
    at as f32 * 100.0
}

/// How many degrees up it is from `a` to `b`, both of them degrees.
fn steps_between(a: f32, b: f32, key: &KeyScale) -> i32 {
    let (lo, hi) = ((a.min(b) / 100.0).round() as i32, (a.max(b) / 100.0).round() as i32);
    let n = (lo + 1..=hi).filter(|s| key.has(s.rem_euclid(12) as u8)).count() as i32;
    if b < a { -n } else { n }
}

/// **What a hand asks of the pitch of some notes.**
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PitchMove {
    /// How far the note under the hand goes, cents.
    pub cents: i32,
    /// For a move that snaps, how many degrees that is, or semitones where
    /// the track has no key: the notes that go along go by as many, and stay
    /// as far off them as they were sung.
    pub steps: Option<(i32, KeyScale)>,
    /// Put where the hand let go and nowhere rounder, so the pitch macro is
    /// told to leave it there.
    pub free: bool,
}

/// What a track without a key counts its steps in: every semitone.
const EVERY_SEMITONE: KeyScale = KeyScale { tonic: 0, mode: Mode::Chromatic };

/// **A drag of a note centred at `from_c`, by `dy_c` cents.** It lands on the
/// key, or on a semitone without one; `free` puts it wherever the hand is.
#[must_use]
pub fn drag_pitch(from_c: f64, dy_c: f64, key: Option<KeyScale>, free: bool) -> PitchMove {
    if free {
        return PitchMove { cents: dy_c.round() as i32, steps: None, free: true };
    }
    let key = key.unwrap_or(EVERY_SEMITONE);
    let to = scale::target_c((from_c + dy_c) as f32, Some(&key));
    let steps = steps_between(scale::target_c(from_c as f32, Some(&key)), to, &key);
    PitchMove { cents: (f64::from(to) - from_c).round() as i32, steps: Some((steps, key)), free: false }
}

/// How far an arrow sends a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    /// A degree of the key, or a semitone without one.
    Step,
    Octave,
    Fine,
}

/// **Apply a move to the pitch of `notes`**; `held` is the one under the hand,
/// if this clip has it. Answers whether anything changed.
pub fn shift_notes(e: &mut ClipEdits, notes: &[usize], held: Option<usize>, m: &PitchMove) -> bool {
    // Notes that go the same way go together: the model holds a group to its
    // furthest reach as one, and one call a note would cost a long selection
    // its square.
    let mut ways: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for &i in notes {
        let Some(r) = e.notes.get(i) else { continue };
        let cents = match m.steps {
            Some((steps, key)) if held != Some(i) => {
                let c = centre_c(r) as f32;
                (step_from(c, steps, Some(&key)) - scale::target_c(c, Some(&key))).round() as i32
            }
            _ => m.cents,
        };
        ways.entry(cents).or_default().push(i);
    }
    let mut changed = false;
    for (cents, notes) in &ways {
        changed |= *cents != 0 && e.shift(notes, *cents);
    }
    if m.free && m.cents != 0 {
        lock(e, notes, true);
    } else if changed && held.is_some() {
        // Snapped by hand onto a degree is where the macro would aim too.
        lock(e, notes, false);
    }
    changed
}

/// Say of `notes` that they are where a hand put them, or take that back.
fn lock(e: &mut ClipEdits, notes: &[usize], on: bool) {
    for &i in notes {
        if let Some(r) = e.notes.get_mut(i) {
            r.flags = if on { r.flags | TARGET_LOCKED } else { r.flags & !TARGET_LOCKED };
        }
    }
}

/// **An arrow up or down**, on each note by itself.
pub fn nudge_pitch(e: &mut ClipEdits, notes: &[usize], up: bool, arrow: Arrow, key: Option<KeyScale>) -> bool {
    let way = if up { 1 } else { -1 };
    let m = match arrow {
        Arrow::Step => PitchMove { cents: 100 * way, steps: key.filter(|k| k.mode != Mode::Chromatic).map(|k| (way, k)), free: false },
        Arrow::Octave => PitchMove { cents: 1200 * way, steps: None, free: false },
        Arrow::Fine => PitchMove { cents: FINE_C * way, steps: None, free: true },
    };
    shift_notes(e, notes, None, &m)
}

/// A note's centre with the hand's own shift in it, cents.
fn centre_c(r: &NoteRow) -> f64 {
    f64::from(r.centre_mc) / 1000.0 + f64::from(r.shift_c)
}

/// **Where a clip's frames are heard**, for edits that count at a rate of
/// their own: a document written at another rate than the decode's is read
/// through this and never rescaled.
#[derive(Clone, Copy)]
pub struct Heeds<'a> {
    pub map: &'a ClipMap,
    /// The rate the map counts at: the analysis's.
    pub rate: u32,
}

impl Heeds<'_> {
    fn ratio(&self, e: &ClipEdits) -> f64 {
        f64::from(self.rate.max(1)) / f64::from(e.rate.max(1))
    }

    /// When frame `f` of `e` is heard, seconds of the song.
    #[must_use]
    pub fn heard(&self, e: &ClipEdits, f: f64) -> f64 {
        self.map.heard_s(f * self.ratio(e))
    }

    /// Which frame of `e` is heard at `t`, never before the file's first.
    #[must_use]
    pub fn frame(&self, e: &ClipEdits, t: f64) -> f64 {
        (self.map.src_frame(t) / self.ratio(e)).max(0.0)
    }
}

/// Where the hand has put a note's vowel, in the edits' own frames. The
/// consonant before it always plays at its own speed.
fn vowel_at(r: &NoteRow) -> u64 {
    r.t_start + (r.vowel - r.start)
}

/// **How far a drag of `dt` seconds carries something heard at `from`**: onto
/// the nearest line of `grid`, or exactly as far as the hand went without one.
#[must_use]
pub fn drag_time(from: f64, dt: f64, grid: Option<&Grid>) -> f64 {
    let to = from + dt;
    grid.map_or(to, |g| g.nearest(to)) - from
}

/// **Move notes by `dt` heard seconds**, lengths kept. `held` is the one the
/// distance was measured on, else the first of them.
pub fn move_by(e: &mut ClipEdits, notes: &[usize], held: Option<usize>, dt: f64, at: Heeds<'_>) -> bool {
    let Some(r) = held.or(notes.first().copied()).and_then(|i| e.notes.get(i)) else {
        return false;
    };
    let from = vowel_at(r) as f64;
    let to = at.frame(e, at.heard(e, from) + dt);
    let d = (to - from).round() as i64;
    d != 0 && e.move_notes(notes, d)
}

/// **Drag a note's front edge by `dt` heard seconds**: the vowel is what lands
/// on the grid, because the vowel is where the beat is heard.
pub fn drag_start(e: &mut ClipEdits, i: usize, dt: f64, at: Heeds<'_>) -> bool {
    let Some(r) = e.notes.get(i) else { return false };
    let lead = r.vowel - r.start;
    let to = at.frame(e, at.heard(e, vowel_at(r) as f64) + dt).round() as u64;
    dt != 0.0 && e.set_start(i, to.saturating_sub(lead))
}

/// **Drag a note's back edge by `dt` heard seconds.**
pub fn drag_end(e: &mut ClipEdits, i: usize, dt: f64, at: Heeds<'_>) -> bool {
    let Some(r) = e.notes.get(i) else { return false };
    let to = at.frame(e, at.heard(e, r.t_end as f64) + dt).round() as u64;
    dt != 0.0 && e.set_end(i, to)
}

/// **Slice note `i` at source frame `at` of the analysis.**
pub fn slice_at(e: &mut ClipEdits, a: &Analysis, i: usize, at: f64) -> bool {
    let at = (at * f64::from(e.rate.max(1)) / f64::from(a.rate.max(1))).round().max(0.0);
    e.slice(a, i, at as u64)
}

/// **Join**: each run of notes that follow each other becomes one, and a note
/// on its own takes the one after it. Answers which notes they became.
pub fn join(e: &mut ClipEdits, a: &Analysis, notes: &[usize]) -> Option<Vec<usize>> {
    let mut runs: Vec<Span<usize>> = Vec::new();
    for &i in notes.iter().filter(|i| **i < e.notes.len()) {
        match runs.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            Some(r) if r.end > i => {}
            _ => runs.push(i..i + 1),
        }
    }
    if let [only] = &mut runs[..] {
        if only.len() == 1 && only.end < e.notes.len() {
            only.end += 1;
        }
    }
    let mut made = Vec::new();
    let mut gone = 0;
    for r in runs.into_iter().filter(|r| r.len() > 1) {
        for _ in 1..r.len() {
            if e.join(a, r.start - gone) {
                continue;
            }
            return None;
        }
        made.push(r.start - gone);
        gone += r.len() - 1;
    }
    (!made.is_empty()).then_some(made)
}

/// **Delete marks the notes as not notes, and again brings them back.** With
/// some of each, the press marks: it never does two things at once.
pub fn toggle_not_a_note(e: &mut ClipEdits, notes: &[usize]) -> bool {
    let all = notes.iter().filter_map(|i| e.notes.get(*i)).all(|r| r.flags & NOT_A_NOTE != 0);
    e.mark_not_note(notes, !all)
}

/// The three macros, in the order the window has them.
const MACROS: [Macro; 3] = [Macro::Center, Macro::Correct, Macro::Quantize];

/// A percentage as it is written: a whole one.
fn whole(p: f32) -> f32 {
    (p * 100.0).round() / 100.0
}

/// The percentage one note is under: its own, or its track's.
fn asked(r: &NoteRow, track: &TrackMacros, which: Macro) -> f32 {
    let own = r.ovr.unwrap_or_default();
    match which {
        Macro::Center => own.center.unwrap_or(track.center),
        Macro::Correct => own.correct.unwrap_or(track.correct),
        Macro::Quantize => own.quantize.unwrap_or(track.quantize),
    }
}

/// One of the track's three percentages.
fn percent(m: &mut TrackMacros, which: Macro) -> &mut f32 {
    match which {
        Macro::Center => &mut m.center,
        Macro::Correct => &mut m.correct,
        Macro::Quantize => &mut m.quantize,
    }
}

/// Whether anything of `e` under `m` is asked to have its drift flattened.
fn corrects(e: &ClipEdits, m: &TrackMacros) -> bool {
    e.notes.iter().any(|r| asked(r, m, Macro::Correct) > 0.0)
}

// ── what is picked ─────────────────────────────────────────────────────────

/// **The selected notes**, by clip. An index is a place in that clip's rows,
/// so it does not outlive a slice, a join or an undo that changes their count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection(BTreeMap<u64, BTreeSet<usize>>);

impl Selection {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.values().map(BTreeSet::len).sum()
    }

    #[must_use]
    pub fn has(&self, clip: u64, note: usize) -> bool {
        self.0.get(&clip).is_some_and(|n| n.contains(&note))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// This note and no other.
    pub fn only(&mut self, clip: u64, note: usize) {
        self.set(clip, [note]);
    }

    /// These notes of one clip and nothing else.
    pub fn set(&mut self, clip: u64, notes: impl IntoIterator<Item = usize>) {
        self.0 = BTreeMap::from([(clip, notes.into_iter().collect::<BTreeSet<_>>())]);
        self.0.retain(|_, n| !n.is_empty());
    }

    pub fn add(&mut self, clip: u64, note: usize) {
        self.0.entry(clip).or_default().insert(note);
    }

    pub fn toggle(&mut self, clip: u64, note: usize) {
        let notes = self.0.entry(clip).or_default();
        if !notes.remove(&note) {
            notes.insert(note);
        }
        self.0.retain(|_, n| !n.is_empty());
    }

    /// The notes of one clip, in order.
    #[must_use]
    pub fn of(&self, clip: u64) -> Vec<usize> {
        self.0.get(&clip).map(|n| n.iter().copied().collect()).unwrap_or_default()
    }

    pub fn clips(&self) -> impl Iterator<Item = u64> + '_ {
        self.0.keys().copied()
    }

    /// Let go of what is no longer there.
    fn retain(&mut self, mut keep: impl FnMut(u64, usize) -> bool) {
        for (clip, notes) in &mut self.0 {
            notes.retain(|n| keep(*clip, *n));
        }
        self.0.retain(|_, n| !n.is_empty());
    }
}

// ── what is known of a clip ────────────────────────────────────────────────

/// **One note as it is drawn**: seconds of the song and cents, as it was sung
/// and as the plan has it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// Where the note, its vowel and its end were sung.
    pub sung: [f64; 3],
    /// Where the plan puts them.
    pub to: [f64; 3],
    pub sung_c: f64,
    pub to_c: f64,
    /// Where the pitch macro would take it.
    pub target_c: f64,
    /// How loud it was sung, 0 to 1.
    pub level: f32,
    /// Marked as not a note.
    pub ghost: bool,
}

impl Bar {
    fn moved(&self) -> bool {
        (self.to_c - self.sung_c).abs() > 0.5 || self.sung.iter().zip(&self.to).any(|(a, b)| (a - b).abs() > 1.0e-3)
    }
}

/// What a scene was worked out from. Anything in here moving is a new plan.
#[derive(Clone, PartialEq)]
struct Seen {
    entry: Option<Value>,
    place: (f64, f64, f64, u32),
    warp: Vec<(u64, u64)>,
    macros: TrackMacros,
    /// The tempo and the meter, by the panel's count of their changes.
    maps: u64,
    /// The draft in the hand, by the panel's count of its changes; 0 for none.
    draft: u64,
    warm: bool,
    /// The frame of the panel's this was found true on ([`Maps::frame`]).
    frame: u64,
}

/// **What is known of one clip**: its edits, what the plan makes of them, and
/// where every note of it is drawn. Kept while its inputs stand.
pub struct Scene {
    seen: Option<Seen>,
    analysis: Arc<Analysis>,
    /// As the document has them, or the untouched notes of a clip with none.
    pub edits: ClipEdits,
    /// The document's entry was written by a newer build: drawn as it was
    /// sung, and not to be touched.
    pub newer: bool,
    pub map: ClipMap,
    pub plan: Plan,
    moved: melody::Points,
    pub bars: Vec<Bar>,
    levels: Vec<((u64, u64), f32)>,
    drifts: Drifts,
    /// The drifts are for this analysis's curves, so a plan with correction in
    /// it costs a fraction of a millisecond.
    warm: bool,
}

/// Whether two analyses are of the same curves, by where they are kept.
fn same_curves(a: &Analysis, b: &Analysis) -> bool {
    Arc::ptr_eq(&a.f0_cents, &b.f0_cents) && Arc::ptr_eq(&a.voiced, &b.voiced) && Arc::ptr_eq(&a.energy_db, &b.energy_db)
}

/// **What centering and the hand ask of a whole note**, cents: the plan's own
/// rule for it, which a test holds this to.
fn whole_shift(r: &NoteRow, m: &TrackMacros, baked: bool) -> f64 {
    if r.flags & NOT_A_NOTE != 0 {
        return 0.0;
    }
    let shift = f64::from(r.shift_c);
    let p = f64::from(asked(r, m, Macro::Center));
    if baked || p == 0.0 || r.flags & TARGET_LOCKED != 0 {
        return shift;
    }
    let c = centre_c(r);
    shift + p * (f64::from(scale::target_c(c as f32, m.key.as_ref())) - c)
}

/// How loud the hops of a note are, 0 to 1 over the forty decibels under
/// which a voice is a whisper.
fn level_of(a: &Analysis, start: u64, end: u64) -> f32 {
    let db = a.energy_db.get(a.hops_in(start, end)).unwrap_or_default();
    if db.is_empty() {
        return 0.5;
    }
    let mean = db.iter().map(|d| f32::from(*d).max(-90.0)).sum::<f32>() / db.len() as f32;
    ((mean + 50.0) / 40.0).clamp(0.0, 1.0)
}

/// The song's maps, and how many times they have changed.
#[derive(Clone, Copy)]
struct Maps<'a> {
    tempo: &'a TempoMap,
    meter: &'a MeterMap,
    count: u64,
    /// The panel's count of its frames. The document cannot change inside one,
    /// so a clip's entry is compared once in each and not once a refresh: the
    /// comparison is of every note the clip has.
    frame: u64,
}

impl Scene {
    fn new(clip: &ArrClip, analysis: &Arc<Analysis>) -> Self {
        Self {
            seen: None,
            analysis: Arc::clone(analysis),
            edits: ClipEdits::snapshot_from(analysis),
            newer: false,
            map: ClipMap::new(clip, analysis.rate, analysis.frames),
            plan: Plan::default(),
            moved: melody::Points::default(),
            bars: Vec::new(),
            levels: Vec::new(),
            drifts: Drifts::default(),
            warm: false,
        }
    }

    /// Where this clip's edits are heard.
    #[must_use]
    pub fn heeds(&self) -> Heeds<'_> {
        Heeds { map: &self.map, rate: self.analysis.rate }
    }

    /// Bring it up to date with its inputs, doing nothing when they stand.
    fn refresh(
        &mut self,
        clip: &ArrClip,
        analysis: &Arc<Analysis>,
        macros: &TrackMacros,
        maps: Maps<'_>,
        draft: Option<(&ClipEdits, u64)>,
    ) {
        let entry = clip.extra.get(melody::KEY);
        let heard = same_curves(&self.analysis, analysis) && Arc::ptr_eq(&self.analysis.notes, &analysis.notes);
        let place = (clip.start_s, clip.offset_s, clip.stretch, clip.warp_rate);
        let count = draft.map_or(0, |d| d.1);
        let read = heard && self.seen.as_ref().is_some_and(|s| s.frame == maps.frame || s.entry.as_ref() == entry);
        if let Some(s) = self.seen.as_mut().filter(|_| read) {
            s.frame = maps.frame;
            let stands = s.place == place
                && s.warp == clip.warp
                && s.macros == *macros
                && (s.maps, s.draft, s.warm) == (maps.count, count, self.warm);
            if stands {
                return;
            }
        }
        if !heard {
            self.warm &= same_curves(&self.analysis, analysis);
            self.analysis = Arc::clone(analysis);
            self.levels.clear();
        }
        let entry = if read {
            self.seen.take().and_then(|s| s.entry)
        } else {
            let read = melody::edits(clip);
            self.newer = melody::is_newer(entry, read.is_some());
            self.edits = melody::shown(read, analysis);
            entry.cloned()
        };
        self.map = ClipMap::new(clip, analysis.rate, analysis.frames);
        self.seen = Some(Seen {
            entry,
            place,
            warp: clip.warp.clone(),
            macros: macros.clone(),
            maps: maps.count,
            draft: count,
            warm: self.warm,
            frame: maps.frame,
        });
        let rows = draft.map_or(&self.edits, |d| d.0);
        self.plan = if self.newer {
            Plan::default()
        } else if self.warm || macros.vibrato == VibratoMode::Flatten || !corrects(rows, macros) {
            melody::plan_of(&mut self.drifts, clip, Some(rows), analysis, macros, maps.tempo, maps.meter)
        } else {
            // The drifts are being worked out beside us. Until they are here
            // the plan is drawn without what they are for, which is a curve
            // that is not flattened yet and not a window that stands still.
            let mut rows = rows.clone();
            for own in rows.notes.iter_mut().filter_map(|r| r.ovr.as_mut()) {
                own.correct = None;
            }
            let macros = TrackMacros { correct: 0.0, ..macros.clone() };
            melody::plan_of(&mut self.drifts, clip, Some(&rows), analysis, &macros, maps.tempo, maps.meter)
        };
        self.moved = melody::moved(&self.plan, analysis.frames);
        let rows = draft.map_or(&self.edits, |d| d.0);
        let k = f64::from(analysis.rate.max(1)) / f64::from(rows.rate.max(1));
        let spans = self.levels.len() == rows.notes.len()
            && self.levels.iter().zip(&rows.notes).all(|(l, r)| l.0 == (r.start, r.end));
        if !spans {
            let at = |f: u64| (f as f64 * k).round() as u64;
            self.levels = rows.notes.iter().map(|r| ((r.start, r.end), level_of(analysis, at(r.start), at(r.end)))).collect();
        }
        self.bars.clear();
        self.bars.extend(rows.notes.iter().zip(&self.levels).map(|(r, l)| {
            let at = [r.start, r.vowel, r.end].map(|f| f as f64 * k);
            let sung_c = f64::from(r.centre_mc) / 1000.0;
            let shift = if self.newer { 0.0 } else { whole_shift(r, macros, rows.baked) };
            Bar {
                sung: at.map(|f| self.map.heard_s(f)),
                to: at.map(|f| self.map.heard_s(self.moved.at(f))),
                sung_c,
                to_c: sung_c + shift,
                target_c: if r.flags & TARGET_LOCKED != 0 {
                    centre_c(r)
                } else {
                    f64::from(scale::target_c(centre_c(r) as f32, macros.key.as_ref()))
                },
                level: l.1,
                ghost: r.flags & NOT_A_NOTE != 0,
            }
        }));
    }

    /// The bars that could be seen between two seconds of the clip's first
    /// pass: they are in order, sung and moved alike.
    fn bars_in(&self, from: f64, to: f64) -> Span<usize> {
        let a = self.bars.partition_point(|b| b.sung[2].max(b.to[2]) < from);
        let b = self.bars.partition_point(|b| b.sung[0].min(b.to[0]) <= to);
        a..b.max(a)
    }

    /// **The notes one pass of the clip plays** between two seconds of the
    /// song, where the plan has put them. A trim leaves the rest of the file's
    /// notes in the scene, before the pass and after it, neither drawn nor
    /// heard.
    fn played(&self, (by, start, end): (f64, f64, f64), from: f64, to: f64) -> impl Iterator<Item = usize> + '_ {
        let (t0, t1) = (start.max(from) - by + SLIVER_S, end.min(to) - by - SLIVER_S);
        self.bars_in(t0, t1).filter(move |i| self.bars[*i].to[2] > t0 && self.bars[*i].to[0] < t1)
    }

    /// How far the plan moves the pitch at a hop, cents.
    fn delta_at(&self, hop: usize) -> f32 {
        let h = hop as u64;
        let i = self.plan.pitch.partition_point(|r| r.hop0 + r.delta_c.len() as u64 <= h);
        self.plan.pitch.get(i).filter(|r| r.hop0 <= h).map_or(0.0, |r| r.delta_c[(h - r.hop0) as usize])
    }
}

/// **The times a clip is played**, as what to add to its first pass and the
/// seconds that pass lasts. A clip that does not loop has the one.
fn passes(clip: &ArrClip, from: f64, to: f64) -> impl Iterator<Item = (f64, f64, f64)> {
    let (start, end) = (clip.start_s, clip.start_s + clip.len_s);
    let every = if clip.loop_s.is_finite() && clip.loop_s > 1.0e-6 { clip.loop_s } else { f64::INFINITY };
    let first = if every.is_finite() { ((from - start) / every).floor().max(0.0) } else { 0.0 };
    let mut k = first;
    std::iter::from_fn(move || {
        let by = if every.is_finite() { k * every } else { 0.0 };
        let (a, b) = (start + by, (start + by + every).min(end));
        k += 1.0;
        (k <= first + 1.0 || every.is_finite()).then_some(())?;
        (a < end && a <= to).then_some((by, a, b))
    })
}

// ── where things are ───────────────────────────────────────────────────────

/// The pitches a lane shows: the top edge, and how many rows of a semitone
/// reach from there to the foot of it. A row is as far either side of its
/// pitch, so a note sung true sits in the middle of one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    pub top: f32,
    pub keys: f32,
}

impl Default for Axis {
    fn default() -> Self {
        Self { top: 72.0, keys: 24.0 }
    }
}

impl Axis {
    /// **What fills the height with these notes**, a little room above and
    /// below, and never so near that a note is a wall.
    fn fit(low_c: f64, high_c: f64) -> Self {
        if low_c > high_c {
            return Self::default();
        }
        let keys = (((high_c - low_c) / 100.0) as f32 + 3.0).clamp(10.0, KEYS_SHOWN.1);
        let mid = ((low_c + high_c) / 200.0) as f32;
        Self { top: mid + keys * 0.5, keys }
    }

    fn held(self) -> Self {
        let keys = self.keys.clamp(KEYS_SHOWN.0, KEYS_SHOWN.1);
        Self { top: self.top.clamp(keys, 128.0), keys }
    }
}

/// **The height of tracks laid over each other**: the picked one's notes, and
/// any other track's that leave those most of it, the nearest first. Fitted to
/// the picked one alone, a harmony over it opened half out of sight.
fn over_each_other(mine: (f64, f64), tracks: &[(TrackId, f64, f64)]) -> Axis {
    let wide = |(low, high): (f64, f64)| Axis::fit(low, high).keys;
    let mut all: Vec<(f64, f64)> = tracks.iter().map(|t| (t.1.min(mine.0), t.2.max(mine.1))).collect();
    all.sort_by(|a, b| wide(*a).total_cmp(&wide(*b)));
    let fits = |at: &(f64, f64), more: &(f64, f64)| {
        let both = (at.0.min(more.0), at.1.max(more.1));
        (wide(both) * 0.6 <= wide(mine)).then_some(both)
    };
    let (low, high) = all.iter().fold(mine, |at, more| fits(&at, more).unwrap_or(at));
    Axis::fit(low, high).held()
}

/// The part of the song across the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub start_s: f64,
    pub len_s: f64,
}

impl View {
    fn end_s(&self) -> f64 {
        self.start_s + self.len_s
    }

    fn zoom(&mut self, factor: f64, about: f64) {
        let len = (self.len_s * factor).clamp(ACROSS_S.0, ACROSS_S.1);
        self.start_s = (about - (about - self.start_s) * len / self.len_s.max(1.0e-9)).max(0.0);
        self.len_s = len;
    }
}

/// One lane: its pitch column and its notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneRect {
    pub keys: Rect,
    pub roll: Rect,
}

/// **Where everything is**, for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub panel: Rect,
    pub strip: Rect,
    pub ruler: Rect,
    pub lanes: Vec<LaneRect>,
    pub foot: Rect,
    pub close: Rect,
    pub grid: Rect,
    pub snap: Rect,
    /// The overlay's other half; no room at all while there is one track.
    pub stack: Rect,
}

impl Layout {
    /// `lanes` is how many tracks are stacked, one for an overlay; `several`
    /// whether there is anything to stack.
    #[must_use]
    pub fn new(rect: Rect, lanes: usize, several: bool) -> Self {
        let mut l = Self {
            panel: rect,
            strip: Rect::NOTHING,
            ruler: Rect::NOTHING,
            lanes: Vec::new(),
            foot: Rect::NOTHING,
            close: Rect::NOTHING,
            grid: Rect::NOTHING,
            snap: Rect::NOTHING,
            stack: Rect::NOTHING,
        };
        if !rect.is_positive() || rect.width() < 160.0 || rect.height() < 120.0 {
            return l;
        }
        l.strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), STRIP_H));
        let foot = FOOT_H.min(rect.height() * 0.4);
        l.foot = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - foot), rect.max);
        let mut right = l.strip.right() - 6.0;
        let mut chip = |w: f32| {
            let r = Rect::from_min_size(Pos2::new(right - w, l.strip.top() + 4.0), Vec2::new(w, STRIP_H - 8.0));
            right -= w + 5.0;
            r
        };
        l.close = chip(18.0);
        l.grid = chip(50.0);
        l.snap = chip(42.0);
        if several {
            l.stack = chip(48.0);
        }
        l.ruler = Rect::from_min_size(
            Pos2::new(rect.left() + KEYS_W, l.strip.bottom()),
            Vec2::new(rect.width() - KEYS_W, RULER_H),
        );
        let body = Rect::from_min_max(Pos2::new(rect.left(), l.ruler.bottom()), Pos2::new(rect.right(), l.foot.top()));
        let n = lanes.max(1);
        let h = body.height() / n as f32;
        for i in 0..n {
            let top = body.top() + h * i as f32;
            // A hair between two lanes, so one track's low notes are not
            // another's high ones.
            let foot = if i + 1 == n { body.bottom() } else { top + h - 2.0 };
            l.lanes.push(LaneRect {
                keys: Rect::from_min_max(Pos2::new(body.left(), top), Pos2::new(body.left() + KEYS_W, foot)),
                roll: Rect::from_min_max(Pos2::new(body.left() + KEYS_W, top), Pos2::new(body.right(), foot)),
            });
        }
        l
    }

    /// How many stacked lanes there is room for.
    fn lanes_that_fit(rect: Rect) -> usize {
        let foot = FOOT_H.min(rect.height() * 0.4);
        (((rect.height() - STRIP_H - RULER_H - foot) / LANE_MIN_H).floor() as usize).max(1)
    }
}

/// **One lane with a view on it**: seconds and cents to points, and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub at: LaneRect,
    pub axis: Axis,
    pub view: View,
}

impl Stage {
    #[must_use]
    pub fn x_of(&self, t: f64) -> f32 {
        let r = self.at.roll;
        r.left() + ((t - self.view.start_s) / self.view.len_s.max(1.0e-9) * f64::from(r.width())) as f32
    }

    #[must_use]
    pub fn t_at(&self, x: f32) -> f64 {
        let r = self.at.roll;
        self.view.start_s + f64::from((x - r.left()) / r.width().max(1.0)) * self.view.len_s
    }

    /// The height of one semitone's row.
    #[must_use]
    pub fn row_h(&self) -> f32 {
        self.at.roll.height() / self.axis.keys.max(1.0)
    }

    #[must_use]
    pub fn y_of(&self, cents: f64) -> f32 {
        self.at.roll.top() + (self.axis.top - (cents / 100.0) as f32) * self.row_h()
    }

    #[must_use]
    pub fn c_at(&self, y: f32) -> f64 {
        f64::from(self.axis.top - (y - self.at.roll.top()) / self.row_h().max(1.0e-3)) * 100.0
    }

    fn px_per_s(&self) -> f64 {
        f64::from(self.at.roll.width()) / self.view.len_s.max(1.0e-9)
    }

    /// **A note's bar** between two seconds, `by` seconds along (a looped
    /// clip's later passes): centred on its pitch, as thick as it was loud.
    #[must_use]
    pub fn bar(&self, t0: f64, t1: f64, by: f64, cents: f64, level: f32) -> Rect {
        let h = (self.row_h() * (0.34 + 0.50 * level)).clamp(4.0, 24.0);
        let (x0, x1) = (self.x_of(t0 + by), self.x_of(t1 + by));
        let y = self.y_of(cents);
        Rect::from_min_max(Pos2::new(x0, y - h * 0.5), Pos2::new(x1.max(x0 + 1.0), y + h * 0.5))
    }
}

/// Which part of a note is under the hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Start,
    Body,
    End,
}

/// **The note under a point**, where the plan has put it, and which part of
/// it. A small note is given room around it, and one too short to have ends
/// is all body.
#[must_use]
pub fn note_at(stage: &Stage, clip: &ArrClip, bars: &Scene, p: Pos2) -> Option<(usize, Part)> {
    if !stage.at.roll.contains(p) {
        return None;
    }
    let t = stage.t_at(p.x);
    let slop = f64::from(EDGE * 0.5) / stage.px_per_s();
    let mut best: Option<(f32, usize, Part)> = None;
    for (by, from, to) in passes(clip, t, t) {
        if t < from || t > to {
            continue;
        }
        for i in bars.bars_in(t - by - slop, t - by + slop) {
            let b = &bars.bars[i];
            let r = stage.bar(b.to[0], b.to[2], by, b.to_c, b.level);
            let reach = (r.height() * 0.5).max(6.0);
            let away = (p.y - r.center().y).abs();
            // A shared edge belongs to the note the hand is over, so being
            // past the end of one counts against it.
            let past = (r.left() - p.x).max(p.x - r.right()).max(0.0);
            if away > reach || past > EDGE * 0.5 {
                continue;
            }
            let edge = EDGE.min(r.width() * 0.25);
            let part = if r.width() < 12.0 {
                Part::Body
            } else if p.x < r.left() + edge {
                Part::Start
            } else if p.x > r.right() - edge {
                Part::End
            } else {
                Part::Body
            };
            let score = away + past * 8.0;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, i, part));
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

// ── the painting ───────────────────────────────────────────────────────────

/// **The theme, as this window wears it.** The MIDI editor's own three roles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dress {
    pub fx_strip: Color32,
    pub meter_bg: Color32,
    /// The digits of a reading: the scope's ink.
    pub lcd: Color32,
    pub dark: bool,
}

impl Dress {
    fn face(&self) -> Color32 {
        roll_face(self.fx_strip, self.meter_bg, self.dark)
    }

    /// The window's ink, for the grip in its corner too.
    #[must_use]
    pub fn ink(&self) -> Color32 {
        panel_ink(self.fx_strip, self.meter_bg, self.dark)
    }

    /// The two strips' ground, a step under the notes'.
    fn strip(&self) -> Color32 {
        face::lerp(self.face(), Color32::BLACK, if wants_light_ink(self.face()) { 0.26 } else { 0.10 })
    }

    fn style(&self) -> FaceStyle {
        FaceStyle::new(self.strip(), self.lcd, self.meter_bg)
    }
}

/// One track, as the window needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub lane: usize,
    pub name: String,
    pub color: Color32,
    pub frozen: bool,
    /// Melody is seated here and in circuit.
    pub live: bool,
}

/// **The song as the window reads it**, borrowed for a frame.
pub struct Song<'a> {
    pub arrangement: &'a Arrangement,
    /// Every track with a Melody on it, in the desk's order.
    pub tracks: &'a [Track],
    pub heard: &'a HashMap<u64, Heard>,
    pub infos: &'a HashMap<u64, ClipInfo>,
    pub tempo: &'a TempoMap,
    pub meter: &'a MeterMap,
    pub at_s: f64,
    /// The transport is not standing: it plays, records or counts in.
    pub rolls: bool,
    /// What came of the note that is held.
    pub sounding: &'a Sounding,
    pub flats: bool,
    pub dress: Dress,
}

impl Song<'_> {
    fn track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The audio clips of one lane.
    fn clips_of(&self, lane: usize) -> impl Iterator<Item = &ArrClip> {
        self.arrangement.clips.iter().filter(move |c| c.lane == lane && c.kind == ClipKind::Audio)
    }

    fn analysis(&self, clip: u64) -> Option<&Arc<Analysis>> {
        self.heard.get(&clip).and_then(|h| h.analysis.as_ref())
    }
}

fn is_black(semitone: i32) -> bool {
    matches!(semitone.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

fn font(size: f32) -> FontId {
    FontId::new(size, crate::fonts::courier())
}

/// A track's colour, moved off the ground until it can be seen on it.
fn seen_on(color: Color32, ground: Color32) -> Color32 {
    velocity_hue(color, color, ground, 0)
}

/// **The pitch column and the rows behind the notes.** The rows a note may
/// land on are the lit ones: the key's degrees, or the white keys without one.
fn paint_rows(p: &Painter, st: &Stage, key: Option<KeyScale>, song: &Song<'_>) {
    let (face, ink) = (song.dress.face(), song.dress.ink());
    let key = key.filter(|k| k.mode != Mode::Chromatic);
    let shade = Color32::from_black_alpha(if wants_light_ink(face) { 56 } else { 22 });
    let h = st.row_h();
    let (keys, roll) = (st.at.keys, st.at.roll);
    let top = (st.axis.top + 0.5).ceil() as i32;
    for s in (top - st.axis.keys.ceil() as i32 - 1..=top).filter(|s| (0..=127).contains(s)) {
        let y0 = st.y_of(f64::from(s) * 100.0 + 50.0);
        let (a, b) = (y0.max(roll.top()), (y0 + h).min(roll.bottom()));
        if b <= a {
            continue;
        }
        let pc = s.rem_euclid(12) as u8;
        let on = key.map_or(!is_black(s), |k| k.has(pc));
        let row = |r: Rect| Rect::from_min_max(Pos2::new(r.left(), a), Pos2::new(r.right(), b));
        if !on {
            p.rect_filled(row(roll), 0.0, shade);
        }
        let home = key.map_or(pc == 0, |k| k.tonic % 12 == pc);
        if home {
            p.rect_filled(row(roll), 0.0, ink.gamma_multiply(0.05));
        }
        let plate = key_plate(is_black(s), face, ink);
        let plate = if on { plate } else { face::lerp(face, plate, 0.45) };
        p.rect_filled(row(keys), 0.0, plate);
        if h >= 3.0 {
            p.line_segment(
                [Pos2::new(keys.left(), b), Pos2::new(keys.right(), b)],
                Stroke::new(1.0_f32, Color32::from_black_alpha(60)),
            );
        }
        // Every row by name when there is room, else the one it is counted
        // from: home, or C.
        if h >= 11.0 || (home && h >= 6.0) {
            let word = pitch_word(f64::from(s) * 100.0, song.flats);
            p.text(
                Pos2::new(keys.right() - 4.0, (y0 + h * 0.5).clamp(a, b)),
                Align2::RIGHT_CENTER,
                word,
                font((h * 0.7).clamp(6.5, 10.0)),
                plate_ink(plate),
            );
        }
    }
    p.line_segment([keys.right_top(), keys.right_bottom()], Stroke::new(1.0_f32, ink.gamma_multiply(0.4)));
}

/// The window's grid through the notes, a bar line heavier than the rest.
fn paint_grid(p: &Painter, st: &Stage, grid: Option<&Grid>, ink: Color32) {
    let Some(grid) = grid else { return };
    // Lines closer than a few points are a wash and not a grid.
    let step = grid.step_at(st.view.start_s) * st.px_per_s();
    let roll = st.at.roll;
    grid.lines(st.view.start_s.max(0.0), st.view.end_s(), |t, bar| {
        let x = st.x_of(t);
        if (bar || step >= 5.0) && roll.x_range().contains(x) {
            p.line_segment(
                [Pos2::new(x, roll.top()), Pos2::new(x, roll.bottom())],
                Stroke::new(1.0_f32, ink.gamma_multiply(if bar { 0.26 } else { 0.09 })),
            );
        }
    });
}

/// **The bar ruler**: the MIDI editor's, bars numbered and beats between them
/// where they have the room.
fn paint_ruler(p: &Painter, l: &Layout, st: &Stage, song: &Song<'_>, ink: Color32) {
    let r = l.ruler;
    p.rect_filled(Rect::from_min_max(Pos2::new(l.panel.left(), r.top()), r.max), 0.0, Color32::from_black_alpha(70));
    let bar_at = |n: u32| song.tempo.seconds_at_beat(song.meter.quarter_at_bar(n));
    let bar_of = |t: f64| song.meter.bar_beat_at_quarter(song.tempo.beat_at_seconds(t.max(0.0))).0;
    let end = st.view.end_s();
    let (first, last) = (bar_of(st.view.start_s), bar_of(end));
    let bar = (bar_at(last.saturating_add(1)) - bar_at(first)) / f64::from(last.saturating_sub(first).saturating_add(1));
    if bar <= 0.0 {
        return;
    }
    let mut step = 1u32;
    while bar * f64::from(step) * st.px_per_s() < 44.0 && step < 1 << 16 {
        step *= 2;
    }
    let tick = |x: f32, h: f32, at: f32| {
        p.line_segment([Pos2::new(x, r.bottom() - h), Pos2::new(x, r.bottom())], Stroke::new(1.0_f32, ink.gamma_multiply(at)));
    };
    let mut n = first / step * step;
    for _ in 0..4_096 {
        let t = bar_at(n);
        if t > end {
            break;
        }
        let x = st.x_of(t);
        if r.x_range().contains(x) {
            tick(x, 4.0, 0.6);
            p.text(Pos2::new(x + 3.0, r.top() + 1.0), Align2::LEFT_TOP, format!("{}", n + 1), font(9.0), ink.gamma_multiply(0.6));
        }
        let sig = song.meter.sig_at_bar(n);
        let beats = u32::from(sig.beats.max(1));
        let each = (bar_at(n.saturating_add(1)) - t) * st.px_per_s() / f64::from(beats);
        if step == 1 && each >= 26.0 {
            let q = song.meter.quarter_at_bar(n);
            for b in 1..beats {
                let x = st.x_of(song.tempo.seconds_at_beat(q + f64::from(b) * 4.0 / f64::from(sig.unit.max(1))));
                if r.x_range().contains(x) {
                    tick(x, 2.5, 0.35);
                    let word = format!("{}.{}", n + 1, b + 1);
                    p.text(Pos2::new(x + 2.0, r.top() + 2.5), Align2::LEFT_TOP, word, font(7.0), ink.gamma_multiply(0.42));
                }
            }
        }
        n = n.saturating_add(step);
    }
}

/// The clip's waveform, faint, one mesh and one column a point.
fn paint_wave(p: &Painter, st: &Stage, clip: &ArrClip, info: &ClipInfo, ink: Color32) {
    let Some(peaks) = info.peaks.as_ref() else { return };
    let roll = st.at.roll;
    let x0 = st.x_of(clip.start_s).max(roll.left()).floor();
    let x1 = st.x_of(clip.start_s + clip.len_s).min(roll.right());
    let dt = 1.0 / st.px_per_s();
    let (mid, half) = (roll.center().y, roll.height() * 0.42);
    let looped = clip.loop_s.is_finite() && clip.loop_s > 1.0e-6;
    let mut mesh = egui::epaint::Mesh::default();
    let mut x = x0;
    let mut open = false;
    while x <= x1 {
        let into = st.t_at(x) - clip.start_s;
        if (0.0..clip.len_s).contains(&into) {
            let src = clip.offset_s + if looped { into.rem_euclid(clip.loop_s) } else { into };
            let (lo, hi) = peaks.minmax_s(src, src + dt);
            let y0 = mid - (hi * clip.gain as f32).clamp(-1.0, 1.0) * half;
            let y1 = (mid - (lo * clip.gain as f32).clamp(-1.0, 1.0) * half).max(y0 + 1.0);
            let v = mesh.vertices.len() as u32;
            mesh.colored_vertex(Pos2::new(x, y0), ink);
            mesh.colored_vertex(Pos2::new(x, y1), ink);
            if open {
                mesh.add_triangle(v - 2, v - 1, v);
                mesh.add_triangle(v - 1, v + 1, v);
            }
            open = true;
        } else {
            open = false;
        }
        x += 1.0;
    }
    if !mesh.indices.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }
}

/// Collects a curve's points and paints a line wherever they break off.
struct Pen<'a> {
    p: &'a Painter,
    stroke: Stroke,
    line: Vec<Pos2>,
}

impl Pen<'_> {
    fn to(&mut self, at: Option<Pos2>) {
        match at {
            Some(p) => self.line.push(p),
            None => self.lift(),
        }
    }

    fn lift(&mut self) {
        if self.line.len() > 1 {
            self.p.add(egui::Shape::line(std::mem::take(&mut self.line), self.stroke));
        }
        self.line.clear();
    }
}

/// The most hops one step of a curve may pass over. Further out than that a
/// wave of vibrato is a point wide and drawing some hops of it draws a wave
/// nobody sang, so the notes stand for the curve.
const STRIDE_MAX: usize = 8;

/// **The curves of one pass**: as it was sung, thin, and where the plan
/// departs from that, its own over it in the track's colour. Hops in view and
/// no others, no more than two a point, and always the same hops at one zoom,
/// so a curve does not shimmer as it scrolls.
fn paint_curves(p: &Painter, st: &Stage, s: &Scene, span: (f64, f64, f64), sung: Color32, planned: Option<Color32>) {
    let a = &s.analysis;
    let (by, from, to) = (span.0, span.1.max(st.view.start_s), span.2.min(st.view.end_s()));
    let hops = |f0: f64, f1: f64| {
        let h = |f: f64| (f.max(0.0) / a.hop_frames().max(1.0e-9)) as usize;
        let (h0, h1) = (h(f0), (h(f1) + 2).min(a.hops()));
        let stride = h1.saturating_sub(h0).div_ceil((st.at.roll.width() * 2.0).max(1.0) as usize).max(1).next_power_of_two();
        (h0 / stride * stride..h1, stride)
    };
    let (f0, f1) = (s.map.src_frame(from - by), s.map.src_frame(to - by));
    let (range, stride) = hops(f0, f1);
    if stride > STRIDE_MAX {
        return;
    }
    let mut pen = Pen { p, stroke: Stroke::new(1.0_f32, sung), line: Vec::new() };
    for h in range.step_by(stride) {
        let c = a.f0_cents[h];
        let t = s.map.heard_s(h as f64 * a.hop_frames()) + by;
        pen.to(c.is_finite().then(|| Pos2::new(st.x_of(t), st.y_of(f64::from(c)))));
    }
    pen.lift();
    let Some(color) = planned.filter(|_| !s.plan.is_identity()) else { return };
    let (range, stride) = hops(s.moved.back(f0), s.moved.back(f1));
    let mut pen = Pen { p, stroke: Stroke::new(1.8_f32, color), line: Vec::new() };
    for h in range.step_by(stride) {
        let (c, d) = (a.f0_cents[h], s.delta_at(h));
        let f = h as f64 * a.hop_frames();
        let to = s.moved.at(f);
        // Where it does nothing the sung curve already says so.
        let does = d.abs() > 0.5 || (to - f).abs() > 0.001 * f64::from(a.rate);
        let at = || Pos2::new(st.x_of(s.map.heard_s(to) + by), st.y_of(f64::from(c + d)));
        pen.to((c.is_finite() && does).then(at));
    }
    pen.lift();
}

/// How one track's notes are to be drawn.
struct Brush<'a> {
    color: Color32,
    ink: Color32,
    /// The track in front. The others are drawn quieter, and only this one's
    /// notes have targets, names and a selection.
    front: bool,
    picked: &'a Selection,
    /// The note of this clip that is being heard now.
    heard: Option<usize>,
    flats: bool,
}

/// **The notes of one pass.**
fn paint_notes(p: &Painter, st: &Stage, clip: u64, s: &Scene, span: (f64, f64, f64), hand: &Brush<'_>) {
    let (by, from, to) = (span.0, span.1.max(st.view.start_s), span.2.min(st.view.end_s()));
    let seen = s.bars_in(from - by, to - by);
    // More notes in view than there are columns to put them in: one mark a
    // column a row, the MIDI editor's own cull.
    let mut crowd = crate::midi_editor::coverage(st.at.roll.width(), seen.len());
    let quiet = if hand.front { 1.0 } else { 0.5 };
    for i in seen {
        let b = &s.bars[i];
        let r = st.bar(b.to[0], b.to[2], by, b.to_c, b.level);
        if r.bottom() < st.at.roll.top() || r.top() > st.at.roll.bottom() {
            continue;
        }
        let picked = hand.front && hand.picked.has(clip, i);
        if let Some(crowd) = crowd.as_mut() {
            let row = (b.to_c / 100.0).round().clamp(0.0, 127.0) as usize;
            if r.width() < 1.5 && !crowd.claim(r.left(), st.at.roll.left(), row, picked) {
                continue;
            }
        }
        let heard = hand.heard == Some(i);
        if b.ghost {
            if heard {
                p.rect_filled(r, 2.0, hand.ink.gamma_multiply(0.45));
            }
            p.rect_stroke(r, 2.0, Stroke::new(1.0_f32, hand.ink.gamma_multiply(0.28 * quiet)), StrokeKind::Inside);
            if picked {
                p.rect_stroke(r.expand(2.0), 3.0, Stroke::new(1.5_f32, hand.ink), StrokeKind::Inside);
            }
            continue;
        }
        if b.moved() && hand.front {
            // Where it was sung, for the eye to measure the move against.
            let was = st.bar(b.sung[0], b.sung[2], by, b.sung_c, b.level);
            p.rect_filled(was, 2.0, hand.ink.gamma_multiply(0.10));
        }
        // The consonant is drawn thin and the note begins at its vowel, which
        // is the edge that is put on the beat.
        // Not a `clamp`: far out a note is a point wide, and a rounding puts
        // the two ends the wrong way round.
        let vowel = st.x_of(b.to[1] + by).min(r.right() - 1.0).max(r.left());
        // The one that sounds stands solid in its colour.
        let fill = hand.color.gamma_multiply(match (heard, hand.front) {
            (true, _) => 0.95,
            (false, true) => 0.44,
            (false, false) => 0.26,
        });
        if vowel - r.left() > 1.0 {
            let thin = Rect::from_center_size(r.center(), Vec2::new(0.0, (r.height() * 0.36).max(2.0)));
            p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), thin.top()), Pos2::new(vowel, thin.bottom())), 0.0, fill);
        }
        let body = Rect::from_min_max(Pos2::new(vowel, r.top()), r.max);
        p.rect_filled(body, 2.0, fill);
        if body.width() > 3.0 {
            let edge = if picked { Stroke::new(1.8_f32, hand.ink) } else { Stroke::new(1.0_f32, hand.color.gamma_multiply(quiet)) };
            p.rect_stroke(body, 2.0, edge, StrokeKind::Inside);
        } else if picked {
            p.rect_filled(body, 0.0, hand.ink);
        }
        if !hand.front || r.width() < 10.0 {
            continue;
        }
        // The target: a tick at the note's front where the pitch macro aims.
        let y = st.y_of(b.target_c);
        if st.at.roll.y_range().contains(y) {
            p.line_segment([Pos2::new(vowel - 5.0, y), Pos2::new(vowel + 4.0, y)], Stroke::new(1.5_f32, hand.ink.gamma_multiply(0.85)));
        }
    }
}

/// **How high and how low the curves run** between two points across one pass,
/// as sung and as planned, in points; `None` where there is none to see.
fn curves_between(st: &Stage, s: &Scene, by: f64, x0: f32, x1: f32) -> Option<(f32, f32)> {
    let a = &s.analysis;
    let (f0, f1) = (s.map.src_frame(st.t_at(x0) - by), s.map.src_frame(st.t_at(x1) - by));
    let hops = |f0: f64, f1: f64| {
        let h = |f: f64| (f.max(0.0) / a.hop_frames().max(1.0e-9)) as usize;
        (h(f0)..(h(f1) + 2).min(a.hops())).filter(|h| a.f0_cents[*h].is_finite())
    };
    let sung = hops(f0, f1).map(|h| a.f0_cents[h]);
    let planned = hops(s.moved.back(f0), s.moved.back(f1)).map(|h| a.f0_cents[h] + s.delta_at(h));
    let (low, high) = sung.chain(planned).fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), c| (l.min(c), h.max(c)));
    (low <= high).then(|| (st.y_of(f64::from(high)), st.y_of(f64::from(low))))
}

/// The names of the notes with the room for one, over its bar or under it,
/// whichever is the nearer place that no curve runs through.
fn paint_names(p: &Painter, st: &Stage, s: &Scene, span: (f64, f64, f64), hand: &Brush<'_>) {
    if !hand.front || st.row_h() < 9.0 {
        return;
    }
    let (by, from, to) = (span.0, span.1.max(st.view.start_s), span.2.min(st.view.end_s()));
    for b in s.bars[s.bars_in(from - by, to - by)].iter().filter(|b| !b.ghost) {
        let r = st.bar(b.to[0], b.to[2], by, b.to_c, b.level);
        let left = st.x_of(b.to[1] + by).max(r.left());
        if r.right() - left < 34.0 {
            continue;
        }
        let ink = hand.ink.gamma_multiply(0.75);
        let word = p.layout_no_wrap(pitch_word(b.to_c, hand.flats), font(8.5), ink);
        let x = left + 6.0;
        let (high, low) = curves_between(st, s, by, x - 2.0, x + word.size().x + 2.0).unwrap_or((r.top(), r.bottom()));
        let (over, under) = (r.top().min(high - 1.0) - 1.0, r.bottom().max(low + 1.0) + 1.0);
        let up = r.top() - over <= under - r.bottom() && over - word.size().y >= st.at.roll.top();
        p.galley(Pos2::new(x, if up { over - word.size().y } else { under }), word, ink);
    }
}

/// Words over the notes, on a plate of the ground so a curve under them does
/// not run through a letter.
/// In the middle of an empty lane, and at the top of one with notes in it.
fn paint_line(p: &Painter, room: Rect, words: &str, notes: bool, dress: &Dress) {
    let size = 11.0;
    let galley = p.layout(words.to_owned(), font(size), dress.ink().gamma_multiply(0.85), (room.width() - 24.0).max(40.0));
    if !room.is_positive() {
        return;
    }
    let y = if notes { room.top() + 24.0_f32.min(room.height() * 0.5) } else { room.center().y };
    let at = Rect::from_center_size(Pos2::new(room.center().x, y), galley.size());
    p.rect_filled(at.expand2(Vec2::new(8.0, 4.0)), 3.0, dress.face().gamma_multiply(0.92));
    p.galley(at.min, galley, dress.ink());
}

/// The figures beside the hand.
fn paint_readout(p: &Painter, room: Rect, at: Pos2, words: &str, dress: &Dress) {
    let galley = p.layout_no_wrap(words.to_owned(), font(12.0), dress.ink());
    let size = galley.size() + Vec2::new(12.0, 6.0);
    let min = Pos2::new(
        (at.x + 16.0).min(room.right() - size.x).max(room.left()),
        (at.y - 12.0 - size.y).max(room.top()).min(room.bottom() - size.y),
    );
    let plate = Rect::from_min_size(min, size);
    p.rect_filled(plate, 3.0, dress.strip());
    p.rect_stroke(plate, 3.0, Stroke::new(1.0_f32, dress.ink().gamma_multiply(0.5)), StrokeKind::Inside);
    p.galley(min + Vec2::new(6.0, 3.0), galley, dress.ink());
}

// ── the window ─────────────────────────────────────────────────────────────

/// **What the window remembers on this machine**, and in no document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    pub stacked: bool,
    pub snap: bool,
    pub grid: GridSnap,
    pub dark: bool,
    /// The seconds last left across it; 0 before anybody has.
    pub across_s: f64,
}

/// **What the window asks of the app.**
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// **One moment**: these clips' edits (`None` for a clip back as it was
    /// sung) and this track's macros, written together.
    Write { clips: Vec<(u64, Option<ClipEdits>)>, macros: Option<(TrackId, TrackMacros)> },
    /// Put the playhead here.
    Locate(f64),
    Close,
    /// Move the window with the hand that is on its strip.
    Carry,
}

/// Which way a drag went first. It goes on that way until it is let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Pitch,
    Time,
}

/// Where a drag has the hand, whether it is free of the magnet, and what the
/// window showed and was set to then.
type Aim = (Pos2, bool, View, Axis, Prefs);

/// What the hand is on.
#[derive(Debug, Clone)]
enum Grab {
    Notes {
        clip: u64,
        note: usize,
        part: Part,
        /// Where it was taken hold of, in points for the dead zone, and in
        /// seconds and cents so the view may move under the hand.
        press: Pos2,
        t: f64,
        c: f64,
        way: Option<Way>,
        /// A press on one of several picked notes picks it alone if nothing
        /// is dragged; a drag takes them all.
        alone: bool,
        /// What the draft was last worked out from. A hand held still asks
        /// for nothing new, and a new draft is a new plan of the whole clip.
        aim: Option<Aim>,
    },
    Marquee { lane: usize, t: f64, c: f64, press: Pos2, base: Selection },
    /// Scrubbing, with the line last asked for.
    Ruler { at: f64 },
    Page { from: Pos2, view: View, axis: Axis, track: TrackId },
}

/// How long a button is down on a note before the note sounds, seconds: a
/// click that picks one, and either click of the pair that cuts one, is over
/// before that and makes no blip.
const HELD_S: f64 = 0.1;
/// The key that is held to hear the picked note.
const HEAR: Key = Key::L;

/// What is holding a note down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Button,
    Key,
}

/// **A press on a note, for as long as it stands.** Beside the gesture and not
/// part of it: a press on another track's note, or with Shift, moves nothing
/// and is heard all the same.
#[derive(Debug, Clone)]
struct Press {
    by: By,
    /// When it went down, by the window's clock.
    since: f64,
    clip: u64,
    note: usize,
    /// The count of the draft its edits were taken from.
    turn: u64,
    held: Held,
    /// It has been held long enough, and sounds until it ends.
    sounds: bool,
}

/// The pointer as one frame finds it.
#[derive(Debug, Clone, Copy)]
struct Hand {
    at: Option<Pos2>,
    /// Where the button went down, which a quick hand may have left within
    /// the frame.
    from: Option<Pos2>,
    /// Pressed on this frame.
    first: bool,
    second: bool,
    middle: bool,
    down: bool,
    middle_down: bool,
}

impl Hand {
    fn read(ctx: &egui::Context) -> Self {
        use egui::PointerButton as B;
        ctx.input(|i| Self {
            at: i.pointer.interact_pos(),
            from: i.pointer.press_origin(),
            first: i.pointer.primary_pressed(),
            second: i.pointer.button_pressed(B::Secondary),
            middle: i.pointer.button_pressed(B::Middle),
            down: i.pointer.primary_down(),
            middle_down: i.pointer.middle_down(),
        })
    }
}

/// Where things are this frame, and which tracks have the lanes.
struct Sight {
    l: Layout,
    lanes: Span<usize>,
    /// The tracks each have a lane of their own.
    stacked: bool,
}

/// Who is holding the draft, which is what decides when it is let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holder {
    Pointer,
    /// An arrow or a dial: let go when no key and no button is down.
    Hand,
}

/// **A gesture so far.** Worked out from `began` every time, never from where
/// it stood a moment ago: what a neighbour gives way stays given, and a drag
/// out and back would leave the notes between them squeezed.
#[derive(Debug, Clone)]
struct Draft {
    holder: Holder,
    /// The track it is of, which stands whatever is picked meanwhile.
    track: TrackId,
    began: BTreeMap<u64, ClipEdits>,
    now: BTreeMap<u64, ClipEdits>,
    /// The track's macros as they were, and as the hand has them.
    macros: Option<(TrackMacros, TrackMacros)>,
    /// The macro of the picked notes a dial is turning.
    dial: Option<Macro>,
    /// A count that is new with every change, for the scenes to compare.
    turn: u64,
}

/// What a menu is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuOf {
    Note,
    Tonic,
    Scale,
    /// The rhythm grid: the window's own, or the one TIME is on.
    Grid { track: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Menu {
    of: MenuOf,
    at: Pos2,
    /// Opened this frame, so the press that opened it does not close it.
    new: bool,
}

/// **A key, as the window hears it.**
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Pitch(bool, Arrow),
    Time(bool),
    Join,
    NotANote,
    Snap,
    Dark,
    Out,
    In,
    Fit,
    All,
    /// Held: the picked note is heard.
    Hear,
    LetGo,
}

/// **The window's keys**, every one of them on its help card
/// (`keys::HelpView::Melody`). What is not here is the desk's: Space, undo,
/// redo, save.
#[must_use]
pub fn act_of(key: Key, m: Modifiers) -> Option<Act> {
    use Act as S;
    let chord = m.command || m.ctrl;
    if chord {
        return (key == Key::A && !m.shift && !m.alt).then_some(S::All);
    }
    if key == Key::ArrowUp || key == Key::ArrowDown {
        let arrow = match (m.shift, m.alt) {
            (true, false) => Arrow::Octave,
            (false, true) => Arrow::Fine,
            (false, false) => Arrow::Step,
            _ => return None,
        };
        return Some(S::Pitch(key == Key::ArrowUp, arrow));
    }
    if m.any() {
        return None;
    }
    Some(match key {
        Key::ArrowLeft => S::Time(false),
        Key::ArrowRight => S::Time(true),
        Key::J => S::Join,
        Key::Delete | Key::Backspace => S::NotANote,
        Key::G => S::Snap,
        Key::D => S::Dark,
        Key::Minus => S::Out,
        Key::Equals => S::In,
        Key::W => S::Fit,
        Key::L => S::Hear,
        Key::Escape => S::LetGo,
        _ => return None,
    })
}

/// How a frame finds the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// The pointer and the controls are this panel's: no question holds the
    /// window and nothing of the app's stands over it.
    pub live: bool,
    /// The keys are its too, and have not been taken already.
    pub keys: bool,
    /// This frame's click closed a pair.
    pub paired: bool,
    /// Offer the notes to the keyboard and to a screen reader.
    pub reader: bool,
    /// In a window of its own, whose corner is a grip and whose strip is what
    /// it is moved by.
    pub window: bool,
}

/// **The window's state between frames.**
pub struct Panel {
    /// The track in front.
    pub track: TrackId,
    pub prefs: Prefs,
    pub view: View,
    pub selected: Selection,
    /// The pitches shown: one for an overlay, and one a track when stacked.
    axis: Axis,
    axes: BTreeMap<TrackId, Axis>,
    scenes: HashMap<u64, Scene>,
    grab: Option<Grab>,
    draft: Option<Draft>,
    turns: u64,
    menu: Option<Menu>,
    /// The two keys SUGGEST found, until one is taken or they are waved away.
    offers: Vec<KeyScale>,
    maps: (TempoMap, MeterMap, u64),
    warming: Option<(u64, Arc<Analysis>, mpsc::Receiver<Drifts>)>,
    /// To be fitted to its notes once they are known.
    unfitted: bool,
    /// The first of the tracks with a lane, when there is not the room for
    /// all of them. Kept, so the lanes stand still under a press on one.
    first: usize,
    /// The gesture in the hand was ended from outside, and the button is
    /// still down: what it is on answers nothing until it is let go.
    spent: bool,
    /// The note a button or a key is down on.
    press: Option<Press>,
    /// How many there have been: [`Held::press`].
    presses: u64,
    /// What is held this frame. Said anew by every frame and taken by the
    /// app, so a frame in which the window was not drawn holds nothing.
    held: Option<Held>,
    /// How many frames it has drawn: [`Maps::frame`].
    frames: u64,
    /// Where the hand was last, for the readout.
    hand: Pos2,
    /// A dial's reading is being typed into, so no key is anybody else's.
    pub typing: bool,
    /// The note the keyboard is on, in reader mode.
    focused: Option<egui::Id>,
    /// How many notes the last frame looked at.
    #[cfg(test)]
    pub(crate) looked: usize,
}

impl Panel {
    /// **Open on a track**: on its clip under the playhead, else the nearest,
    /// as wide as the window was last left, and as tall as its notes.
    #[must_use]
    pub fn open(track: TrackId, prefs: Prefs, song: &Song<'_>) -> Self {
        let mut p = Self {
            track,
            prefs,
            view: View { start_s: 0.0, len_s: 12.0 },
            selected: Selection::default(),
            axis: Axis::default(),
            axes: BTreeMap::new(),
            scenes: HashMap::new(),
            grab: None,
            draft: None,
            turns: 0,
            menu: None,
            offers: Vec::new(),
            maps: (song.tempo.clone(), song.meter.clone(), 1),
            warming: None,
            unfitted: true,
            first: 0,
            spent: false,
            press: None,
            presses: 0,
            held: None,
            frames: 0,
            hand: Pos2::ZERO,
            typing: false,
            focused: None,
            #[cfg(test)]
            looked: 0,
        };
        p.go_to(track, song);
        p
    }

    /// The clip a track is opened on.
    fn clip_near<'a>(song: &'a Song<'_>, track: TrackId) -> Option<&'a ArrClip> {
        let lane = song.track(track)?.lane;
        let away = |c: &ArrClip| (c.start_s - song.at_s).max(song.at_s - (c.start_s + c.len_s)).max(0.0);
        song.clips_of(lane).min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// Bring a track to the front, and its clip into view if none of it is.
    pub fn go_to(&mut self, track: TrackId, song: &Song<'_>) {
        self.track = track;
        self.selected.clear();
        self.unfitted = true;
        let Some(clip) = Self::clip_near(song, track) else { return };
        let whole = clip.len_s * 1.06;
        let across = if self.prefs.across_s > 0.0 { self.prefs.across_s } else { whole.min(12.0) };
        self.view.len_s = across.clamp(ACROSS_S.0, ACROSS_S.1);
        let under = song.at_s >= clip.start_s && song.at_s < clip.start_s + clip.len_s;
        self.view.start_s = if whole <= self.view.len_s || !under {
            clip.start_s - (self.view.len_s * 0.03).min(clip.len_s * 0.03)
        } else {
            song.at_s - self.view.len_s * 0.25
        }
        .max(0.0);
    }

    /// Whether a gesture that began here is still in the hand, so a press or a
    /// release anywhere is this window's.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.grab.is_some()
    }

    /// A gesture of any kind is in the hand.
    #[cfg(test)]
    pub(crate) fn holds(&self) -> bool {
        self.draft.is_some()
    }

    /// The pitches a track is shown at.
    fn axis_of(&self, track: TrackId) -> Axis {
        if self.prefs.stacked { self.axes.get(&track).copied().unwrap_or(self.axis) } else { self.axis }
    }

    fn set_axis(&mut self, track: TrackId, axis: Axis) {
        let axis = axis.held();
        // A hand has said what it wants to see.
        self.unfitted = false;
        if self.prefs.stacked {
            self.axes.insert(track, axis);
        } else {
            self.axis = axis;
        }
    }

    /// Where things are now. Stacked, every track gets a lane, or as many as
    /// there is room for with the picked one among them: the ones that had a
    /// lane last, moved along no further than that takes.
    fn sight(&self, song: &Song<'_>, rect: Rect) -> Sight {
        let shown = song.tracks.len();
        let stacked = self.prefs.stacked && shown > 1;
        let lanes = if stacked {
            let fit = Layout::lanes_that_fit(rect).min(shown);
            let at = song.tracks.iter().position(|t| t.id == self.track).unwrap_or(0);
            let first = self.first.min(at).max((at + 1).saturating_sub(fit)).min(shown - fit);
            first..first + fit
        } else {
            0..1
        };
        Sight { l: Layout::new(rect, lanes.len(), shown > 1), lanes, stacked }
    }

    /// The view on one lane.
    fn stage(&self, l: &Layout, lane: usize, track: TrackId) -> Option<Stage> {
        Some(Stage { at: *l.lanes.get(lane)?, axis: self.axis_of(track), view: self.view })
    }

    /// The macros the window draws by: the hand's while a dial is turning.
    fn macros(&self, doc: &MelodyDoc, track: TrackId) -> TrackMacros {
        match &self.draft {
            Some(Draft { track: t, macros: Some((_, m)), .. }) if *t == track => m.clone(),
            _ => melody::macros(doc, track),
        }
    }

    /// **Why the picked track is not to be edited**, in words, or `None`.
    fn refusal(&self, song: &Song<'_>) -> Option<&'static str> {
        Self::refusal_of(song, self.track)
    }

    /// Why a track is not to be edited. One that has no Melody any more has
    /// nobody to say it to, and is not to be written either.
    fn refusal_of(song: &Song<'_>, track: TrackId) -> Option<&'static str> {
        let Some(t) = song.track(track) else { return Some("") };
        let entry = song.arrangement.extra.get(melody::KEY);
        if melody::is_newer(entry, entry.and_then(MelodyDoc::from_value).is_some()) {
            return Some("A newer Tangent wrote this song's Melody settings. They are kept as they are and cannot be changed here.");
        }
        if !t.live {
            return Some("Melody is bypassed on this track.");
        }
        if t.frozen {
            return Some("This track is frozen. Thaw it to edit its notes.");
        }
        if song.clips_of(t.lane).next().is_none() {
            return Some("Melody edits the audio clips on this track.");
        }
        None
    }

    /// Bring what is known of the clips in view up to date, and let go of what
    /// is no longer there.
    fn refresh(&mut self, ctx: &egui::Context, song: &Song<'_>, doc: &MelodyDoc) {
        if (&self.maps.0, &self.maps.1) != (song.tempo, song.meter) {
            self.maps = (song.tempo.clone(), song.meter.clone(), self.maps.2 + 1);
        }
        let lane = song.track(self.track).map(|t| t.lane);
        let here = |clip: u64| song.arrangement.clips.iter().any(|c| c.id == clip && Some(c.lane) == lane);
        self.selected.0.retain(|clip, _| here(*clip));
        let cold = self.refresh_scenes(song, doc);
        // A draft is of the rows and the macros the document had, on a track
        // that may be edited. When those went (an undo, a cut on the timeline,
        // a freeze) there is nothing left to finish. A track's draft holds all
        // of its macros, so one kept past an undo of its key would write the
        // key again.
        let stale = |d: &Draft| {
            d.began.iter().any(|(id, was)| !here(*id) || self.scenes.get(id).is_none_or(|s| s.edits != *was))
                || d.macros.as_ref().is_some_and(|m| m.0 != melody::macros(doc, d.track))
                || Self::refusal_of(song, d.track).is_some()
        };
        if self.draft.as_ref().is_some_and(stale) {
            self.draft = None;
            self.grab = None;
            self.spent = ctx.input(|i| i.pointer.any_down());
            self.refresh_scenes(song, doc);
        }
        self.warm_up(ctx, cold);
        let scenes = &self.scenes;
        // What may not be edited is not picked, so that one clip a newer build
        // wrote does not hold up a gesture on the notes beside it.
        self.selected.retain(|clip, note| scenes.get(&clip).is_some_and(|s| note < s.bars.len() && !s.newer && s.analysis.done));
        if self.unfitted {
            self.fit_height(song);
        }
    }

    /// Every clip in view or in the hand. Answers one whose drifts are still
    /// to be worked out, the picked track's before another's.
    fn refresh_scenes(&mut self, song: &Song<'_>, doc: &MelodyDoc) -> Option<u64> {
        let mut cold: Option<(bool, u64)> = None;
        let mut seen = 0;
        for t in song.tracks.iter().filter(|t| t.live) {
            let macros = self.macros(doc, t.id);
            let mine = t.id == self.track;
            for clip in song.clips_of(t.lane) {
                let view = clip.start_s <= self.view.end_s() && clip.start_s + clip.len_s >= self.view.start_s;
                if !view && !self.selected.0.contains_key(&clip.id) {
                    continue;
                }
                seen += 1;
                let Some(a) = song.analysis(clip.id) else {
                    self.scenes.remove(&clip.id);
                    continue;
                };
                let maps = Maps { tempo: &self.maps.0, meter: &self.maps.1, count: self.maps.2, frame: self.frames };
                let draft = self.draft.as_ref().and_then(|d| Some((d.now.get(&clip.id)?, d.turn)));
                let scene = self.scenes.entry(clip.id).or_insert_with(|| Scene::new(clip, a));
                scene.refresh(clip, a, &macros, maps, draft);
                if !scene.warm && a.done && !a.notes.is_empty() && cold.is_none_or(|c| mine && !c.0) {
                    cold = Some((mine, clip.id));
                }
            }
        }
        // What has been scrolled past is kept a while, so that scrolling back
        // is free, and not for ever.
        if self.scenes.len() > 64 + 2 * seen {
            let (view, selected) = (self.view, &self.selected);
            self.scenes.retain(|id, _| {
                selected.0.contains_key(id)
                    || song.arrangement.clips.iter().any(|c| c.id == *id && c.start_s <= view.end_s() && c.start_s + c.len_s >= view.start_s)
            });
        }
        cold.map(|c| c.1)
    }

    /// **The notes' drifts, worked out beside the window.** They take a tenth
    /// of a second to most of one for a clip, once, and every plan after that
    /// is a fraction of a millisecond; so one clip at a time is done on a
    /// thread, the picked track's first, before anybody turns the dial that
    /// needs them.
    fn warm_up(&mut self, ctx: &egui::Context, cold: Option<u64>) {
        if let Some((clip, a, rx)) = self.warming.take() {
            match rx.try_recv() {
                Ok(drifts) => {
                    if let Some(s) = self.scenes.get_mut(&clip).filter(|s| same_curves(&s.analysis, &a)) {
                        (s.drifts, s.warm) = (drifts, true);
                        ctx.request_repaint();
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.warming = Some((clip, a, rx));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            return;
        }
        let Some((id, s)) = cold.and_then(|id| Some((id, self.scenes.get_mut(&id)?))) else { return };
        let (tx, rx) = mpsc::channel();
        let (analysis, rows, back) = (Arc::clone(&s.analysis), s.edits.clone(), ctx.clone());
        let work = move || {
            if let Some(quietly) = QUIETLY.get() {
                quietly();
            }
            let mut drifts = Drifts::default();
            let all = TrackMacros { correct: 1.0, ..TrackMacros::default() };
            let still = tangent_melody::plan::LinearMap { start_s: 0.0, offset_frames: 0.0, rate: analysis.rate, speed: 1.0 };
            let _ = tangent_melody::plan::compose_with(&mut drifts, &analysis, Some(&rows), Some(&all), &still, &|t| t);
            // The window may have been closed meanwhile; then nobody is asking.
            let _ = tx.send(drifts);
            back.request_repaint();
        };
        match std::thread::Builder::new().name("melody drifts".to_owned()).spawn(work) {
            Ok(_) => self.warming = Some((id, Arc::clone(&s.analysis), rx)),
            // No thread to be had: the first plan that needs them pays.
            Err(_) => s.warm = true,
        }
    }

    /// Fit the height to the notes each track plays in view: stacked, each
    /// lane to its own, and overlaid, to the picked track's and as many of the
    /// others' as leave those most of the height.
    fn fit_height(&mut self, song: &Song<'_>) {
        let (from, to) = (self.view.start_s, self.view.end_s());
        let mut lanes = Vec::new();
        for t in song.tracks {
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            for clip in song.clips_of(t.lane) {
                let Some(s) = self.scenes.get(&clip.id) else { continue };
                for b in passes(clip, from, to).flat_map(|pass| s.played(pass, from, to)).map(|i| &s.bars[i]) {
                    low = low.min(b.sung_c.min(b.to_c));
                    high = high.max(b.sung_c.max(b.to_c));
                }
            }
            if low <= high {
                lanes.push((t.id, low, high));
            }
        }
        let mine = lanes.iter().find(|l| l.0 == self.track).copied();
        for &(id, low, high) in &lanes {
            self.axes.insert(id, Axis::fit(low, high).held());
            if id == self.track {
                self.axis = over_each_other(mine.map_or((low, high), |m| (m.1, m.2)), &lanes);
                // Until the clip is heard to its end, there may be more.
                let lane = song.track(id).map_or(usize::MAX, |t| t.lane);
                self.unfitted = song.clips_of(lane).filter_map(|c| self.scenes.get(&c.id)).any(|s| !s.analysis.done);
            }
        }
    }

    /// Where note `i` of the picked track's first clip is drawn in `rect`, and
    /// how high a semitone is there.
    #[cfg(test)]
    pub(crate) fn note_at_screen(&self, song: &Song<'_>, rect: Rect, i: usize) -> (Rect, f32) {
        let stage = self.front(song, &self.sight(song, rect)).expect("the picked track's lane");
        let clip = song.clips_of(song.track(self.track).expect("a track").lane).next().expect("a clip");
        let b = self.scenes[&clip.id].bars[i];
        (stage.bar(b.to[0], b.to[2], 0.0, b.to_c, b.level), stage.row_h())
    }

    /// Turn to a track as a press on its tab does.
    #[cfg(test)]
    pub(crate) fn go_to_for_test(&mut self, track: TrackId) {
        (self.track, self.unfitted) = (track, true);
        self.selected.clear();
    }

    /// Nothing is being worked out beside the window, and nothing waits to be.
    #[cfg(test)]
    pub(crate) fn rested(&self) -> bool {
        self.warming.is_none() && self.scenes.values().all(|s| s.warm)
    }

    // ── the hand ───────────────────────────────────────────────────────────

    /// The rows a gesture starts from: every picked clip's, as the document
    /// has them, or `None` where the document may not be written.
    fn begin(&self, song: &Song<'_>) -> Option<BTreeMap<u64, ClipEdits>> {
        if self.refusal(song).is_some() {
            return None;
        }
        let mut out = BTreeMap::new();
        for id in self.selected.clips() {
            let s = self.scenes.get(&id).filter(|s| !s.newer && s.analysis.done)?;
            out.insert(id, s.edits.clone());
        }
        (!out.is_empty()).then_some(out)
    }

    /// Take up a new draft, worked out from `began`.
    fn hold(&mut self, holder: Holder, began: BTreeMap<u64, ClipEdits>, now: BTreeMap<u64, ClipEdits>, macros: Option<(TrackMacros, TrackMacros)>) {
        self.turns += 1;
        self.draft = Some(Draft { holder, track: self.track, began, now, macros, dial: None, turn: self.turns });
    }

    /// What the next key or press goes on from: what the hand has done and not
    /// yet let go of, else the document.
    fn take_up(&mut self, song: &Song<'_>) -> Option<(BTreeMap<u64, ClipEdits>, BTreeMap<u64, ClipEdits>)> {
        let same = |d: &Draft| d.holder == Holder::Hand && !d.began.is_empty() && d.began.keys().copied().eq(self.selected.clips());
        if self.draft.as_ref().is_some_and(same) {
            return self.draft.take().map(|d| (d.began, d.now));
        }
        self.begin(song).map(|b| (b.clone(), b))
    }

    /// **The end of a gesture**: what it changed, as one ask, or nothing. And
    /// nothing on a track that stopped being one to edit while it was held.
    fn let_go(&mut self, song: &Song<'_>, doc: &MelodyDoc) -> Option<Ask> {
        let mut d = self.draft.take()?;
        self.turns += 1;
        if Self::refusal_of(song, d.track).is_some() {
            return None;
        }
        let macros = d.macros.map(|(was, mut m)| {
            for which in MACROS {
                let p = percent(&mut m, which);
                *p = whole(*p);
            }
            (was, m)
        });
        if let Some(which) = d.dial {
            // Whole percents are what is written. The dial's own fraction was
            // kept while it turned, or a slow turn would have been rounded
            // back to where it was on every frame; and a note turned to where
            // its track is follows the track again.
            let track = macros.as_ref().map_or_else(|| melody::macros(doc, d.track), |m| m.1.clone());
            for (id, e) in &mut d.now {
                let notes = self.selected.of(*id);
                let at = notes.first().and_then(|i| e.notes.get(*i)).map(|r| whole(asked(r, &track, which)));
                e.set_override(&notes, which, at.filter(|v| *v != whole(asked_of_track(&track, which))));
            }
        }
        let mut clips = Vec::new();
        for (id, now) in d.now {
            if d.began.get(&id) != Some(&now) {
                let a = song.analysis(id)?;
                let kept = melody::kept(&now, a).cloned();
                // What the document will have when this frame is over, which is
                // what the rest of the frame goes on from: another key in it,
                // and the drawing, or a note let go of was drawn once more
                // where it had been. The next frame reads the document again.
                if let Some(s) = self.scenes.get_mut(&id) {
                    s.edits = kept.clone().unwrap_or_else(|| ClipEdits::snapshot_from(a));
                }
                clips.push((id, kept));
            }
        }
        let macros = macros.filter(|(was, m)| m != was).map(|(_, m)| (d.track, m));
        (!clips.is_empty() || macros.is_some()).then_some(Ask::Write { clips, macros })
    }

    /// One change made and let go at once: a key, a menu row, a double click.
    /// `f` is given each picked clip's id, its edits, its analysis and which of
    /// its notes are picked.
    fn at_once(&mut self, song: &Song<'_>, doc: &MelodyDoc, mut f: impl FnMut(u64, &mut ClipEdits, &Analysis, &[usize])) -> Option<Ask> {
        let (began, mut now) = self.take_up(song)?;
        for (id, e) in &mut now {
            f(*id, e, song.analysis(*id)?, &self.selected.of(*id));
        }
        self.hold(Holder::Hand, began, now, None);
        self.let_go(song, doc)
    }

    /// The lines things are put on, with the magnet on; none with it off.
    fn magnet(&self, song: &Song<'_>, free: bool) -> Option<Grid> {
        (self.prefs.snap && !free).then(|| melody::grid(&self.prefs.grid, song.tempo, song.meter)).flatten()
    }

    /// What a drag of notes has come to with the hand at `p`.
    fn drag_to(&mut self, song: &Song<'_>, doc: &MelodyDoc, stage: &Stage, p: Pos2, free: bool) {
        let Some(Grab::Notes { clip, note, part, press, t, c, way, aim, .. }) = self.grab.clone() else { return };
        let now = (p, free, self.view, stage.axis, self.prefs);
        if self.draft.is_some() && aim == Some(now) {
            return;
        }
        let (dt, dc) = (stage.t_at(p.x) - t, stage.c_at(p.y) - c);
        // Measured in points of what is on screen now, so a view that moved
        // under the hand counts as the distance it is.
        let (dx, dy) = ((dt * stage.px_per_s()) as f32, (dc / 100.0) as f32 * stage.row_h());
        let way = way.or_else(|| {
            ((p - press).length() > DEAD).then_some(if part != Part::Body || dx.abs() > dy.abs() { Way::Time } else { Way::Pitch })
        });
        let Some(way) = way else { return };
        if let Some(Grab::Notes { way: slot, aim, .. }) = self.grab.as_mut() {
            (*slot, *aim) = (Some(way), Some(now));
        }
        let began = match &self.draft {
            Some(d) if d.holder == Holder::Pointer => d.began.clone(),
            _ => match self.begin(song) {
                Some(b) => b,
                None => return,
            },
        };
        let mut now = began.clone();
        let along = if way == Way::Time { dx } else { dy };
        // Back where it was taken up is not a gesture at all, however far off
        // the grid that was.
        let home = !free && along.abs() <= HOME;
        let from = began.get(&clip).and_then(|e| Some((e, e.notes.get(note)?)));
        if let (false, Some((e0, r0)), Some(s0)) = (home, from, self.scenes.get(&clip)) {
            let pitch = drag_pitch(centre_c(r0), dc, self.macros(doc, self.track).key, free);
            let edge = if part == Part::End { r0.t_end } else { vowel_at(r0) };
            let dt = drag_time(s0.heeds().heard(e0, edge as f64), dt, self.magnet(song, free).as_ref());
            for (id, e) in &mut now {
                let (Some(s), notes) = (self.scenes.get(id), self.selected.of(*id)) else { continue };
                let (at, held) = (s.heeds(), (*id == clip).then_some(note));
                match (way, part) {
                    (Way::Pitch, _) => shift_notes(e, &notes, held, &pitch),
                    (Way::Time, Part::Body) => move_by(e, &notes, held, dt, at),
                    (Way::Time, Part::Start) => held.is_some_and(|i| drag_start(e, i, dt, at)),
                    (Way::Time, Part::End) => held.is_some_and(|i| drag_end(e, i, dt, at)),
                };
            }
        }
        self.hold(Holder::Pointer, began, now, None);
    }

    /// The figures beside the hand: how far from where it was sung, and to
    /// what.
    fn readout(&self, song: &Song<'_>) -> Option<String> {
        let Some(Grab::Notes { clip, note, part, way: Some(way), .. }) = self.grab.as_ref() else { return None };
        let d = self.draft.as_ref()?;
        let (was, now) = (d.began.get(clip)?.notes.get(*note)?, d.now.get(clip)?.notes.get(*note)?);
        if *way == Way::Pitch {
            return Some(format!("{:+} c \u{2192} {}", now.shift_c, pitch_word(centre_c(now), song.flats)));
        }
        let s = self.scenes.get(clip)?;
        let e = &d.now[clip];
        let heard = |f: u64| s.heeds().heard(e, f as f64);
        let (from, to) = if *part == Part::End { (heard(was.t_end), heard(now.t_end)) } else { (heard(vowel_at(was)), heard(vowel_at(now))) };
        Some(format!("{:+.0} ms \u{2192} {}", (to - from) * 1000.0, place_word(song, to)))
    }

    /// Pick what the marquee is over: the picked track's notes that touch it.
    fn sweep(&mut self, song: &Song<'_>, stage: &Stage, p: Pos2) {
        let Some(Grab::Marquee { t, c, press, base, .. }) = self.grab.clone() else { return };
        if (p - press).length() <= DEAD {
            return;
        }
        let (t1, c1) = (stage.t_at(p.x), stage.c_at(p.y));
        let (t0, t1, c0, c1) = (t.min(t1), t.max(t1), c.min(c1), c.max(c1));
        self.selected = base;
        let Some(lane) = song.track(self.track).map(|t| t.lane) else { return };
        for clip in song.clips_of(lane) {
            let Some(s) = self.scenes.get(&clip.id) else { continue };
            for pass in passes(clip, t0, t1) {
                for i in s.played(pass, t0, t1) {
                    let b = &s.bars[i];
                    let half = 50.0 * f64::from(0.34 + 0.5 * b.level);
                    if b.to_c + half >= c0 && b.to_c - half <= c1 {
                        self.selected.add(clip.id, i);
                    }
                }
            }
        }
    }

    /// The note under a point: the picked track's before any other's.
    fn hit(&self, song: &Song<'_>, sight: &Sight, p: Pos2) -> Option<(TrackId, u64, usize, Part)> {
        let find = |lane: usize, t: &Track| {
            let stage = self.stage(&sight.l, lane, t.id).filter(|s| t.live && s.at.roll.contains(p))?;
            song.clips_of(t.lane).find_map(|clip| {
                let (note, part) = note_at(&stage, clip, self.scenes.get(&clip.id)?, p)?;
                Some((t.id, clip.id, note, part))
            })
        };
        if sight.stacked {
            return song.tracks[sight.lanes.clone()].iter().enumerate().find_map(|(lane, t)| find(lane, t));
        }
        let (front, rest): (Vec<&Track>, Vec<&Track>) = song.tracks.iter().partition(|t| t.id == self.track);
        front.into_iter().chain(rest.into_iter().rev()).find_map(|t| find(0, t))
    }

    /// The lane a point is over and the track it is of.
    fn lane_under(&self, song: &Song<'_>, sight: &Sight, p: Pos2) -> Option<(usize, TrackId)> {
        let i = sight.l.lanes.iter().position(|r| r.roll.union(r.keys).contains(p))?;
        Some((i, if sight.stacked { song.tracks.get(sight.lanes.start + i)?.id } else { self.track }))
    }

    /// The picked track's lane and its view.
    fn front(&self, song: &Song<'_>, sight: &Sight) -> Option<Stage> {
        let i = if sight.stacked { song.tracks[sight.lanes.clone()].iter().position(|t| t.id == self.track)? } else { 0 };
        self.stage(&sight.l, i, self.track)
    }

    /// **The pointer, for one frame**: a gesture in the hand goes on, one that
    /// is not begins, and one whose button is up ends.
    fn pointer(&mut self, ctx: &egui::Context, song: &Song<'_>, doc: &MelodyDoc, sight: &Sight, frame: Frame, asks: &mut Vec<Ask>) {
        let (hand, m) = (Hand::read(ctx), ctx.input(|i| i.modifiers));
        if let Some(p) = hand.at {
            self.hand = p;
            if self.grab.is_some() {
                self.carry_on(ctx, song, doc, sight, p, m, asks);
            } else if frame.live && self.menu.is_none() && !(frame.window && crate::detached::grip_rect(sight.l.panel).contains(p)) {
                self.wheel(ctx, song, sight, p);
                self.take_hold(ctx, song, doc, sight, p, hand, m, asks);
            }
        }
        // A gesture ends when its button is not down, whether or not the
        // release was seen here: a question raised over the window takes it.
        let held = match &self.grab {
            Some(Grab::Page { .. }) => hand.middle_down,
            Some(_) => hand.down,
            None => return,
        };
        if !held {
            // A click may slip a little. The cut goes where it was aimed.
            let at = if let Some(Grab::Notes { press, .. }) = &self.grab { *press } else { self.hand };
            self.release(song, doc, m, asks);
            if frame.paired && frame.live {
                self.slice(song, doc, sight, at, asks);
            }
        }
    }

    /// A gesture in the hand, with the hand at `p`.
    fn carry_on(&mut self, ctx: &egui::Context, song: &Song<'_>, doc: &MelodyDoc, sight: &Sight, p: Pos2, m: Modifiers, asks: &mut Vec<Ask>) {
        let Some(stage) = self.front(song, sight) else { return };
        match self.grab.clone() {
            Some(Grab::Notes { .. }) => {
                self.drag_to(song, doc, &stage, p, m.alt);
                self.edge_scroll(ctx, &stage, p);
            }
            Some(Grab::Marquee { .. }) => self.sweep(song, &stage, p),
            Some(Grab::Ruler { at }) => {
                let to = self.line_at(song, stage.t_at(p.x), m.alt);
                if to != at {
                    self.grab = Some(Grab::Ruler { at: to });
                    asks.push(Ask::Locate(to));
                }
            }
            Some(Grab::Page { from, view, axis, track }) => {
                self.view.start_s = (view.start_s - f64::from(p.x - from.x) / stage.px_per_s()).max(0.0);
                self.set_axis(track, Axis { top: axis.top + (p.y - from.y) / stage.row_h(), ..axis });
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            None => {}
        }
    }

    /// Nothing in the hand yet: what a press takes hold of.
    #[allow(clippy::too_many_arguments)]
    fn take_hold(&mut self, ctx: &egui::Context, song: &Song<'_>, doc: &MelodyDoc, sight: &Sight, p: Pos2, hand: Hand, m: Modifiers, asks: &mut Vec<Ask>) {
        let p = hand.from.filter(|_| hand.first).unwrap_or(p);
        if hand.first && sight.l.ruler.contains(p) {
            if let Some(stage) = self.front(song, sight) {
                let at = self.line_at(song, stage.t_at(p.x), m.alt);
                asks.push(Ask::Locate(at));
                self.grab = Some(Grab::Ruler { at });
            }
            return;
        }
        let Some((lane, track)) = self.lane_under(song, sight, p) else { return };
        if hand.middle {
            self.grab = Some(Grab::Page { from: p, view: self.view, axis: self.axis_of(track), track });
            return;
        }
        let hit = self.hit(song, sight, p);
        if !hand.down {
            match hit {
                Some((t, .., Part::Body)) if t == self.track => ctx.set_cursor_icon(egui::CursorIcon::Grab),
                Some((t, ..)) if t == self.track => ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
                Some(_) => ctx.set_cursor_icon(egui::CursorIcon::PointingHand),
                None => {}
            }
        }
        if !(hand.first || hand.second) {
            return;
        }
        // A press is the end of whatever the keys were doing.
        asks.extend(self.let_go(song, doc));
        self.offers.clear();
        if let Some((track, clip, note, _)) = hit.filter(|_| hand.first) {
            self.press_on(ctx, By::Button, track, clip, note);
        }
        match hit {
            Some((track, clip, note, _)) if track != self.track => {
                self.track = track;
                self.selected.only(clip, note);
            }
            Some((_, clip, note, _)) if hand.first && m.shift => self.selected.toggle(clip, note),
            Some((_, clip, note, part)) => {
                let had = self.selected.has(clip, note);
                if !had {
                    self.selected.only(clip, note);
                }
                if hand.second {
                    self.menu = Some(Menu { of: MenuOf::Note, at: p, new: true });
                } else if let Some(stage) = self.front(song, sight) {
                    let (t, c) = (stage.t_at(p.x), stage.c_at(p.y));
                    let alone = had && self.selected.len() > 1;
                    self.grab = Some(Grab::Notes { clip, note, part, press: p, t, c, way: None, alone, aim: None });
                }
            }
            None if hand.first => {
                if track != self.track {
                    self.track = track;
                    self.selected.clear();
                }
                if let Some(stage) = self.stage(&sight.l, lane, track).filter(|s| s.at.roll.contains(p)) {
                    let base = if m.shift { self.selected.clone() } else { Selection::default() };
                    self.grab = Some(Grab::Marquee { lane, t: stage.t_at(p.x), c: stage.c_at(p.y), press: p, base });
                }
            }
            None => {}
        }
    }

    /// A button or the key has gone down on a note.
    fn press_on(&mut self, ctx: &egui::Context, by: By, track: TrackId, clip: u64, note: usize) {
        let Some(edits) = self.scenes.get(&clip).map(|s| &s.edits) else { return };
        let Some(r) = edits.notes.get(note) else { return };
        self.presses += 1;
        let held = Held { press: self.presses, track, clip, note: [r.start, r.vowel, r.end], rate: edits.rate, edits: None };
        self.press = Some(Press { by, since: ctx.input(|i| i.time), clip, note, turn: 0, held, sounds: false });
    }

    /// **A note held down is heard**: which one, and as what, this frame.
    ///
    /// Asked anew every frame of everything a hold depends on, so there is no
    /// way out of one that has to be remembered: the button up here or
    /// outside the window, the focus gone, a question raised over it, the
    /// clip, its Melody or the note itself gone, the song set rolling. What
    /// has ended has ended until the next press.
    fn listen(&mut self, ctx: &egui::Context, song: &Song<'_>, frame: Frame) {
        let Some(mut press) = self.press.take() else { return };
        let (down, focused, now) = ctx.input(|i| {
            let down = match press.by {
                By::Button => i.pointer.primary_down(),
                By::Key => i.key_down(HEAR),
            };
            (down, i.focused, i.time)
        });
        let here = song.track(press.held.track).is_some_and(|t| song.clips_of(t.lane).any(|c| c.id == press.clip));
        let stands = down
            && here
            && frame.live
            && self.menu.is_none()
            && !self.spent
            && !song.rolls
            && Self::refusal_of(song, press.held.track).is_none();
        if !stands || (press.sounds && !focused) {
            return;
        }
        // **The note is the one with its place in the file, and not the one
        // with its number**: an undo under the hand joins two notes again, or
        // cuts one before it, and what stands at the number then is another.
        let Some(edits) = self.scenes.get(&press.clip).map(|s| &s.edits) else { return };
        let its = |r: &NoteRow| [r.start, r.vowel, r.end] == press.held.note;
        if !edits.notes.get(press.note).is_some_and(its) {
            let Some(at) = edits.notes.iter().position(its) else { return };
            press.note = at;
        }
        let wait = if press.by == By::Key { 0.0 } else { press.since + HELD_S - now };
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        } else if focused {
            press.sounds = true;
            // A drag up or down is heard as it goes. One in time, or of an
            // end, changes nothing anybody hears in the one note: it goes on
            // as what it was.
            let in_time = matches!(self.grab, Some(Grab::Notes { way: Some(Way::Time), .. }));
            let draft = self.draft.as_ref().and_then(|d| Some((d.began.get(&press.clip)?, d.now.get(&press.clip)?, d.turn)));
            match draft {
                _ if in_time => {}
                Some((began, now, turn)) if turn != press.turn => {
                    press.turn = turn;
                    if press.held.edits.as_deref() != Some(now) {
                        press.held.edits = (began != now).then(|| Arc::new(now.clone()));
                    }
                }
                Some(_) => {}
                None => (press.held.edits, press.turn) = (None, 0),
            }
            self.held = Some(press.held.clone());
        }
        self.press = Some(press);
    }

    /// The host says no hand is on the button: a note held by it is let go,
    /// whatever this window has or has not been told.
    pub fn no_button_is_down(&mut self) {
        self.press = self.press.take().filter(|p| p.by != By::Button);
    }

    /// The note held this frame, taken: see [`Panel::held`].
    pub fn take_held(&mut self) -> Option<Held> {
        self.held.take()
    }

    /// The line a press on the ruler means.
    fn line_at(&self, song: &Song<'_>, t: f64, free: bool) -> f64 {
        self.magnet(song, free).map_or(t, |g| g.nearest(t)).max(0.0)
    }

    /// A drag held past the edge of the notes takes the view along.
    fn edge_scroll(&mut self, ctx: &egui::Context, st: &Stage, p: Pos2) {
        let Some(Grab::Notes { way: Some(way), .. }) = self.grab else { return };
        let r = st.at.roll;
        let past = |lo: f32, hi: f32, x: f32| (x - hi).max(0.0) - (lo - x).max(0.0);
        let by = match way {
            Way::Pitch => -past(r.top(), r.bottom(), p.y),
            Way::Time => past(r.left(), r.right(), p.x),
        };
        if by == 0.0 {
            return;
        }
        let dt = f64::from(ctx.input(|i| i.stable_dt).min(0.1));
        let share = f64::from((by / 60.0).clamp(-1.0, 1.0)) * dt;
        match way {
            Way::Pitch => {
                let a = st.axis;
                self.set_axis(self.track, Axis { top: a.top + (share as f32) * a.keys, ..a });
            }
            Way::Time => self.view.start_s = (self.view.start_s + share * self.view.len_s).max(0.0),
        }
        ctx.request_repaint();
    }

    /// The button came up.
    fn release(&mut self, song: &Song<'_>, doc: &MelodyDoc, m: Modifiers, asks: &mut Vec<Ask>) {
        match self.grab.take() {
            Some(Grab::Notes { clip, note, way: None, alone: true, .. }) => self.selected.only(clip, note),
            Some(Grab::Marquee { press, .. }) if (self.hand - press).length() <= DEAD && !m.shift => self.selected.clear(),
            _ => {}
        }
        if self.draft.as_ref().is_some_and(|d| d.holder == Holder::Pointer) {
            asks.extend(self.let_go(song, doc));
        }
    }

    /// A double click cuts the note under it there, and leaves the half after
    /// the cut picked, which is the one a hand goes on to move.
    fn slice(&mut self, song: &Song<'_>, doc: &MelodyDoc, sight: &Sight, p: Pos2, asks: &mut Vec<Ask>) {
        let Some((track, clip, note, _)) = self.hit(song, sight, p).filter(|h| h.0 == self.track) else { return };
        let Some(t) = self.front(song, sight).map(|s| s.t_at(p.x)) else { return };
        let by = song.clips_of(song.track(track).map_or(0, |t| t.lane)).find(|c| c.id == clip).and_then(|c| passes(c, t, t).last());
        let (Some(s), Some((by, ..))) = (self.scenes.get(&clip), by) else { return };
        let at = s.moved.back(s.map.src_frame(t - by));
        self.selected.only(clip, note);
        let mut cut = false;
        asks.extend(self.at_once(song, doc, |_, e, a, _| cut = slice_at(e, a, note, at)));
        if cut {
            self.selected.only(clip, note + 1);
        }
    }

    /// **The wheel, as the MIDI editor turns it**: along is a pan, up and down
    /// a zoom about the playhead, with Alt a pan, with Shift the pitches
    /// shown, and over the pitch column or with the chord held, up and down
    /// them.
    fn wheel(&mut self, ctx: &egui::Context, song: &Song<'_>, sight: &Sight, p: Pos2) {
        let l = &sight.l;
        let (scroll, zoom, m) = ctx.input(|i| (i.raw_scroll_delta, i.zoom_delta(), i.modifiers));
        let chord = m.command || m.ctrl;
        if (l.grid.contains(p) || (chord && m.alt)) && scroll.y.abs() > 0.5 {
            let g = &mut self.prefs.grid;
            g.exp = (g.exp + if scroll.y > 0.0 { 1 } else { -1 }).clamp(-7, 3);
            return;
        }
        let Some((lane, track)) = self.lane_under(song, sight, p) else { return };
        let Some(stage) = self.stage(l, lane, track) else { return };
        let axis = stage.axis;
        if zoom != 1.0 && !chord {
            self.view.zoom(1.0 / f64::from(zoom.max(0.01)), stage.t_at(p.x));
            self.prefs.across_s = self.view.len_s;
        }
        if scroll == Vec2::ZERO {
            return;
        }
        if m.shift {
            // Shift turns a wheel sideways on this platform, so either way.
            let keys = (axis.keys * (-(scroll.x + scroll.y) * 0.004).exp()).clamp(KEYS_SHOWN.0, KEYS_SHOWN.1);
            let mid = axis.top - axis.keys * 0.5;
            self.set_axis(track, Axis { top: mid + keys * 0.5, keys });
        } else if chord || stage.at.keys.contains(p) {
            self.set_axis(track, Axis { top: axis.top + scroll.y / stage.row_h(), ..axis });
        } else {
            let along = scroll.x + if m.alt { scroll.y } else { 0.0 };
            self.view.start_s = (self.view.start_s - f64::from(along) / stage.px_per_s()).max(0.0);
            if !m.alt && scroll.y != 0.0 {
                self.view.zoom(f64::from(-scroll.y * 0.005).exp(), self.anchor(song));
                self.prefs.across_s = self.view.len_s;
            }
        }
    }

    /// What a zoom holds still: the playhead, or the middle when it is not in
    /// view, since a zoom about a second off screen pushes the notes away.
    fn anchor(&self, song: &Song<'_>) -> f64 {
        if (self.view.start_s..=self.view.end_s()).contains(&song.at_s) { song.at_s } else { self.view.start_s + self.view.len_s * 0.5 }
    }

    // ── the keys ───────────────────────────────────────────────────────────

    /// **Take the window's keys out of the frame**, so nothing under it hears
    /// them too. The arrows stay where they are while a dial has the focus.
    pub fn take_acts(&self, ctx: &egui::Context) -> Vec<Act> {
        if self.typing {
            return Vec::new();
        }
        let turning = ctx.memory(|m| m.focused()).is_some_and(|f| self.focused != Some(f));
        let mut out = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = e else { return true };
                match act_of(*key, *modifiers) {
                    Some(Act::Pitch(..) | Act::Time(_)) if turning => true,
                    // One press, however long it is down: a hold that has
                    // been ended does not begin again under the same finger.
                    Some(Act::Hear) if *repeat => false,
                    Some(s) => {
                        out.push(s);
                        false
                    }
                    None => true,
                }
            });
        });
        out
    }

    /// **What the keys do.** Escape lets go of one thing at a time: a drag, a
    /// menu, the notes, and then the window. A note that is held is let go
    /// with the drag it is in, and before anything else where it is in none.
    pub fn act(&mut self, ctx: &egui::Context, song: &Song<'_>, acts: &[Act]) -> Vec<Ask> {
        let doc = melody::doc(song.arrangement);
        let mut asks = Vec::new();
        for s in acts {
            if self.grab.is_some() && *s != Act::LetGo {
                continue;
            }
            match *s {
                Act::LetGo => {
                    let heard = self.press.take().is_some();
                    if self.grab.take().is_some() || self.draft.is_some() || heard {
                        self.draft = None;
                        self.turns += 1;
                    } else if self.menu.take().is_some() || !self.offers.is_empty() {
                        self.offers.clear();
                    } else if !self.selected.is_empty() {
                        self.selected.clear();
                    } else {
                        asks.push(Ask::Close);
                    }
                }
                Act::Pitch(up, arrow) => {
                    let key = self.macros(&doc, self.track).key;
                    self.nudge(song, |e, notes, _| {
                        nudge_pitch(e, notes, up, arrow, key);
                    });
                }
                Act::Time(on) => {
                    let Some(grid) = melody::grid(&self.prefs.grid, song.tempo, song.meter) else { continue };
                    self.nudge(song, |e, notes, at| {
                        let Some(r) = notes.first().and_then(|i| e.notes.get(*i)) else { return };
                        let step = grid.step_at(at.heard(e, vowel_at(r) as f64));
                        move_by(e, notes, None, if on { step } else { -step }, at);
                    });
                }
                Act::Hear => {
                    // The first of the notes picked: where a run of them begins.
                    let first = self.selected.clips().filter_map(|c| Some((c, *self.selected.of(c).first()?))).min_by(|a, b| {
                        let at = |(c, n): &(u64, usize)| self.scenes.get(c).and_then(|s| s.bars.get(*n)).map_or(f64::MAX, |b| b.to[0]);
                        at(a).total_cmp(&at(b))
                    });
                    if let Some((clip, note)) = first {
                        self.press_on(ctx, By::Key, self.track, clip, note);
                    }
                }
                Act::Join => asks.extend(self.join(song, &doc)),
                Act::NotANote => asks.extend(self.at_once(song, &doc, |_, e, _, notes| {
                    toggle_not_a_note(e, notes);
                })),
                Act::Snap => self.prefs.snap = !self.prefs.snap,
                Act::Dark => self.prefs.dark = !self.prefs.dark,
                Act::Out | Act::In => {
                    let factor = if *s == Act::Out { 1.3 } else { 1.0 / 1.3 };
                    self.view.zoom(factor, self.anchor(song));
                    self.prefs.across_s = self.view.len_s;
                }
                Act::Fit => {
                    let (at, across) = (self.selected.clone(), self.prefs.across_s);
                    self.prefs.across_s = Self::clip_near(song, self.track).map_or(across, |c| c.len_s * 1.06);
                    self.go_to(self.track, song);
                    self.selected = at;
                }
                Act::All => {
                    let Some(lane) = song.track(self.track).map(|t| t.lane) else { continue };
                    self.selected.clear();
                    // Every clip of it, in view or not: one out of view has no
                    // scene yet, and gets one by being picked. Then the notes
                    // it plays, and none a trim has left out: every pass of a
                    // loop plays the first one's.
                    for c in song.clips_of(lane) {
                        self.selected.add(c.id, 0);
                    }
                    self.frames += 1;
                    self.refresh_scenes(song, &doc);
                    self.selected.clear();
                    for c in song.clips_of(lane) {
                        let (Some(s), Some(pass)) = (self.scenes.get(&c.id), passes(c, c.start_s, c.start_s).next()) else { continue };
                        for i in s.played(pass, f64::NEG_INFINITY, f64::INFINITY) {
                            self.selected.add(c.id, i);
                        }
                    }
                }
            }
        }
        asks
    }

    /// An arrow: on top of what the arrows before it did while one is held, so
    /// a run of them is one moment.
    fn nudge(&mut self, song: &Song<'_>, f: impl Fn(&mut ClipEdits, &[usize], Heeds<'_>)) {
        let Some((began, mut now)) = self.take_up(song) else { return };
        for (id, e) in &mut now {
            if let Some(s) = self.scenes.get(id) {
                f(e, &self.selected.of(*id), s.heeds());
            }
        }
        self.hold(Holder::Hand, began, now, None);
    }

    /// Join the picked notes, and leave picked what they became.
    fn join(&mut self, song: &Song<'_>, doc: &MelodyDoc) -> Option<Ask> {
        let mut made = Selection::default();
        let ask = self.at_once(song, doc, |id, e, a, notes| {
            let left = join(e, a, notes).unwrap_or_else(|| notes.to_vec());
            left.into_iter().for_each(|i| made.add(id, i));
        });
        if ask.is_some() {
            self.selected = made;
        }
        ask
    }

    // ── the frame ──────────────────────────────────────────────────────────

    /// **One frame of the window** in `rect`: read the hand, bring the clips
    /// in view up to date, paint, and answer with what is asked for.
    pub fn show(&mut self, ui: &mut egui::Ui, rect: Rect, song: &Song<'_>, frame: Frame) -> Vec<Ask> {
        let mut asks = Vec::new();
        let (ctx, prefs) = (ui.ctx().clone(), self.prefs);
        let doc = melody::doc(song.arrangement);
        self.frames += 1;
        self.held = None;
        let down = ctx.input(|i| i.pointer.any_down());
        self.spent &= down;
        if song.track(self.track).is_none() {
            // Its Melody was taken off: the window goes on with another's, and
            // a hand still on a dial does not go on to that one's.
            self.spent = down;
            match song.tracks.first() {
                Some(t) => self.go_to(t.id, song),
                None => return vec![Ask::Close],
            }
        }
        self.refresh(&ctx, song, &doc);
        if frame.keys {
            let acts = self.take_acts(&ctx);
            asks.extend(self.act(&ctx, song, &acts));
        }
        let sight = self.sight(song, rect);
        self.pointer(&ctx, song, &doc, &sight, frame, &mut asks);
        self.refresh(&ctx, song, &doc);
        self.listen(&ctx, song, frame);
        // The hand may have picked another track's lane.
        let sight = self.sight(song, rect);
        self.first = if sight.stacked { sight.lanes.start } else { self.first };
        let l = &sight.l;
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        self.paint(&p, &sight, song, &doc);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        ui.set_clip_rect(p.clip_rect());
        if !frame.live || self.menu.is_some() || self.grab.is_some() || self.spent {
            ui.disable();
        }
        self.strip(&mut ui, &p, l, song, frame, &mut asks);
        self.foot(&mut ui, &p, l, song, &doc, &mut asks);
        self.focused = None;
        if frame.reader {
            self.offer_notes(&ui, &sight, song);
        }
        self.hang_menu(&ctx, l, song, &doc, frame, &mut asks);
        // An arrow or a dial is let go when nothing is held any more.
        let held = ctx.input(|i| i.pointer.any_down() || [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().any(|k| i.key_down(*k)));
        if !held && self.draft.as_ref().is_some_and(|d| d.holder == Holder::Hand) {
            asks.extend(self.let_go(song, &doc));
        }
        if !asks.is_empty() || self.draft.is_some() || self.prefs != prefs {
            ctx.request_repaint();
        }
        asks
    }

    /// **What is still in the hand when the window goes away**, let go as its
    /// release would have let it go.
    pub fn close(&mut self, song: &Song<'_>) -> Option<Ask> {
        self.grab = None;
        self.menu = None;
        (self.press, self.held) = (None, None);
        self.let_go(song, &melody::doc(song.arrangement))
    }

    /// Everything but the controls.
    fn paint(&mut self, p: &Painter, sight: &Sight, song: &Song<'_>, doc: &MelodyDoc) {
        let (l, stacked) = (&sight.l, sight.stacked);
        let dress = song.dress;
        let ink = dress.ink();
        p.rect_filled(l.panel, 0.0, dress.face());
        let Some(front) = self.front(song, sight) else { return };
        let grid = melody::grid(&self.prefs.grid, song.tempo, song.meter);
        let mut notes = 0;
        for (i, at) in l.lanes.iter().enumerate() {
            let of = if stacked { song.tracks.get(sight.lanes.start + i) } else { song.track(self.track) };
            let Some(of) = of else { continue };
            let stage = Stage { at: *at, axis: self.axis_of(of.id), view: self.view };
            let p = p.with_clip_rect(at.keys.union(at.roll).intersect(p.clip_rect()));
            paint_rows(&p, &stage, self.macros(doc, of.id).key, song);
            let p = p.with_clip_rect(at.roll.intersect(p.clip_rect()));
            paint_grid(&p, &stage, grid.as_ref(), ink);
            let one = std::slice::from_ref(of);
            let in_lane = if stacked { one } else { song.tracks };
            // The picked track last, so it is in front.
            for t in in_lane.iter().filter(|t| t.id != self.track).chain(in_lane.iter().filter(|t| t.id == self.track)) {
                notes += self.paint_track(&p, &stage, t, song, stacked);
            }
            if stacked {
                let color = seen_on(of.color, dress.face());
                let name = crate::arrangement_panel::cut_to(&p, at.roll.width() * 0.4, &of.name, &font(10.0));
                p.text(at.roll.min + Vec2::new(7.0, 4.0), Align2::LEFT_TOP, name, font(10.0), color);
                if of.id == self.track {
                    p.line_segment([at.roll.left_top() + Vec2::new(1.5, 0.0), at.roll.left_bottom() + Vec2::new(1.5, 0.0)], Stroke::new(3.0_f32, color));
                }
            }
            if of.id == self.track {
                // And why a note that is held is not heard.
                let mute = match (song.sounding, &self.held) {
                    (Sounding::Refused(press, why), Some(h)) if h.press == *press => Some(why.as_str()),
                    _ => None,
                };
                if let Some(words) = self.refusal(song).or(mute) {
                    paint_line(&p, at.roll, words, song.clips_of(of.lane).next().is_some(), &dress);
                }
            }
            if let Some(Grab::Marquee { lane, t, c, press, .. }) = &self.grab {
                if *lane == i && (self.hand - *press).length() > DEAD {
                    let r = Rect::from_two_pos(Pos2::new(stage.x_of(*t), stage.y_of(*c)), self.hand);
                    p.rect_filled(r, 0.0, ink.gamma_multiply(0.08));
                    p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, ink.gamma_multiply(0.6)), StrokeKind::Inside);
                }
            }
        }
        paint_ruler(p, l, &front, song, ink);
        let x = front.x_of(song.at_s);
        if front.at.roll.x_range().contains(x) {
            p.line_segment([Pos2::new(x, l.ruler.top()), Pos2::new(x, l.foot.top())], Stroke::new(1.0_f32, PLAYHEAD));
        }
        if let Some(words) = self.readout(song) {
            let room = Rect::from_min_max(Pos2::new(l.panel.left(), l.ruler.bottom()), Pos2::new(l.panel.right(), l.foot.top()));
            paint_readout(p, room, self.hand, &words, &dress);
        }
        #[cfg(test)]
        {
            self.looked = notes;
        }
        let _ = notes;
    }

    /// One track's clips in one lane. Answers how many notes it looked at.
    fn paint_track(&self, p: &Painter, st: &Stage, t: &Track, song: &Song<'_>, stacked: bool) -> usize {
        let (face, ink) = (song.dress.face(), song.dress.ink());
        let front = t.id == self.track;
        let color = seen_on(t.color, face);
        let mut looked = 0;
        for clip in song.clips_of(t.lane) {
            if clip.start_s > st.view.end_s() || clip.start_s + clip.len_s < st.view.start_s {
                continue;
            }
            let (x0, x1) = (st.x_of(clip.start_s), st.x_of(clip.start_s + clip.len_s));
            let roll = st.at.roll;
            let here = Rect::from_min_max(Pos2::new(x0.max(roll.left()), roll.top()), Pos2::new(x1.min(roll.right()), roll.bottom()));
            if front || stacked {
                if let Some(info) = song.infos.get(&clip.id) {
                    paint_wave(p, st, clip, info, ink.gamma_multiply(0.10));
                }
                for x in [x0, x1].into_iter().filter(|x| roll.x_range().contains(*x)) {
                    p.line_segment([Pos2::new(x, roll.top()), Pos2::new(x, roll.bottom())], Stroke::new(1.0_f32, color.gamma_multiply(0.5)));
                }
            }
            if let Some(s) = self.scenes.get(&clip.id).filter(|_| t.live) {
                let sounds = |p: &&Press| p.clip == clip.id && *song.sounding == Sounding::Press(p.held.press);
                let heard = self.press.as_ref().filter(|p| self.held.is_some() && sounds(p)).map(|p| p.note);
                let hand = Brush { color, ink, front: front || stacked, picked: &self.selected, heard, flats: song.flats };
                for span in passes(clip, st.view.start_s, st.view.end_s()) {
                    let cut = Rect::from_x_y_ranges(st.x_of(span.1)..=st.x_of(span.2), roll.y_range());
                    let p = p.with_clip_rect(cut.expand2(Vec2::new(1.0, 0.0)).intersect(p.clip_rect()));
                    looked += s.bars_in(st.view.start_s - span.0, st.view.end_s() - span.0).len();
                    paint_notes(&p, st, clip.id, s, span, &hand);
                    let (sung, planned) = if front { (0.62, 1.0) } else { (0.34, 0.6) };
                    paint_curves(&p, st, s, span, ink.gamma_multiply(sung), Some(color.gamma_multiply(planned)));
                    paint_names(&p, st, s, span, &hand);
                }
            }
            if !(front || stacked) || !t.live {
                continue;
            }
            let heard = song.heard.get(&clip.id);
            let newer = self.scenes.get(&clip.id).is_some_and(|s| s.newer);
            let words = match heard.map(|h| (&h.hearing, h.analysis.as_ref())) {
                Some((Hearing::Refused(why), _)) => why.as_str(),
                None => "listening",
                Some((Hearing::Listening, a)) if a.is_none_or(|a| !a.done) => "listening",
                _ if newer => "A newer Tangent wrote these edits. They are kept as they are and cannot be changed here.",
                _ => continue,
            };
            let notes = self.scenes.get(&clip.id).is_some_and(|s| !s.bars.is_empty());
            paint_line(p, here, words, notes, &song.dress);
        }
        looked
    }

    // ── the controls ───────────────────────────────────────────────────────

    /// **The strip along the top**: a tab a track, and the switches.
    fn strip(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Layout, song: &Song<'_>, frame: Frame, asks: &mut Vec<Ask>) {
        if !l.strip.is_positive() {
            return;
        }
        let (ground, ink) = (song.dress.strip(), song.dress.ink());
        p.rect_filled(l.strip, 0.0, ground);
        // The bare strip is what the window is moved by, so it is asked for
        // first and everything on it lies over it.
        let bare = ui.interact(l.strip, egui::Id::new("melody strip"), Sense::click_and_drag());
        if frame.window && bare.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            asks.push(Ask::Carry);
        }
        let last = [l.stack, l.snap].into_iter().filter(|r| r.is_positive()).map(|r| r.left()).fold(f32::INFINITY, f32::min);
        let mut x = l.strip.left() + 6.0;
        for (i, t) in song.tracks.iter().enumerate() {
            let room = last - 8.0 - x;
            if room < 40.0 {
                break;
            }
            let on = t.id == self.track;
            let f = font(11.0);
            let name = crate::arrangement_panel::cut_to(p, (room - 26.0).min(150.0), &t.name, &f);
            let galley = p.layout_no_wrap(name, f, if on { ink } else { ink.gamma_multiply(0.62) });
            let r = Rect::from_min_size(Pos2::new(x, l.strip.top() + 4.0), Vec2::new(galley.size().x + 24.0, STRIP_H - 8.0));
            if on {
                p.rect_filled(r, 3.0, ink.gamma_multiply(0.14));
            }
            p.circle_filled(Pos2::new(r.left() + 9.0, r.center().y), 4.0, seen_on(t.color, ground));
            p.galley(Pos2::new(r.left() + 18.0, r.center().y - galley.size().y * 0.5), galley, ink);
            let resp = ui.interact(r, egui::Id::new(("melody track", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, format!("track {}", t.name)));
            ring(p, &resp, r, ink);
            if resp.clicked() && !on {
                self.track = t.id;
                self.selected.clear();
                self.offers.clear();
                self.unfitted = true;
            }
            x = r.right() + 4.0;
        }
        if chip(ui, p, l.stack, "STACK", self.prefs.stacked, ground, ink, "each track in a lane of its own") {
            self.prefs.stacked = !self.prefs.stacked;
            self.unfitted = true;
        }
        if chip(ui, p, l.snap, "SNAP", self.prefs.snap, ground, ink, "notes moved in time land on the grid (G)") {
            self.prefs.snap = !self.prefs.snap;
        }
        let word = grid_word(&self.prefs.grid, song.meter);
        if chip(ui, p, l.grid, &word, false, ground, ink, "the grid notes are moved on") {
            self.menu = Some(Menu { of: MenuOf::Grid { track: false }, at: l.grid.left_bottom(), new: true });
        }
        let c = l.close.center();
        for s in [-1.0_f32, 1.0] {
            p.line_segment([c + Vec2::new(-4.5, -4.5 * s), c + Vec2::new(4.5, 4.5 * s)], Stroke::new(1.5_f32, ink.gamma_multiply(0.75)));
        }
        let resp = ui.interact(l.close, egui::Id::new("melody close"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "close Melody"));
        ring(p, &resp, l.close, ink);
        if resp.clicked() {
            asks.push(Ask::Close);
        }
    }

    /// Whether TIME is doing anything on the picked track: its grid is the
    /// track's own then, and the window's grid may change without moving it.
    /// Asked of the document and not of the scenes, which are only of the
    /// clips that have been in view.
    fn timed(&self, song: &Song<'_>, m: &TrackMacros) -> bool {
        let Some(lane) = song.track(self.track).map(|t| t.lane) else { return false };
        m.quantize > 0.0 || song.clips_of(lane).any(melody::has_timed_notes)
    }

    /// **A macro put at `v`**: the picked notes' own, or the track's.
    fn turn(&mut self, song: &Song<'_>, doc: &MelodyDoc, which: Macro, v: f32) {
        let track = melody::macros(doc, self.track);
        let mut m = self.macros(doc, self.track);
        // The grid TIME moves things to is taken when it first leaves zero, so
        // that editing on another grid later does not move what is in time.
        // And given back when the same turn goes home: a dial that ended where
        // it began has changed nothing.
        if which == Macro::Quantize && !self.timed(song, &track) {
            m.grid = if whole(v) > 0.0 { self.prefs.grid } else { track.grid };
        }
        if self.selected.is_empty() {
            *percent(&mut m, which) = v;
            self.hold_track(doc, m);
            return;
        }
        let Some((began, mut now)) = self.take_up(song) else { return };
        for (id, e) in &mut now {
            e.set_override(&self.selected.of(*id), which, Some(v));
        }
        let macros = (m != track).then_some((track, m));
        self.hold(Holder::Hand, began, now, macros);
        if let Some(d) = self.draft.as_mut() {
            d.dial = Some(which);
        }
    }

    /// The track's options, changed by one press.
    fn set_track(&mut self, song: &Song<'_>, doc: &MelodyDoc, f: impl FnOnce(&mut TrackMacros)) -> Option<Ask> {
        let mut m = melody::macros(doc, self.track);
        f(&mut m);
        self.hold_track(doc, m);
        self.let_go(song, doc)
    }

    /// The track's macros in the hand, beside whatever of its notes already is.
    fn hold_track(&mut self, doc: &MelodyDoc, m: TrackMacros) {
        let (began, now) = self.draft.take().map(|d| (d.began, d.now)).unwrap_or_default();
        self.hold(Holder::Hand, began, now, Some((melody::macros(doc, self.track), m)));
    }

    /// What a macro reads: the picked notes' own, or the track's; and whether
    /// the picked notes agree on it.
    fn reads(&self, m: &TrackMacros, which: Macro) -> (f32, bool) {
        let mut found: Option<f32> = None;
        for id in self.selected.clips() {
            let rows = self.draft.as_ref().and_then(|d| d.now.get(&id)).or_else(|| self.scenes.get(&id).map(|s| &s.edits));
            for r in rows.iter().flat_map(|e| self.selected.0[&id].iter().filter_map(|i| e.notes.get(*i))) {
                let v = asked(r, m, which);
                match found {
                    Some(f) if (f - v).abs() > 5.0e-4 => return (f, false),
                    _ => found = Some(v),
                }
            }
        }
        (found.unwrap_or_else(|| asked_of_track(m, which)), true)
    }

    /// **The strip along the bottom**: three macros, and what they aim at.
    fn foot(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Layout, song: &Song<'_>, doc: &MelodyDoc, asks: &mut Vec<Ask>) {
        let r = l.foot;
        if !r.is_positive() {
            return;
        }
        let style = song.dress.style();
        let st = &style;
        p.rect_filled(r, 0.0, st.s.bg);
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, song.dress.ink().gamma_multiply(0.3)));
        let v = &mut ui.style_mut().visuals;
        v.extreme_bg_color = st.s.well;
        v.override_text_color = Some(st.s.ink);
        v.selection.bg_fill = st.s.hover;
        v.selection.stroke = Stroke::new(1.0_f32, st.s.ink);
        let dead = self.refusal(song).is_some();
        let m = self.macros(doc, self.track);
        let track = melody::macros(doc, self.track);
        // Whose the dials are, in the place the eye goes before the hand.
        let n = self.selected.len();
        let whose = match n {
            0 => "the whole track".to_owned(),
            1 => "this note alone".to_owned(),
            _ => format!("these {n} notes alone"),
        };
        let dial_w = 62.0_f32.min(r.width() * 0.105);
        let left = r.left() + 8.0;
        let dials = Rect::from_min_size(Pos2::new(left, r.top() + 4.0), Vec2::new(dial_w * 3.0, r.height() - 8.0));
        let ink = if n > 0 { st.s.ink } else { st.s.faint };
        face::fitted_word(p, Pos2::new(dials.center().x, dials.top()), Align2::CENTER_TOP, dials.width(), &whose, 10.0, crate::fonts::courier(), ink);
        self.typing = false;
        for (i, (which, name, tip)) in [
            (Macro::Center, "PITCH", "moves each note to the nearest right note"),
            (Macro::Correct, "DRIFT", "flattens the slow wander inside a note"),
            (Macro::Quantize, "TIME", "moves each note onto the rhythm grid"),
        ]
        .into_iter()
        .enumerate()
        {
            let cell = Rect::from_min_max(
                Pos2::new(left + dial_w * i as f32, dials.top() + 13.0),
                Pos2::new(left + dial_w * (i + 1) as f32, dials.bottom()),
            );
            let (value, agree) = self.reads(&m, which);
            let reading = if agree { format!("{:.0}", value * 100.0) } else { "mixed".to_owned() };
            let default = if n > 0 { asked_of_track(&track, which) } else { 0.0 };
            let id = egui::Id::new(("melody dial", i));
            let dial = Dial { dead, typed: true, tip: Some(tip), ..Dial::new(id, name, &reading, value, default) };
            match face::dial(ui, p, st, cell, &dial).filter(|_| !self.spent) {
                Some(SliderAsk::Value(v)) => self.turn(song, doc, which, v),
                Some(SliderAsk::Type(words)) => {
                    let typed = words.trim().trim_end_matches('%').trim().parse::<f32>().ok().filter(|v| v.is_finite());
                    if let Some(v) = typed {
                        self.turn(song, doc, which, (v / 100.0).clamp(0.0, 1.0));
                    }
                }
                None => {}
            }
            self.typing |= ui.data(|d| d.get_temp::<String>(id.with("reading")).is_some());
        }
        let rest = Rect::from_min_max(Pos2::new(dials.right() + 12.0, r.top() + 6.0), Pos2::new(r.right() - 10.0, r.bottom() - 6.0));
        if rest.width() < 120.0 {
            return;
        }
        let mut p = p.clone();
        if dead {
            // Drawn as what it is, a set of controls that cannot be used now.
            p.set_opacity(0.45);
        }
        ui.add_enabled_ui(!dead, |ui| self.aims(ui, &p, st, rest, song, doc, &m, asks));
    }

    /// The key, the scale and SUGGEST over the vibrato, the range and the
    /// rhythm grid.
    #[allow(clippy::too_many_arguments)]
    fn aims(&mut self, ui: &mut egui::Ui, p: &Painter, st: &FaceStyle, at: Rect, song: &Song<'_>, doc: &MelodyDoc, m: &TrackMacros, asks: &mut Vec<Ask>) {
        let (gap, h) = (10.0, at.height() * 0.5);
        // One row cut into cells by share, a word over each.
        let row = |i: usize, shares: &[f32]| -> Vec<Rect> {
            let w = at.width() - gap * (shares.len() - 1) as f32;
            let all: f32 = shares.iter().sum();
            let mut x = at.left();
            shares
                .iter()
                .map(|s| {
                    let r = Rect::from_min_size(Pos2::new(x, at.top() + h * i as f32), Vec2::new(w * s / all, h - 3.0));
                    x = r.right() + gap;
                    r
                })
                .collect()
        };
        let cell = |r: Rect, word: &str| {
            face::fitted_word(p, r.left_top(), Align2::LEFT_TOP, r.width(), word, 9.5, crate::fonts::courier_bold(), st.s.faint);
            Rect::from_min_max(Pos2::new(r.left(), r.top() + 13.0), Pos2::new(r.right(), (r.top() + 13.0 + 24.0).min(r.bottom())))
        };
        let top = row(0, &[0.7, 1.7, 1.0, 2.6]);
        let tonic = m.key.map_or("none", |k| class_word(k.tonic, song.flats));
        let r = cell(top[0], "key");
        if chooser(ui, p, st, r, "key", tonic, true, "PITCH moves notes to this key; without one, to the nearest semitone") {
            self.menu = Some(Menu { of: MenuOf::Tonic, at: r.left_top(), new: true });
        }
        let scale = m.key.map_or_else(|| "every semitone".to_owned(), |k| mode_word(k.mode));
        let r = cell(top[1], "scale");
        if chooser(ui, p, st, r, "scale", &scale, m.key.is_some(), "which notes of the key are right") {
            self.menu = Some(Menu { of: MenuOf::Scale, at: r.left_top(), new: true });
        }
        let r = cell(top[2], "");
        if press(ui, p, st, r, "SUGGEST", "find the two likeliest keys; nothing changes until one is pressed") {
            self.offers = self.suggest(song);
        }
        let r = cell(top[3], if self.offers.is_empty() { "" } else { "press one to take it" });
        for (i, key) in self.offers.clone().into_iter().enumerate() {
            let w = (r.width() - 6.0) * 0.5;
            let r = Rect::from_min_size(Pos2::new(r.left() + (w + 6.0) * i as f32, r.top()), Vec2::new(w, r.height()));
            if press(ui, p, st, r, &key_word(Some(key), song.flats), "take this key") {
                asks.extend(self.set_track(song, doc, |m| m.key = Some(key)));
                self.offers.clear();
            }
        }
        let foot = row(1, &[1.6, 3.0, 1.2]);
        let at = if m.vibrato == VibratoMode::Keep { 0.0 } else { 1.0 };
        let r = cell(foot[0], "vibrato");
        if let Some(v) = face::segments(ui, p, st, egui::Id::new("melody vibrato"), "vibrato", r, at, 0.0, &["keep", "flatten"]) {
            let to = if v < 0.5 { VibratoMode::Keep } else { VibratoMode::Flatten };
            asks.extend(self.set_track(song, doc, |m| m.vibrato = to));
        }
        let at = Range::ALL.iter().position(|r| *r == m.range).unwrap_or(0) as f32 / 2.0;
        let r = cell(foot[1], "listen for");
        if let Some(v) = face::segments(ui, p, st, egui::Id::new("melody range"), "listen for", r, at, 0.0, &["voice", "bass", "instrument"]) {
            let to = Range::ALL[face::step_of(v, 3)];
            asks.extend(self.set_track(song, doc, |m| m.range = to));
        }
        // Until TIME is up, the grid it would take is the window's.
        let own = self.timed(song, m);
        let word = grid_word(if own { &m.grid } else { &self.prefs.grid }, song.meter);
        let r = cell(foot[2], "rhythm grid");
        if chooser(ui, p, st, r, "rhythm grid", &word, true, "the lines TIME moves notes to") {
            self.menu = Some(Menu { of: MenuOf::Grid { track: own }, at: r.left_top(), new: true });
        }
    }

    /// The two likeliest keys of the picked track's notes.
    fn suggest(&self, song: &Song<'_>) -> Vec<KeyScale> {
        let Some(lane) = song.track(self.track).map(|t| t.lane) else { return Vec::new() };
        let mut clips: Vec<&ArrClip> = song.clips_of(lane).collect();
        clips.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
        let heard: Vec<(f32, f32, f32)> = clips
            .iter()
            .filter_map(|c| Some((c, song.analysis(c.id)?, passes(c, c.start_s, c.start_s).next()?)))
            .flat_map(|(c, a, (_, from, to))| {
                // What a trim has left out is no part of the song's key.
                let map = ClipMap::new(c, a.rate, a.frames);
                let played = move |n: &&tangent_melody::analysis::Detected| map.heard_s(n.end as f64) > from && map.heard_s(n.start as f64) < to;
                a.notes.iter().filter(played).map(|n| (n.centre_c, (n.end - n.vowel) as f32 / a.rate.max(1) as f32, n.confidence))
            })
            .collect();
        scale::suggest(&heard).into_iter().take(2).map(|(k, _)| k).collect()
    }

    // ── the menus ──────────────────────────────────────────────────────────

    /// What a menu says: each row's words, whether it is what stands, and
    /// whether it can be pressed.
    fn rows(&self, of: MenuOf, song: &Song<'_>, m: &TrackMacros) -> Vec<(String, bool, bool)> {
        match of {
            MenuOf::Note => {
                let ghost = self.picked_rows().all(|r| r.flags & NOT_A_NOTE != 0);
                let can = self.refusal(song).is_none();
                let sung = self.picked_rows().any(|r| r.shift_c != 0 || r.flags != 0 || r.ovr.is_some() || (r.t_start, r.t_end) != (r.start, r.end));
                let not = if ghost { "a note after all" } else { "not a note" };
                vec![
                    ("up a step".to_owned(), false, can),
                    ("down a step".to_owned(), false, can),
                    ("up an octave".to_owned(), false, can),
                    ("down an octave".to_owned(), false, can),
                    ("join with the next".to_owned(), false, can),
                    (not.to_owned(), false, can),
                    ("back to what was sung".to_owned(), false, can && sung),
                ]
            }
            MenuOf::Tonic => std::iter::once(("none".to_owned(), m.key.is_none(), true))
                .chain((0..12).map(|pc| (class_word(pc, song.flats).to_owned(), m.key.is_some_and(|k| k.tonic % 12 == pc), true)))
                .collect(),
            MenuOf::Scale => {
                Mode::ALL.into_iter().map(|mode| (mode_word(mode), m.key.is_some_and(|k| k.mode == mode), true)).collect()
            }
            MenuOf::Grid { track } => {
                let g = if track { m.grid } else { self.prefs.grid };
                let rung = |exp| (grid_word(&GridSnap { exp, triplet: false, swing_pct: 0.0 }, song.meter), g.exp == exp, true);
                RUNGS.into_iter().map(rung).chain([("triplets".to_owned(), g.triplet, true), ("swing".to_owned(), g.swing_pct > 0.0, true)]).collect()
            }
        }
    }

    fn picked_rows(&self) -> impl Iterator<Item = &NoteRow> {
        self.selected.0.iter().filter_map(|(id, n)| Some((self.scenes.get(id)?, n))).flat_map(|(s, n)| n.iter().filter_map(|i| s.edits.notes.get(*i)))
    }

    /// **A row of a menu pressed.**
    fn choose(&mut self, of: MenuOf, row: usize, song: &Song<'_>, doc: &MelodyDoc) -> Vec<Ask> {
        let key = melody::macros(doc, self.track).key;
        let step = |s: &mut Self, up, arrow| {
            s.at_once(song, doc, |_, e, _, notes| {
                nudge_pitch(e, notes, up, arrow, key);
            })
        };
        let ask = match (of, row) {
            (MenuOf::Note, 0 | 1) => step(self, row == 0, Arrow::Step),
            (MenuOf::Note, 2 | 3) => step(self, row == 2, Arrow::Octave),
            (MenuOf::Note, 4) => self.join(song, doc),
            (MenuOf::Note, 5) => self.at_once(song, doc, |_, e, _, notes| {
                toggle_not_a_note(e, notes);
            }),
            (MenuOf::Note, _) => self.at_once(song, doc, |_, e, _, notes| {
                e.clear(notes);
            }),
            (MenuOf::Tonic, 0) => self.set_track(song, doc, |m| m.key = None),
            (MenuOf::Tonic, n) => self.set_track(song, doc, |m| {
                let mode = m.key.map_or(Mode::Major, |k| k.mode);
                m.key = Some(KeyScale { tonic: n as u8 - 1, mode });
            }),
            (MenuOf::Scale, n) => self.set_track(song, doc, |m| {
                if let Some(k) = m.key.as_mut() {
                    k.mode = Mode::ALL[n.min(Mode::ALL.len() - 1)];
                }
            }),
            (MenuOf::Grid { track }, n) => {
                let turn = |g: &mut GridSnap| match n.checked_sub(RUNGS.len()) {
                    None => g.exp = RUNGS[n],
                    Some(0) => (g.triplet, g.swing_pct) = (!g.triplet, 0.0),
                    Some(_) => (g.triplet, g.swing_pct) = (false, if g.swing_pct > 0.0 { 0.0 } else { SWING }),
                };
                if track {
                    self.set_track(song, doc, |m| turn(&mut m.grid))
                } else {
                    turn(&mut self.prefs.grid);
                    None
                }
            }
        };
        ask.into_iter().collect()
    }

    /// The menu that is up, over everything, and put away by a press anywhere
    /// else, which does nothing more than that.
    fn hang_menu(&mut self, ctx: &egui::Context, l: &Layout, song: &Song<'_>, doc: &MelodyDoc, frame: Frame, asks: &mut Vec<Ask>) {
        let Some(menu) = self.menu else { return };
        if !frame.live {
            self.menu = None;
            return;
        }
        const ROW: f32 = 19.0;
        let rows = self.rows(menu.of, song, &melody::macros(doc, self.track));
        let st = song.dress.style();
        let w = if menu.of == MenuOf::Note { 176.0 } else { 134.0 };
        let size = Vec2::new(w, ROW * rows.len() as f32 + 6.0);
        // Held inside the panel: under a canvas panel there is another
        // surface, and a row out there would be a press on that.
        let at = Pos2::new(
            menu.at.x.min(l.panel.right() - size.x - 4.0).max(l.panel.left() + 4.0),
            menu.at.y.min(l.panel.bottom() - size.y - 4.0).max(l.panel.top() + 4.0),
        );
        let plate = Rect::from_min_size(at, size);
        let mut chosen = None;
        egui::Area::new(egui::Id::new("melody menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(false).fade_in(false).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(size, Sense::click());
            let p = ui.painter();
            p.rect_filled(r, 4.0, st.s.bg);
            p.rect_stroke(r, 4.0, Stroke::new(1.2_f32, st.s.edge), StrokeKind::Inside);
            for (i, (word, on, can)) in rows.iter().enumerate() {
                let row = Rect::from_min_size(r.min + Vec2::new(3.0, 3.0 + ROW * i as f32), Vec2::new(w - 6.0, ROW));
                let resp = ui.interact(row, egui::Id::new(("melody menu row", i)), if *can { Sense::click() } else { Sense::hover() });
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, *can, *on, word));
                if *can && (resp.hovered() || resp.has_focus()) {
                    ui.painter().rect_filled(row, 3.0, st.s.hover);
                }
                let ink = if *can { st.s.ink } else { st.s.faint.gamma_multiply(0.7) };
                ui.painter().text(Pos2::new(row.left() + 9.0, row.center().y), Align2::LEFT_CENTER, word, font(12.0), ink);
                if *on {
                    // Two strokes and not a glyph: the fonts here do not all
                    // carry a tick.
                    let c = Pos2::new(row.right() - 12.0, row.center().y);
                    let mark = vec![c + Vec2::new(-4.0, 0.0), c + Vec2::new(-1.0, 3.5), c + Vec2::new(4.5, -4.0)];
                    ui.painter().add(egui::Shape::line(mark, Stroke::new(1.6_f32, ink)));
                }
                if resp.clicked() {
                    chosen = Some(i);
                }
            }
        });
        if let Some(i) = chosen {
            self.menu = None;
            asks.extend(self.choose(menu.of, i, song, doc));
            return;
        }
        let away = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_none_or(|p| !plate.contains(p)));
        if away && !menu.new {
            self.menu = None;
        } else if let Some(m) = self.menu.as_mut() {
            m.new = false;
        }
    }

    // ── for a screen reader ────────────────────────────────────────────────

    /// The notes in view, each a stop for the keyboard that says what it is.
    /// Landing on one picks it, so the arrows and the letters are its.
    fn offer_notes(&mut self, ui: &egui::Ui, sight: &Sight, song: &Song<'_>) {
        let Some(stage) = self.front(song, sight) else { return };
        let nodes = self.note_nodes(&stage, song);
        let list: Vec<crate::a11y::Node> = nodes.iter().map(|n| n.2.clone()).collect();
        for ((clip, note, node), resp) in nodes.iter().zip(crate::a11y::install(ui, &list)) {
            if !resp.has_focus() {
                continue;
            }
            self.focused = Some(resp.id);
            // The arrows are the note's, so the focus must not walk on them.
            let arrows = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, arrows));
            crate::a11y::draw_focus_ring(ui.painter(), node.rect, song.dress.ink());
            if !self.selected.has(*clip, *note) {
                self.selected.only(*clip, *note);
            }
        }
    }

    /// The picked track's notes in view, in the order they are sung: the ones
    /// that are played, and each of them once, where a loop first brings it.
    pub(crate) fn note_nodes(&self, stage: &Stage, song: &Song<'_>) -> Vec<(u64, usize, crate::a11y::Node)> {
        let mut out = Vec::new();
        let Some(lane) = song.track(self.track).map(|t| t.lane) else { return out };
        for clip in song.clips_of(lane) {
            let Some(s) = self.scenes.get(&clip.id) else { continue };
            let (from, to) = (stage.view.start_s, stage.view.end_s());
            let mut had = BTreeSet::new();
            for (pass, i) in passes(clip, from, to).flat_map(|pass| s.played(pass, from, to).map(move |i| (pass, i))) {
                let (b, by) = (&s.bars[i], pass.0);
                let cut = Rect::from_x_y_ranges(stage.x_of(pass.1)..=stage.x_of(pass.2), stage.at.roll.y_range());
                let r = stage.bar(b.to[0], b.to[2], by, b.to_c, b.level).intersect(stage.at.roll).intersect(cut);
                if out.len() >= NOTES_READ || !r.is_positive() || !had.insert(i) {
                    continue;
                }
                let (bar, beat) = song.meter.bar_beat_at_quarter(song.tempo.beat_at_seconds((b.to[1] + by).max(0.0)) + 1.0e-6);
                let what = if b.ghost { "not a note, " } else { "" };
                let says = format!("{what}{}, bar {} beat {:.0}", spoken_pitch(b.to_c, song.flats), bar + 1, beat.floor() + 1.0);
                out.push((clip.id, i, crate::a11y::Node::readout(note_id(clip.id, i), r, format!("note {}", i + 1), says)));
            }
        }
        out
    }
}

/// The most notes offered to the keyboard at once. A window zoomed out over a
/// whole song is not something anybody tabs through.
const NOTES_READ: usize = 256;

fn note_id(clip: u64, note: usize) -> egui::Id {
    egui::Id::new(("melody note", clip, note))
}

/// A pitch for the ear: a reader says a sharp sign as "number sign".
fn spoken_pitch(cents: f64, flats: bool) -> String {
    let semitone = (cents / 100.0).round();
    let off = (cents - semitone * 100.0).round() as i32;
    let name = class_word(semitone.rem_euclid(12.0) as u8, flats);
    let name = match name.split_at(1) {
        (letter, "#") => format!("{letter} sharp"),
        (letter, "b") => format!("{letter} flat"),
        _ => name.to_owned(),
    };
    let octave = (semitone / 12.0).floor() as i32 - 1;
    match off {
        0 => format!("{name} {octave}"),
        o if o > 0 => format!("{name} {octave}, {o} cents sharp"),
        o => format!("{name} {octave}, {} cents flat", -o),
    }
}

/// The grids on offer: four bars down to a thirty-second.
const RUNGS: [i8; 7] = [1, 0, -1, -2, -3, -4, -5];
/// Where a swung off-beat sits in its pair: the shuffle the MIDI editor
/// ships with.
const SWING: f64 = 0.667;

fn asked_of_track(m: &TrackMacros, which: Macro) -> f32 {
    match which {
        Macro::Center => m.center,
        Macro::Correct => m.correct,
        Macro::Quantize => m.quantize,
    }
}

/// The ring round a control the keyboard is on.
fn ring(p: &Painter, resp: &egui::Response, r: Rect, ink: Color32) {
    if resp.has_focus() {
        crate::a11y::draw_focus_ring(p, r.shrink(1.0), ink);
    }
}

/// A chip on the strip, the MIDI editor's: lit is on.
#[allow(clippy::too_many_arguments)]
fn chip(ui: &mut egui::Ui, p: &Painter, r: Rect, word: &str, lit: bool, ground: Color32, ink: Color32, tip: &str) -> bool {
    if !r.is_positive() {
        return false;
    }
    if lit {
        p.rect_filled(r, 3.0, ink.gamma_multiply(0.85));
    }
    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, ink.gamma_multiply(if lit { 0.9 } else { 0.4 })), StrokeKind::Inside);
    let on = if lit { ground } else { ink.gamma_multiply(0.75) };
    crate::arrangement_panel::paint_fitted_word(p, r, r.shrink(1.0), word, crate::fonts::courier(), r.height() * 0.55, on);
    let resp = ui.interact(r, egui::Id::new(("melody chip", tip)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, lit, format!("{word}, {tip}")));
    ring(p, &resp, r, ink);
    resp.on_hover_text(tip).clicked()
}

/// A raised plate with a word on it, pressed.
fn press(ui: &mut egui::Ui, p: &Painter, st: &FaceStyle, r: Rect, word: &str, tip: &str) -> bool {
    let resp = ui.interact(r, egui::Id::new(("melody press", word)), Sense::click());
    p.rect_filled(r, 3.0, if resp.hovered() { st.s.hover } else { st.s.raised });
    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);
    face::fitted_word(p, r.center(), Align2::CENTER_CENTER, r.width() - 8.0, word, 11.0, crate::fonts::courier_bold(), st.s.ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, word));
    ring(p, &resp, r, st.s.edge);
    resp.on_hover_text(tip).clicked()
}

/// What stands, on a well with a mark that says there is a list behind it.
#[allow(clippy::too_many_arguments)]
fn chooser(ui: &mut egui::Ui, p: &Painter, st: &FaceStyle, r: Rect, name: &str, word: &str, can: bool, tip: &str) -> bool {
    let resp = ui.interact(r, egui::Id::new(("melody chooser", name)), if can { Sense::click() } else { Sense::hover() });
    p.rect_filled(r, 3.0, if can && resp.hovered() { st.s.hover } else { st.s.raised });
    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);
    let ink = if can { st.s.ink } else { st.s.faint };
    face::fitted_word(p, Pos2::new(r.left() + 7.0, r.center().y), Align2::LEFT_CENTER, r.width() - 22.0, word, 11.0, crate::fonts::courier_bold(), ink);
    if can {
        let c = Pos2::new(r.right() - 9.0, r.center().y);
        let mark = vec![c + Vec2::new(-3.5, -2.0), c + Vec2::new(3.5, -2.0), c + Vec2::new(0.0, 2.5)];
        p.add(egui::Shape::convex_polygon(mark, ink, Stroke::NONE));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, can, format!("{name}, {word}")));
    ring(p, &resp, r, st.s.edge);
    resp.on_hover_text(tip).clicked()
}

#[cfg(test)]
#[path = "melody_panel_tests.rs"]
mod tests;
