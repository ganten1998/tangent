//! The Melody window's tests: the gestures as functions on a clip's edits,
//! then the panel driven by a pointer and keys in a bare egui context, and
//! last the pictures a person looks at (`TANGENT_SHOT`).
//!
//! The notes are the synthetic singer's (`tangent_melody::synth`), so where
//! each one is and how high is known because the test wrote it.

use super::*;
use crate::recorder_panel::contrast_ratio;
use tangent_melody::synth::{sing, to_interleaved_stereo, Onset, SynthNote, Vibrato, VoiceSpec};

const RATE: u32 = 48_000;
const C_MAJOR: KeyScale = KeyScale { tonic: 0, mode: Mode::Major };

/// Four notes a little off, half a second each with a tenth between: C4 +20,
/// E4 -30, G4 +10 and A4 straight. At 120 a beat is half a second.
fn four() -> Arc<Analysis> {
    let spec = VoiceSpec::new(RATE).notes(&[(6020.0, 0.5), (6370.0, 0.5), (6710.0, 0.5), (6900.0, 0.5)], 0.1);
    Arc::new(sing(&spec).1.to_analysis(RATE))
}

/// Two low notes, for a second track.
fn low() -> Arc<Analysis> {
    let spec = VoiceSpec::new(RATE).notes(&[(5500.0, 0.5), (5700.0, 0.5)], 0.1);
    Arc::new(sing(&spec).1.to_analysis(RATE))
}

fn frames(s: f64) -> u64 {
    (s * f64::from(RATE)).round() as u64
}

fn clip_of(id: u64, lane: usize, start_s: f64, a: &Analysis) -> ArrClip {
    ArrClip { id, lane, start_s, path: "take.wav".to_owned(), len_s: a.frames as f64 / f64::from(a.rate), ..ArrClip::default() }
}

/// A clip at the song's start and the map its edits are heard through.
fn plain(a: &Analysis) -> ClipMap {
    ClipMap::new(&clip_of(1, 0, 0.0, a), a.rate, a.frames)
}

fn centres(e: &ClipEdits) -> Vec<f64> {
    e.notes.iter().map(centre_c).collect()
}

// ── the snap table ─────────────────────────────────────────────────────────

/// **Where a dragged note lands**: on the nearest degree with a key, on the
/// nearest semitone without one, and with Alt where the hand is.
///
/// Revert check, performed: with `drag_pitch` snapping the distance and not
/// the place, a note twenty cents sharp stayed so.
#[test]
fn a_dragged_note_lands_on_the_key_or_a_semitone_or_the_hand() {
    let key = Some(C_MAJOR);
    for (from, dy, key, free, to) in [
        (6020.0, 0.0, None, false, 6000.0),
        (6020.0, 95.0, None, false, 6100.0),
        (6020.0, 95.0, key, false, 6200.0),
        (6020.0, 60.0, key, false, 6000.0),
        (6020.0, -90.0, key, false, 5900.0),
        (6370.0, 170.0, key, false, 6500.0),
        (6370.0, 37.0, key, true, 6407.0),
        (6370.0, -3.4, None, true, 6367.0),
    ] {
        let m = drag_pitch(from, dy, key, free);
        assert_eq!(from + f64::from(m.cents), to, "{from} by {dy} with {key:?}, free {free}");
        assert_eq!(m.free, free);
    }
    let up = drag_pitch(6400.0, 330.0, Some(C_MAJOR), false);
    assert_eq!(up.steps, Some((2, C_MAJOR)), "E to G is two degrees");
    assert_eq!(drag_pitch(6400.0, -330.0, Some(C_MAJOR), false).steps, Some((-2, C_MAJOR)));
}

/// **A step is a degree of the key**, both ways, across octaves, from a note
/// that is on none of them; and a semitone without a key.
///
/// Revert check, performed: with the walk stopped at the first semitone, E
/// went down to E flat in C major.
#[test]
fn a_step_is_a_degree_of_the_key() {
    let minor = KeyScale { tonic: 9, mode: Mode::NaturalMinor };
    for (from, steps, key, to) in [
        (6400.0, 1, Some(C_MAJOR), 6500.0),
        (6400.0, -1, Some(C_MAJOR), 6200.0),
        (7100.0, 1, Some(C_MAJOR), 7200.0),
        (6000.0, 7, Some(C_MAJOR), 7200.0),
        (6930.0, 1, Some(minor), 7100.0),
        (6930.0, 1, None, 7000.0),
        (6930.0, -3, Some(KeyScale { tonic: 0, mode: Mode::Chromatic }), 6600.0),
    ] {
        assert_eq!(step_from(from, steps, key.as_ref()), to, "{from} by {steps} in {key:?}");
    }
}

/// **Something moved in time lands on a line, by where it was heard**, and
/// with no grid goes exactly as far as the hand.
///
/// Revert check, performed: with the distance rounded and not the place, what
/// was sung at 0.53 s was on no line after it.
#[test]
fn a_time_drag_lands_on_a_line() {
    let grid = Grid::new(TempoMap::constant(120.0), MeterMap::default(), -2, false, None).expect("quarters");
    for (from, dt, to) in [(0.53, 0.4, 1.0), (0.53, 0.1, 0.5), (1.97, -0.3, 1.5), (0.1, -0.4, 0.0)] {
        assert!((from + drag_time(from, dt, Some(&grid)) - to).abs() < 1.0e-9, "{from} by {dt}");
    }
    assert!((drag_time(0.53, 0.123, None) - 0.123).abs() < 1.0e-12);
}

// ── the gestures, on a clip's edits ────────────────────────────────────────

/// **A group goes by as many degrees as the note in the hand**, each keeping
/// how far it was sung off its own; and a free drag tells the pitch macro to
/// leave them where they were put, which a snapped one takes back.
///
/// Revert check, performed: with every note given the hand's cents, C went to
/// 6150 and not to 6220.
#[test]
fn a_group_moves_by_degrees_and_keeps_its_own_tuning() {
    let a = four();
    let mut e = ClipEdits::snapshot_from(&a);
    let up = drag_pitch(centre_c(&e.notes[1]), 100.0, Some(C_MAJOR), false);
    assert!(shift_notes(&mut e, &[0, 1, 2], Some(1), &up));
    let c = centres(&e);
    assert_eq!(c[1], 6500.0, "the note in the hand is not on its degree");
    assert!((c[0] - 6220.0).abs() < 1.0, "C did not go to D and keep its twenty cents: {c:?}");
    assert!((c[2] - 6910.0).abs() < 1.0, "G did not go to A and keep its ten cents: {c:?}");
    assert_eq!(c[3], 6900.0, "a note that was not picked moved");
    let free = drag_pitch(centre_c(&e.notes[1]), 33.0, Some(C_MAJOR), true);
    shift_notes(&mut e, &[1], Some(1), &free);
    assert_ne!(e.notes[1].flags & TARGET_LOCKED, 0, "a free drag is not held where it was put");
    let back = drag_pitch(centre_c(&e.notes[1]), 0.0, Some(C_MAJOR), false);
    shift_notes(&mut e, &[1], Some(1), &back);
    assert_eq!(e.notes[1].flags & TARGET_LOCKED, 0, "a snapped drag left it held");
}

/// **The arrows**: a degree or a semitone, an octave, ten cents.
///
/// Revert check, performed: with Alt's cents taken for a snapped move, the
/// note was not held where it was put.
#[test]
fn an_arrow_is_a_step_an_octave_or_ten_cents() {
    let a = four();
    for (up, arrow, key, want) in [
        (true, Arrow::Step, Some(C_MAJOR), 6470.0),
        (true, Arrow::Step, None, 6470.0),
        (false, Arrow::Step, Some(C_MAJOR), 6170.0),
        (true, Arrow::Octave, Some(C_MAJOR), 7570.0),
        (false, Arrow::Fine, Some(C_MAJOR), 6360.0),
    ] {
        let mut e = ClipEdits::snapshot_from(&a);
        assert!(nudge_pitch(&mut e, &[1], up, arrow, key));
        assert!((centre_c(&e.notes[1]) - want).abs() < 1.0, "{arrow:?} up {up}: {:?}", centres(&e));
        assert_eq!(e.notes[1].flags & TARGET_LOCKED != 0, arrow == Arrow::Fine, "{arrow:?}");
    }
}

/// **A note moved lands its vowel where it was sent, whatever plays its
/// clip**: a stretch, a trim, and edits written at another rate than the file
/// is decoded at, which are read through the ratio and left at their own.
///
/// Where they are is asked of the edits at the file's own rate, and not of the
/// arithmetic that put them there: asked of that, this passed with the ratio
/// left out of it both ways.
///
/// Revert check, performed: with the ratio taken for 1, the 44.1 kHz edits
/// were heard somewhere else than the note.
#[test]
fn a_note_moved_lands_its_vowel_on_the_beat() {
    let a = four();
    for (stretch, rate) in [(1.0, RATE), (1.25, RATE), (1.0, 44_100), (0.8, 96_000)] {
        let clip = ArrClip { stretch, offset_s: 0.05, ..clip_of(1, 0, 3.0, &a) };
        let map = ClipMap::new(&clip, a.rate, a.frames);
        let at = Heeds { map: &map, rate: a.rate };
        let mut e = ClipEdits::snapshot_from(&a).at_rate(rate);
        let heard = |e: &ClipEdits| map.heard_s(vowel_at(&e.at_rate(a.rate).notes[1]) as f64);
        let from = heard(&e);
        assert!((at.heard(&e, vowel_at(&e.notes[1]) as f64) - from).abs() < 1.0e-4, "at {rate} it is heard elsewhere");
        assert!(move_by(&mut e, &[1], Some(1), 0.05, at));
        let to = heard(&e);
        assert!((to - from - 0.05).abs() < 1.0e-4, "stretch {stretch} at {rate}: {from} to {to}");
        assert_eq!(e.rate, rate, "the edits were rewritten at another rate");
    }
}

/// **An edge sets its own end and no other.** The front lands by its vowel.
///
/// Revert check, performed: with the front edge put where the vowel was sent,
/// the vowel came out late by the consonant.
#[test]
fn an_edge_moves_its_own_end() {
    let spec = VoiceSpec::new(RATE).rest(0.3).note(SynthNote::new(6000.0, 0.6).onset(Onset::Sibilant(0.09))).rest(0.3);
    let a = sing(&spec).1.to_analysis(RATE);
    let map = plain(&a);
    let at = Heeds { map: &map, rate: RATE };
    let e0 = ClipEdits::snapshot_from(&a);
    assert!(e0.notes[0].vowel > e0.notes[0].start, "fixture: no consonant");
    let mut e = e0.clone();
    assert!(drag_start(&mut e, 0, 0.05, at));
    assert!((at.heard(&e, vowel_at(&e.notes[0]) as f64) - at.heard(&e0, e0.notes[0].vowel as f64) - 0.05).abs() < 1.0e-4);
    assert_eq!(e.notes[0].t_end, e0.notes[0].t_end, "the other end moved");
    let mut e = e0.clone();
    assert!(drag_end(&mut e, 0, 0.1, at));
    assert!((at.heard(&e, e.notes[0].t_end as f64) - at.heard(&e0, e0.notes[0].t_end as f64) - 0.1).abs() < 1.0e-4);
    assert_eq!(e.notes[0].t_start, e0.notes[0].t_start, "the other end moved");
    assert!(!drag_end(&mut e0.clone(), 0, 0.0, at), "an edge that went nowhere is a change");
}

/// **A slice and a join are each other's way back**, a run of picked notes is
/// one note after, and a note alone takes the next.
///
/// Revert check, performed: with a single note's run not widened, `j` on one
/// note did nothing.
#[test]
fn a_slice_and_a_join() {
    let a = four();
    let e0 = ClipEdits::snapshot_from(&a);
    let mut e = e0.clone();
    let mid = (e.notes[1].start + e.notes[1].end) as f64 * 0.5;
    assert!(slice_at(&mut e, &a, 1, mid));
    assert_eq!(e.notes.len(), 5);
    assert!(melody::kept(&e, &a).is_some(), "a note cut in two is not an edit");
    assert_eq!(join(&mut e, &a, &[1]), Some(vec![1]));
    assert_eq!(e.notes.len(), 4);
    assert_eq!((e.notes[1].start, e.notes[1].end), (e0.notes[1].start, e0.notes[1].end));
    assert_eq!(join(&mut e, &a, &[0, 1, 2, 3]), Some(vec![0]));
    assert_eq!(e.notes.len(), 1);
    let mut e = e0.clone();
    assert_eq!(join(&mut e, &a, &[0, 1, 3]), Some(vec![0]), "a note away from the run was joined to it");
    assert_eq!(e.notes.len(), 3);
    assert_eq!(join(&mut e0.clone(), &a, &[3]), None, "the last note joined with nothing");
}

/// **Delete marks, and again brings back**; with some of each it marks.
///
/// Revert check, performed: with each note turned over by itself, a press on
/// one of each gave the marked one back.
#[test]
fn delete_marks_and_again_brings_back() {
    let a = four();
    let mut e = ClipEdits::snapshot_from(&a);
    let ghosts = |e: &ClipEdits| e.notes.iter().map(|r| r.flags & NOT_A_NOTE != 0).collect::<Vec<_>>();
    toggle_not_a_note(&mut e, &[1]);
    assert_eq!(ghosts(&e), [false, true, false, false]);
    toggle_not_a_note(&mut e, &[1, 2]);
    assert_eq!(ghosts(&e), [false, true, true, false]);
    toggle_not_a_note(&mut e, &[1, 2]);
    assert_eq!(ghosts(&e), [false; 4]);
    assert_eq!(melody::kept(&e, &a), None, "a note marked and brought back left an edit behind");
}

// ── what is drawn ──────────────────────────────────────────────────────────

/// **A bar is drawn where the plan plays it.** The window works a note's pitch
/// out from its row; the renderer adds the plan's own numbers, hop by hop. In
/// the middle of a note the two are the same, for a shifted note, one under
/// the macro, one with a macro of its own, one held where it was put and one
/// that is no note at all.
///
/// Revert check, performed: with `whole_shift` taking a held note to its
/// degree, the fourth note was drawn thirty cents under the plan.
#[test]
fn a_bar_is_where_the_plan_plays_it() {
    let spec = VoiceSpec::new(RATE).notes(&[(6020.0, 0.5), (6370.0, 0.5), (6710.0, 0.5), (6930.0, 0.5), (7140.0, 0.5)], 0.1);
    let a = Arc::new(sing(&spec).1.to_analysis(RATE));
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[0], 200);
    e.set_override(&[2], Macro::Center, Some(0.5));
    e.shift(&[3], 7);
    lock(&mut e, &[3], true);
    e.mark_not_note(&[4], true);
    let mut clip = clip_of(1, 0, 0.0, &a);
    melody::set_edits(&mut clip, Some(&e));
    let macros = TrackMacros { center: 0.8, key: Some(C_MAJOR), ..TrackMacros::default() };
    let (tempo, meter) = (TempoMap::constant(120.0), MeterMap::default());
    let mut s = Scene::new(&clip, &a);
    s.refresh(&clip, &a, &macros, Maps { tempo: &tempo, meter: &meter, count: 1, frame: 1 }, None);
    assert_eq!(s.bars.len(), 5);
    for (i, b) in s.bars.iter().enumerate() {
        let r = &e.notes[i];
        let hop = a.hop_of((r.vowel + r.end) / 2);
        assert!((f64::from(s.delta_at(hop)) - (b.to_c - b.sung_c)).abs() < 1.0, "note {i}: the plan moves it {} and the bar {}", s.delta_at(hop), b.to_c - b.sung_c);
        assert_eq!(b.ghost, i == 4);
    }
    assert!((s.bars[1].target_c - 6400.0).abs() < 0.1, "the tick is not on the right note");
    assert!((s.bars[3].target_c - 6937.0).abs() < 0.1, "a held note aims at a degree");
}

/// **A scene is worked out when something it is made of changes and not once
/// a frame**: the same inputs leave the same plan standing.
///
/// And the clip's entry is looked through once a frame, however often the
/// frame asks: the document stands still inside one.
///
/// Revert check, performed: with the early return gone, the untouched refresh
/// built the marked bars again. With the frame not asked, a second refresh in
/// one went through the entry again and found the edit.
#[test]
fn a_scene_stands_while_its_inputs_do() {
    let a = four();
    let mut clip = clip_of(1, 0, 0.0, &a);
    let mut macros = TrackMacros::default();
    let (tempo, meter) = (TempoMap::constant(120.0), MeterMap::default());
    let on = |frame| Maps { tempo: &tempo, meter: &meter, count: 1, frame };
    let mut s = Scene::new(&clip, &a);
    s.refresh(&clip, &a, &macros, on(1), None);
    let marked = |s: &mut Scene| std::mem::replace(&mut s.bars[0].level, -1.0);
    marked(&mut s);
    s.refresh(&clip, &a, &macros, on(2), None);
    assert_eq!(marked(&mut s), -1.0, "it was worked out again for nothing");
    macros.center = 1.0;
    s.refresh(&clip, &a, &macros, on(3), None);
    assert_ne!(marked(&mut s), -1.0, "a macro moved and the bars did not");
    clip.start_s = 1.0;
    s.refresh(&clip, &a, &macros, on(4), None);
    assert_ne!(marked(&mut s), -1.0, "the clip moved and the bars did not");
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[0], 100);
    melody::set_edits(&mut clip, Some(&e));
    s.refresh(&clip, &a, &macros, on(4), None);
    assert_eq!(marked(&mut s), -1.0, "one frame went through the clip's entry twice");
    s.refresh(&clip, &a, &macros, on(5), None);
    assert_ne!(marked(&mut s), -1.0, "an edit came and the bars did not move");
    s.refresh(&clip, &a, &macros, Maps { count: 2, ..on(6) }, None);
    assert_ne!(marked(&mut s), -1.0, "the tempo moved and the bars did not");
}

/// **What is under the hand**: a note's body and its ends, the nearer of two
/// that share an edge, and a looped clip's every pass.
///
/// Revert check, performed: with the passes cut to the first, the note at the
/// loop's second turn was not found.
#[test]
fn a_note_is_found_where_it_is_drawn() {
    let a = four();
    let whole = a.frames as f64 / f64::from(a.rate);
    let clip = ArrClip { len_s: whole * 2.0, loop_s: whole, ..clip_of(1, 0, 1.0, &a) };
    let mut s = Scene::new(&clip, &a);
    let (tempo, meter) = (TempoMap::constant(120.0), MeterMap::default());
    s.refresh(&clip, &a, &TrackMacros::default(), Maps { tempo: &tempo, meter: &meter, count: 1, frame: 1 }, None);
    let l = Layout::new(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0)), 1, false);
    let stage = Stage { at: l.lanes[0], axis: Axis { top: 74.0, keys: 18.0 }, view: View { start_s: 0.0, len_s: 8.0 } };
    for (i, b) in s.bars.iter().enumerate() {
        for by in [0.0, whole] {
            let r = stage.bar(b.to[0], b.to[2], by, b.to_c, b.level);
            assert_eq!(note_at(&stage, &clip, &s, r.center()), Some((i, Part::Body)), "note {i}, pass {by}");
            assert_eq!(note_at(&stage, &clip, &s, r.left_center() + Vec2::new(1.0, 0.0)), Some((i, Part::Start)));
            assert_eq!(note_at(&stage, &clip, &s, r.right_center() - Vec2::new(1.0, 0.0)), Some((i, Part::End)));
            assert_eq!(note_at(&stage, &clip, &s, r.center() + Vec2::new(0.0, 40.0)), None);
        }
    }
}

// ── the panel, driven ──────────────────────────────────────────────────────

/// A song with a Melody on its tracks and the window open over it, with the
/// app's half of the bargain done by hand: what is asked for is written.
struct Rig {
    ctx: egui::Context,
    arr: Arrangement,
    tracks: Vec<Track>,
    heard: HashMap<u64, Heard>,
    infos: HashMap<u64, ClipInfo>,
    tempo: TempoMap,
    meter: MeterMap,
    at_s: f64,
    dress: Dress,
    size: Vec2,
    panel: Option<Panel>,
    asked: Vec<Ask>,
    mods: Modifiers,
    clock: f64,
    reader: bool,
    /// What the last frame painted.
    painted: Vec<egui::epaint::ClippedShape>,
    /// The song is rolling, the window has the focus, and the pointer is its.
    rolls: bool,
    focused: bool,
    live: bool,
    /// The note the last frame held, and what came of it.
    held: Option<Held>,
    sounding: Sounding,
    /// How long the last frame was content to wait for the next.
    rests: std::time::Duration,
}

const DRESS: Dress =
    Dress { fx_strip: Color32::from_rgb(0x3A, 0x2E, 0x26), meter_bg: Color32::from_rgb(0x12, 0x10, 0x0E), lcd: Color32::from_rgb(0xE8, 0xA8, 0x40), dark: true };

fn track(n: usize) -> Track {
    Track {
        id: TrackId(700 + n as u32),
        lane: n,
        name: ["Lead vocal", "Harmony", "Low harmony"][n % 3].to_owned(),
        color: [Color32::from_rgb(0x2E, 0x8B, 0x57), Color32::from_rgb(0xC0, 0x6A, 0x2C), Color32::from_rgb(0x5A, 0x6A, 0xC8)][n % 3],
        frozen: false,
        live: true,
    }
}

impl Rig {
    /// One clip a track, id one more than its lane, at the song's start.
    fn new(voices: Vec<Arc<Analysis>>) -> Self {
        let mut arr = Arrangement::default();
        arr.clips = voices.iter().enumerate().map(|(i, a)| clip_of(i as u64 + 1, i, 0.0, a)).collect();
        let heard = voices.iter().enumerate().map(|(i, a)| (i as u64 + 1, Heard { analysis: Some(Arc::clone(a)), hearing: Hearing::Ready })).collect();
        let mut rig = Self {
            ctx: face::fit::a_ctx(crate::fonts::FontChoice::Courier),
            arr,
            tracks: (0..voices.len()).map(track).collect(),
            heard,
            infos: HashMap::new(),
            tempo: TempoMap::constant(120.0),
            meter: MeterMap::default(),
            at_s: 0.0,
            dress: DRESS,
            size: Vec2::new(980.0, 560.0),
            panel: None,
            asked: Vec::new(),
            mods: Modifiers::NONE,
            clock: 0.0,
            reader: false,
            painted: Vec::new(),
            rolls: false,
            focused: true,
            live: true,
            held: None,
            sounding: Sounding::Silent,
            rests: std::time::Duration::ZERO,
        };
        rig.panel = Some(Panel::open(TrackId(700), PREFS, &rig.song()));
        rig.frame(vec![]);
        rig.frame(vec![]);
        rig
    }

    fn song(&self) -> Song<'_> {
        Song {
            arrangement: &self.arr,
            tracks: &self.tracks,
            heard: &self.heard,
            infos: &self.infos,
            tempo: &self.tempo,
            meter: &self.meter,
            at_s: self.at_s,
            rolls: self.rolls,
            sounding: &self.sounding,
            flats: false,
            dress: self.dress,
        }
    }

    fn panel(&mut self) -> &mut Panel {
        self.panel.as_mut().expect("the window")
    }

    fn rect(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.size)
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.frame_as(events, false);
    }

    fn frame_as(&mut self, events: Vec<egui::Event>, paired: bool) {
        self.clock += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(self.rect()),
            modifiers: self.mods,
            events,
            time: Some(self.clock),
            focused: self.focused,
            ..Default::default()
        };
        let mut panel = self.panel.take().expect("the window");
        let mut asks = Vec::new();
        let frame = Frame { live: self.live, keys: self.live, paired, reader: self.reader, window: true };
        let out = self.ctx.clone().run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                asks.extend(panel.show(ui, self.rect(), &self.song(), frame));
            });
        });
        self.painted = out.shapes;
        self.rests = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
        self.held = panel.take_held();
        self.panel = Some(panel);
        for ask in &asks {
            if let Ask::Write { clips, macros } = ask {
                for (id, e) in clips {
                    let c = self.arr.clips.iter_mut().find(|c| c.id == *id).expect("a clip that is there");
                    melody::set_edits(c, e.as_ref());
                }
                if let Some((t, m)) = macros {
                    let mut doc = melody::doc(&self.arr);
                    doc.tracks.insert(t.to_string(), m.clone());
                    melody::set_doc(&mut self.arr, &doc);
                }
            }
        }
        let wrote = asks.iter().any(|a| matches!(a, Ask::Write { .. }));
        self.asked.extend(asks);
        if wrote {
            // The frame the app would draw next, with what was written in it.
            self.frame(vec![]);
        }
    }

    /// The drifts, however long the thread takes.
    fn warm(&mut self) {
        for _ in 0..2_000 {
            self.frame(vec![]);
            let p = self.panel();
            if p.warming.is_none() && p.scenes.values().all(|s| s.warm || s.bars.is_empty()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the drifts never came");
    }

    fn stage(&mut self) -> Stage {
        let (rect, panel) = (self.rect(), self.panel.take().expect("the window"));
        let stage = {
            let song = self.song();
            let sight = panel.sight(&song, rect);
            panel.front(&song, &sight).expect("the picked track's lane")
        };
        self.panel = Some(panel);
        stage
    }

    /// The middle of a note as it is drawn.
    fn note(&mut self, clip: u64, i: usize) -> Rect {
        let stage = self.stage();
        let b = self.panel().scenes[&clip].bars[i];
        stage.bar(b.to[0], b.to[2], 0.0, b.to_c, b.level)
    }

    fn go(&mut self, p: Pos2) {
        self.frame(vec![egui::Event::PointerMoved(p)]);
    }

    fn button(&mut self, p: Pos2, pressed: bool) {
        self.button_of(p, pressed, egui::PointerButton::Primary, false);
    }

    fn button_of(&mut self, p: Pos2, pressed: bool, button: egui::PointerButton, paired: bool) {
        let modifiers = self.mods;
        self.frame_as(vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button, pressed, modifiers }], paired);
    }

    fn click(&mut self, p: Pos2) {
        self.button(p, true);
        self.button(p, false);
        // Past the time in which the next would be a double click.
        self.clock += 1.0;
    }

    fn double_click(&mut self, p: Pos2) {
        self.button(p, true);
        self.button(p, false);
        self.button(p, true);
        self.button_of(p, false, egui::PointerButton::Primary, true);
        self.clock += 1.0;
    }

    /// Press at `a`, go to `b` in steps, and let go there.
    fn drag(&mut self, a: Pos2, b: Pos2) {
        self.button(a, true);
        for i in 1..=6 {
            self.go(a + (b - a) * (i as f32 / 6.0));
        }
        self.button(b, false);
        self.clock += 1.0;
    }

    /// `s` seconds go by with nothing new from the hand. Answers whether any
    /// frame of them held a note.
    fn wait(&mut self, s: f64) -> bool {
        let to = self.clock + s;
        let mut held = false;
        while self.clock < to {
            self.frame(vec![]);
            held |= self.held.is_some();
        }
        held
    }

    fn key_is(&mut self, key: Key, pressed: bool) {
        let modifiers = self.mods;
        self.frame(vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
    }

    fn key(&mut self, key: Key) {
        let modifiers = self.mods;
        let of = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.frame(vec![of(true)]);
        self.frame(vec![of(false)]);
    }

    /// How many writes were asked for since last asked: each is one moment.
    fn writes(&mut self) -> usize {
        std::mem::take(&mut self.asked).iter().filter(|a| matches!(a, Ask::Write { .. })).count()
    }

    fn edits(&self, clip: u64) -> Option<ClipEdits> {
        melody::edits(self.arr.clips.iter().find(|c| c.id == clip).expect("the clip"))
    }

    fn macros(&self, track: u32) -> TrackMacros {
        melody::macros(&melody::doc(&self.arr), TrackId(track))
    }

    /// **The document reads back as it was written**, whatever was just done:
    /// the brief's fixed point.
    fn settled(&self) {
        let once = self.arr.to_json();
        assert_eq!(Arrangement::from_json(&once).to_json(), once, "the document is not a fixed point");
    }
}

const PREFS: Prefs = Prefs { stacked: false, snap: true, grid: GridSnap { exp: -4, triplet: false, swing_pct: 0.0 }, dark: true, across_s: 0.0 };

/// **It opens on the track's clip under the playhead, its notes filling the
/// height**; else on the nearest clip it has.
///
/// Revert check, performed: with the axis left as it was born, the notes
/// stood in 154 points of the 421.
#[test]
fn it_opens_on_the_clip_with_its_notes_filling_the_height() {
    let a = four();
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    rig.arr.clips.push(clip_of(9, 0, 40.0, &a));
    rig.heard.insert(9, Heard { analysis: Some(a), hearing: Hearing::Ready });
    for (at, clip) in [(0.5, 1), (41.0, 9), (30.0, 9), (5.0, 1)] {
        rig.at_s = at;
        rig.panel = Some(Panel::open(TrackId(700), PREFS, &rig.song()));
        rig.frame(vec![]);
        let (st, start) = (rig.stage(), rig.arr.clips.iter().find(|c| c.id == clip).expect("it").start_s);
        assert!(st.view.start_s <= start && start < st.view.start_s + st.view.len_s, "playhead at {at}: {:?}", st.view);
        let ys: Vec<f32> = (0..4).map(|i| rig.note(clip, i).center().y).collect();
        let (lo, hi) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
        assert!(st.at.roll.y_range().contains(lo) && st.at.roll.y_range().contains(hi), "a note is out of sight");
        assert!(hi - lo > st.at.roll.height() * 0.6, "the notes stand in {} of {}", hi - lo, st.at.roll.height());
    }
}

/// **A weld opens on the notes heard in it.** Its file holds the moved notes
/// already, so it is written as baked and with no rows, nobody having listened
/// to the new file yet; and a note moved in it is written beside that word and
/// not over it, or the track's dials would tune the sound a second time.
///
/// Revert check, performed: with the entry's own rows shown, the window had no
/// note to draw. With the word dropped, the edit was written as an unbaked one.
#[test]
fn a_glued_clip_opens_on_what_was_heard_in_it() {
    let a = four();
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let weld = ClipEdits { baked: true, notes: Vec::new(), ..ClipEdits::snapshot_from(&a) };
    melody::set_edits(&mut rig.arr.clips[0], Some(&weld));
    rig.panel = Some(Panel::open(TrackId(700), PREFS, &rig.song()));
    rig.frame(vec![]);
    rig.frame(vec![]);
    assert_eq!(rig.edits(1), Some(weld), "opening it wrote something");
    let (n, h) = (rig.note(1, 0).center(), rig.stage().row_h());
    rig.drag(n, n - Vec2::new(0.0, h * 2.0));
    assert_eq!(rig.writes(), 1);
    let e = rig.edits(1).expect("an edit");
    assert_eq!((e.notes.len(), centre_c(&e.notes[0])), (4, 6200.0));
    assert!(e.baked, "the clip forgot that its sound holds an edit already");
}

/// **Click, shift and the marquee**, none of which is an edit.
///
/// Revert check, performed: with the marquee's own base dropped, a shifted
/// one let go of the note picked before it.
#[test]
fn picking_notes_is_not_an_edit() {
    let mut rig = Rig::new(vec![four()]);
    let (n0, n1, n3) = (rig.note(1, 0).center(), rig.note(1, 1).center(), rig.note(1, 3));
    rig.click(n0);
    assert_eq!(rig.panel().selected.of(1), [0]);
    rig.mods = Modifiers::SHIFT;
    rig.click(n1);
    assert_eq!(rig.panel().selected.of(1), [0, 1]);
    rig.click(n0);
    assert_eq!(rig.panel().selected.of(1), [1]);
    let past = n3.right_bottom() + Vec2::new(8.0, 8.0);
    rig.drag(past, n3.left_top() - Vec2::new(4.0, 4.0));
    assert_eq!(rig.panel().selected.of(1), [1, 3]);
    rig.mods = Modifiers::NONE;
    rig.drag(past, n3.left_top() - Vec2::new(4.0, 4.0));
    assert_eq!(rig.panel().selected.of(1), [3]);
    rig.mods = Modifiers::COMMAND;
    rig.key(Key::A);
    rig.mods = Modifiers::NONE;
    assert_eq!(rig.panel().selected.of(1), [0, 1, 2, 3]);
    rig.click(n1);
    assert_eq!(rig.panel().selected.of(1), [1], "a click on one of several did not pick it alone");
    rig.click(past);
    assert!(rig.panel().selected.is_empty(), "a click on nothing let go of nothing");
    assert_eq!(rig.writes(), 0);
    assert_eq!(rig.edits(1), None);
}

/// **A drag up is one moment, on a semitone, however many frames it took**;
/// one that comes back to where it began is none; and Escape is none.
///
/// Revert check, performed: with the draft written on every move, 49 moments
/// were asked for. With the dead zone not asked on the way back, a drag that
/// came home was a moment.
#[test]
fn a_pitch_drag_is_one_moment_and_none_when_it_comes_home() {
    let mut rig = Rig::new(vec![four()]);
    let (n, h) = (rig.note(1, 0).center(), rig.stage().row_h());
    rig.drag(n, n - Vec2::new(0.0, h * 2.0));
    assert_eq!(rig.writes(), 1);
    assert_eq!(centre_c(&rig.edits(1).expect("an edit").notes[0]), 6200.0);
    rig.settled();
    let n = rig.note(1, 1).center();
    rig.button(n, true);
    rig.go(n - Vec2::new(0.0, h * 3.0));
    let words = rig.panel.as_ref().and_then(|p| p.readout(&rig.song())).expect("a readout");
    assert_eq!(words, "+330 c \u{2192} G4");
    rig.go(n - Vec2::new(0.0, 1.0));
    rig.button(n, false);
    assert_eq!(rig.writes(), 0, "a drag that ended where it began was a moment");
    rig.button(n, true);
    rig.go(n - Vec2::new(0.0, h * 3.0));
    rig.key(Key::Escape);
    rig.button(n - Vec2::new(0.0, h * 3.0), false);
    assert_eq!(rig.writes(), 0, "Escape did not let go of the drag");
    assert!(centre_c(&rig.edits(1).expect("the first").notes[1]) - 6370.0 < 0.1);
    // Alt is free of the semitones, and the macro will leave it there.
    rig.mods = Modifiers::ALT;
    rig.drag(n, n - Vec2::new(0.0, h * 0.37));
    let r = &rig.edits(1).expect("an edit").notes[1];
    assert!((r.shift_c - 37).abs() <= 1 && r.flags & TARGET_LOCKED != 0, "{r:?}");
}

/// **Sideways is time**, on the grid; an end sets that end; and a drag there
/// and back leaves the notes beside it exactly as they were.
///
/// Revert check, performed: with each move worked out from the last one's
/// result, the vowel went on past the line to 1.08 s.
#[test]
fn a_time_drag_is_on_the_grid_and_gives_back_what_it_took() {
    let mut rig = Rig::new(vec![four()]);
    let (n, st) = (rig.note(1, 1).center(), rig.stage());
    let px = st.px_per_s() as f32;
    let sung = rig.panel().scenes[&1].bars.clone();
    rig.button(n, true);
    for dt in [0.05, 0.15, 0.3, 0.4, 0.3, 0.15, 0.1] {
        rig.go(n + Vec2::new(dt * px, 0.0));
    }
    rig.button(n + Vec2::new(0.1 * px, 0.0), false);
    assert_eq!(rig.writes(), 1);
    rig.settled();
    let now = rig.panel().scenes[&1].bars.clone();
    let grid = (now[1].to[1] / 0.125).fract();
    assert!(grid.min(1.0 - grid) < 1.0e-3, "the vowel is at {}, off the sixteenths", now[1].to[1]);
    assert!((now[1].to[1] - sung[1].to[1] - 0.1).abs() < 0.063, "it went {}", now[1].to[1] - sung[1].to[1]);
    let e = rig.edits(1).expect("an edit");
    for i in [0, 3] {
        assert_eq!((e.notes[i].t_start, e.notes[i].t_end), (e.notes[i].start, e.notes[i].end), "note {i} did not get its place back");
    }
    // Its end, by itself.
    let r = rig.note(1, 3);
    rig.drag(r.right_center() - Vec2::new(2.0, 0.0), r.right_center() + Vec2::new(0.12 * px, 0.0));
    let was = e.notes[3].clone();
    let e = rig.edits(1).expect("an edit");
    assert_eq!(e.notes[3].t_start, was.t_start, "the front came with the end");
    assert!(e.notes[3].t_end > was.t_end + frames(0.03), "the end did not move: {:?}", e.notes[3]);
    assert_eq!(rig.writes(), 1);
}

/// **A double click cuts the note there** and leaves the later half picked;
/// `j` puts it back; Delete marks and brings back; each one moment.
///
/// Revert check, performed: with `set_edits` dropping rows nobody moved, as
/// it did, the cut was not in the document.
#[test]
fn a_cut_a_join_and_a_delete_are_a_moment_each() {
    let mut rig = Rig::new(vec![four()]);
    let r = rig.note(1, 2);
    rig.double_click(r.center());
    assert_eq!(rig.writes(), 1);
    let e = rig.edits(1).expect("a cut is an edit");
    assert_eq!(e.notes.len(), 5);
    let cut = f64::from(r.center().x - rig.stage().at.roll.left()) / rig.stage().px_per_s() + rig.stage().view.start_s;
    assert!((e.notes[3].start as f64 / f64::from(RATE) - cut).abs() < 0.02, "it was cut at {}, not {cut}", e.notes[3].start);
    assert_eq!(rig.panel().selected.of(1), [3]);
    rig.settled();
    rig.mods = Modifiers::SHIFT;
    let first = rig.note(1, 2).center();
    rig.click(first);
    rig.mods = Modifiers::NONE;
    rig.key(Key::J);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.edits(1), None, "joined again, it is as it was sung, and an entry is still kept");
    assert_eq!(rig.panel().selected.of(1), [2]);
    rig.key(Key::Delete);
    assert_eq!(rig.writes(), 1);
    assert!(rig.panel().scenes[&1].bars[2].ghost);
    rig.settled();
    rig.key(Key::Backspace);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.edits(1), None);
}

/// **An arrow held is one moment**, let go with the key; and left and right
/// are a step of the grid.
///
/// Revert check, performed: with the draft let go every frame, three moments
/// were asked for.
#[test]
fn an_arrow_held_is_one_moment() {
    let mut rig = Rig::new(vec![four()]);
    let n = rig.note(1, 0).center();
    rig.click(n);
    let down = |key, repeat| egui::Event::Key { key, physical_key: None, pressed: true, repeat, modifiers: Modifiers::NONE };
    let up = |key| egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE };
    for i in 0..3 {
        rig.frame(vec![down(Key::ArrowUp, i > 0)]);
    }
    assert_eq!(rig.writes(), 0, "a key still held was written");
    rig.frame(vec![up(Key::ArrowUp)]);
    rig.frame(vec![]);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.edits(1).expect("an edit").notes[0].shift_c, 300);
    let was = rig.panel().scenes[&1].bars[0].to[1];
    rig.key(Key::ArrowRight);
    rig.frame(vec![]);
    assert!((rig.panel().scenes[&1].bars[0].to[1] - was - 0.125).abs() < 1.0e-3);
    assert_eq!(rig.writes(), 1);
    rig.settled();
}

/// **A macro is the picked notes' own, or the track's with none picked**: one
/// moment a turn, whole percents, and a note turned back to where its track
/// is follows the track again.
///
/// Revert check, performed: with the override kept whatever it was turned to,
/// the note stayed pinned at the track's own value.
#[test]
fn a_macro_is_the_notes_or_the_tracks() {
    let mut rig = Rig::new(vec![four()]);
    let l = Layout::new(rig.rect(), 1, false);
    let dial = Pos2::new(l.foot.left() + 8.0 + 31.0, l.foot.center().y);
    let turn = |rig: &mut Rig, by: f32| {
        rig.button(dial, true);
        for i in 1..=5 {
            rig.go(dial - Vec2::new(0.0, by * i as f32 / 5.0));
        }
        rig.button(dial - Vec2::new(0.0, by), false);
        rig.frame(vec![]);
        rig.clock += 1.0;
    };
    turn(&mut rig, 60.0);
    assert_eq!(rig.writes(), 1, "a turn of the dial");
    let center = rig.macros(700).center;
    assert!(center > 0.05 && ((center * 100.0).round() - center * 100.0).abs() < 1.0e-3, "it was left at {center}");
    assert_eq!(rig.edits(1), None, "the track's dial wrote on the notes");
    rig.settled();
    let n = rig.note(1, 1).center();
    rig.click(n);
    turn(&mut rig, 30.0);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.macros(700).center, center, "a note's dial turned the track's");
    let own = rig.edits(1).expect("an edit").notes[1].ovr.and_then(|o| o.center).expect("its own");
    assert!(own > center, "{own} over {center}");
    rig.settled();
    // A double click is the way back to the track's.
    rig.double_click(dial);
    rig.frame(vec![]);
    assert_eq!(rig.edits(1), None, "a note back on its track's dial is still pinned");
}

/// **TIME takes the window's grid when it first leaves zero**, and after that
/// the window's grid can change without moving what is already in time.
///
/// Revert check, performed: with the capture left out, TIME went to the
/// quarter a fresh track names and not to the triplets on the chip.
#[test]
fn time_takes_the_grid_it_was_turned_up_on() {
    let mut rig = Rig::new(vec![four()]);
    rig.panel().prefs.grid = GridSnap { exp: -3, triplet: true, swing_pct: 0.0 };
    let panel = rig.panel.take().expect("the window");
    let mut panel = panel;
    let doc = melody::doc(&rig.arr);
    panel.turn(&rig.song(), &doc, Macro::Quantize, 0.5);
    let ask = panel.let_go(&rig.song(), &doc);
    let Some(Ask::Write { macros: Some((_, m)), .. }) = ask else { panic!("{ask:?}") };
    assert_eq!((m.quantize, m.grid), (0.5, GridSnap { exp: -3, triplet: true, swing_pct: 0.0 }));
    let mut doc = doc;
    doc.tracks.insert(TrackId(700).to_string(), m);
    melody::set_doc(&mut rig.arr, &doc);
    panel.prefs.grid = GridSnap::default();
    panel.turn(&rig.song(), &doc, Macro::Quantize, 0.7);
    let Some(Ask::Write { macros: Some((_, m)), .. }) = panel.let_go(&rig.song(), &doc) else { panic!("no write") };
    assert_eq!(m.grid.exp, -3, "the grid changed under notes that were in time");
}

/// **SUGGEST offers two keys and changes nothing until one is pressed.**
///
/// Revert check, performed: with the first offer taken at once, the key was
/// set by the press on SUGGEST.
#[test]
fn suggest_changes_nothing_until_an_offer_is_pressed() {
    let mut rig = Rig::new(vec![four()]);
    let find = |rig: &mut Rig, word: &str| -> Pos2 {
        let id = egui::Id::new(("melody press", word));
        rig.frame(vec![]);
        rig.ctx.read_response(id).unwrap_or_else(|| panic!("no {word}")).rect.center()
    };
    let at = find(&mut rig, "SUGGEST");
    rig.click(at);
    assert_eq!(rig.panel().offers.len(), 2);
    assert_eq!((rig.writes(), rig.macros(700).key), (0, None));
    let key = rig.panel().offers[1];
    let at = find(&mut rig, &key_word(Some(key), false));
    rig.click(at);
    assert_eq!((rig.writes(), rig.macros(700).key), (1, Some(key)));
    assert!(rig.panel().offers.is_empty());
    rig.settled();
}

/// **The menu does what the keys do**, and "back to what was sung" is the way
/// home; a press beside it puts it away and does nothing more.
///
/// Revert check, performed: with the lane under an open menu left live, the
/// lane took the press on the menu's first row and the row did nothing.
#[test]
fn the_menu_on_a_note() {
    let mut rig = Rig::new(vec![four()]);
    let n = rig.note(1, 0).center();
    let open = |rig: &mut Rig, p: Pos2| {
        rig.button_of(p, true, egui::PointerButton::Secondary, false);
        rig.button_of(p, false, egui::PointerButton::Secondary, false);
    };
    let row = |rig: &mut Rig, i: usize| {
        rig.frame(vec![]);
        let at = rig.ctx.read_response(egui::Id::new(("melody menu row", i))).unwrap_or_else(|| panic!("no row {i}, menu {:?}", rig.panel.as_ref().and_then(|p| p.menu))).rect.center();
        rig.click(at);
    };
    open(&mut rig, n);
    row(&mut rig, 0);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.edits(1).expect("an edit").notes[0].shift_c, 100);
    let n = rig.note(1, 0).center();
    open(&mut rig, n);
    row(&mut rig, 6);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.edits(1), None, "back to what was sung left an entry");
    let (n, other) = (rig.note(1, 0).center(), rig.note(1, 3).center());
    open(&mut rig, n);
    rig.click(other);
    assert!(rig.panel().menu.is_none());
    assert_eq!(rig.panel().selected.of(1), [0], "the press that put the menu away was a press on a note too");
}

/// **A press on another track's note brings that track to the front**, over
/// each other and one under another.
///
/// Revert check, performed: with only the picked track hit, the press fell
/// through to the marquee and nothing was picked.
#[test]
fn a_press_on_another_tracks_note_picks_that_track() {
    let low = VoiceSpec::new(RATE).notes(&[(5500.0, 0.5), (5700.0, 0.5)], 0.1);
    let mut rig = Rig::new(vec![four(), Arc::new(sing(&low).1.to_analysis(RATE))]);
    rig.panel().set_axis(TrackId(700), Axis { top: 74.0, keys: 24.0 });
    rig.frame(vec![]);
    let at = rig.note(2, 1).center();
    rig.click(at);
    assert_eq!(rig.panel().track, TrackId(701));
    assert_eq!(rig.panel().selected.of(2), [1]);
    let chip = Layout::new(rig.rect(), 1, true).stack.center();
    rig.click(chip);
    assert!(rig.panel().prefs.stacked);
    rig.frame(vec![]);
    let lanes = Layout::new(rig.rect(), 2, true).lanes;
    let up = rig.panel().axis_of(TrackId(700));
    let view = rig.panel().view;
    let b = rig.panel().scenes[&1].bars[0];
    let r = Stage { at: lanes[0], axis: up, view }.bar(b.to[0], b.to[2], 0.0, b.to_c, b.level);
    assert!(lanes[0].roll.contains(r.center()), "stacked, a lane is not fitted to its own notes");
    rig.click(r.center());
    assert_eq!((rig.panel().track, rig.panel().selected.of(1)), (TrackId(700), vec![0]));
    assert_eq!(rig.writes(), 0);
}

/// **What may not be edited is not**: a newer build's words, on a clip and on
/// the song; a track that is frozen, or whose Melody is off; a clip still
/// being heard. Each says why.
///
/// Revert check, performed: with `newer` asked neither of what is picked nor
/// of what a gesture begins from, three keys wrote over the newer build's
/// words three times.
#[test]
fn what_may_not_be_edited_is_not() {
    let newer = serde_json::json!({ "v": 99, "notes": [] });
    let try_all = |rig: &mut Rig, what: &str| {
        let was = rig.arr.to_json();
        rig.panel().selected.only(1, 0);
        rig.frame(vec![]);
        for key in [Key::ArrowUp, Key::Delete, Key::J] {
            rig.key(key);
        }
        rig.frame(vec![]);
        assert_eq!(rig.writes(), 0, "{what}");
        assert_eq!(rig.arr.to_json(), was, "{what}");
    };
    let mut rig = Rig::new(vec![four()]);
    rig.arr.clips[0].extra.insert(melody::KEY.into(), newer.clone());
    rig.frame(vec![]);
    assert!(rig.panel().scenes[&1].newer);
    try_all(&mut rig, "a clip a newer build edited");
    let mut rig = Rig::new(vec![four()]);
    rig.arr.extra.insert(melody::KEY.into(), serde_json::json!({ "v": 99 }));
    assert!(rig.panel.as_ref().is_some_and(|p| p.refusal(&rig.song()).is_some_and(|w| w.contains("newer"))));
    try_all(&mut rig, "a song a newer build set");
    let mut rig = Rig::new(vec![four()]);
    rig.tracks[0].frozen = true;
    try_all(&mut rig, "a frozen track");
    let mut rig = Rig::new(vec![four()]);
    let half = Analysis { done: false, ..(*four()).clone() };
    rig.heard.insert(1, Heard { analysis: Some(Arc::new(half)), hearing: Hearing::Listening });
    try_all(&mut rig, "a clip half heard");
}

/// **An undo under a gesture ends it.** What was in the hand was of notes the
/// document no longer has.
///
/// Revert check, performed: with the stale draft kept, the release wrote the
/// old rows back over the undo.
#[test]
fn a_document_changed_under_the_hand_ends_the_gesture() {
    let mut rig = Rig::new(vec![four()]);
    let (n, h) = (rig.note(1, 0).center(), rig.stage().row_h());
    rig.button(n, true);
    rig.go(n - Vec2::new(0.0, h * 2.0));
    let mut e = ClipEdits::snapshot_from(&four());
    e.shift(&[2], 500);
    melody::set_edits(&mut rig.arr.clips[0], Some(&e));
    rig.go(n - Vec2::new(0.0, h * 2.0));
    rig.button(n - Vec2::new(0.0, h * 2.0), false);
    rig.frame(vec![]);
    assert_eq!(rig.writes(), 0);
    assert_eq!(rig.edits(1), Some(e));
}

/// **The wheel and the keys that move the view**, and none of them an edit.
///
/// Revert check, performed: with the zoom held about the window's left edge,
/// the playhead slid under the hand.
#[test]
fn the_wheel_zooms_about_the_playhead_and_walks_the_pitches() {
    let mut rig = Rig::new(vec![four()]);
    rig.at_s = 1.0;
    let st = rig.stage();
    let p = st.at.roll.center();
    let wheel = |rig: &mut Rig, x: f32, y: f32, mods: Modifiers| {
        rig.mods = mods;
        rig.go(p);
        rig.frame(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(x, y), modifiers: mods }]);
        rig.mods = Modifiers::NONE;
        rig.stage()
    };
    let x = st.x_of(1.0);
    let now = wheel(&mut rig, 0.0, 60.0, Modifiers::NONE);
    assert!(now.view.len_s < st.view.len_s, "the wheel did not zoom in");
    assert!((now.x_of(1.0) - x).abs() < 0.5, "the playhead moved under the zoom");
    assert_eq!(rig.panel().prefs.across_s, now.view.len_s, "the zoom is not remembered");
    let then = wheel(&mut rig, 0.0, 30.0, Modifiers::COMMAND);
    assert!(then.axis.top > now.axis.top && then.view == now.view, "the chord did not walk the pitches");
    let then = wheel(&mut rig, 0.0, -30.0, Modifiers::SHIFT);
    assert!(then.axis.keys > now.axis.keys, "shift did not show more pitches");
    let then = wheel(&mut rig, -40.0, 0.0, Modifiers::NONE);
    assert!(then.view.start_s > now.view.start_s, "sideways did not move along");
    rig.key(Key::G);
    assert!(!rig.panel().prefs.snap);
    rig.key(Key::Minus);
    assert!(rig.stage().view.len_s > then.view.len_s);
    assert_eq!(rig.writes(), 0);
}

/// **DRIFT is drawn once the drifts have come back**, and the window does not
/// stand still for them: until then the plan is without it.
///
/// Revert check, performed: with the finished drifts thrown away, the plan
/// never got its flattened curve. Without the call to [`QUIETLY`] nobody says
/// the thread may wait.
#[test]
fn the_drifts_come_from_beside_the_window() {
    // Said on the thread that does the work, by its own name. Set
    // before there is a window: its first frame may start the thread.
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let _ = QUIETLY.set(|| {
        let name = std::thread::current().name().unwrap_or_default().to_owned();
        SAID.lock().expect("the list").push(name);
    });
    let spec = VoiceSpec::new(RATE).note(SynthNote::new(6000.0, 1.5).drift(60.0).vibrato(Vibrato::new(5.5, 40.0)));
    let mut rig = Rig::new(vec![Arc::new(sing(&spec).1.to_analysis(RATE))]);
    let mut doc = melody::doc(&rig.arr);
    doc.tracks.insert(TrackId(700).to_string(), TrackMacros { correct: 1.0, ..TrackMacros::default() });
    melody::set_doc(&mut rig.arr, &doc);
    rig.warm();
    let said = SAID.lock().expect("the list").clone();
    assert!(!said.is_empty() && said.iter().all(|n| n == "melody drifts"), "who said it may wait: {said:?}");
    assert!(!rig.panel().scenes[&1].plan.pitch.is_empty(), "the drift is not flattened");
    let clip = &rig.arr.clips[0];
    let a = rig.heard[&1].analysis.clone().expect("notes");
    let want = melody::plan(&mut Drifts::default(), clip, &a, Some(&doc.tracks[&TrackId(700).to_string()]), &rig.tempo, &rig.meter);
    assert_eq!(rig.panel.as_ref().expect("the window").scenes[&1].plan, want, "the window draws another plan than the host renders");
}

/// **The notes are in the tree a screen reader walks**, and landing on one
/// picks it, so the arrows move the note and not the focus.
///
/// Revert check, performed: with the focus not lent its arrows, the arrow up
/// did nothing to the note.
#[test]
fn a_note_can_be_walked_to_and_moved() {
    let mut rig = Rig::new(vec![four()]);
    rig.reader = true;
    rig.frame(vec![]);
    let nodes = {
        let st = rig.stage();
        rig.panel.as_ref().expect("the window").note_nodes(&st, &rig.song())
    };
    assert_eq!(nodes.len(), 4);
    let says = nodes[0].2.value.clone().unwrap_or_default();
    assert_eq!(says, "C 4, 20 cents sharp, bar 1 beat 1");
    rig.ctx.memory_mut(|m| m.request_focus(note_id(1, 1)));
    rig.frame(vec![]);
    rig.frame(vec![]);
    assert_eq!(rig.panel().selected.of(1), [1]);
    rig.key(Key::ArrowUp);
    rig.frame(vec![]);
    assert_eq!(rig.writes(), 1);
    assert_eq!(rig.edits(1).expect("an edit").notes[1].shift_c, 100);
}

/// **The arrows are the dial's while the keyboard is on one**, and no note's:
/// they turn it by its own step, for the notes that are picked.
///
/// Revert check, performed: with the arrows taken out of the frame whatever
/// has the focus, the note went up a semitone and the dial stood.
#[test]
fn the_arrows_stay_with_a_dial_that_has_the_focus() {
    let mut rig = Rig::new(vec![four()]);
    let n = rig.note(1, 1).center();
    rig.click(n);
    rig.ctx.memory_mut(|m| m.request_focus(egui::Id::new(("melody dial", 0_usize))));
    rig.frame(vec![]);
    rig.key(Key::ArrowUp);
    rig.frame(vec![]);
    assert_eq!(rig.writes(), 1);
    let r = &rig.edits(1).expect("an edit").notes[1];
    assert_eq!(r.shift_c, 0, "the arrow moved the note under a dial that had the focus");
    assert!(r.ovr.and_then(|o| o.center).is_some_and(|c| c > 0.0), "the arrow did not turn the dial: {r:?}");
}

/// **TIME turned up and home again is nothing**: the grid it took on the way
/// up is given back, so there is no moment and the song is not unsaved.
///
/// Revert check, performed: with the grid left as it was taken, the turn was a
/// write of the window's sixteenths over the track's quarters.
#[test]
fn a_time_dial_that_comes_home_changes_nothing() {
    let mut rig = Rig::new(vec![four()]);
    let dial = rig.ctx.read_response(egui::Id::new(("melody dial", 2_usize))).expect("TIME").rect.center();
    let turn = |rig: &mut Rig, to: &[f32]| {
        rig.button(dial, true);
        to.iter().for_each(|y| rig.go(dial - Vec2::new(0.0, *y)));
        rig.button(dial - Vec2::new(0.0, *to.last().expect("a place")), false);
        rig.frame(vec![]);
        rig.clock += 1.0;
    };
    turn(&mut rig, &[10.0, 30.0]);
    assert_eq!((rig.writes(), rig.macros(700).grid), (1, PREFS.grid), "fixture: TIME is not on the window's grid");
    let mut rig = Rig::new(vec![four()]);
    turn(&mut rig, &[10.0, 30.0, 5.0, -20.0, -40.0]);
    assert_eq!((rig.writes(), rig.macros(700)), (0, TrackMacros::default()), "it came home and is a moment");
    // The same with a note picked, whose own TIME takes the track's grid too.
    let n = rig.note(1, 1).center();
    rig.click(n);
    turn(&mut rig, &[10.0, 30.0, 5.0, -20.0, -40.0]);
    assert_eq!((rig.writes(), rig.macros(700)), (0, TrackMacros::default()), "a note's came home and is a moment");
}

/// **Notes with a TIME of their own keep the track's grid, seen or not**: the
/// clip they are in may never have been in view.
///
/// Revert check, performed: with only the scenes asked, the track's quarters
/// gave way to the window's sixteenths under notes four hundred seconds on.
#[test]
fn time_leaves_the_grid_of_notes_out_of_view() {
    let a = four();
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let mut e = ClipEdits::snapshot_from(&a);
    e.set_override(&[0, 1], Macro::Quantize, Some(1.0));
    let mut far = clip_of(9, 0, 400.0, &a);
    melody::set_edits(&mut far, Some(&e));
    rig.arr.clips.push(far);
    rig.heard.insert(9, Heard { analysis: Some(a), hearing: Hearing::Ready });
    rig.frame(vec![]);
    assert!(!rig.panel().scenes.contains_key(&9), "fixture: the far clip has been in view");
    let mut panel = rig.panel.take().expect("the window");
    let doc = melody::doc(&rig.arr);
    panel.turn(&rig.song(), &doc, Macro::Quantize, 0.5);
    let Some(Ask::Write { macros: Some((_, m)), .. }) = panel.let_go(&rig.song(), &doc) else { panic!("no write") };
    assert_eq!((m.quantize, m.grid), (0.5, TrackMacros::default().grid), "the notes out of view were sent to other lines");
}

/// **The view stands where a hand put it, playing or not**: somebody looks
/// ahead, or goes back over a phrase, while the song goes on.
///
/// Revert check, performed: with the page turned after a playhead that had
/// been in view, the second pan never got past it.
#[test]
fn the_view_stands_while_the_song_plays() {
    let mut rig = Rig::new(vec![an_hour()]);
    let p = rig.stage().at.roll.center();
    rig.go(p);
    let mut last = rig.stage().view.start_s;
    for i in 0..12 {
        rig.at_s = 0.5 + f64::from(i) / 60.0;
        rig.frame(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(-150.0, 0.0), modifiers: Modifiers::NONE }]);
        let now = rig.stage().view.start_s;
        assert!(now > last + 0.5, "pan {i} went from {last} to {now}");
        last = now;
    }
    rig.at_s = 2.0;
    rig.frame(vec![]);
    assert_eq!(rig.stage().view.start_s, last, "the playhead took the view back");
}

/// **A group keeps its own tuning without a key too**: each note goes by as
/// many semitones as the one in the hand, which alone lands on one.
///
/// Revert check, performed: with the steps of a track without a key left out,
/// the others went by the held note's cents, and the A sung true was at 7080.
#[test]
fn a_group_keeps_its_tuning_without_a_key() {
    let sung = [6020.0, 6370.0, 6710.0, 6900.0];
    for (key, want) in [(None, [6200.0, 6570.0, 6910.0, 7100.0]), (Some(C_MAJOR), [6200.0, 6470.0, 6910.0, 7100.0])] {
        let mut rig = Rig::new(vec![four()]);
        let mut doc = melody::doc(&rig.arr);
        doc.tracks.insert(TrackId(700).to_string(), TrackMacros { key, ..TrackMacros::default() });
        melody::set_doc(&mut rig.arr, &doc);
        rig.frame(vec![]);
        rig.mods = Modifiers::COMMAND;
        rig.key(Key::A);
        rig.mods = Modifiers::NONE;
        let (n, h) = (rig.note(1, 0).center(), rig.stage().row_h());
        rig.drag(n, n - Vec2::new(0.0, h * 2.0));
        assert_eq!(rig.writes(), 1);
        let now = centres(&rig.edits(1).expect("an edit"));
        assert!(now.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1.0), "{sung:?} went to {now:?} and not {want:?} in {key:?}");
    }
}

/// **What a clip does not play is none of its notes**: a trim's leavings are
/// not what the height is fitted to, not offered to a screen reader, not
/// picked with the rest and not heard in the key; the two halves of a split
/// have each their own; and a loop's later pass offers the notes it draws.
///
/// Revert check, performed, each on its own: with every note of the file taken
/// for the clip's, the played ones stood in 116 points of the 421, a clip cut
/// in two offered eight notes, five were picked with the low one among them,
/// and the key was the trimmed phrase's. With the first pass alone offered,
/// the third had none.
#[test]
fn what_a_trim_leaves_out_is_none_of_its_notes() {
    let says = |rig: &mut Rig| -> Vec<String> {
        let st = rig.stage();
        let nodes = rig.panel.as_ref().expect("the window").note_nodes(&st, &rig.song());
        nodes.iter().map(|n| n.2.value.clone().unwrap_or_default()).collect()
    };
    let all = |rig: &mut Rig| {
        rig.mods = Modifiers::COMMAND;
        rig.key(Key::A);
        rig.mods = Modifiers::NONE;
        rig.panel().selected.len()
    };
    let again = |rig: &mut Rig| {
        rig.panel = Some(Panel::open(TrackId(700), PREFS, &rig.song()));
        rig.frame(vec![]);
    };
    // A low note at the front of the take, and the clip begins after it.
    let spec = VoiceSpec::new(RATE).notes(&[(4000.0, 0.6), (6020.0, 0.5), (6370.0, 0.5), (6710.0, 0.5), (6900.0, 0.5)], 0.1);
    let a = Arc::new(sing(&spec).1.to_analysis(RATE));
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let cut = a.notes[1].start as f64 / f64::from(RATE) - 0.05;
    let c = &mut rig.arr.clips[0];
    (c.start_s, c.offset_s, c.len_s) = (4.0, cut, c.len_s - cut);
    again(&mut rig);
    let (top, foot) = (rig.note(1, 4).center().y, rig.note(1, 1).center().y);
    let high = rig.stage().at.roll.height();
    assert!(foot - top > high * 0.6, "the played notes stand in {} of {high}", foot - top);
    assert_eq!(says(&mut rig).len(), 4, "a note that is not played is offered: {:?}", says(&mut rig));
    assert_eq!((all(&mut rig), rig.panel().selected.has(1, 0)), (4, false), "a note that is not played is picked");

    // Cut in two, on the edge of a note: two and two.
    let a = four();
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let at = a.notes[2].start as f64 / f64::from(RATE);
    let back = ArrClip { id: 9, start_s: at, offset_s: at, len_s: rig.arr.clips[0].len_s - at, ..rig.arr.clips[0].clone() };
    rig.arr.clips[0].len_s = at;
    rig.arr.clips.push(back);
    rig.heard.insert(9, Heard { analysis: Some(Arc::clone(&a)), hearing: Hearing::Ready });
    again(&mut rig);
    // It opens on the first half, and is fitted to that.
    rig.panel().view = View { start_s: 0.0, len_s: 4.0 };
    rig.panel().unfitted = true;
    rig.frame(vec![]);
    assert_eq!(says(&mut rig).len(), 4, "{:?}", says(&mut rig));
    assert_eq!(all(&mut rig), 4);
    assert_eq!((rig.panel().selected.of(1), rig.panel().selected.of(9)), (vec![0, 1], vec![2, 3]));

    // The third time round.
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let whole = rig.arr.clips[0].len_s;
    (rig.arr.clips[0].loop_s, rig.arr.clips[0].len_s) = (whole, whole * 4.0);
    rig.panel().view = View { start_s: whole * 2.0, len_s: whole * 0.99 };
    rig.frame(vec![]);
    let third = says(&mut rig);
    assert_eq!(third.len(), 4, "drawn and not offered: {third:?}");
    let (bar, beat) = rig.meter.bar_beat_at_quarter(rig.tempo.beat_at_seconds(whole * 2.0 + a.notes[0].vowel as f64 / f64::from(RATE)));
    assert!(third[0].ends_with(&format!("bar {} beat {:.0}", bar + 1, beat.floor() + 1.0)), "{third:?}");
    rig.panel().view = View { start_s: 0.0, len_s: whole * 4.0 };
    rig.frame(vec![]);
    assert_eq!(says(&mut rig).len(), 4, "a note is offered once a pass");
    assert_eq!(all(&mut rig), 4);

    // A phrase in C, and one in F sharp that has been trimmed away.
    let c = [6000.0, 6200.0, 6400.0, 6500.0, 6700.0, 6900.0, 7100.0, 7200.0].map(|c| (c, 0.3));
    let both: Vec<_> = c.iter().copied().chain(c.iter().flat_map(|n| [(n.0 + 600.0, 0.9); 2])).collect();
    let a = Arc::new(sing(&VoiceSpec::new(RATE).notes(&both, 0.05)).1.to_analysis(RATE));
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let of = |rig: &Rig| rig.panel.as_ref().expect("the window").suggest(&rig.song())[0].tonic;
    assert_eq!(of(&rig), 6, "fixture: the whole take is not in F sharp");
    rig.arr.clips[0].len_s = a.notes[7].end as f64 / f64::from(RATE);
    assert_eq!(of(&rig), 0, "the key is of notes nobody hears");
}

/// **Two keys in one frame are two gestures, the second on the first's
/// notes**: a frame that stalled hands over both at once.
///
/// Revert check, performed: with the second started from the document as the
/// first had found it, the join was lost.
#[test]
fn two_keys_in_one_frame_both_count() {
    let down = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let pick = |rig: &mut Rig| {
        let n = rig.note(1, 1).center();
        rig.click(n);
    };
    let mut rig = Rig::new(vec![four()]);
    pick(&mut rig);
    rig.frame(vec![down(Key::J), down(Key::Delete)]);
    assert_eq!(rig.writes(), 2);
    let e = rig.edits(1).expect("an edit");
    assert_eq!((e.notes.len(), e.notes[1].flags & NOT_A_NOTE != 0), (3, true), "the join was lost");
    let mut rig = Rig::new(vec![four()]);
    pick(&mut rig);
    rig.frame(vec![down(Key::Delete), down(Key::Delete)]);
    rig.frame(vec![]);
    assert_eq!(rig.edits(1), None, "marked and brought back, it is still marked");
    assert!(!rig.panel().scenes[&1].bars[1].ghost, "the window draws a mark the document has not got");
    rig.settled();
}

/// **The lanes stand still under a press**: with more tracks than there is
/// room for, picking one that is in sight moves none of them, so a marquee
/// ends in the lane it began in.
///
/// Revert check, performed: with the lanes gathered round the picked track,
/// the press on the first lane in sight moved them all down by one.
#[test]
fn the_lanes_stand_still_under_a_press() {
    let mut rig = Rig::new(vec![four(), four(), four()]);
    rig.size = WINDOW_MIN;
    rig.panel().prefs.stacked = true;
    rig.panel().go_to_for_test(TrackId(702));
    rig.frame(vec![]);
    rig.frame(vec![]);
    let sight = |rig: &Rig| rig.panel.as_ref().expect("the window").sight(&rig.song(), rig.rect());
    let was = sight(&rig);
    assert_eq!(was.lanes, 1..3, "fixture: every track has a lane, or the third has none");
    let roll = was.l.lanes[0].roll;
    let foot = roll.left_bottom() + Vec2::new(4.0, -4.0);
    rig.button(foot, true);
    rig.go(foot + Vec2::new(roll.width() * 0.5, 0.0));
    rig.go(foot + Vec2::new(roll.width() - 8.0, 3.0));
    assert_eq!((rig.panel().track, sight(&rig).lanes), (TrackId(701), 1..3), "the lanes moved under the hand");
    let picked = rig.panel().selected.len();
    rig.button(foot + Vec2::new(roll.width() - 8.0, 3.0), false);
    assert_eq!(picked, 0, "a sweep along the foot of a lane picked notes it never touched");
    // One that has no lane gets one, and the rest move no further than that.
    rig.panel().go_to_for_test(TrackId(700));
    rig.frame(vec![]);
    assert_eq!(sight(&rig).lanes, 0..2);
}

/// **A drag begins where a click ends**, so that no release is both; and a
/// semitone is still in reach where a row is lower than that is far.
///
/// Revert check, performed: with a drag home again within all of that, the
/// note on rows of 5 points went nowhere.
#[test]
fn a_drag_begins_where_a_click_ends() {
    assert_eq!(DEAD, egui::Options::default().input_options.max_click_dist);
    let mut rig = Rig::new(vec![four()]);
    let high = rig.stage().at.roll.height();
    rig.panel().axis.keys = high / 5.0;
    rig.frame(vec![]);
    let n = rig.note(1, 1).center();
    assert!((rig.stage().row_h() - 5.0).abs() < 0.1, "fixture: a row is {}", rig.stage().row_h());
    rig.button(n, true);
    rig.go(n - Vec2::new(0.0, 12.0));
    rig.go(n - Vec2::new(0.0, 5.0));
    rig.button(n - Vec2::new(0.0, 5.0), false);
    assert_eq!(rig.edits(1).map(|e| e.notes[1].shift_c), Some(130), "a semitone is out of reach");
}

/// **A quick hand takes the note it pressed**, though it had left it before
/// the frame that saw the press was drawn.
///
/// Revert check, performed: with the press looked for where the pointer had
/// got to, the note stood.
#[test]
fn a_quick_hand_takes_what_it_pressed() {
    let mut rig = Rig::new(vec![four()]);
    let (n, h) = (rig.note(1, 1).center(), rig.stage().row_h());
    let to = n - Vec2::new(0.0, h * 2.0);
    let down = egui::Event::PointerButton { pos: n, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE };
    rig.go(n);
    rig.frame(vec![down, egui::Event::PointerMoved(to)]);
    rig.go(to);
    rig.button(to, false);
    assert_eq!(rig.edits(1).map(|e| e.notes[1].shift_c), Some(230));
}

// ── how it looks ───────────────────────────────────────────────────────────

/// **No curve runs through a note's name**: over a note with a wide vibrato
/// the name stands clear of the wave, on whichever side is nearer.
///
/// Revert check, performed: with the name put on the bar's own top, the curve
/// crossed it.
#[test]
fn a_name_is_clear_of_the_curves() {
    let spec = VoiceSpec::new(RATE)
        .note(SynthNote::new(6010.0, 1.5).vibrato(Vibrato::new(5.4, 60.0)).level(-20.0))
        .rest(0.2)
        .note(SynthNote::new(6440.0, 1.5).vibrato(Vibrato::new(5.4, 90.0)).drift(40.0).level(-20.0));
    let mut rig = Rig::new(vec![Arc::new(sing(&spec).1.to_analysis(RATE))]);
    rig.warm();
    rig.frame(vec![]);
    let roll = rig.stage().at.roll;
    let (mut names, mut curve) = (Vec::new(), Vec::new());
    for s in rig.painted.iter().filter(|s| s.clip_rect.top() >= roll.top() - 2.0) {
        match &s.shape {
            egui::Shape::Text(t) if roll.contains(t.pos) => names.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
            egui::Shape::Path(line) if line.points.len() > 8 => curve.extend(line.points.iter().copied()),
            _ => {}
        }
    }
    assert_eq!((names.len(), curve.len() > 100), (2, true), "fixture: {names:?}, {} points of curve", curve.len());
    for (word, r) in names {
        assert!(!curve.iter().any(|p| r.contains(*p)), "the curve runs through {word}");
    }
}

/// **A white key is light and a black one dark on every theme**, in the key
/// and out of it. The keys were drawn in the ink, which a pale theme has dark.
///
/// Revert check, performed: with the ink for every theme, the white keys of
/// the first pale one were darker than its black ones.
#[test]
fn the_pitch_column_is_a_keyboard_on_every_theme() {
    let light = |c: Color32| contrast_ratio(c, Color32::BLACK);
    let mut pale = 0;
    for theme in crate::theme::factory() {
        let mut set = crate::settings::Settings::default();
        theme.apply(&mut set);
        for dark in [false, true] {
            let mut rig = Rig::new(vec![four()]);
            rig.dress = Dress { fx_strip: set.fx_strip_color.to_color32(), meter_bg: set.meter_bg_color.to_color32(), lcd: set.scope_draw_color.to_color32(), dark };
            rig.frame(vec![]);
            pale += usize::from(!wants_light_ink(rig.dress.face()));
            let st = rig.stage();
            let plate = |rig: &Rig, c: f64| {
                let at = Pos2::new(st.at.keys.left() + 3.0, st.y_of(c));
                let on = |s: &&egui::epaint::ClippedShape| matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(at) && r.rect.width() < KEYS_W + 1.0);
                match rig.painted.iter().rfind(on).map(|s| &s.shape) {
                    Some(egui::Shape::Rect(r)) => r.fill,
                    _ => panic!("no key at {c}"),
                }
            };
            for (white, black) in [(6400.0, 6300.0), (6700.0, 6600.0)] {
                let (w, b) = (light(plate(&rig, white)), light(plate(&rig, black)));
                assert!(w > b * 1.5, "{} dark {dark}: a white key at {w:.1} and a black one at {b:.1}", theme.name);
            }
        }
    }
    assert!(pale > 0, "fixture: no theme here is pale");
}

/// **Tracks over each other open with the notes of both in sight**, for as
/// long as the picked track's own keep most of the height; one far away does
/// not make them small.
///
/// Revert check, performed: fitted to the picked track alone, the harmony's
/// top note was above the lane.
#[test]
fn an_overlay_opens_with_both_tracks_in_sight() {
    let over = VoiceSpec::new(RATE).notes(&[(6400.0, 0.5), (6900.0, 0.5), (7200.0, 0.5)], 0.1);
    let far = VoiceSpec::new(RATE).notes(&[(3600.0, 0.5), (4000.0, 0.5)], 0.1);
    let of = |v: &VoiceSpec| Arc::new(sing(v).1.to_analysis(RATE));
    let mut rig = Rig::new(vec![four(), of(&over), of(&far)]);
    let roll = rig.stage().at.roll;
    for (clip, notes) in [(1, 4), (2, 3)] {
        for i in 0..notes {
            let r = rig.note(clip, i);
            assert!(roll.y_range().contains(r.top()) && roll.y_range().contains(r.bottom()), "note {i} of clip {clip} is at {r:?} in {roll:?}");
        }
    }
    let mine = rig.note(1, 0).center().y - rig.note(1, 3).center().y;
    assert!(mine > roll.height() * 0.4, "the picked track's notes stand in {mine} of {}", roll.height());
    assert!(rig.note(3, 0).top() > roll.bottom(), "a track two octaves down was fitted in");
}

// ── an hour of it ──────────────────────────────────────────────────────────

/// An hour of singing, two notes a second.
fn an_hour() -> Arc<Analysis> {
    sung_for(3_600.0)
}

/// The same two notes a second, for as long as is asked.
fn sung_for(seconds: f64) -> Arc<Analysis> {
    let one = VoiceSpec::new(RATE).notes(&[(6000.0, 0.35), (6400.0, 0.4), (6700.0, 0.3), (6900.0, 0.45)], 0.125);
    let a = sing(&one).1.to_analysis(RATE);
    let times = (seconds * f64::from(RATE) / a.frames as f64).ceil() as usize;
    let hops = a.hops();
    // Whole hops a turn, so the notes stay on their curves.
    let turn = (hops as f64 * a.hop_frames()).round() as u64;
    let again = |v: &[f32]| (0..times).flat_map(|_| v[..hops].iter().copied()).collect::<Vec<f32>>();
    let notes: Vec<_> = (0..times as u64)
        .flat_map(|k| {
            a.notes.iter().map(move |n| {
                let mut n = *n;
                (n.start, n.vowel, n.end) = (n.start + k * turn, n.vowel + k * turn, n.end + k * turn);
                n
            })
        })
        .collect();
    Arc::new(Analysis {
        frames: turn * times as u64,
        f0_cents: again(&a.f0_cents).into(),
        voiced: (0..times).flat_map(|_| a.voiced[..hops].to_vec()).collect::<Vec<u8>>().into(),
        energy_db: (0..times).flat_map(|_| a.energy_db[..hops].to_vec()).collect::<Vec<i8>>().into(),
        notes: notes.into(),
        analysed_to_s: turn as f64 * times as f64 / f64::from(RATE),
        ..a
    })
}

/// **An hour of notes is painted as what is in view.** The notes looked at are
/// the view's own at any place in the hour, and the shapes painted are the
/// ones the same view of a minute has.
///
/// The painting is what this holds, and not the whole of a frame. Two things
/// go by the clip's length: a clip that has edits is compared with the
/// document once a frame, and a drag plans the whole clip at each move of the
/// hand (`a_hand_held_still_plans_nothing`). `an_hour_scrolls_at_the_displays_rate`
/// times both.
///
/// Revert check, performed: with `bars_in` answering every bar, 5,760 notes
/// were looked at a frame.
#[test]
fn an_hour_of_notes_is_painted_as_what_is_in_view() {
    let shapes = |rig: &mut Rig, at: f64| {
        rig.panel().view = View { start_s: at, len_s: 12.0 };
        rig.frame(vec![]);
        rig.painted.len()
    };
    let minute = shapes(&mut Rig::new(vec![sung_for(60.0)]), 24.0);
    let mut rig = Rig::new(vec![an_hour()]);
    let notes = rig.panel().scenes[&1].bars.len();
    assert!(notes > 5_000, "fixture: {notes} notes are not an hour of them");
    for at in [0.0, 1_700.0, 3_400.0] {
        let painted = shapes(&mut rig, at);
        let looked = rig.panel().looked;
        assert!((10..60).contains(&looked), "at {at} s it looked at {looked} notes");
        assert!(painted <= minute + minute / 5, "at {at} s it painted {painted} shapes, and {minute} for a minute of it");
    }
}

/// **A hand held still in a drag asks for no new plan**: working one out is of
/// the whole clip, and a drag is held still for most of its life.
///
/// Revert check, performed: with the draft taken up again on every frame, the
/// marked bars were built anew under a hand that had not moved.
#[test]
fn a_hand_held_still_plans_nothing() {
    let mut rig = Rig::new(vec![four()]);
    let (n, h) = (rig.note(1, 1).center(), rig.stage().row_h());
    rig.button(n, true);
    rig.go(n - Vec2::new(0.0, h * 2.0));
    rig.frame(vec![]);
    rig.panel().scenes.get_mut(&1).expect("the clip").bars[0].level = -1.0;
    rig.frame(vec![]);
    rig.go(n - Vec2::new(0.0, h * 2.0));
    assert_eq!(rig.panel().scenes[&1].bars[0].level, -1.0, "it was worked out again under a hand that stood still");
    rig.go(n - Vec2::new(0.0, h * 3.0));
    assert_ne!(rig.panel().scenes[&1].bars[0].level, -1.0, "the hand moved and the plan did not");
    rig.button(n - Vec2::new(0.0, h * 3.0), false);
    assert_eq!(rig.writes(), 1);
}

/// **Far out, where a note is a point wide or less, everything is still
/// drawn.** The start of a vowel was held between a note's two ends with a
/// `clamp`, and at ten minutes across the ends cross by a rounding.
///
/// Revert check, performed: with the `clamp` back, "min > max" ends the frame.
#[test]
fn a_note_a_point_wide_is_drawn() {
    let mut rig = Rig::new(vec![an_hour()]);
    for i in 0..40 {
        rig.panel().view = View { start_s: 100.0 + f64::from(i) * 12.0, len_s: 600.0 };
        rig.frame(vec![]);
    }
    assert!(rig.panel().looked > 500, "fixture: only {} notes in view", rig.panel().looked);
}

/// How long a frame of the hour takes while it scrolls, for a person to read.
#[test]
#[ignore = "a timing, for a person to read"]
fn an_hour_scrolls_at_the_displays_rate() {
    let a = an_hour();
    let mut e = ClipEdits::snapshot_from(&a);
    let all: Vec<usize> = (0..e.notes.len()).collect();
    e.shift(&all, 100);
    let mut rig = Rig::new(vec![a]);
    melody::set_edits(&mut rig.arr.clips[0], Some(&e));
    for across in [12.0, 60.0, 600.0] {
        rig.panel().view = View { start_s: 100.0, len_s: across };
        rig.frame(vec![]);
        rig.frame(vec![]);
        let from = std::time::Instant::now();
        for i in 0..100 {
            rig.panel().view.start_s = 100.0 + f64::from(i) * across * 0.02;
            rig.frame(vec![]);
        }
        println!("{across} s across: {:.2} ms a frame", from.elapsed().as_secs_f64() * 10.0);
    }
    rig.panel().view = View { start_s: 100.0, len_s: 12.0 };
    rig.frame(vec![]);
    let time = |rig: &mut Rig, what: &str, f: &dyn Fn(&mut Rig, usize)| {
        let from = std::time::Instant::now();
        for i in 0..100 {
            f(rig, i);
        }
        println!("{what}: {:.2} ms a frame", from.elapsed().as_secs_f64() * 10.0);
    };
    time(&mut rig, "at rest", &|rig, _| rig.frame(vec![]));
    let i = rig.panel().scenes[&1].bars.iter().position(|b| b.to[0] > 104.0).expect("a note in view");
    let (n, mid) = (rig.note(1, i).center(), rig.stage().at.roll.center().y);
    // Towards the middle, or the lane scrolls under a hand past its edge.
    let way = if n.y > mid { -1.0 } else { 1.0 };
    rig.button(n, true);
    time(&mut rig, "a note dragged", &|rig, i| rig.go(n + Vec2::new(0.0, way * (30.0 + (i % 40) as f32))));
    time(&mut rig, "and held still", &|rig, _| rig.frame(vec![]));
}

// ── pictures ───────────────────────────────────────────────────────────────

/// A line sung by somebody: a scoop, a wander, some vibrato, four bars of it.
fn a_line(up: f32, seed: u64) -> (Vec<f32>, Arc<Analysis>) {
    let v = |c: f64| Vibrato::new(5.4, c);
    let mut spec = VoiceSpec::new(RATE)
        .rest(0.22)
        .note(SynthNote::new(6018.0 + up, 0.42).scoop(90.0).level(-8.0))
        .rest(0.07)
        .note(SynthNote::new(6225.0 + up, 0.38).onset(Onset::Sibilant(0.09)).level(-5.0))
        .note(SynthNote::new(6377.0 + up, 0.95).onset(Onset::Legato(0.06)).drift(35.0).vibrato(v(45.0)).level(-3.0))
        .rest(0.3)
        .note(SynthNote::new(6722.0 + up, 0.5).onset(Onset::Plosive).overshoot(60.0).level(0.0))
        .note(SynthNote::new(6488.0 + up, 0.45).onset(Onset::Legato(0.05)).level(-4.0))
        .rest(0.12)
        .note(SynthNote::new(6196.0 + up, 1.3).scoop(120.0).drift(-40.0).vibrato(v(55.0)).level(-3.0))
        .rest(0.4)
        .note(SynthNote::new(6012.0 + up, 0.4).onset(Onset::Sibilant(0.09)).level(-13.0))
        .rest(0.05)
        .note(SynthNote::new(5890.0 + up, 1.1).drift(25.0).vibrato(v(30.0)).level(-7.0))
        .rest(0.5);
    spec.seed = seed;
    let (mono, truth) = sing(&spec);
    (to_interleaved_stereo(&mono), Arc::new(truth.to_analysis(RATE)))
}

/// The pictures, into the folder `TANGENT_SHOT` names.
#[test]
#[ignore = "writes a picture for a person to look at"]
fn shots() {
    let Some(dir) = std::env::var_os("TANGENT_SHOT").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).expect("the folder");
    let dress = |theme: &str, dark: bool| {
        let mut set = crate::settings::Settings::default();
        crate::theme::factory().iter().find(|t| t.name == theme).unwrap_or_else(|| panic!("no theme {theme}")).apply(&mut set);
        Dress { fx_strip: set.fx_strip_color.to_color32(), meter_bg: set.meter_bg_color.to_color32(), lcd: set.scope_draw_color.to_color32(), dark }
    };
    let names: Vec<String> = crate::theme::factory().iter().map(|t| t.name.clone()).collect();
    let rig_of = |voices: usize| {
        let sung: Vec<_> = (0..voices).map(|i| a_line([0.0, 412.0, -790.0][i], 7 + i as u64)).collect();
        let mut rig = Rig::new(sung.iter().map(|s| Arc::clone(&s.1)).collect());
        for (i, (pcm, a)) in sung.iter().enumerate() {
            let peaks = Some(Arc::new(crate::peaks::Peaks::build(pcm, 2, RATE)));
            let span = a.frames as f64 / f64::from(RATE);
            rig.infos.insert(i as u64 + 1, ClipInfo { id: i as u64 + 1, file_s: span, wave_span_s: span, peaks, ..ClipInfo::default() });
        }
        let mut doc = melody::doc(&rig.arr);
        let m = TrackMacros { center: 0.85, correct: 0.6, key: Some(C_MAJOR), ..TrackMacros::default() };
        doc.tracks.insert(TrackId(700).to_string(), m);
        melody::set_doc(&mut rig.arr, &doc);
        let mut e = ClipEdits::snapshot_from(&sung[0].1);
        e.shift(&[4], 100);
        e.mark_not_note(&[6], true);
        let map = plain(&sung[0].1);
        move_by(&mut e, &[3], Some(3), 0.09, Heeds { map: &map, rate: RATE });
        melody::set_edits(&mut rig.arr.clips[0], Some(&e));
        rig.at_s = 1.9;
        rig.warm();
        rig.panel().unfitted = true;
        rig.frame(vec![]);
        rig
    };
    let shoot = |rig: &mut Rig, name: &str| {
        let mut panel = rig.panel.take().expect("the window");
        let surface = rig.dress.style().s;
        let window = rig.size + Vec2::new(0.0, crate::shell::CHROME_BAR_H);
        let (rect, ctx) = (rig.rect(), face::fit::a_ctx(crate::fonts::FontChoice::Courier));
        let frame = Frame { live: true, keys: false, paired: false, reader: false, window: true };
        let (hand, grab, draft) = (panel.hand, panel.grab.clone(), panel.draft.clone());
        let (w, h, px) = face::fit::shoot(&ctx, window, "melody", &surface, &mut |ui| {
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            ui.set_clip_rect(rect);
            // The picture's context has no pointer, so what is in the hand is
            // put back for each of its passes.
            (panel.hand, panel.grab, panel.draft) = (hand, grab.clone(), draft.clone());
            let song = rig.song();
            let doc = melody::doc(song.arrangement);
            panel.refresh(ui.ctx(), &song, &doc);
            if panel.grab.is_some() {
                let sight = panel.sight(&song, rect);
                let p = ui.painter().clone();
                panel.paint(&p, &sight, &song, &doc);
                panel.strip(&mut ui, &p, &sight.l, &song, frame, &mut Vec::new());
                panel.foot(&mut ui, &p, &sight.l, &song, &doc, &mut Vec::new());
            } else {
                panel.show(&mut ui, rect, &song, frame);
            }
        });
        face::fit::write_png(&dir.join(format!("{name}.png")), &px, w, h);
        rig.panel = Some(panel);
    };

    let mut one = rig_of(1);
    shoot(&mut one, "01-one-track");
    let n = one.note(1, 2).center();
    one.click(n);
    shoot(&mut one, "02-one-picked");
    let h = one.stage().row_h();
    one.button(n, true);
    one.go(n - Vec2::new(-6.0, h * 1.3));
    one.go(n - Vec2::new(-6.0, h * 2.1));
    shoot(&mut one, "03-a-drag-in-progress");
    one.button(n, false);
    one.panel().offers = vec![C_MAJOR, KeyScale { tonic: 9, mode: Mode::NaturalMinor }];
    one.panel().menu = Some(Menu { of: MenuOf::Note, at: n, new: true });
    shoot(&mut one, "04-menu-and-offers");
    one.panel().menu = None;
    one.panel().offers.clear();
    for (i, name) in names.iter().enumerate().take(8) {
        one.dress = dress(name, i % 2 == 0);
        shoot(&mut one, &format!("1{i}-theme-{}", name.to_lowercase().replace(' ', "-")));
        one.dress.dark = !one.dress.dark;
        shoot(&mut one, &format!("1{i}-theme-{}-other", name.to_lowercase().replace(' ', "-")));
    }
    one.dress = dress(&names[0], true);
    one.size = WINDOW_MIN;
    shoot(&mut one, "20-smallest");
    one.size = Vec2::new(640.0, 1000.0);
    one.panel().unfitted = true;
    shoot(&mut one, "21-tall");
    one.size = Vec2::new(1500.0, 420.0);
    one.panel().unfitted = true;
    shoot(&mut one, "22-wide");
    one.size = Vec2::new(980.0, 560.0);
    one.panel().view = View { start_s: 0.0, len_s: 90.0 };
    shoot(&mut one, "23-zoomed-out");

    let mut two = rig_of(2);
    two.dress = dress(&names[0], true);
    two.panel().unfitted = true;
    shoot(&mut two, "30-two-overlaid");
    two.panel().prefs.stacked = true;
    two.panel().unfitted = true;
    two.frame(vec![]);
    shoot(&mut two, "31-two-stacked");
    two.dress = names.iter().map(|n| dress(n, false)).find(|d| !wants_light_ink(d.face())).expect("a pale theme");
    shoot(&mut two, "32-two-stacked-light");
    two.panel().prefs.stacked = false;
    two.panel().unfitted = true;
    two.frame(vec![]);
    shoot(&mut two, "34-two-overlaid-light");
    let mut three = rig_of(3);
    three.panel().prefs.stacked = true;
    three.panel().unfitted = true;
    three.frame(vec![]);
    shoot(&mut three, "33-three-stacked");

    let mut one = rig_of(1);
    let a = one.heard[&1].analysis.clone().expect("notes");
    one.heard.insert(1, Heard { analysis: None, hearing: Hearing::Listening });
    shoot(&mut one, "40-listening");
    one.heard.insert(1, Heard { analysis: None, hearing: Hearing::Refused("The file could not be read.".into()) });
    shoot(&mut one, "41-refused");
    one.heard.insert(1, Heard { analysis: Some(a), hearing: Hearing::Ready });
    one.arr.clips[0].extra.insert(melody::KEY.into(), serde_json::json!({ "v": 99, "notes": [] }));
    shoot(&mut one, "42-a-newer-build");
    one.arr.clips.clear();
    shoot(&mut one, "43-no-clip");
}

// ── a note held down ───────────────────────────────────────────────────────

/// **A note held down is heard after a tenth of a second, and a click never
/// is**: what is held names the note, its track and the press, and nothing is
/// written and no undo moment made.
///
/// Revert check, performed: with [`HELD_S`] at nothing the click and both
/// clicks of the pair hold a note.
#[test]
fn a_note_held_down_is_heard_and_a_click_is_not() {
    let a = four();
    let mut rig = Rig::new(vec![Arc::clone(&a)]);
    let before = rig.arr.to_json();
    let at = rig.note(1, 1).center();
    rig.button(at, true);
    let click = rig.wait(0.06) || rig.held.is_some();
    rig.button(at, false);
    assert!(!click && rig.held.is_none() && !rig.wait(1.0), "a click made a sound");
    assert_eq!((rig.panel().selected.len(), rig.panel().selected.of(1)), (1, vec![1]), "a click still picks");

    rig.button(at, true);
    assert!(!rig.wait(0.05), "it spoke too soon");
    assert!(rig.wait(0.1), "a note held down is not heard");
    let first = rig.held.clone().expect("held");
    assert_eq!((first.track, first.clip, first.note), (TrackId(700), 1, [a.notes[1].start, a.notes[1].vowel, a.notes[1].end]));
    assert_eq!((first.rate, &first.edits), (a.rate, &None));
    rig.wait(3.0);
    assert_eq!(rig.held.as_ref(), Some(&first), "it goes on as itself for as long as the button is down");
    rig.button(at, false);
    assert!(rig.held.is_none() && !rig.wait(0.5), "it went on after the button came up");

    rig.button(at, true);
    rig.wait(0.2);
    assert_ne!(rig.held.as_ref().expect("held again").press, first.press, "a new press is a new note");
    rig.button(at, false);
    assert_eq!((rig.writes(), rig.arr.to_json()), (0, before), "listening changed the song");

    rig.button(at, true);
    rig.button(at, false);
    assert!(!rig.wait(0.05));
    rig.button(at, true);
    assert!(rig.held.is_none(), "the pair that cuts made a blip");
    rig.button_of(at, false, egui::PointerButton::Primary, true);
    assert!(rig.held.is_none());
    assert_eq!(rig.edits(1).expect("cut").notes.len(), 5, "and it still cuts");
}

/// **The pitch a hand drags a note to is heard as it goes**, step by step, in
/// the same press; a drag in time changes nothing of what is heard.
///
/// Revert check, performed: with the draft not asked no edits come with the
/// hold, and the pitch heard is the one it was taken up at; with a drag in
/// time not told apart the edits held are the moved ones.
#[test]
fn a_drag_is_heard_at_the_pitch_it_has_come_to() {
    let mut rig = Rig::new(vec![four()]);
    let (r, row) = (rig.note(1, 2), rig.stage().row_h());
    rig.button(r.center(), true);
    rig.wait(0.2);
    let press = rig.held.as_ref().expect("held").press;
    for up in 1..=3 {
        rig.go(r.center() - Vec2::new(0.0, row * up as f32));
        rig.wait(0.03);
        let held = rig.held.clone().expect("still held");
        assert_eq!(held.press, press, "the note started over");
        let shifts: Vec<i32> = held.edits.expect("the hand's own").notes.iter().map(|n| n.shift_c).collect();
        // Ten cents sharp as it was sung, and on a semitone at every step.
        assert_eq!(shifts, [0, 0, up * 100 - 10, 0]);
        let same = rig.held.clone();
        rig.wait(0.1);
        assert_eq!(rig.held, same);
        assert_eq!(rig.writes(), 0, "a drag was written before it was let go");
    }
    rig.go(r.center());
    rig.wait(0.03);
    assert_eq!(rig.held.as_ref().expect("held").edits, None, "back where it was is the document's own");
    rig.button(r.center(), false);
    rig.clock += 1.0;

    for (from, by) in [(r.center(), Vec2::new(60.0, 0.0)), (Pos2::new(r.right() - 1.0, r.center().y), Vec2::new(30.0, 0.0))] {
        rig.button(from, true);
        rig.wait(0.2);
        rig.go(from + by);
        rig.go(from + by * 1.5);
        assert!(rig.panel().holds(), "nothing was dragged");
        assert_eq!(rig.held.as_ref().expect("held through it").edits, None);
        rig.key(Key::Escape);
        rig.button(from, false);
        rig.clock += 1.0;
    }
}

/// **A note of the track behind sounds through its own track**, and so does
/// one picked with Shift: neither press is the start of a gesture.
#[test]
fn a_note_is_heard_through_the_track_it_is_on() {
    let mut rig = Rig::new(vec![four(), low()]);
    rig.panel().set_axis(TrackId(700), Axis { top: 74.0, keys: 24.0 });
    rig.frame(vec![]);
    let behind = rig.note(2, 0).center();
    assert_eq!(rig.panel().track, TrackId(700));
    rig.button(behind, true);
    rig.wait(0.2);
    let held = rig.held.clone().expect("held");
    assert_eq!((held.track, held.clip), (TrackId(701), 2));
    rig.button(behind, false);
    rig.clock += 1.0;
    rig.mods = Modifiers::SHIFT;
    rig.button(behind, true);
    rig.wait(0.2);
    assert_eq!(rig.held.as_ref().map(|h| h.clip), Some(2));
    rig.button(behind, false);
    assert!(rig.held.is_none());
}

/// **There is no way out of a hold that leaves it standing**, and none that
/// brings it back while the button stays down.
///
/// Revert check, performed, one at a time: with the clip's track, the notes,
/// the roll, the bypass, the window's own state, the focus or Escape not asked
/// in `listen` and `act`, the row of that name is red.
#[test]
fn every_way_out_ends_a_hold_for_good() {
    type Way = fn(&mut Rig);
    let ways: [(&str, Way, Way); 9] = [
        ("Escape", |r| r.key(Key::Escape), |_| {}),
        ("the song rolling", |r| r.rolls = true, |r| r.rolls = false),
        ("the focus gone", |r| r.focused = false, |r| r.focused = true),
        ("a question over the window", |r| r.live = false, |r| r.live = true),
        ("the Melody bypassed", |r| r.tracks[0].live = false, |r| r.tracks[0].live = true),
        ("the track frozen", |r| r.tracks[0].frozen = true, |r| r.tracks[0].frozen = false),
        // Another is left on the track, so the track is one to edit still.
        ("the clip gone", |r| (r.arr.clips[0].lane, r.arr.clips[1].lane) = (9, 0), |r| (r.arr.clips[0].lane, r.arr.clips[1].lane) = (0, 1)),
        ("the notes gone", |r| drop(r.heard.remove(&1)), |r| {
            r.heard.insert(1, Heard { analysis: Some(four()), hearing: Hearing::Ready });
        }),
        ("the Melody taken off", |r| r.tracks.rotate_left(1), |r| r.tracks.rotate_left(1)),
    ];
    for by_key in [false, true] {
        for (what, go, back) in ways {
            let mut rig = Rig::new(vec![four(), low()]);
            let at = rig.note(1, 1).center();
            if by_key {
                rig.click(at);
                rig.key_is(Key::L, true);
            } else {
                rig.button(at, true);
            }
            rig.wait(0.2);
            assert!(rig.held.is_some(), "{what}: nothing was held");
            if what == "the Melody taken off" {
                rig.tracks.remove(0);
                rig.frame(vec![]);
                assert!(rig.held.is_none(), "{what}: it still sounds");
                continue;
            }
            go(&mut rig);
            rig.frame(vec![]);
            assert!(rig.held.is_none(), "{what}: it still sounds");
            back(&mut rig);
            assert!(!rig.wait(0.5), "{what}: it came back");
            assert!(!rig.asked.contains(&Ask::Close), "{what}: and closed the window");
        }
    }
    // Let go of past the window's edge.
    let mut rig = Rig::new(vec![four()]);
    let at = rig.note(1, 1).center();
    rig.button(at, true);
    rig.wait(0.2);
    rig.button(Pos2::new(-400.0, 4000.0), false);
    assert!(rig.held.is_none() && !rig.wait(0.5));
    // And the window put away in the middle of it.
    rig.button(at, true);
    rig.wait(0.2);
    let mut panel = rig.panel.take().expect("the window");
    let _ = panel.close(&rig.song());
    assert_eq!(panel.take_held(), None);
}

/// **A hold is of a note and not of a number.** The cut that made a note
/// undone under the hand, the note is gone and so is its sound, and nothing
/// else is marked for it; a cut in front of it undone, it has another number
/// and sounds on, marked where it is.
///
/// Revert check, performed: with the note not looked for in `listen` the half
/// that was held goes on after the undo has joined it again.
#[test]
fn a_note_that_is_gone_is_not_heard_any_more() {
    for by_key in [false, true] {
        for (cut, held, stays) in [(1, 2, false), (0, 2, true)] {
            let mut rig = Rig::new(vec![four()]);
            let before = rig.arr.to_json();
            let mid = rig.note(1, cut).center();
            rig.double_click(mid);
            assert_eq!(rig.edits(1).expect("a cut").notes.len(), 5);
            rig.wait(0.5);
            let at = rig.note(1, held).center();
            if by_key {
                rig.click(at);
                rig.key_is(Key::L, true);
            } else {
                rig.button(at, true);
            }
            rig.wait(0.2);
            let first = rig.held.clone().expect("held");
            rig.sounding = Sounding::Press(first.press);
            rig.arr = Arrangement::from_json(&before);
            rig.frame(vec![]);
            rig.wait(0.1);
            assert_eq!(rig.held.is_some(), stays, "by key {by_key}: the note is {} the clip", if stays { "in" } else { "not in" });
            if let Some(h) = rig.held.clone() {
                let marked = rig.panel().press.as_ref().expect("a press").note;
                let r = &rig.panel().scenes[&1].edits.notes[marked];
                assert_eq!((h.press, h.note), (first.press, first.note));
                assert_eq!([r.start, r.vowel, r.end], h.note, "another note is marked");
            }
            rig.arr = Arrangement::from_json(&before);
            assert_eq!(rig.wait(0.5), stays, "by key {by_key}: it came back");
        }
    }
}

/// **The key hears the picked note for as long as it is down**, however often
/// the keyboard repeats it, and the arrows are heard on it: what a hand that
/// uses no pointer has, on the note the keyboard is on.
#[test]
fn the_key_holds_the_picked_note() {
    let mut rig = Rig::new(vec![four()]);
    rig.key_is(Key::L, true);
    assert!(rig.held.is_none() && !rig.wait(0.3), "nothing is picked, so nothing is heard");
    rig.key_is(Key::L, false);
    let at = rig.note(1, 1).center();
    rig.click(at);
    rig.key_is(Key::L, true);
    let first = rig.held.clone().expect("heard at once");
    assert_eq!(first.clip, 1);
    for _ in 0..5 {
        rig.key_is(Key::L, true);
        assert_eq!(rig.held.as_ref(), Some(&first), "a repeat started it over");
    }
    rig.key_is(Key::ArrowUp, true);
    let up = rig.held.clone().expect("held");
    assert_eq!((up.press, up.edits.expect("the arrow's").notes[1].shift_c), (first.press, 100));
    rig.key_is(Key::ArrowUp, false);
    rig.wait(0.1);
    // Written, it is the document's own again, and the same press.
    assert_eq!((rig.writes(), rig.edits(1).expect("written").notes[1].shift_c), (1, 100));
    assert_eq!(rig.held.as_ref().map(|h| (h.press, h.edits.is_none())), Some((first.press, true)));
    rig.key_is(Key::L, false);
    assert!(rig.held.is_none() && !rig.wait(0.3));
}

/// **The note that sounds stands solid, and only while it does**: the window
/// is told, rather than guessing from what it asked. Once it shows, nothing is
/// drawn again for its sake.
///
/// Revert check, performed: with the mark painted from the press the note is
/// solid before anything sounds, and nothing changes when it does.
#[test]
fn the_note_that_sounds_is_marked_and_the_window_rests() {
    let mut rig = Rig::new(vec![four()]);
    let r = rig.note(1, 1);
    let fills = |rig: &Rig| -> Vec<Color32> {
        let of = |s: &egui::Shape| match s {
            egui::Shape::Rect(q) if q.rect.contains(r.center()) && q.rect.height() < r.height() * 1.5 && q.fill != Color32::TRANSPARENT => Some(q.fill),
            _ => None,
        };
        rig.painted.iter().filter_map(|c| of(&c.shape)).collect()
    };
    rig.button(r.center(), true);
    rig.wait(0.2);
    let waiting = fills(&rig);
    rig.sounding = Sounding::Press(rig.held.as_ref().expect("held").press);
    rig.frame(vec![]);
    let sounds = fills(&rig);
    assert!(!waiting.is_empty() && sounds != waiting, "nothing shows that it sounds: {sounds:?}");
    rig.frame(vec![]);
    assert!(rig.rests > std::time::Duration::from_secs(1), "it draws itself again every {:?}", rig.rests);
    rig.sounding = Sounding::Press(999);
    rig.frame(vec![]);
    assert_eq!(fills(&rig), waiting, "another press's sound marked this one");
    rig.sounding = Sounding::Refused(rig.held.as_ref().expect("held").press, "A take is being recorded.".to_owned());
    rig.frame(vec![]);
    let says = |rig: &Rig| rig.painted.iter().any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text().contains("being recorded")));
    assert!(says(&rig), "why it is not heard is not said");
    rig.button(r.center(), false);
    rig.frame(vec![]);
    assert!(!says(&rig));
}
