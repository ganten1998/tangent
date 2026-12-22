//! **Melody's third milestone, the edit model: what it has to prove.**
//!
//! The model, the macros and the plan against the synthetic singer's answer
//! key ([`Truth::to_analysis`]), so nothing here depends on how well the
//! tracker hears: the laws R3, R8 and R10 of
//! `docs/design/melody-m2-to-m5.md`, the JSON fixed point of `model.rs`'s
//! header, and what `plan.rs` promises the renderer and the host's warp.
//!
//! Every rule here was seen to bite: 36 one-line breaks of the three files
//! (a tie sent down, a clamp left out, a ghost moved), each failing the test
//! that names it.
//!
//! The one measurement is `#[ignore]`d, to run in release on a quiet machine:
//!
//! ```text
//! cargo test --release -p tangent-melody --test m3_edits -- --ignored --nocapture
//! ```

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use tangent_melody::analysis::{analyse, hop_count, Analysis, Options, Range};
use tangent_melody::model::{
    Anchor, ClipEdits, GridSnap, Macro, MelodyDoc, NoteRow, Overrides, TrackMacros, VibratoMode, DOC_V, EDITS_V, MAX_SHIFT_C, MIN_NOTE_S,
    TARGET_LOCKED,
};
use tangent_melody::plan::{compose, compose_with, Drifts, LinearMap, Plan, TimeAnchor, TimeMap};
use tangent_melody::scale::{suggest, target_c, KeyScale, Mode};
use tangent_melody::shape;
use tangent_melody::synth::{sing, Lcg, Onset, SynthNote, Truth, Vibrato, VoiceSpec};

const RATE: u32 = 48_000;

// ── the material ───────────────────────────────────────────────────────────

/// Eleven notes, none of them on a semitone: rests, plosives and sibilants,
/// three legato joins (one of them with a drift and a vibrato either side), a
/// scoop, and long notes that drift.
fn phrase() -> Truth {
    sing(&phrase_spec()).1
}

fn phrase_spec() -> VoiceSpec {
    let vib = Vibrato::new(5.5, 45.0);
    VoiceSpec::new(RATE)
        .note(SynthNote::new(5523.0, 0.45))
        .rest(0.12)
        .note(SynthNote::new(5688.0, 0.40).onset(Onset::Plosive))
        .rest(0.10)
        .note(SynthNote::new(6031.0, 1.00).vibrato(vib).drift(30.0))
        .note(SynthNote::new(6214.0, 0.90).onset(Onset::Legato(0.06)).vibrato(vib))
        .rest(0.15)
        .note(SynthNote::new(6177.0, 0.35).onset(Onset::Sibilant(0.09)).scoop(80.0))
        .rest(0.06)
        .note(SynthNote::new(6420.0, 0.50).drift(-40.0))
        .note(SynthNote::new(6681.0, 0.30).onset(Onset::Legato(0.05)))
        .note(SynthNote::new(6412.0, 0.60).onset(Onset::Legato(0.05)).drift(25.0))
        .rest(0.30)
        .note(SynthNote::new(6935.0, 1.10).vibrato(vib).drift(25.0))
        .rest(0.05)
        .note(SynthNote::new(7228.0, 0.25).onset(Onset::Plosive))
        .rest(0.08)
        .note(SynthNote::new(6920.0, 0.80))
}

fn heard() -> Analysis {
    phrase().to_analysis(RATE)
}

/// Timeline seconds are source seconds.
fn plain() -> LinearMap {
    LinearMap { start_s: 0.0, offset_frames: 0.0, rate: RATE, speed: 1.0 }
}

/// The nearest line of a straight grid of `step` seconds.
fn lines(step: f64) -> impl Fn(f64) -> f64 {
    move |t| (t / step).round() * step
}

fn no_grid(t: f64) -> f64 {
    panic!("the grid was asked about {t} with no quantize percentage above zero")
}

fn pitch(center: f32, correct: f32) -> TrackMacros {
    TrackMacros { center, correct, ..TrackMacros::default() }
}

fn rhythm(quantize: f32) -> TrackMacros {
    TrackMacros { quantize, ..TrackMacros::default() }
}

fn composed(a: &Analysis, e: Option<&ClipEdits>, m: &TrackMacros) -> Plan {
    compose(a, e, Some(m), &plain(), &no_grid)
}

// ── the measures ───────────────────────────────────────────────────────────

/// The delta the plan gives every hop, cents; zero outside its regions.
fn deltas(p: &Plan, hops: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; hops];
    for r in &p.pitch {
        for (i, d) in r.delta_c.iter().enumerate() {
            let h = r.hop0 as usize + i;
            if *d != 0.0 {
                assert_eq!(out[h], 0.0, "two regions both move hop {h}");
                out[h] = *d;
            }
        }
    }
    out
}

/// The analysis of a perfect render of the plan's pitch half: the curve with
/// the deltas added, each note centred again on it.
fn sung_again(a: &Analysis, p: &Plan) -> Analysis {
    let f0: Vec<f32> = a.f0_cents.iter().zip(deltas(p, a.hops())).map(|(f, d)| f + d).collect();
    let mut b = Analysis { f0_cents: Arc::from(f0), ..a.clone() };
    let notes: Vec<_> = b.notes.iter().map(|d| tangent_melody::analysis::Detected { centre_c: shape::centre(&b, d.vowel, d.end), ..*d }).collect();
    b.notes = Arc::from(notes);
    b
}

/// The same analysis with every note centred by [`shape::centre`], so that a
/// centre before and a centre after are one measure.
fn centred(a: &Analysis) -> Analysis {
    sung_again(a, &Plan::default())
}

/// Where the plan puts a source frame, as [`TimeAnchor`] says: linear between
/// anchors, the identity outside them.
fn placed(anchors: &[TimeAnchor], at: f64) -> f64 {
    for w in anchors.windows(2) {
        let (s0, s1) = (w[0].src as f64, w[1].src as f64);
        if at >= s0 && at <= s1 {
            let (d0, d1) = (w[0].dst as f64, w[1].dst as f64);
            return d0 + (at - s0) / (s1 - s0) * (d1 - d0);
        }
    }
    at
}

/// The anchors `warp::warp` would render from (`warp::usable`'s rule, copied:
/// this crate cannot see the binary's).
fn usable(frames: u64, anchors: &[TimeAnchor]) -> Vec<TimeAnchor> {
    let mut pts: Vec<TimeAnchor> = Vec::new();
    for a in anchors {
        if a.src >= frames || pts.last().is_some_and(|l| a.src <= l.src || a.dst <= l.dst) {
            continue;
        }
        pts.push(*a);
    }
    pts
}

/// **Everything `plan.rs` promises about any plan**, whatever was asked.
fn check_plan(a: &Analysis, p: &Plan, what: &str) {
    for r in &p.pitch {
        assert!(r.delta_c.len() >= 3, "{what}: a region of {} hops moves nothing", r.delta_c.len());
        assert!(r.delta_c.iter().all(|d| d.is_finite()), "{what}: a delta is not a number");
        assert_eq!((r.delta_c[0], r.delta_c[r.delta_c.len() - 1]), (0.0, 0.0), "{what}: a region begins or ends on a step");
        let last = r.hop0 as usize + r.delta_c.len() - 1;
        assert!(last < a.hops(), "{what}: a region runs past the curve");
        assert!(r.start as f64 >= r.hop0 as f64 * a.hop_frames() && r.end as f64 <= last as f64 * a.hop_frames(), "{what}: a region is not covered by its hops");
        assert!(r.start < r.end && r.end <= a.frames, "{what}: a region is empty or outside the decode");
    }
    assert!(p.pitch.windows(2).all(|w| w[0].end <= w[1].start), "{what}: two regions overlap or are out of order");
    for (h, d) in deltas(p, a.hops()).iter().enumerate() {
        assert!(*d == 0.0 || a.f0_cents[h].is_finite(), "{what}: unvoiced hop {h} was given {d} cents");
    }
    assert_eq!(usable(a.frames, &p.anchors), p.anchors, "{what}: the warp's clean-up would drop an anchor");
    for w in p.anchors.windows(2) {
        let (src, dst) = (w[1].src - w[0].src, w[1].dst - w[0].dst);
        assert!(2 * dst >= src && dst <= 2 * src, "{what}: a stretch of {src} frames was given {dst} (outside 0.5 to 2)");
    }
}

/// **Everything the model promises about its rows**, after any edit.
fn check_rows(e: &ClipEdits, what: &str) {
    let shortest = (MIN_NOTE_S * f64::from(e.rate)).round() as u64;
    for (i, r) in e.notes.iter().enumerate() {
        assert!(r.start <= r.vowel && r.vowel < r.end, "{what}: row {i}'s parts are out of order: {r:?}");
        assert!(r.end - r.start >= shortest, "{what}: row {i} is a scrap: {r:?}");
        assert!(r.t_end >= r.t_start + shortest, "{what}: row {i} was made shorter than a note may be: {r:?}");
    }
    for (i, w) in e.notes.windows(2).enumerate() {
        assert!(w[0].end <= w[1].start, "{what}: rows {i} and {} overlap in source", i + 1);
        assert!(w[0].t_end <= w[1].t_start, "{what}: rows {i} and {} overlap in target", i + 1);
        let (rest, given) = (w[1].start - w[0].end, w[1].t_start - w[0].t_end);
        assert!(2 * given >= rest && given <= 2 * rest, "{what}: a rest of {rest} frames was given {given} between rows {i} and {}", i + 1);
    }
}

struct Dice(Lcg);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(Lcg::new(seed))
    }

    fn below(&mut self, n: u64) -> u64 {
        u64::from(self.0.next_u32()) % n.max(1)
    }

    fn percent(&mut self) -> f32 {
        self.below(101) as f32 / 100.0
    }

    fn chance(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }

    /// Up to four indices, some twice, some past the end.
    fn some(&mut self, len: usize) -> Vec<usize> {
        (0..=self.below(4)).map(|_| if self.chance(20) { usize::MAX - self.below(2) as usize } else { self.below(len as u64 + 2) as usize }).collect()
    }
}

/// One random edit, wild ones included.
fn random_edit(d: &mut Dice, a: &Analysis, e: &mut ClipEdits) -> &'static str {
    let len = e.notes.len();
    let i = if d.chance(30) { usize::MAX } else { d.below(len as u64 + 1) as usize };
    let frame = |d: &mut Dice| match d.below(12) {
        0 => 0,
        1 => u64::MAX,
        _ => d.below(a.frames + 48_000),
    };
    match d.below(12) {
        0 | 1 => {
            // Most cuts inside the note, so that some of them land.
            let inside = if d.chance(4) { None } else { e.notes.get(i).map(|r| (r.start, r.end)) };
            let at = match inside {
                Some((s, t)) => s + d.below(t - s + 1),
                None => frame(d),
            };
            e.slice(a, i, at);
            "slice"
        }
        2 => {
            e.join(a, i);
            "join"
        }
        3 | 4 => {
            let t = frame(d);
            e.set_start(i, t);
            "set_start"
        }
        5 | 6 => {
            let t = frame(d);
            e.set_end(i, t);
            "set_end"
        }
        7 => {
            let by = d.below(4_000) as i32 - 2_000;
            e.shift(&d.some(len), if d.chance(15) { i32::MIN } else { by });
            "shift"
        }
        8 => {
            let on = d.chance(2);
            e.mark_not_note(&d.some(len), on);
            "mark"
        }
        9 => {
            let which = [Macro::Center, Macro::Correct, Macro::Quantize][d.below(3) as usize];
            let p = [None, Some(d.percent()), Some(f32::NAN), Some(7.0), Some(f32::NEG_INFINITY)][d.below(5) as usize];
            e.set_override(&d.some(len), which, p);
            "override"
        }
        10 => {
            e.clear(&d.some(len));
            "clear"
        }
        _ => {
            let by = if d.chance(15) { [i64::MIN, i64::MAX][d.below(2) as usize] } else { d.below(96_000) as i64 - 48_000 };
            e.move_notes(&d.some(len), by);
            "move"
        }
    }
}

fn random_macros(d: &mut Dice) -> TrackMacros {
    let mut p = || if d.chance(3) { 0.0 } else { d.percent() };
    let (center, correct, quantize) = (p(), p(), p());
    TrackMacros {
        center,
        correct,
        quantize,
        anchor: if d.chance(2) { Anchor::Vowel } else { Anchor::Consonant },
        keep_dur: d.chance(2),
        vibrato: if d.chance(2) { VibratoMode::Keep } else { VibratoMode::Flatten },
        key: d.chance(2).then(|| KeyScale { tonic: d.below(12) as u8, mode: Mode::ALL[d.below(13) as usize] }),
        ..TrackMacros::default()
    }
}

// ── R3: reversible ─────────────────────────────────────────────────────────

/// **R3.** Three thousand random sessions of edits, wild indices and frames
/// among them. After every single edit the rows are rows, and whatever the
/// macros ask of them the plan is one the renderer and the warp can take.
/// Then every note is cleared and every macro set back to zero: nothing of the
/// session is left, and the plan is the identity.
#[test]
fn r3_any_edits_cleared_and_any_macros_zeroed_are_the_untouched_clip() {
    let a = heard();
    let mut d = Dice::new(3);
    let mut touched = 0u32;
    for session in 0..3_000 {
        let mut e = ClipEdits::snapshot_from(&a);
        assert!(e.is_untouched());
        for step in 0..1 + d.below(14) {
            let did = random_edit(&mut d, &a, &mut e);
            check_rows(&e, &format!("session {session}, step {step} ({did})"));
        }
        touched += u32::from(!e.is_untouched());
        let m = random_macros(&mut d);
        let map = LinearMap { start_s: 1.7, offset_frames: 9_000.0, rate: RATE, speed: 0.8 };
        let p = compose(&a, Some(&e), Some(&m), &map, &lines(0.25));
        check_plan(&a, &p, &format!("session {session} under {m:?}"));
        let all: Vec<usize> = (0..e.notes.len()).collect();
        e.clear(&all);
        check_rows(&e, &format!("session {session}, cleared"));
        assert!(e.is_untouched(), "session {session}: something is left after clearing every note: {e:?}");
        let zeroed = TrackMacros { center: 0.0, correct: 0.0, quantize: 0.0, ..m };
        assert!(compose(&a, Some(&e), Some(&zeroed), &map, &no_grid).is_identity(), "session {session}: a cleared clip still has a plan");
        assert!(compose(&a, Some(&e), None, &map, &no_grid).is_identity());
    }
    assert!(touched > 2_000, "only {touched} sessions left a mark, so this proved little");
    assert!(compose(&a, None, None, &plain(), &no_grid).is_identity(), "an unedited clip has a plan");
    assert_eq!(compose(&a, None, Some(&TrackMacros::default()), &plain(), &no_grid), Plan::default(), "nothing asked is an empty plan");
}

/// The same on what the tracker hears in the phrase rather than on the answer
/// key: its notes begin and end between hops and its curve has the tracker's
/// own holes in it.
#[test]
fn r3_holds_on_what_the_tracker_hears() {
    let a = analyse(&sing(&phrase_spec()).0, 1, RATE, &[], &Options::default());
    assert!(a.notes.len() >= 10, "{:?}", a.notes);
    let mut d = Dice::new(6);
    for session in 0..400 {
        let mut e = ClipEdits::snapshot_from(&a);
        for _ in 0..1 + d.below(10) {
            random_edit(&mut d, &a, &mut e);
            check_rows(&e, &format!("session {session}"));
        }
        check_plan(&a, &compose(&a, Some(&e), Some(&random_macros(&mut d)), &plain(), &lines(0.25)), &format!("session {session}"));
        e.clear(&(0..e.notes.len()).collect::<Vec<_>>());
        assert!(e.is_untouched() && compose(&a, Some(&e), None, &plain(), &no_grid).is_identity(), "session {session}");
    }
}

/// **What the rows say is what the plan does.** With no macro on, every note's
/// start and end land on their targets to the frame, after any edits at all:
/// a drag stops where the sound stops, and the window never draws a place the
/// audio does not go.
#[test]
fn a_note_lands_where_its_row_says_after_any_edits() {
    let a = heard();
    let mut d = Dice::new(4);
    let mut moved = 0u32;
    for session in 0..1_500 {
        let mut e = ClipEdits::snapshot_from(&a);
        for _ in 0..1 + d.below(10) {
            random_edit(&mut d, &a, &mut e);
        }
        let all: Vec<usize> = (0..e.notes.len()).collect();
        e.mark_not_note(&all, false);
        for m in [Macro::Center, Macro::Correct, Macro::Quantize] {
            e.set_override(&all, m, None);
        }
        let p = compose(&a, Some(&e), None, &plain(), &no_grid);
        check_plan(&a, &p, &format!("session {session}"));
        for (i, r) in e.notes.iter().enumerate() {
            moved += u32::from(r.t_start != r.start);
            for (src, want) in [(r.start, r.t_start), (r.end, r.t_end)] {
                let at = placed(&p.anchors, src as f64);
                assert!((at - want as f64).abs() < 1e-6, "session {session}: row {i} asks frame {src} to be at {want} and the plan puts it at {at}: {r:?}");
            }
        }
    }
    assert!(moved > 2_000, "only {moved} notes were moved, so this proved little");
}

/// The gestures one at a time: a start that comes at the note before it
/// shortens that note and nothing further off, a legato edge is one edge, the
/// listed notes move together, and a slice joined again is the note it was.
#[test]
fn neighbours_absorb_and_nothing_ripples() {
    let a = heard();
    let fresh = ClipEdits::snapshot_from(&a);
    // Note 1 stands 100 ms after note 0's end. Bring it 200 ms earlier.
    let mut e = fresh.clone();
    let t = fresh.notes[1].start - 9_600;
    assert!(e.set_start(1, t));
    assert_eq!(e.notes[1].t_start, t, "the start went where it was put");
    assert!(e.notes[0].t_end < fresh.notes[0].end, "the note before gave way");
    assert_eq!(e.notes[0].t_start, fresh.notes[0].start, "and only at the edge that faces the moved one");
    assert_eq!(e.notes[2..], fresh.notes[2..]);
    assert!(!e.set_start(1, t), "asking for the same place again changes nothing");

    // Notes 2 and 3 are sung without a gap: one edge, whichever side is asked.
    assert_eq!(fresh.notes[2].end, fresh.notes[3].start, "the material holds a legato pair");
    let (mut by_start, mut by_end) = (fresh.clone(), fresh.clone());
    let t = fresh.notes[3].start + 7_000;
    assert!(by_start.set_start(3, t) && by_end.set_end(2, t));
    assert_eq!((by_start.notes[2].t_end, by_start.notes[3].t_start), (t, t));
    assert_eq!(by_start, by_end);

    // Notes 5 and 7 move together; 6, between them, is carried or gives.
    let mut e = fresh.clone();
    assert!(e.move_notes(&[5, 7, 5, 99], 2_400));
    for i in [5, 7] {
        assert_eq!((e.notes[i].t_start, e.notes[i].t_end), (fresh.notes[i].start + 2_400, fresh.notes[i].end + 2_400), "note {i}");
    }
    assert_eq!((e.notes[6].t_start, e.notes[6].t_end), (e.notes[5].t_end, e.notes[7].t_start));
    assert!(e.move_notes(&[5, 7], i64::MAX), "a drag off the edge of the world goes as far as it can");
    let by: Vec<i64> = [5usize, 7].iter().map(|&i| e.notes[i].t_start as i64 - fresh.notes[i].start as i64).collect();
    assert_eq!(by[0], by[1], "and the notes keep their distance");
    check_rows(&e, "after the long drag");
    assert!(!e.clone().move_notes(&[], 500) && !e.clone().move_notes(&[400], 500));

    // A slice, a slice of the slice, and the joins back.
    let mut e = fresh.clone();
    let n = &fresh.notes[2];
    assert!(!e.slice(&a, 2, n.start + 2_399) && !e.slice(&a, 2, n.end - 2_399), "a cut within 50 ms of an end is no cut");
    assert!(e.slice(&a, 2, n.start + 12_000) && e.slice(&a, 3, n.start + 30_000));
    assert_eq!(e.notes.len(), fresh.notes.len() + 2);
    assert!(e.is_untouched(), "a slice alone changes no sound");
    assert_eq!((e.notes[3].start, e.notes[3].vowel, e.notes[3].end), (n.start + 12_000, n.start + 12_000, n.start + 30_000));
    assert!((e.notes[2].centre_mc - e.notes[4].centre_mc).abs() > 5_000, "each piece of a drifting note has its own centre");
    assert!(e.join(&a, 2) && e.join(&a, 2));
    assert_eq!(e, fresh, "the pieces put back together are the note");
    assert!(!e.join(&a, e.notes.len() - 1), "the last note has nothing to join");

    // A cut inside a consonant leaves the vowel with the note.
    let n = fresh.notes[4].clone();
    assert!(n.vowel - n.start >= 4_000, "the material holds a sibilant");
    let mut e = fresh.clone();
    assert!(e.slice(&a, 4, n.start + 3_000));
    assert_eq!((e.notes[4].vowel, e.notes[5].vowel), (n.start, n.vowel));
    assert_eq!(e.notes[4].centre_mc, n.centre_mc, "a half with no pitch keeps the note's");
    assert!(e.join(&a, 4));
    assert_eq!(e, fresh);
}

/// **One note cleared is one note home**, whatever its neighbours had taken
/// from it: they give that room back, and keep the rest of what was done to
/// them.
#[test]
fn a_cleared_note_goes_home_and_its_neighbours_make_room() {
    let a = heard();
    let fresh = ClipEdits::snapshot_from(&a);
    let mut e = fresh.clone();
    // Note 1 comes 200 ms earlier, over the end of note 0.
    assert!(e.set_start(1, fresh.notes[1].start - 9_600) && e.shift(&[0, 1], 100));
    assert_ne!(e.notes[0].t_end, fresh.notes[0].end);
    assert!(e.clear(&[0]));
    assert_eq!(e.notes[0], fresh.notes[0]);
    assert!(e.notes[1].t_start > fresh.notes[1].start - 9_600 && e.notes[1].t_start < fresh.notes[1].start, "the neighbour gave no more than it had to");
    assert_eq!(e.notes[1].shift_c, 100);
    check_rows(&e, "after clearing one");

    let mut d = Dice::new(5);
    for session in 0..1_000 {
        let mut e = fresh.clone();
        for _ in 0..1 + d.below(10) {
            random_edit(&mut d, &a, &mut e);
        }
        let i = d.below(e.notes.len() as u64) as usize;
        e.clear(&[i]);
        check_rows(&e, &format!("session {session}, note {i} cleared"));
        let r = &e.notes[i];
        assert_eq!((r.t_start, r.t_end, r.shift_c, r.flags, r.ovr), (r.start, r.end, 0, 0, None), "session {session}: note {i} is not home");
    }
}

/// Shifts add up, move a group as a group, and stop at the limit without
/// closing the intervals inside it.
#[test]
fn a_shift_moves_a_chord_of_notes_as_one() {
    let a = heard();
    let mut e = ClipEdits::snapshot_from(&a);
    assert!(e.shift(&[1, 1, 3, 1_000], 100));
    assert!(e.shift(&[3], 300));
    assert_eq!((e.notes[1].shift_c, e.notes[3].shift_c, e.notes[2].shift_c), (100, 400, 0));
    assert!(e.shift(&[1, 3], i32::MAX));
    assert_eq!((e.notes[1].shift_c, e.notes[3].shift_c), (MAX_SHIFT_C - 300, MAX_SHIFT_C));
    assert!(!e.shift(&[1, 3], 1), "there is no further up");
    assert!(e.shift(&[1, 3], i32::MIN));
    assert_eq!((e.notes[1].shift_c, e.notes[3].shift_c), (-MAX_SHIFT_C, -MAX_SHIFT_C + 300));
    assert!(!e.shift(&[], 100) && !e.shift(&[1], 0));
}

// ── R8: the pitch macros ───────────────────────────────────────────────────

/// **R8, they commute.** Centering a take and then correcting what that gives,
/// and correcting it first and centering afterwards, are one curve to a
/// twentieth of a cent, and the plan that does both at once is that curve too.
#[test]
fn r8_centering_and_correction_commute() {
    let a = centred(&heard());
    for vibrato in [VibratoMode::Keep, VibratoMode::Flatten] {
        for (p, q) in [(1.0f32, 1.0f32), (0.5, 0.8), (0.3, 0.4)] {
            let (c, k) = (TrackMacros { vibrato, ..pitch(p, 0.0) }, TrackMacros { vibrato, ..pitch(0.0, q) });
            // Each second step is aimed from the first step's own notes, but
            // at the targets of the take: correction must not have moved a
            // centre far enough to matter.
            let then = |first: &TrackMacros, second: &TrackMacros| {
                let b = sung_again(&a, &composed(&a, None, first));
                let kept = Analysis { notes: Arc::from(b.notes.iter().zip(a.notes.iter()).map(|(n, o)| if first.center == 0.0 { *o } else { *n }).collect::<Vec<_>>()), ..b.clone() };
                sung_again(&b, &composed(&kept, None, second))
            };
            let (one, two) = (then(&c, &k), then(&k, &c));
            let both = sung_again(&a, &composed(&a, None, &TrackMacros { vibrato, ..pitch(p, q) }));
            for h in (0..a.hops()).filter(|&h| a.f0_cents[h].is_finite()) {
                assert!((one.f0_cents[h] - two.f0_cents[h]).abs() < 0.05, "{vibrato:?} {p} {q}: hop {h} is {} one way and {} the other", one.f0_cents[h], two.f0_cents[h]);
                assert!((one.f0_cents[h] - both.f0_cents[h]).abs() < 0.05, "{vibrato:?} {p} {q}: hop {h} is {} in two steps and {} in one", one.f0_cents[h], both.f0_cents[h]);
            }
        }
    }
}

/// **Centering**: at 100 % every note's planned centre is within a cent of its
/// target, chromatic or in a key; at 50 % it is half way there.
#[test]
fn r8_centering_takes_each_centre_to_its_target_and_half_way_at_half() {
    let a = centred(&heard());
    let a_major = KeyScale { tonic: 9, mode: Mode::Major };
    for key in [None, Some(a_major)] {
        for (p, bar) in [(1.0f32, 1.0f32), (0.5, 1.0)] {
            let b = sung_again(&a, &composed(&a, None, &TrackMacros { key, ..pitch(p, 0.0) }));
            for (was, is) in a.notes.iter().zip(b.notes.iter()) {
                let target = target_c(was.centre_c, key.as_ref());
                let want = was.centre_c + p * (target - was.centre_c);
                assert!((is.centre_c - want).abs() <= bar, "{key:?} at {p}: a note at {} aimed at {target} came to {} and not {want}", was.centre_c, is.centre_c);
                if let (Some(k), true) = (key, p == 1.0) {
                    assert!(k.has(((target / 100.0) as i32 % 12) as u8), "{target} is not a degree of {k:?}");
                }
            }
        }
    }
}

/// **R8, correction keeps the vibrato and takes the drift.** At 100 % with the
/// vibrato kept, its extent is within 10 % of what was sung while the drift is
/// gone from the note's body; flattened, at least 90 % of the vibrato is gone
/// too. Neither moves the centre by more than a cent or two.
#[test]
fn r8_correction_takes_the_drift_and_leaves_or_takes_the_vibrato() {
    for (hz, extent) in [(4.6f64, 60.0f64), (5.5, 45.0), (6.5, 30.0)] {
        let spec = VoiceSpec::new(RATE).note(SynthNote::new(6233.0, 1.6).vibrato(Vibrato::new(hz, extent)).drift(60.0));
        let a = centred(&sing(&spec).1.to_analysis(RATE));
        let n = a.notes[0];
        let was = shape::decompose(&a, n.vowel, n.end);
        assert!(was.vib.valid);
        let body = |s: &shape::NoteShape| {
            let len = s.drift.len();
            s.drift[len / 5..len * 4 / 5].iter().fold(0.0f32, |m, d| m.max(d.abs()))
        };
        assert!(body(&was) > 15.0, "the material drifts");

        let kept = sung_again(&a, &composed(&a, None, &pitch(0.0, 1.0)));
        let s = shape::decompose(&kept, n.vowel, n.end);
        assert!(s.vib.valid && (s.vib.extent_c / was.vib.extent_c - 1.0).abs() <= 0.10, "{hz} Hz: an extent of {} became {}", was.vib.extent_c, s.vib.extent_c);
        assert!(body(&s) < 0.15 * body(&was), "{hz} Hz: a drift of {} cents is still {}", body(&was), body(&s));
        assert!((kept.notes[0].centre_c - n.centre_c).abs() < 1.0);

        let flat = sung_again(&a, &composed(&a, None, &TrackMacros { vibrato: VibratoMode::Flatten, ..pitch(0.0, 1.0) }));
        let s = shape::decompose(&flat, n.vowel, n.end);
        let left = if s.vib.valid { s.vib.extent_c } else { swing(&flat, n.vowel, n.end) };
        assert!(left <= 0.10 * was.vib.extent_c, "{hz} Hz: {left} cents of a {} cent vibrato are left", was.vib.extent_c);
        // The attack and the release keep theirs, and part of a cycle left
        // there leans on the mean.
        assert!((flat.notes[0].centre_c - n.centre_c).abs() < 2.0, "{hz} Hz: flattening took the centre from {} to {}", n.centre_c, flat.notes[0].centre_c);

        let half = sung_again(&a, &composed(&a, None, &pitch(0.0, 0.5)));
        let s = shape::decompose(&half, n.vowel, n.end);
        assert!((body(&s) / body(&was) - 0.5).abs() < 0.1, "{hz} Hz: half a correction left {} of {} cents", body(&s), body(&was));
    }
}

/// The extent a sinusoid of this much energy would have, over the note's core.
fn swing(a: &Analysis, start: u64, end: u64) -> f32 {
    let hops = a.hops_in(start, end);
    let core: Vec<f32> = a.f0_cents[hops.start + 14..hops.end - 12].to_vec();
    let mean = core.iter().sum::<f32>() / core.len() as f32;
    (2.0 * core.iter().map(|f| (f - mean).powi(2)).sum::<f32>() / core.len() as f32).sqrt()
}

/// **Correction pulls toward the row's centre**, the one the window draws and
/// centering aims, also where it is not the mean of the whole note: the
/// analysis centres a note on its body, a long scoop left out.
#[test]
fn correction_pulls_toward_the_centre_the_row_names() {
    let a = centred(&heard());
    let mut e = ClipEdits::snapshot_from(&a);
    e.notes[0].centre_mc += 12_000;
    for vibrato in [VibratoMode::Keep, VibratoMode::Flatten] {
        let b = sung_again(&a, &composed(&a, Some(&e), &TrackMacros { vibrato, ..pitch(0.0, 1.0) }));
        let went = b.notes[0].centre_c - a.notes[0].centre_c;
        assert!((went - 12.0).abs() < 1.5, "{vibrato:?}: a note 12 cents under its row's centre moved {went}");
    }
}

/// **An octave slip of the tracker is not a drift.** Sixty milliseconds of a
/// steady note read an octave high: a full correction, either way, leaves the
/// note alone instead of singing the slip into it.
#[test]
fn correction_does_not_sing_the_trackers_slips() {
    let truth = sing(&VoiceSpec::new(RATE).note(SynthNote::new(6200.0, 1.2))).1;
    let a = truth.to_analysis(RATE);
    let mut f0 = a.f0_cents.to_vec();
    let mid = a.hop_of((a.notes[0].start + a.notes[0].end) / 2);
    for f in &mut f0[mid..mid + 12] {
        *f += 1200.0;
    }
    let slipped = Analysis { f0_cents: Arc::from(f0), ..a.clone() };
    for vibrato in [VibratoMode::Keep, VibratoMode::Flatten] {
        let p = composed(&slipped, None, &TrackMacros { vibrato, ..pitch(0.0, 1.0) });
        let worst = deltas(&p, a.hops()).iter().fold(0.0f32, |m, d| m.max(d.abs()));
        assert!(worst < 2.0, "{vibrato:?}: a steady note was bent by {worst} cents");
    }
}

/// **Correction does not bend a note toward its neighbour.** Three steady notes
/// sung legato, nearly three semitones apart, have no drift to take: a full
/// correction leaves their bodies within three cents of what was sung. (With
/// the glides left in the curve the drift is measured on, this read 60.)
#[test]
fn correction_leaves_a_steady_legato_line_alone() {
    let spec = VoiceSpec::new(RATE)
        .note(SynthNote::new(6420.0, 0.5))
        .note(SynthNote::new(6681.0, 0.3).onset(Onset::Legato(0.06)))
        .note(SynthNote::new(6400.0, 0.6).onset(Onset::Legato(0.06)));
    let a = centred(&sing(&spec).1.to_analysis(RATE));
    let d = deltas(&composed(&a, None, &pitch(0.0, 1.0)), a.hops());
    let worst = d.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(worst < 3.0, "a steady note was bent by {worst} cents");
}

// ── who is under which macro ───────────────────────────────────────────────

/// A note's own percentage wins over its track's, zero included, for each of
/// the three macros; `None` follows the track again.
#[test]
fn a_notes_own_percentage_wins_over_its_tracks() {
    let a = centred(&heard());
    let span = |i: usize| a.hops_in(a.notes[i].vowel, a.notes[i].end);
    let core = |i: usize| span(i).start + 14..span(i).end - 12;
    let grid = lines(0.25);
    let on = TrackMacros { quantize: 1.0, ..pitch(1.0, 1.0) };
    let mut e = ClipEdits::snapshot_from(&a);
    let plan = |e: &ClipEdits, m: &TrackMacros| compose(&a, Some(e), Some(m), &plain(), &grid);
    let everyone = plan(&e, &on);

    for m in [Macro::Center, Macro::Correct, Macro::Quantize] {
        assert!(e.set_override(&[8], m, Some(0.0)));
    }
    let p = plan(&e, &on);
    let d = deltas(&p, a.hops());
    assert!(d[span(8)].iter().all(|x| *x == 0.0), "a note at zero on a track at 100 % was moved");
    assert_eq!(placed(&p.anchors, a.notes[8].start as f64), a.notes[8].start as f64);
    assert_eq!(placed(&p.anchors, a.notes[8].end as f64), a.notes[8].end as f64);
    assert_eq!(d[core(0)], deltas(&everyone, a.hops())[core(0)], "the others follow the track");

    // The other way: one note at 100 % on a track at zero.
    let off = TrackMacros::default();
    for m in [Macro::Center, Macro::Correct, Macro::Quantize] {
        assert!(e.set_override(&[8], m, Some(1.0)));
    }
    let d = deltas(&plan(&e, &off), a.hops());
    assert_eq!(d[core(8)], deltas(&everyone, a.hops())[core(8)]);
    assert!((0..a.notes.len()).filter(|i| *i != 8).all(|i| d[span(i)].iter().all(|x| *x == 0.0)), "only that note moved");

    // One macro overridden leaves the other two on the track's.
    e.clear(&[8]);
    e.set_override(&[8], Macro::Center, Some(0.0));
    let d = deltas(&plan(&e, &on), a.hops());
    let just_correct = deltas(&composed(&a, None, &pitch(0.0, 1.0)), a.hops());
    assert_eq!(d[core(8)], just_correct[core(8)]);
    assert!(e.set_override(&[8], Macro::Center, None));
    assert_eq!(e.notes[8].ovr, None, "a row that follows its track in everything has no overrides");
    assert_eq!(plan(&e, &on), everyone);
    assert!(!e.set_override(&[8], Macro::Center, Some(f32::NAN)) && e.is_untouched(), "a percentage that is no number is refused");
}

/// A baked clip takes its note edits and no macro; what is not a note is left
/// alone by everything; a locked target is not aimed again.
#[test]
fn baked_clips_ghosts_and_locked_targets() {
    let a = centred(&heard());
    let on = TrackMacros { quantize: 1.0, ..pitch(1.0, 1.0) };
    let grid = lines(0.25);
    let mut e = ClipEdits::snapshot_from(&a);
    e.set_override(&[2], Macro::Center, Some(1.0));
    e.baked = true;
    assert!(!e.is_untouched());
    assert!(compose(&a, Some(&e), Some(&on), &plain(), &no_grid).is_identity(), "a macro was applied to audio that already carries it");
    e.shift(&[2], 100);
    e.move_notes(&[8], 1_000);
    let p = compose(&a, Some(&e), Some(&on), &plain(), &no_grid);
    let hand = ClipEdits { baked: false, notes: e.notes.iter().map(|r| NoteRow { ovr: None, ..r.clone() }).collect(), ..e.clone() };
    assert!(!p.pitch_is_identity() && !p.anchors.is_empty(), "the hand's edits still play");
    assert_eq!(p, compose(&a, Some(&hand), None, &plain(), &no_grid));

    // Note 6 stands between two others with no gap either side.
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[5, 6, 7], 200);
    e.set_override(&[6], Macro::Correct, Some(1.0));
    e.mark_not_note(&[6], true);
    let p = compose(&a, Some(&e), Some(&on), &plain(), &grid);
    check_plan(&a, &p, "with a ghost");
    let g = &a.notes[6];
    assert!(deltas(&p, a.hops())[a.hops_in(g.start, g.end)].iter().all(|d| *d == 0.0), "what is not a note was shifted");
    assert_eq!((placed(&p.anchors, g.start as f64), placed(&p.anchors, g.end as f64)), (g.start as f64, g.end as f64), "or moved");

    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[0, 1], 130);
    e.notes[0].flags |= TARGET_LOCKED;
    let b = sung_again(&a, &composed(&a, Some(&e), &pitch(1.0, 0.0)));
    assert!((b.notes[0].centre_c - (a.notes[0].centre_c + 130.0)).abs() < 0.1, "a locked target was aimed again");
    assert!((b.notes[1].centre_c - target_c(a.notes[1].centre_c + 130.0, None)).abs() < 1.0);
}

// ── time: the rhythm macro ─────────────────────────────────────────────────

/// **The rhythm macro in heard time**, on a clip trimmed by a fifth of a
/// second, stretched to 1.25 times its length and placed off the bar: at 100 %
/// every note's anchor point is heard on a grid line, at 50 % half way, and a
/// note keeps its length when the track says so.
#[test]
fn the_rhythm_macro_puts_every_anchor_on_the_grid_as_heard() {
    // Notes 0.5 to 0.62 s apart with real rests between: every move is one the
    // rests can give.
    let spec = (0..9).fold(VoiceSpec::new(RATE), |s, k| {
        let n = SynthNote::new(6000.0 + 40.0 * k as f32, 0.30 + 0.01 * k as f64);
        s.note(if k % 3 == 1 { n.onset(Onset::Sibilant(0.07)) } else { n }).rest(0.20 + 0.013 * (k * k % 5) as f64)
    });
    let a = sing(&spec).1.to_analysis(RATE);
    let map = LinearMap { start_s: 10.37, offset_frames: 9_600.0, rate: RATE, speed: 0.8 };
    let grid = lines(0.125);
    for anchor in [Anchor::Vowel, Anchor::Consonant] {
        for keep_dur in [true, false] {
            for r in [1.0f32, 0.5] {
                let what = format!("{anchor:?}, keep_dur {keep_dur}, {r}");
                let p = compose(&a, None, Some(&TrackMacros { anchor, keep_dur, ..rhythm(r) }), &map, &grid);
                assert!(p.pitch_is_identity());
                check_plan(&a, &p, &what);
                let heard = |f: u64| map.heard_s(placed(&p.anchors, f as f64));
                for n in a.notes.iter() {
                    let o = if anchor == Anchor::Vowel { n.vowel } else { n.start };
                    let was = map.heard_s(o as f64);
                    let want = was + f64::from(r) * (grid(was) - was);
                    assert!((heard(o) - want).abs() <= 1.5 / f64::from(RATE), "{what}: a note heard at {was} came to {} and not {want}", heard(o));
                    let (len, now) = (map.heard_s(n.end as f64) - map.heard_s(n.start as f64), heard(n.end) - heard(n.start));
                    if keep_dur {
                        assert!((now - len).abs() <= 3.0 / f64::from(RATE), "{what}: a note {len} s long is now {now}");
                    } else {
                        assert_eq!(heard(n.end), map.heard_s(n.end as f64), "{what}: the end was not asked to move");
                    }
                    // The consonant and the first 40 ms at their own speed.
                    let (s, head) = (placed(&p.anchors, n.start as f64), n.vowel - n.start + 1_920);
                    assert!((placed(&p.anchors, (n.start + head) as f64) - s - head as f64).abs() < 1.0, "{what}: a note's opening was stretched");
                }
                assert!(a.notes.iter().any(|n| placed(&p.anchors, n.start as f64) != n.start as f64));
            }
        }
    }
}

/// **What cannot go where it was sent does not cross.** A grid so coarse that
/// every note wants one of two lines: the order stays, the limits hold, and
/// the first note to want a line has it.
#[test]
fn notes_that_would_cross_do_not() {
    let a = heard();
    for step in [2.0, 4.0, 40.0] {
        for r in [0.5f32, 1.0] {
            let p = compose(&a, None, Some(&rhythm(r)), &plain(), &lines(step));
            check_plan(&a, &p, &format!("a line every {step} s at {r}"));
            let at: Vec<f64> = a.notes.iter().map(|n| placed(&p.anchors, n.start as f64)).collect();
            assert!(at.windows(2).all(|w| w[0] < w[1]), "two notes changed places");
        }
    }
    // A grid, or a map, that answers nonsense moves nothing.
    for nonsense in [f64::NAN, f64::INFINITY] {
        assert!(compose(&a, None, Some(&rhythm(1.0)), &plain(), &|_| nonsense).is_identity());
        let broken = LinearMap { start_s: nonsense, ..plain() };
        assert!(compose(&a, None, Some(&rhythm(1.0)), &broken, &|t| t + 0.1).is_identity());
    }
}

/// **An untouched note between two moved ones stays put**, by the hand and by
/// the macro, and so does everything past the notes that moved.
#[test]
fn an_untouched_note_between_two_moved_ones_stays_put() {
    let a = heard();
    let mut e = ClipEdits::snapshot_from(&a);
    e.move_notes(&[0], 2_000);
    e.move_notes(&[2], 1_500);
    assert_eq!((e.notes[1].t_start, e.notes[1].t_end), (e.notes[1].start, e.notes[1].end), "the rests were wide enough");
    let by_hand = compose(&a, Some(&e), None, &plain(), &no_grid);
    let mut e = ClipEdits::snapshot_from(&a);
    e.set_override(&[0, 2], Macro::Quantize, Some(1.0));
    let by_macro = compose(&a, Some(&e), None, &plain(), &|t| t + 0.03);
    for (p, what) in [(by_hand, "by hand"), (by_macro, "by the macro")] {
        check_plan(&a, &p, what);
        assert!(placed(&p.anchors, a.notes[0].start as f64) > a.notes[0].start as f64 + 1_000.0, "{what}");
        assert!(placed(&p.anchors, a.notes[2].start as f64) > a.notes[2].start as f64 + 1_000.0, "{what}");
        for f in (a.notes[1].start..=a.notes[1].end).step_by(97).chain(a.notes[4].start..a.notes[4].start + 5) {
            assert_eq!(placed(&p.anchors, f as f64), f as f64, "{what}: frame {f} moved");
        }
        // Closed at both ends by an anchor that did not move, so a reader that
        // carries the last anchor's move over the tail carries nothing.
        let ends = [p.anchors[0], p.anchors[p.anchors.len() - 1]];
        assert!(ends.iter().all(|x| x.src == x.dst), "{what}: {ends:?}");
    }
}

/// **An onset goes before an end.** Two notes 60 ms apart, one sent 40 ms
/// later and the next 40 ms earlier: both onsets arrive, and the first note's
/// end, which no longer fits, gives way. With only the second note under the
/// macro the first begins where it was sung and gives at its end alone.
#[test]
fn an_onset_reaches_the_grid_and_the_end_before_it_gives_way() {
    let spec = VoiceSpec::new(RATE).note(SynthNote::new(6000.0, 0.5)).rest(0.06).note(SynthNote::new(6200.0, 0.5));
    let a = sing(&spec).1.to_analysis(RATE);
    let (first, second) = (a.notes[0], a.notes[1]);
    let apart = |t: f64| if t < 0.5 { t + 0.04 } else { t - 0.04 };
    let p = compose(&a, None, Some(&rhythm(1.0)), &plain(), &apart);
    check_plan(&a, &p, "two onsets coming together");
    assert_eq!(placed(&p.anchors, first.start as f64), (first.start + 1_920) as f64);
    assert_eq!(placed(&p.anchors, second.start as f64), (second.start - 1_920) as f64);
    assert!(placed(&p.anchors, first.end as f64) < first.end as f64);

    let mut e = ClipEdits::snapshot_from(&a);
    e.set_override(&[1], Macro::Quantize, Some(1.0));
    let p = compose(&a, Some(&e), None, &plain(), &apart);
    check_plan(&a, &p, "one onset coming at a note");
    assert_eq!(placed(&p.anchors, second.start as f64), (second.start - 1_920) as f64);
    assert_eq!(placed(&p.anchors, first.start as f64), first.start as f64);
    assert!(placed(&p.anchors, first.end as f64) < first.end as f64);
}

/// **The file's own ends give way last.** A first note that starts 20 ms in and
/// a last one that ends 20 ms before the end still go where they are sent, and
/// the list still covers the file, so nothing outside it is left to argue over.
#[test]
fn a_note_at_the_files_edge_can_still_move() {
    let spec = VoiceSpec { lead_in_s: 0.02, tail_s: 0.02, ..VoiceSpec::new(RATE) }.note(SynthNote::new(6000.0, 0.5)).rest(0.3).note(SynthNote::new(6000.0, 0.5));
    let a = sing(&spec).1.to_analysis(RATE);
    let mut e = ClipEdits::snapshot_from(&a);
    let (first, last) = (e.notes[0].clone(), e.notes[1].clone());
    assert!(e.move_notes(&[0], 4_800) && e.set_end(1, last.end + 9_600));
    let p = compose(&a, Some(&e), None, &plain(), &no_grid);
    check_plan(&a, &p, "at the file's edges");
    assert_eq!(placed(&p.anchors, first.start as f64), (first.start + 4_800) as f64);
    assert_eq!(placed(&p.anchors, last.end as f64), (last.end + 9_600) as f64);
    assert_eq!(p.anchors[0].src, 0);
    assert!(a.frames - p.anchors[p.anchors.len() - 1].src <= 242, "the last anchor stands within a hop of the end");
}

// ── the glide between two notes ────────────────────────────────────────────

/// **Two notes sung without a gap meet without a step.** One goes up two
/// semitones and the next down one: between any two hops of the voiced run the
/// delta moves by no more than a raised cosine across the two notes' edges
/// does. Regions open and close on exactly zero, in order, apart, and say
/// nothing on unvoiced hops, with every macro on.
#[test]
fn two_joined_notes_meet_without_a_step() {
    let a = heard();
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[2], 200);
    e.shift(&[3], -100);
    let p = compose(&a, Some(&e), None, &plain(), &no_grid);
    check_plan(&a, &p, "a joined pair");
    let d = deltas(&p, a.hops());
    let run = a.hops_in(a.notes[2].vowel, a.notes[3].end);
    assert!(run.clone().all(|h| a.f0_cents[h].is_finite()), "the pair is one voiced run");
    assert_eq!((d[run.start], d[run.end - 1]), (200.0, -100.0), "each note holds its own shift to its outer edge");
    // 300 cents over the 70 ms from core to core: 15 steps of a raised cosine.
    let steepest = 300.0 * std::f32::consts::FRAC_PI_2 / 15.0;
    let worst = run.clone().skip(1).map(|h| (d[h] - d[h - 1]).abs()).fold(0.0f32, f32::max);
    assert!(worst <= steepest * 1.01, "the delta steps by {worst} cents in a hop");
    let edge = a.hop_of(a.notes[3].start);
    assert!((d[edge] - 50.0).abs() < 60.0, "the glide is centred near the edge the two share, and is {} there", d[edge]);

    // Every pair of joined notes, under every macro at once.
    let on = TrackMacros { quantize: 1.0, ..pitch(1.0, 1.0) };
    let p = compose(&a, None, Some(&on), &plain(), &lines(0.25));
    check_plan(&a, &p, "every macro at 100 %");
    let d = deltas(&p, a.hops());
    for w in a.notes.windows(2).filter(|w| w[0].end == w[1].start) {
        let edge = a.hop_of(w[1].start);
        for h in edge - 8..edge + 10 {
            assert!((d[h] - d[h - 1]).abs() < 15.0, "a step of {} cents at a joined edge", d[h] - d[h - 1]);
        }
    }
}

/// A voice that is already sounding at the first frame and still is at the
/// last has no unvoiced hop to open or close a region on: the first and the
/// last hop are left alone and the rest of the note is moved.
#[test]
fn a_voice_cut_off_at_both_ends_still_opens_and_closes_on_zero() {
    let hops = 200usize;
    let frames = hops as u64 * 240;
    for hops in [hops, 3, 2, 1] {
        let mut a = Analysis::empty(RATE, frames, 0);
        a.f0_cents = Arc::from(vec![6000.0f32; hops]);
        a.voiced = Arc::from(vec![255u8; hops]);
        a.energy_db = Arc::from(vec![-12i8; hops]);
        a.notes = Arc::from(vec![tangent_melody::analysis::Detected { start: 0, vowel: 0, end: frames, centre_c: 6000.0, confidence: 1.0 }]);
        a.done = true;
        let mut e = ClipEdits::snapshot_from(&a);
        e.shift(&[0], 100);
        let p = composed(&a, Some(&e), &pitch(0.0, 1.0));
        check_plan(&a, &p, "a voice cut off at both ends");
        let d = deltas(&p, hops);
        assert!(d.iter().enumerate().all(|(h, d)| *d == if h == 0 || h + 1 == hops { 0.0 } else { 100.0 }), "{hops} hops: {d:?}");
    }
}

/// An untouched note in the middle of a voiced run keeps its own bits: the
/// regions either side of it end where the glides into it do. And the voice
/// that sounds on past a note, with no note there, goes with it.
#[test]
fn a_region_is_no_wider_than_what_was_asked() {
    let a = heard();
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[5, 7], 100);
    let p = compose(&a, Some(&e), None, &plain(), &no_grid);
    assert_eq!(p.pitch.len(), 2, "one voiced run, two regions");
    let n = &a.notes[6];
    assert!(p.pitch[0].end <= n.start + 2_160 && p.pitch[1].start >= n.end - 1_680, "the middle of the untouched note is in a region");

    // A curve voiced for 60 ms past the note, and one voiced for a second.
    let truth = sing(&VoiceSpec::new(RATE).note(SynthNote::new(6000.0, 1.8))).1;
    let whole = truth.to_analysis(RATE);
    let n = whole.notes[0];
    for (short_of_end, carried) in [(2_880u64, true), (48_000, false)] {
        let end = n.end - short_of_end;
        let b = Analysis { notes: Arc::from(vec![tangent_melody::analysis::Detected { end, ..n }]), ..whole.clone() };
        let mut e = ClipEdits::snapshot_from(&b);
        e.shift(&[0], 100);
        let p = compose(&b, Some(&e), None, &plain(), &no_grid);
        check_plan(&b, &p, "a tail");
        let d = deltas(&p, b.hops());
        assert_eq!(d[b.hop_of(end) + 1] > 95.0, true, "the shift stops dead at the note's end");
        assert_eq!(d[b.hop_of(n.end) - 2] == 100.0, carried, "{short_of_end} frames past the note");
    }
}

// ── the document ───────────────────────────────────────────────────────────

fn random_edits(d: &mut Dice) -> ClipEdits {
    let mut notes = Vec::new();
    let (mut at, mut t) = (d.below(90_000), d.below(90_000));
    for _ in 0..d.below(9) {
        let (len, vowel) = (1 + d.below(90_000), d.below(9_000));
        let t_len = 1 + d.below(90_000);
        let mut own = || [None, None, Some(d.percent()), Some(f32::from_bits(d.0.next_u32()))][d.below(4) as usize];
        let ovr = Overrides { center: own(), correct: own(), quantize: own() };
        let wide = d.chance(9);
        notes.push(NoteRow {
            start: at,
            vowel: at + vowel.min(len - 1),
            end: at + len,
            centre_mc: if wide { i32::MIN } else { d.below(9_000_000) as i32 },
            shift_c: if wide { i32::MAX } else { d.below(2_400) as i32 - 1_200 },
            flags: if d.chance(3) { d.0.next_u32() } else { 0 },
            t_start: t,
            t_end: t + t_len,
            ovr: d.chance(2).then_some(ovr),
        });
        at += len + if d.chance(3) { 0 } else { d.below(50_000) };
        t += t_len + if d.chance(3) { 0 } else { d.below(50_000) };
        if wide {
            at += 1 << 60;
        }
        if at > 1 << 62 {
            break;
        }
    }
    ClipEdits { v: d.below(3) as u32, rate: 1 + d.below(200_000) as u32, algo: d.below(9) as u32, notes, baked: d.chance(5) }
}

fn random_track(d: &mut Dice) -> TrackMacros {
    let mut m = random_macros(d);
    if d.chance(3) {
        m = TrackMacros::default();
    }
    if d.chance(4) {
        m.center = [f32::NAN, f32::INFINITY, -3.0, 2.0][d.below(4) as usize];
    }
    m.grid = GridSnap { exp: d.below(256) as u8 as i8, triplet: d.chance(2), swing_pct: [0.0, 0.62, f64::NAN, 0.1 + 0.2][d.below(4) as usize] };
    if d.chance(2) {
        m.grid = GridSnap::default();
    }
    m.range = Range::ALL[d.below(3) as usize];
    if d.chance(5) {
        m.key = Some(KeyScale { tonic: d.below(256) as u8, mode: Mode::Dorian });
    }
    m
}

/// Through text and back, as the document goes to disk.
fn saved(v: &Value) -> Value {
    serde_json::from_str(&v.to_string()).expect("what serde_json wrote it reads")
}

/// **The JSON is a fixed point**, both laws of `model.rs`'s header, over
/// random models with wild numbers in them, in memory and through text: what
/// `to_value` wrote, `from_value` reads and `to_value` writes again, and what
/// `from_value` read comes back equal.
#[test]
fn the_json_is_a_fixed_point_both_ways() {
    let mut d = Dice::new(11);
    for _ in 0..4_000 {
        let x = random_edits(&mut d).to_value();
        assert_eq!(saved(&x), x);
        let m = ClipEdits::from_value(&x).unwrap_or_else(|| panic!("unreadable: {x}"));
        assert_eq!(m.to_value(), x);
        assert_eq!(ClipEdits::from_value(&saved(&m.to_value())), Some(m));

        let x = random_track(&mut d).to_value();
        assert_eq!(saved(&x), x);
        let m = TrackMacros::from_value(&x).expect("an object");
        assert_eq!(m.to_value(), x);
        assert_eq!(TrackMacros::from_value(&x), Some(m));

        let tracks: BTreeMap<String, TrackMacros> = (0..d.below(4)).map(|k| (format!("t{k}"), random_track(&mut d))).collect();
        let x = MelodyDoc { v: d.below(2) as u32, tracks }.to_value();
        let m = MelodyDoc::from_value(&saved(&x)).expect("a document entry");
        assert_eq!(m.to_value(), x);
        assert_eq!(MelodyDoc::from_value(&m.to_value()), Some(m));
    }
    // The shapes the types' docs give, and defaults left out.
    let e = ClipEdits::snapshot_from(&heard());
    let row = &e.to_value()["notes"][0];
    assert_eq!(row.as_array().map(Vec::len), Some(8), "an untouched row is eight integers: {row}");
    assert_eq!(e.to_value()["v"], json!(EDITS_V));
    let plain_track = json!({
        "center": 0.0, "correct": 0.0, "quantize": 0.0, "grid": {"exp": -2, "triplet": false, "swing_pct": 0.0},
        "anchor": "vowel", "keep_dur": true, "vibrato": "keep", "range": "voice", "key": null
    });
    assert_eq!(TrackMacros::default().to_value(), plain_track);
    let doc = MelodyDoc { v: DOC_V, tracks: BTreeMap::from([("a".into(), TrackMacros::default()), ("b".into(), pitch(0.5, 0.0))]) };
    assert_eq!(doc.to_value(), json!({"v": DOC_V, "tracks": {"b": pitch(0.5, 0.0).to_value()}}));
    let sparse = json!({"center": 0.25, "key": {"tonic": 9, "mode": "minor"}, "from_a_newer_build": [1]});
    let want = TrackMacros { center: 0.25, key: Some(KeyScale { tonic: 9, mode: Mode::NaturalMinor }), ..TrackMacros::default() };
    assert_eq!(TrackMacros::from_value(&sparse), Some(want), "missing keys take their defaults");
}

/// **What cannot be read plays unedited**: a larger version, and any row that
/// is not one. What can be read is held to its limits, and a bit this build
/// does not know is kept for the one that does.
#[test]
fn what_cannot_be_read_is_refused_and_what_can_is_held_to_its_limits() {
    let good = json!({"v": 1, "rate": 48000, "algo": 1, "notes": [[0, 10, 5000, 6000000, 0, 0, 0, 5000], [5000, 5000, 9000, 6100000, -100, 0, 5000, 9000]], "baked": false});
    assert!(ClipEdits::from_value(&good).is_some());
    let with = |key: &str, v: Value| {
        let mut x = good.clone();
        x[key] = v;
        ClipEdits::from_value(&x)
    };
    let with_row = |row: Value| with("notes", json!([[0, 10, 5000, 6000000, 0, 0, 0, 5000], row]));
    assert_eq!(with("v", json!(EDITS_V + 1)), None);
    assert_eq!(with("v", json!("1")), None);
    assert_eq!(with("rate", json!(0)), None);
    assert_eq!(with("notes", json!({})), None);
    assert_eq!(with("baked", json!("yes")), None);
    assert!(with_row(json!([5000, 5000, 9000, 6100000, -100, 0, 5000, 9000])).is_some());
    for (row, why) in [
        (json!([5000, 5000, 9000, 6100000, -100, 0, 5000]), "seven numbers"),
        (json!([5000, 5000, 9000, 6100000, -100, 0, 5000, 9000, {}, 1]), "ten"),
        (json!([5000, 5000, 9000, 6100000, -100, 0, 5000, 9000, 1]), "a ninth that is not an object"),
        (json!([5000, 5000, 9000, 6100000, -100, 0, 5000, 9000, {"center": "all"}]), "an override that is a word"),
        (json!([5000, 5000, 9000, 6100000, -100, 0, 5000, null]), "a null (what a NaN is written as)"),
        (json!([5000, 5000, 9000, 6100000.5, -100, 0, 5000, 9000]), "a fraction"),
        (json!([5000, 5000, 9000, 6100000, 3000000000u32, 0, 5000, 9000]), "a shift past an i32"),
        (json!([5000, 5000, 9000, 6100000, -100, -1, 5000, 9000]), "negative flags"),
        (json!([5000, 9000, 9000, 6100000, -100, 0, 5000, 9000]), "a vowel at the end"),
        (json!([5000, 5000, 9000, 6100000, -100, 0, 9000, 9000]), "no length left"),
        (json!([4999, 5000, 9000, 6100000, -100, 0, 5000, 9000]), "an overlap in source"),
        (json!([5000, 5000, 9000, 6100000, -100, 0, 4999, 9000]), "an overlap in target"),
        (json!("row"), "a word"),
    ] {
        assert_eq!(with_row(row), None, "{why}");
    }
    let e = with_row(json!([5000, 5000, 9000, 6100000, -100, 0x8000_0005u32, 5000, 9000, {"center": 7.5, "correct": -2, "quantize": 1e300}])).expect("readable");
    assert_eq!(e.notes[1].flags, 0x8000_0005, "an unknown bit is kept");
    assert_eq!(e.notes[1].ovr, Some(Overrides { center: Some(1.0), correct: Some(0.0), quantize: Some(1.0) }));

    let m = TrackMacros::from_value(&json!({"center": 1e300, "correct": null, "quantize": -5, "vibrato": "wobble", "range": 3, "grid": {"exp": 9999}, "key": {"tonic": 14, "mode": "newer"}}));
    assert_eq!(m, Some(TrackMacros { center: 1.0, key: Some(KeyScale { tonic: 2, mode: Mode::Chromatic }), ..TrackMacros::default() }));
    assert_eq!(TrackMacros::from_value(&json!([])), None);
    assert_eq!(MelodyDoc::from_value(&json!({"v": DOC_V + 1, "tracks": {}})), None);
    assert_eq!(MelodyDoc::from_value(&json!({"v": 1, "tracks": {"t": 5}})), None);
    assert_eq!(MelodyDoc::from_value(&json!({"tracks": {}})), None);
}

/// **No number that is not one reaches a plan**, from a percentage, from the
/// curve, or from a document at the edges of its integers.
#[test]
fn nothing_that_is_not_a_number_reaches_a_plan() {
    let a = heard();
    let grid = lines(0.25);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 9.0] {
        let m = TrackMacros { center: bad, correct: bad, quantize: bad, ..TrackMacros::default() };
        let p = compose(&a, None, Some(&m), &plain(), &grid);
        check_plan(&a, &p, &format!("every macro at {bad}"));
        let held = if bad > 0.0 { 1.0 } else { 0.0 };
        assert_eq!(p, compose(&a, None, Some(&TrackMacros { quantize: held, ..pitch(held, held) }), &plain(), &grid), "{bad} is not {held}");
        let mut e = ClipEdits::snapshot_from(&a);
        e.notes[1].ovr = Some(Overrides { center: Some(bad), correct: Some(bad), quantize: Some(bad) });
        check_plan(&a, &compose(&a, Some(&e), None, &plain(), &grid), "one note's own");
    }
    let mut d = Dice::new(12);
    for _ in 0..2_000 {
        let e = random_edits(&mut d);
        check_plan(&a, &compose(&a, Some(&e), Some(&random_track(&mut d)), &plain(), &grid), "a stranger's rows");
    }
    let mut f0 = a.f0_cents.to_vec();
    (f0[100], f0[101]) = (f32::INFINITY, f32::NEG_INFINITY);
    let odd = Analysis { f0_cents: Arc::from(f0), ..a.clone() };
    check_plan(&odd, &compose(&odd, None, Some(&pitch(1.0, 1.0)), &plain(), &no_grid), "a curve with infinities in it");
    for (frames, rate) in [(0, 0), (0, RATE), (1, RATE), (200, RATE), (480, RATE)] {
        let tiny = Analysis::empty(rate, frames, 0);
        let e = random_edits(&mut d);
        check_plan(&tiny, &compose(&tiny, Some(&e), Some(&random_track(&mut d)), &plain(), &grid), "a decode of nothing");
    }
}

// ── keys ───────────────────────────────────────────────────────────────────

/// **A tie goes up, in every mode**, so a note between two targets cannot
/// flicker; everything else goes to the nearest, and always to a whole
/// semitone of the key.
#[test]
fn a_target_is_the_nearest_degree_and_a_tie_goes_up() {
    for (c, want) in [(6000.0, 6000.0), (6049.9, 6000.0), (6050.0, 6100.0), (5950.0, 6000.0), (0.0, 0.0), (-50.0, 0.0), (-50.1, -100.0)] {
        assert_eq!(target_c(c, None), want, "{c}");
        assert_eq!(target_c(c, Some(&KeyScale { tonic: 5, mode: Mode::Chromatic })), want, "chromatic is no key: {c}");
    }
    for mode in Mode::ALL {
        for tonic in 0..12u8 {
            let key = KeyScale { tonic, mode };
            let degrees: Vec<i32> = (36..=96).filter(|m| key.has((m % 12) as u8)).map(|m| m * 100).collect();
            for w in degrees.windows(2) {
                let mid = (w[0] + w[1]) as f32 / 2.0;
                assert_eq!(target_c(mid, Some(&key)), w[1] as f32, "{key:?}: halfway between {} and {}", w[0], w[1]);
                assert_eq!(target_c(mid - 0.01, Some(&key)), w[0] as f32, "{key:?}");
                assert_eq!(target_c(w[0] as f32, Some(&key)), w[0] as f32, "{key:?}");
            }
        }
    }
    assert!(target_c(f32::NAN, None).is_nan() && target_c(f32::NAN, Some(&KeyScale { tonic: 1, mode: Mode::Blues })).is_nan());
}

/// Tunes everybody knows, all of them older than copyright, in semitones from
/// the tonic and beats: three in major, three in minor.
const TUNES: [(&str, Mode, &[(i32, f32)]); 6] = [
    ("the little star", Mode::Major, &[
        (0, 1.0), (0, 1.0), (7, 1.0), (7, 1.0), (9, 1.0), (9, 1.0), (7, 2.0), (5, 1.0), (5, 1.0), (4, 1.0), (4, 1.0), (2, 1.0), (2, 1.0), (0, 2.0),
    ]),
    ("the ode", Mode::Major, &[
        (4, 1.0), (4, 1.0), (5, 1.0), (7, 1.0), (7, 1.0), (5, 1.0), (4, 1.0), (2, 1.0), (0, 1.0), (0, 1.0), (2, 1.0), (4, 1.0), (2, 1.5), (0, 0.5), (0, 2.0),
    ]),
    ("joy to the world", Mode::Major, &[
        (12, 2.0), (11, 1.5), (9, 0.5), (7, 3.0), (5, 1.0), (4, 2.0), (2, 2.0), (0, 3.0), (7, 1.0), (9, 3.0), (9, 1.0), (11, 3.0), (11, 1.0), (12, 3.0),
    ]),
    ("god rest you merry", Mode::NaturalMinor, &[
        (0, 1.0), (0, 1.0), (7, 1.0), (7, 1.0), (5, 1.0), (3, 1.0), (2, 1.0), (0, 1.0), (-2, 1.0), (0, 1.0), (2, 1.0), (3, 1.0), (5, 1.0), (7, 3.0),
        (0, 1.0), (0, 1.0), (7, 1.0), (7, 1.0), (5, 1.0), (3, 1.0), (2, 1.0), (0, 1.0), (-2, 1.0), (0, 1.0), (2, 1.0), (3, 1.0), (2, 1.0), (0, 3.0),
    ]),
    ("the coventry carol", Mode::NaturalMinor, &[
        (0, 1.0), (0, 1.0), (-1, 1.0), (0, 2.0), (3, 1.0), (2, 2.0), (0, 1.0), (-1, 3.0), (0, 1.0), (2, 1.0), (3, 1.0), (5, 2.0), (2, 1.0), (0, 3.0),
    ]),
    ("we three kings", Mode::NaturalMinor, &[
        (7, 2.0), (5, 1.0), (3, 2.0), (0, 1.0), (2, 1.0), (3, 1.0), (2, 1.0), (0, 3.0), (7, 2.0), (5, 1.0), (3, 2.0), (0, 1.0), (2, 1.0), (3, 1.0), (2, 1.0), (0, 3.0),
    ]),
];

/// **The key of a tune that was sung.** Each tune sung by the synthetic
/// singer, a few cents out on every note, and heard by the analysis itself:
/// its key is one of the first two suggested. Sung a semitone at a time
/// higher, the suggestions are the same ones with the same scores, moved.
#[test]
fn the_key_of_a_sung_tune_is_suggested_and_moves_with_it() {
    for (name, mode, tune) in TUNES {
        let tonic = 5700i32;
        let mut dice = Lcg::new(5);
        let spec = tune.iter().fold(VoiceSpec::new(RATE), |s, &(up, beats)| {
            let c = (tonic + 100 * up) as f32 + 18.0 * dice.uniform();
            s.note(SynthNote::new(c, f64::from(beats) * 0.3)).rest(0.04)
        });
        let a = analyse(&sing(&spec).0, 1, RATE, &[], &Options::default());
        let sung: Vec<(f32, f32, f32)> = a.notes.iter().map(|n| (n.centre_c, (n.end - n.start) as f32 / RATE as f32, n.confidence)).collect();
        let found = suggest(&sung);
        let key = KeyScale { tonic: 9, mode };
        let place = found.iter().position(|(k, _)| *k == key);
        assert!(place.is_some_and(|p| p < 2), "{name}: its key came {place:?}: {:?}", &found[..4]);

        let at = |up: i32| -> Vec<(f32, f32, f32)> { tune.iter().map(|&(s, beats)| ((5700 + 100 * (s + up)) as f32, beats, 1.0)).collect() };
        let home = suggest(&at(0));
        assert!(home[..2].iter().any(|(k, _)| *k == key), "{name}, on the page: {:?}", &home[..4]);
        for up in 1..12 {
            let there = suggest(&at(up));
            for ((k0, s0), (k1, s1)) in home.iter().zip(&there) {
                assert_eq!(((i32::from(k0.tonic) + up) % 12, k0.mode, s0.to_bits()), (i32::from(k1.tonic), k1.mode, s1.to_bits()), "{name}, {up} semitones up");
            }
        }
    }
    assert!(suggest(&[]).is_empty());
    for odd in [vec![(f32::NAN, 1.0, 1.0)], vec![(6000.0, 0.0, 1.0)], vec![(6000.0, f32::INFINITY, -1.0), (6400.0, 1.0, 1.0)]] {
        let s = suggest(&odd);
        assert!(!s.is_empty() && s.iter().all(|(k, p)| k.mode != Mode::Chromatic && (0.0..=1.0).contains(p)), "{odd:?}");
        assert!(s.windows(2).all(|w| w[0].1 >= w[1].1));
    }
}

// ── R10: another rate ──────────────────────────────────────────────────────

/// **R10.** The plan composed at 48 kHz and counted again at 44.1 or 96 plans
/// the same cents at the same seconds as before, within a frame, keeps every
/// anchor through the warp's clean-up whichever way the other decode's length
/// was rounded, and sits on an analysis that fits that decode.
#[test]
fn r10_a_plan_at_another_rate_is_the_same_plan() {
    let a = heard();
    let mut d = Dice::new(10);
    for round in 0..200 {
        let mut e = ClipEdits::snapshot_from(&a);
        for _ in 0..6 {
            random_edit(&mut d, &a, &mut e);
        }
        let p = compose(&a, Some(&e), Some(&random_macros(&mut d)), &plain(), &lines(0.2));
        assert_eq!(p.at_rate(RATE, RATE), p);
        for to in [44_100u32, 96_000] {
            let q = p.at_rate(RATE, to);
            let k = f64::from(to) / f64::from(RATE);
            assert_eq!((q.pitch.len(), q.anchors.len()), (p.pitch.len(), p.anchors.len()));
            for (r, s) in p.pitch.iter().zip(&q.pitch) {
                assert!(Arc::ptr_eq(&r.delta_c, &s.delta_c) && r.hop0 == s.hop0, "the deltas are the same deltas");
                assert!((s.start as f64 - r.start as f64 * k).abs() <= 1.0 && (s.end as f64 - r.end as f64 * k).abs() <= 1.0);
                let hop = 0.005 * f64::from(to);
                assert!(s.start as f64 >= s.hop0 as f64 * hop - 1e-6 && s.end as f64 <= (s.hop0 as usize + s.delta_c.len() - 1) as f64 * hop + 1e-6);
            }
            assert!(q.pitch.windows(2).all(|w| w[0].end <= w[1].start));
            for (x, y) in p.anchors.iter().zip(&q.anchors) {
                assert!((y.src as f64 - x.src as f64 * k).abs() <= 1.0 && (y.dst as f64 - x.dst as f64 * k).abs() <= 1.0, "round {round}: {x:?} became {y:?} at {to}");
                assert!(x.src != x.dst || y.src == y.dst, "round {round}: a pin moved at {to}");
            }
            let exact = a.frames as f64 * k;
            for frames in [exact.floor() as u64, exact.ceil() as u64] {
                assert_eq!(usable(frames, &q.anchors), q.anchors, "round {round}: an anchor is lost at {to}");
                let b = a.at_rate(to, frames);
                assert!(b.fits(to, frames) && b.done);
                assert_eq!(b.hops(), hop_count(frames, to, b.hop_s));
                assert_eq!((b.notes.len(), b.content), (a.notes.len(), a.content));
                for (h, f) in b.f0_cents.iter().enumerate().take(a.hops()) {
                    assert_eq!(f.to_bits(), a.f0_cents[h].to_bits());
                }
                for (n, m) in a.notes.iter().zip(b.notes.iter()) {
                    assert!((m.start as f64 - n.start as f64 * k).abs() <= 1.0 && (m.vowel as f64 - n.vowel as f64 * k).abs() <= 1.0 && (m.end as f64 - n.end as f64 * k).abs() <= 1.0);
                }
            }
        }
    }
    // Anchors a frame apart, which half the rate would lay on one frame.
    let close = [(100, 100), (101, 102), (102, 103), (104, 104)].map(|(src, dst)| TimeAnchor { src, dst });
    let q = Plan { pitch: Vec::new(), anchors: close.to_vec() }.at_rate(96_000, 44_100);
    assert_eq!(q.anchors.len(), 4);
    assert_eq!(usable(48_000, &q.anchors), q.anchors, "two anchors came to stand on one frame");
    let same = a.at_rate(RATE, a.frames);
    assert!(Arc::ptr_eq(&same.f0_cents, &a.f0_cents) && Arc::ptr_eq(&same.notes, &a.notes), "an analysis that fits is handed back");
}

/// **Edits written at one rate play at another**: a session made at 48 kHz and
/// opened at 44.1 plans the same cents at the same seconds, and a row nobody
/// touched is still untouched there.
#[test]
fn edits_made_at_one_rate_are_the_same_edits_at_another() {
    let truth = phrase();
    let (a, b) = (truth.to_analysis(RATE), truth.to_analysis(44_100));
    let mut e = ClipEdits::snapshot_from(&a);
    assert!(compose(&b, Some(&e), None, &plain(), &no_grid).is_identity());
    assert!(e.at_rate(44_100).is_untouched() && e.at_rate(44_100).rate == 44_100);
    e.shift(&[2], 200);
    e.move_notes(&[8], 4_800);
    let here = compose(&a, Some(&e), Some(&pitch(1.0, 0.0)), &plain(), &no_grid);
    let there = compose(&b, Some(&e), Some(&pitch(1.0, 0.0)), &plain(), &no_grid);
    let (d, f) = (deltas(&here, a.hops()), deltas(&there, b.hops()));
    let core = |a: &Analysis, i: usize| a.hops_in(a.notes[i].vowel, a.notes[i].end).start + 16;
    for i in 0..a.notes.len() {
        assert_eq!(d[core(&a, i)], f[core(&b, i)], "note {i}");
    }
    let s = |p: &Plan, at: f64, rate: u32| placed(&p.anchors, at * f64::from(rate)) / f64::from(rate);
    for k in 0..80 {
        let at = 0.1 * f64::from(k);
        assert!((s(&here, at, RATE) - s(&there, at, 44_100)).abs() < 2.0 / 44_100.0, "at {at} s");
    }
}

// ── pure, and quick ────────────────────────────────────────────────────────

/// **Compose is a function**: the same inputs give the same bits, and the
/// signature sees it.
#[test]
fn the_same_question_gets_the_same_plan() {
    let a = heard();
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[1, 4], 70);
    e.set_end(6, 200_000);
    let m = TrackMacros { quantize: 0.7, ..pitch(0.9, 0.8) };
    let ask = || compose(&a, Some(&e), Some(&m), &plain(), &lines(0.25));
    let p = ask();
    assert!(!p.pitch_is_identity() && !p.anchors.is_empty());
    for _ in 0..5 {
        let q = ask();
        assert_eq!(q.sig(), p.sig());
        assert!(q.pitch.iter().zip(&p.pitch).all(|(x, y)| x.delta_c.iter().zip(y.delta_c.iter()).all(|(u, v)| u.to_bits() == v.to_bits())));
        assert_eq!(q.anchors, p.anchors);
    }
}

/// **The kept drifts change nothing but the time.** One [`Drifts`] carried
/// through a session of edits, macros and a change of analysis gives every
/// plan [`compose`] gives, to the bit.
#[test]
fn the_kept_drifts_give_the_same_plan_to_the_bit() {
    let a = heard();
    let mut f0 = a.f0_cents.to_vec();
    for f in &mut f0[200..260] {
        *f += 25.0;
    }
    // Another curve under the same content key, as no host would hand over.
    let b = Analysis { f0_cents: Arc::from(f0), ..a.clone() };
    let mut d = Dice::new(21);
    let mut kept = Drifts::default();
    let mut e = ClipEdits::snapshot_from(&a);
    for step in 0..300 {
        random_edit(&mut d, &a, &mut e);
        let m = TrackMacros { correct: 0.9, vibrato: if d.chance(5) { VibratoMode::Flatten } else { VibratoMode::Keep }, ..random_macros(&mut d) };
        let which = if step % 40 < 20 { &a } else { &b };
        let (p, q) = (compose_with(&mut kept, which, Some(&e), Some(&m), &plain(), &lines(0.25)), compose(which, Some(&e), Some(&m), &plain(), &lines(0.25)));
        assert_eq!(p.sig(), q.sig(), "step {step}");
        assert_eq!(p, q, "step {step}");
    }
}

/// **What the preview costs**: a hundred notes over three minutes, each macro
/// alone and all of them, asked cold and with the drifts kept. A measurement: it
/// prints, and holds nothing.
#[test]
#[ignore = "a measurement: run in release on a quiet machine"]
fn how_long_compose_takes() {
    let vib = Vibrato::new(5.5, 40.0);
    let spec = (0..100).fold(VoiceSpec::new(RATE), |s, k| s.note(SynthNote::new(6010.0 + (k % 12) as f32 * 97.0, 1.3).vibrato(vib).drift(30.0)).rest(0.5));
    let a = sing(&spec).1.to_analysis(RATE);
    println!("{:.0} s, {} notes, {} hops", a.duration_s(), a.notes.len(), a.hops());
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[3, 50], 100);
    e.move_notes(&[20], 3_000);
    let flat = |m: TrackMacros| TrackMacros { vibrato: VibratoMode::Flatten, ..m };
    for (what, m) in [
        ("edits alone", TrackMacros::default()),
        ("centering", pitch(1.0, 0.0)),
        ("rhythm", rhythm(1.0)),
        ("centering and rhythm", TrackMacros { quantize: 1.0, ..pitch(1.0, 0.0) }),
        ("correction, vibrato flattened", flat(pitch(0.0, 1.0))),
        ("correction, vibrato kept", pitch(0.0, 1.0)),
        ("everything", TrackMacros { quantize: 1.0, ..pitch(1.0, 1.0) }),
    ] {
        let time = |f: &mut dyn FnMut() -> Plan| {
            let mut took: Vec<f64> = (0..40)
                .map(|_| {
                    let t0 = std::time::Instant::now();
                    std::hint::black_box(f());
                    t0.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            took.sort_by(f64::total_cmp);
            (took[0], took[20])
        };
        let mut kept = Drifts::default();
        let _ = compose_with(&mut kept, &a, Some(&e), Some(&m), &plain(), &lines(0.25));
        let cold = time(&mut || compose(&a, Some(&e), Some(&m), &plain(), &lines(0.25)));
        let warm = time(&mut || compose_with(&mut kept, &a, Some(&e), Some(&m), &plain(), &lines(0.25)));
        println!("{what}: {:.3} ms at best, {:.3} median; drifts kept: {:.3}, {:.3}", cold.0, cold.1, warm.0, warm.1);
    }
}
