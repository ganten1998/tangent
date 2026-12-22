//! The Melody window's tests: the gestures as functions on a clip's edits,
//! then the panel driven by a pointer and keys in a bare egui context, and
//! last the pictures a person looks at (`TANGENT_SHOT`).
//!
//! The notes are the synthetic singer's (`tangent_melody::synth`), so where
//! each one is and how high is known because the test wrote it.

use super::*;
use tangent_melody::synth::{sing, to_interleaved_stereo, Onset, SynthNote, Vibrato, VoiceSpec};

const RATE: u32 = 48_000;
const C_MAJOR: KeyScale = KeyScale { tonic: 0, mode: Mode::Major };

/// Four notes a little off, half a second each with a tenth between: C4 +20,
/// E4 -30, G4 +10 and A4 straight. At 120 a beat is half a second.
fn four() -> Arc<Analysis> {
    let spec = VoiceSpec::new(RATE).notes(&[(6020.0, 0.5), (6370.0, 0.5), (6710.0, 0.5), (6900.0, 0.5)], 0.1);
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
    s.refresh(&clip, &a, &macros, Maps { tempo: &tempo, meter: &meter, count: 1 }, None);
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
/// Revert check, performed: with the early return gone, the untouched refresh
/// built the marked bars again.
#[test]
fn a_scene_stands_while_its_inputs_do() {
    let a = four();
    let mut clip = clip_of(1, 0, 0.0, &a);
    let mut macros = TrackMacros::default();
    let (tempo, meter) = (TempoMap::constant(120.0), MeterMap::default());
    let maps = Maps { tempo: &tempo, meter: &meter, count: 1 };
    let mut s = Scene::new(&clip, &a);
    s.refresh(&clip, &a, &macros, maps, None);
    let marked = |s: &mut Scene| std::mem::replace(&mut s.bars[0].level, -1.0);
    marked(&mut s);
    s.refresh(&clip, &a, &macros, maps, None);
    assert_eq!(marked(&mut s), -1.0, "it was worked out again for nothing");
    macros.center = 1.0;
    s.refresh(&clip, &a, &macros, maps, None);
    assert_ne!(marked(&mut s), -1.0, "a macro moved and the bars did not");
    clip.start_s = 1.0;
    s.refresh(&clip, &a, &macros, maps, None);
    assert_ne!(marked(&mut s), -1.0, "the clip moved and the bars did not");
    let mut e = ClipEdits::snapshot_from(&a);
    e.shift(&[0], 100);
    melody::set_edits(&mut clip, Some(&e));
    s.refresh(&clip, &a, &macros, maps, None);
    assert_ne!(marked(&mut s), -1.0, "an edit came and the bars did not move");
    s.refresh(&clip, &a, &macros, Maps { count: 2, ..maps }, None);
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
    s.refresh(&clip, &a, &TrackMacros::default(), Maps { tempo: &tempo, meter: &meter, count: 1 }, None);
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
            rolling: false,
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
        let input = egui::RawInput { screen_rect: Some(self.rect()), modifiers: self.mods, events, time: Some(self.clock), ..Default::default() };
        let mut panel = self.panel.take().expect("the window");
        let mut asks = Vec::new();
        let frame = Frame { live: true, keys: true, paired, reader: self.reader, window: true };
        let _ = self.ctx.clone().run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                asks.extend(panel.show(ui, self.rect(), &self.song(), frame));
            });
        });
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
/// never got its flattened curve.
#[test]
fn the_drifts_come_from_beside_the_window() {
    let spec = VoiceSpec::new(RATE).note(SynthNote::new(6000.0, 1.5).drift(60.0).vibrato(Vibrato::new(5.5, 40.0)));
    let mut rig = Rig::new(vec![Arc::new(sing(&spec).1.to_analysis(RATE))]);
    let mut doc = melody::doc(&rig.arr);
    doc.tracks.insert(TrackId(700).to_string(), TrackMacros { correct: 1.0, ..TrackMacros::default() });
    melody::set_doc(&mut rig.arr, &doc);
    rig.warm();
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

// ── an hour of it ──────────────────────────────────────────────────────────

/// An hour of singing, two notes a second.
fn an_hour() -> Arc<Analysis> {
    let one = VoiceSpec::new(RATE).notes(&[(6000.0, 0.35), (6400.0, 0.4), (6700.0, 0.3), (6900.0, 0.45)], 0.125);
    let a = sing(&one).1.to_analysis(RATE);
    let times = (3_600.0 * f64::from(RATE) / a.frames as f64).ceil() as usize;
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

/// **An hour of notes costs what is in view.** The notes looked at are the
/// view's own at any place in the hour, and the shapes painted no more than
/// for the same view of a short clip.
///
/// Revert check, performed: with `bars_in` answering every bar, 5,760 notes
/// were looked at a frame.
#[test]
fn an_hour_of_notes_costs_what_is_in_view() {
    let mut rig = Rig::new(vec![an_hour()]);
    let notes = rig.panel().scenes[&1].bars.len();
    assert!(notes > 5_000, "fixture: {notes} notes are not an hour of them");
    for at in [0.0, 1_700.0, 3_400.0] {
        rig.panel().view = View { start_s: at, len_s: 12.0 };
        rig.frame(vec![]);
        let looked = rig.panel().looked;
        assert!((10..60).contains(&looked), "at {at} s it looked at {looked} notes");
    }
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
    two.dress.dark = false;
    shoot(&mut two, "32-two-stacked-light");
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
