//! **One control by its name, on a desk with one of everything**: set and
//! read back, nothing else moved, no step and no save on the way, and what
//! refuses.
//!
//! Every app here is built on a settings value with `persist_global_settings`
//! off and a licence store of its own under the temp dir, so nothing reaches
//! a real home.

use super::super::tests::project_scratch;
use super::super::tiers;
use super::*;
use crate::arrangement::{ArrClip, ArrMarker, ClipKind};
use crate::automation::{Point, Shape};
use crate::desk_model::{Frozen, RowKind, TrackRow};
use crate::dialogs::Dialog;
use crate::host::Caps;
use crate::ports::BuiltinFace;
use crate::recorder::{BusRole, RecorderRequest};
use crate::routing::Route;
use crate::settings::Settings;

const QUIET: Caps = Caps { persist_global_settings: false, ..Caps::DESKTOP };

const BASS: TrackId = TrackId(500);
const GUITAR: TrackId = TrackId(501);
const PIANO: TrackId = TrackId(502);
const DRUMS: TrackId = TrackId(503);
const BAND: TrackId = TrackId(504);

const AMP: &str = "@tangent-amp";
/// The guitar's amp.
const AMP_BAY: SeatBay = SeatBay::new(Node::Track(GUITAR), Rack::Chain(0), 1);
/// Its knobs: a plain one, a switch and one of three steps.
const TREBLE: u32 = 0;
const BRIGHT: u32 = 1;
const CHANNEL: u32 = 2;
/// The pad with a sound on it.
const KICK: u8 = 36;

fn knob(id: u32, name: &str, steps: i32) -> BuiltinFaceParam {
    BuiltinFaceParam {
        id,
        symbol: format!("p{id}"),
        name: name.to_owned(),
        units: String::new(),
        default: 0.0,
        reading: String::new(),
        choices: Vec::new(),
        steps,
        value: 0.0,
    }
}

fn amp_face() -> BuiltinFace {
    BuiltinFace {
        path: AMP.to_owned(),
        params: vec![knob(TREBLE, "Treble", 0), knob(BRIGHT, "Bright", 2), knob(CHANNEL, "Channel", 3)],
        ..Default::default()
    }
}

/// **One of everything a name can mean**: a bass sent to a return, a guitar
/// with an amp and routed into a bus, a piano with Keys, drums with one pad
/// filled, a folder. All five tracks are selected. Its history starts here.
fn desk(tag: &str) -> (egui::Context, TangentApp) {
    let mut s = Settings { show_welcome: false, ..Settings::default() };
    s.plugins.clear();
    s.routes = crate::routing::Routes::default();
    s.insert_keys = crate::routing::KeyEdges::default();
    s.rows = [(BASS, "Bass"), (GUITAR, "Guitar"), (PIANO, "Piano"), (DRUMS, "Drums"), (BAND, "Band")]
        .into_iter()
        .map(|(id, name)| {
            let mut r = TrackRow::vacant(id);
            r.kind = Some(RowKind::Midi);
            r.added = true;
            r.name = name.to_owned();
            r.folder = id == BAND;
            r
        })
        .collect();
    s.next_track_id = 505;
    s.arm_unsaid = false;
    s.plugins.insert(AMP_BAY, AMP.to_owned());
    s.plugins.insert(SeatBay::new(Node::Track(PIANO), Rack::Chain(0), 0), dialogs::KEYS_PATH.to_owned());
    s.plugins.insert(SeatBay::new(Node::Track(DRUMS), Rack::Chain(0), 0), dialogs::DRUMPAD_PATH.to_owned());
    let ctx = egui::Context::default();
    let mut app = TangentApp::with_license(&ctx, s, QUIET, tiers::free(tag));
    let verb = app.new_bus(BusRole::Return).expect("a return");
    app.settings.rows[verb].name = "Verb".to_owned();
    assert!(app.add_send(StripRef::Row(0), verb), "fixture: no send");
    let sum = app.new_bus(BusRole::Bus).expect("a bus");
    app.settings.rows[sum].name = "Sum".to_owned();
    let sum = app.row_node(sum);
    assert!(app.settings.routes.add(Route::new(Node::Track(GUITAR), Target::Node(sum))), "fixture: no route");
    app.set_bay_face(AMP_BAY, amp_face());
    app.drumpad_kits.entry(DRUMS).or_default().pads[usize::from(KICK)].path = "media/kick.wav".to_owned();
    app.selected_tracks = vec![BASS, GUITAR, PIANO, DRUMS, BAND];
    app.dialog = None;
    app.undo_reset();
    (ctx, app)
}

/// One frame of the app, drawn into nothing.
fn run_frame(ctx: &egui::Context, app: &mut TangentApp) {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1300.0, 900.0));
    let _ = ctx.run(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| app.frame(ctx));
}

/// The node of the bus of that name.
fn bus(app: &TangentApp, name: &str) -> Node {
    let row = app.settings.rows.iter().position(|r| r.name == name).expect("the bus");
    app.row_node(row)
}

/// Every level the desk of [`desk`] has.
fn levels(app: &TangentApp) -> Vec<ControlName> {
    use ControlName as C;
    let (verb, sum) = (bus(app, "Verb"), bus(app, "Sum"));
    let mut all = vec![C::Tempo, C::Master, C::Pitch, C::MetLevel];
    all.extend(Fx::ALL.map(C::Fx));
    for node in [Node::Track(BASS), Node::Track(BAND), verb] {
        all.extend([StripControl::Gain, StripControl::Pan, StripControl::Send].map(|w| C::strip(node, w)));
    }
    all.push(C::Send { from: Node::Track(BASS), to: verb });
    all.push(C::Route { from: Node::Track(GUITAR), to: sum });
    all.push(C::Param { bay: AMP_BAY, id: TREBLE });
    // The sound the piano plays, and one it does not.
    all.extend([0, 5].map(|sound| C::Keys { track: PIANO, sound, knob: 2 }));
    all.extend([PadKnob::Gain, PadKnob::Pan, PadKnob::Tune].map(|knob| C::Pad { track: DRUMS, pad: KICK, knob }));
    all
}

/// Every switch it has.
fn switches(app: &TangentApp) -> Vec<ControlName> {
    use ControlName as C;
    use StripControl as S;
    let mut all = vec![C::Do(Action::Metronome), C::Do(Action::Snap)];
    all.extend([S::Mute, S::Solo, S::Phase, S::Arm, S::Theory].map(|w| C::Strip(Node::Track(BASS), w)));
    all.extend([S::Mute, S::Solo, S::Phase, S::Folder].map(|w| C::Strip(Node::Track(BAND), w)));
    all.extend([S::Mute, S::Solo, S::Phase].map(|w| C::Strip(bus(app, "Verb"), w)));
    all.extend([S::Mute, S::Solo, S::Phase].map(|w| C::Strip(Node::Click, w)));
    all.extend([S::Mute, S::Solo, S::Mono].map(|w| C::Strip(Node::Master, w)));
    all.push(C::Param { bay: AMP_BAY, id: BRIGHT });
    all.push(C::Bypass(AMP_BAY));
    all
}

/// Which kind of name it is. Written out, so a new kind has to be put on the
/// desk above before the first test is green again.
fn kind(c: ControlName) -> usize {
    match c {
        ControlName::Do(_) => 0,
        ControlName::Tempo => 1,
        ControlName::Master => 2,
        ControlName::Pitch => 3,
        ControlName::Fx(_) => 4,
        ControlName::MetLevel => 5,
        ControlName::Strip(..) => 6,
        ControlName::Send { .. } => 7,
        ControlName::Route { .. } => 8,
        ControlName::Param { .. } => 9,
        ControlName::Bypass(_) => 10,
        ControlName::Keys { .. } => 11,
        ControlName::Pad { .. } => 12,
        ControlName::PresetNext(_) => 13,
        ControlName::PresetPrev(_) => 14,
    }
}
/// The kinds that have a value: all but the last two.
const KINDS_WITH_A_VALUE: usize = 13;

/// How far a value may come back from where it was sent. The tempo stands on
/// whole beats, 280 of them.
fn near(c: ControlName) -> f32 {
    if c == ControlName::Tempo {
        0.5 / 280.0 + 1.0e-6
    } else {
        1.0e-4
    }
}

/// Whether a trailing write is on the clock.
fn owes_a_write(app: &TangentApp) -> bool {
    app.settings_save_at.get().is_some()
}

/// **Set, then read: the value comes back, for every kind of target.**
///
/// Bites: with the send's arm of `control_set` answering `true` and writing
/// nothing, the send read 1 where 0 was set.
#[test]
fn a_set_reads_back_for_every_kind_of_control() {
    let (_ctx, mut app) = desk("doors-back");
    let (levels, switches) = (levels(&app), switches(&app));
    let mut kinds: Vec<usize> = levels.iter().chain(&switches).map(|c| kind(*c)).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds, (0..KINDS_WITH_A_VALUE).collect::<Vec<_>>(), "a kind of name is not on the test's desk");
    for c in levels {
        for v in [0.0, 0.25, 0.8, 1.0, 0.37] {
            assert!(app.control_set(&c, v), "{c} refused {v}");
            let back = app.control_read(&c).unwrap_or_else(|| panic!("{c} is not there"));
            assert!((back - v).abs() <= near(c), "{c} was set to {v} and reads {back}");
        }
        // Past its ends it stands at them, and what is no number is refused.
        assert!(app.control_set(&c, 7.0));
        assert_eq!(app.control_read(&c), Some(1.0), "{c} above its end");
        assert!(!app.control_set(&c, f32::NAN), "{c} took what is no number");
        assert_eq!(app.control_read(&c), Some(1.0), "{c}");
    }
    for c in switches {
        for (v, stands) in [(1.0, 1.0), (1.0, 1.0), (0.0, 0.0), (0.5, 1.0), (0.49, 0.0), (0.0, 0.0)] {
            assert!(app.control_set(&c, v), "{c} refused {v}");
            assert_eq!(app.control_read(&c), Some(stands), "{c} set to {v}");
        }
    }
}

/// A stepped parameter stands at the nearest of its steps.
///
/// Bites: with the value passed on as it came, 0.3 read 0.3.
#[test]
fn a_stepped_parameter_stands_on_a_step() {
    let (_ctx, mut app) = desk("doors-steps");
    let c = ControlName::Param { bay: AMP_BAY, id: CHANNEL };
    for (v, stands) in [(0.3, 0.5), (0.2, 0.0), (0.74, 0.5), (0.76, 1.0)] {
        assert!(app.control_set(&c, v));
        assert_eq!(app.control_read(&c), Some(stands), "sent {v}");
    }
}

/// **One control moves**, with every track selected and with Alt or Shift
/// held: each control in turn is moved to its other end and every other one
/// is read before and after.
///
/// Bites: with `apply_mixer_hit` for `apply_mixer_hit_one` the bass's fader
/// took the folder's along. With `press_switch` for the mute, Alt left one
/// strip muted of the five that had been.
#[test]
fn a_set_moves_that_control_and_nothing_else() {
    for (alt, shift) in [(false, false), (true, false), (false, true)] {
        let (_ctx, mut app) = desk("doors-alone");
        app.alt_down = alt;
        app.shift_down = shift;
        let all: Vec<ControlName> = levels(&app).into_iter().chain(switches(&app)).collect();
        // From the middle, with every switch on, so that there is something
        // to be taken away as well as something to be added.
        for c in &all {
            assert!(app.control_set(c, 0.5), "{c}");
        }
        for moved in &all {
            for to in [0.0, 0.5] {
                let before: Vec<_> = all.iter().map(|c| app.control_read(c)).collect();
                assert!(before.iter().all(|v| v.is_some_and(|v| v > 0.49) || to == 0.5), "somebody let go: {before:?}");
                assert!(app.control_set(moved, to), "{moved}");
                for (c, was) in all.iter().zip(&before).filter(|(c, _)| *c != moved) {
                    assert_eq!(app.control_read(c), *was, "{moved} moved {c} too (alt {alt}, shift {shift})");
                }
            }
        }
    }
}

/// **A switch set to where it stands is left alone**: no write is owed and no
/// point goes on an armed row's curve.
///
/// Bites: without the guard on a switch that stands there already, the mute
/// put a point.
#[test]
fn a_switch_set_to_where_it_stands_does_nothing() {
    let (_ctx, mut app) = desk("doors-still");
    app.recorder.playing = true;
    app.recorder.position_s = 4.0;
    let mute = app.auto_row_at(0, AutoParam::Mute);
    app.arr_auto_armed.insert(mute);
    for stands in [0.0, 1.0] {
        for c in switches(&app) {
            assert!(app.control_set(&c, stands));
        }
        app.settings_save_at.set(None);
        let points = app.arrangement.automation.get(0, AutoParam::Mute).map_or(0, |c| c.points().len());
        for c in switches(&app) {
            assert!(app.control_set(&c, stands), "{c} refused where it stands");
            assert!(!owes_a_write(&app), "{c} wrote where nothing changed");
        }
        let after = app.arrangement.automation.get(0, AutoParam::Mute).map_or(0, |c| c.points().len());
        assert_eq!(after, points, "a mute that did not move was written into its curve");
    }
}

/// **No set takes an undo step or saves at once**, of any kind, with the
/// transport rolling and rows armed too; and all of it together is one step.
///
/// Bites: with `arr_save_edits` back in the armed row's point, the first
/// fader was a step. With `set_to_theory` for the theory switch the write was
/// made at once.
#[test]
fn a_set_takes_no_step_and_saves_nothing_at_once() {
    let (_ctx, mut app) = desk("doors-quiet");
    // Into the tests' own file, so that the writes are counted.
    app.caps.persist_global_settings = true;
    app.arrangement.clips.push(ArrClip { kind: ClipKind::Midi, start_s: 1.0, len_s: 2.0, ..Default::default() });
    app.undo_reset();
    app.recorder.playing = true;
    for param in [AutoParam::Gain, AutoParam::Pan, AutoParam::Send, AutoParam::Mute] {
        let row = app.auto_row_at(0, param);
        app.arr_auto_armed.insert(row);
    }
    let (at, writes) = (app.hist_at, app.settings_writes());
    for c in levels(&app).into_iter().chain(switches(&app)) {
        for v in [1.0, 0.2, 0.6] {
            app.recorder.position_s += 0.1;
            assert!(app.control_set(&c, v), "{c}");
            assert_eq!(app.hist_at, at, "{c} took an undo step");
            assert_eq!(app.settings_writes(), writes, "{c} saved at once");
        }
    }
    assert!(owes_a_write(&app), "nothing of it would reach the file");
    app.settle_controls();
    assert_eq!(app.hist_at, at + 1, "the movement is not one step");
    app.settle_controls();
    assert_eq!(app.hist_at, at + 1, "a movement that changed nothing is a step");
}

/// **A sweep of the tempo is one undo step**, and the undo puts the clips
/// back with it.
///
/// Bites: with the flag raised after the value instead of before it, the
/// first of the 128 was a step of its own.
#[test]
fn a_sweep_of_the_tempo_is_one_step() {
    let (_ctx, mut app) = desk("doors-tempo");
    app.apply_recorder_hit(BandHit::SetTempo(120.0));
    app.arrangement.clips.push(ArrClip { kind: ClipKind::Midi, start_s: 4.0, len_s: 2.0, ..Default::default() });
    app.undo_reset();
    let at = app.hist_at;
    for k in 0..128 {
        assert!(app.control_set(&ControlName::Tempo, k as f32 / 127.0));
        assert_eq!(app.hist_at, at, "value {k} took a step");
    }
    assert_eq!(app.tempo_bpm(), recorder::MAX_BPM);
    let start = |app: &TangentApp| app.arrangement.clips[0].start_s;
    assert!((start(&app) - 4.0 * 120.0 / recorder::MAX_BPM).abs() < 1.0e-6, "the clip did not follow");
    app.settle_controls();
    assert_eq!(app.hist_at, at + 1, "the sweep is not one step");
    app.undo();
    assert_eq!(app.tempo_bpm(), 120.0, "the undo left the tempo");
    assert!((start(&app) - 4.0).abs() < 1.0e-6, "the undo left the clip at {}", start(&app));
    // And a hand's own tempo is a step at once again.
    let at = app.hist_at;
    app.apply_recorder_hit(BandHit::SetTempo(90.0));
    assert_eq!(app.hist_at, at + 1, "the flag stayed up after the movement");
}

/// **A tempo that is held is refused**, and a tap with it.
///
/// Bites: without `band_refuses` in the door the set answered `true`.
#[test]
fn a_held_tempo_refuses() {
    let (_ctx, mut app) = desk("doors-held");
    let was = app.control_read(&ControlName::Tempo);
    app.recorder.exporting = true;
    assert!(!app.control_set(&ControlName::Tempo, 0.9), "a held tempo was set");
    assert!(!app.control_press(&ControlName::Do(Action::Tap)), "a held tempo was tapped");
    assert_eq!(app.control_read(&ControlName::Tempo), was);
    assert!(!app.controls.owed.tempo, "a refusal owes the document a save");
}

/// **A parameter a curve plays refuses**, whether its window is open or not,
/// and one whose curve is switched off or waits for another plugin does not.
///
/// Bites: with only `face_param_automated` asked, the shut window's knob was
/// written under its curve.
#[test]
fn a_parameter_a_curve_plays_refuses() {
    let (_ctx, mut app) = desk("doors-curve");
    let c = ControlName::Param { bay: AMP_BAY, id: TREBLE };
    assert!(app.control_set(&c, 0.2));
    // Open: the host lends the window a face with the curve's values.
    app.set_live_bay_face(AMP_BAY, Some(BuiltinFace { params: vec![knob(TREBLE, "Treble", 0)], ..amp_face() }));
    assert!(!app.control_set(&c, 0.9), "the open window's automated knob moved");
    app.set_live_bay_face(AMP_BAY, None);
    assert!(app.control_set(&c, 0.3), "fixture: no curve left");
    // Shut: only the document knows.
    let (lane, param) = app.param_row(AMP_BAY, TREBLE).expect("a row");
    app.arrangement.automation.entry(lane, param).put(Point { at_s: 1.0, value: 0.7, shape: Shape::Linear });
    assert!(!app.control_set(&c, 0.9), "the shut window's automated knob moved");
    assert_eq!(app.control_read(&c), Some(0.3), "it reads the control, not the curve");
    assert!(app.control_set(&ControlName::Param { bay: AMP_BAY, id: BRIGHT }, 1.0), "the knob beside it refused");
    let row = app.auto_row(lane, param).expect("a row");
    app.arr_auto_bypassed.insert(row);
    assert!(app.control_set(&c, 0.4), "a curve that is switched off held the knob");
    app.arr_auto_bypassed.remove(&row);
    app.arrangement.automation.entry(lane, param).tenant = "@tangent-eq".to_owned();
    assert!(app.control_set(&c, 0.5), "a curve that waits for another plugin held the knob");
}

/// **A plugin whose window is shut moves**: the host is asked, and once.
///
/// Bites: without `set_bay_param` nothing was asked of the host.
#[test]
fn a_shut_windows_plugin_moves() {
    let (_ctx, mut app) = desk("doors-shut");
    while app.take_recorder_request().is_some() {}
    assert!(app.dialog.is_none(), "fixture: a window is open");
    let c = ControlName::Param { bay: AMP_BAY, id: TREBLE };
    assert!(app.control_set(&c, 0.6));
    let asked = app.take_recorder_request();
    assert!(
        matches!(asked, Some(RecorderRequest::SetInsertParam { bay, id: TREBLE, value }) if bay == AMP_BAY && value == 0.6),
        "{asked:?}"
    );
    // The value it already has is allowed and is nothing to ask for.
    assert!(app.control_set(&c, 0.6));
    assert!(app.take_recorder_request().is_none(), "asked again for where it stands");
}

/// **An open window follows**, the unit's and the Keys one.
///
/// Bites: with the request made and the face not told, the window drew 0.
#[test]
fn an_open_window_follows() {
    let (ctx, mut app) = desk("doors-open");
    app.dialog = Some(Dialog::InsertFace { bay: AMP_BAY, live: Box::default() });
    assert!(app.control_set(&ControlName::Param { bay: AMP_BAY, id: TREBLE }, 0.6));
    run_frame(&ctx, &mut app);
    let Some(Dialog::InsertFace { live, .. }) = &app.dialog else { panic!("the window shut") };
    assert_eq!(live.face.params[0].value, 0.6, "the open face stayed behind");

    let row = app.row_of(PIANO).expect("the piano");
    app.open_keys_picker(row);
    let sound = u8::try_from(app.keys_patch_of(row)).expect("a sound");
    assert!(app.control_set(&ControlName::Keys { track: PIANO, sound, knob: 2 }, 0.9));
    run_frame(&ctx, &mut app);
    let Some(Dialog::KeysPatch { params, .. }) = &app.dialog else { panic!("the Keys window shut") };
    assert!((params[2] - 0.9).abs() < 1.0e-6, "the Keys window shows {}", params[2]);
}

/// **A frozen track refuses what is in its rack and says nothing**, and its
/// strip goes on working, as it does under a hand.
///
/// Bites: without the question each of the three took the value.
#[test]
fn a_frozen_track_refuses_without_a_word() {
    let (_ctx, mut app) = desk("doors-frozen");
    for row in app.settings.rows.iter_mut() {
        row.frozen = Some(Frozen { path: "media/frozen.wav".to_owned(), len_s: 1.0 });
    }
    let notes = app.said().notes().len();
    let inside = [
        ControlName::Param { bay: AMP_BAY, id: TREBLE },
        ControlName::Param { bay: AMP_BAY, id: BRIGHT },
        ControlName::Bypass(AMP_BAY),
        ControlName::Keys { track: PIANO, sound: 0, knob: 2 },
        ControlName::Pad { track: DRUMS, pad: KICK, knob: PadKnob::Gain },
    ];
    for c in inside {
        let was = app.control_read(&c);
        assert!(was.is_some(), "{c} is not there while its track is frozen");
        assert!(!app.control_set(&c, 0.9), "{c} was set on a frozen track");
        assert!(!app.control_press(&c), "{c} was pressed on a frozen track");
        assert_eq!(app.control_read(&c), was, "{c} moved");
    }
    assert!(app.control_set(&ControlName::Strip(Node::Track(GUITAR), StripControl::Gain), 0.4), "the fader is live");
    assert_eq!(app.said().notes().len(), notes, "a refusal was said");
}

/// **A pad's knob reaches the kit's own file when the movement is over**, and
/// not once a value.
///
/// Bites: with the kits left out of what is owed, there was no file.
#[test]
fn a_pads_knob_is_filed_at_the_end() {
    let (_ctx, mut app) = desk("doors-kit");
    app.project_doc = project_scratch("doors-kit").join("project.tan");
    let file = crate::drumpad::DrumpadDoc::sidecar(&app.project_doc);
    let c = ControlName::Pad { track: DRUMS, pad: KICK, knob: PadKnob::Pan };
    for v in [0.1, 0.2, 0.3] {
        assert!(app.control_set(&c, v));
        assert!(!file.exists(), "the kits were written for the value {v}");
    }
    app.settle_controls();
    assert!(file.exists(), "the movement is over and the kits are not written");
    // The panel shows another track's pads and has another one selected.
    assert_ne!(app.drumpad_track(), DRUMS, "fixture: the panel is on the drums already");
}

/// **What is not there answers so, and is not made**: a track that is gone,
/// an empty bay, a pad with nothing on it, a send that was taken away, a
/// strip's control on a strip without one, the two buses with no strip.
///
/// Bites: with a send made where there was none, the one taken away was back.
#[test]
fn what_is_not_there_is_not_made() {
    use ControlName as C;
    let (_ctx, mut app) = desk("doors-gone");
    let gone = Node::Track(TrackId(9_999));
    let verb = bus(&app, "Verb");
    let sent = C::Send { from: Node::Track(BASS), to: verb };
    assert!(app.remove_send(StripRef::Row(0), verb, false), "fixture: nothing to take away");
    let mut absent = vec![
        sent,
        C::Send { from: Node::Track(BASS), to: Node::Fx },
        C::Send { from: Node::Click, to: verb },
        C::Route { from: Node::Track(BASS), to: verb },
        C::Param { bay: AMP_BAY, id: 77 },
        C::Param { bay: SeatBay::new(Node::Track(GUITAR), Rack::Chain(0), 2), id: TREBLE },
        C::Param { bay: SeatBay::new(gone, Rack::Chain(0), 1), id: TREBLE },
        C::Bypass(SeatBay::new(Node::Track(GUITAR), Rack::Chain(0), 2)),
        C::Bypass(SeatBay::new(gone, Rack::Chain(0), 1)),
        C::Keys { track: BASS, sound: 0, knob: 0 },
        C::Keys { track: PIANO, sound: u8::MAX, knob: 0 },
        C::Pad { track: DRUMS, pad: KICK + 1, knob: PadKnob::Gain },
        C::Pad { track: BASS, pad: KICK, knob: PadKnob::Gain },
        C::Strip(Node::Track(BASS), StripControl::Folder),
        C::Strip(Node::Track(BASS), StripControl::Mono),
        C::Strip(Node::Track(BAND), StripControl::Arm),
        C::Strip(verb, StripControl::Theory),
        C::Strip(Node::Click, StripControl::Pan),
        C::Strip(Node::Master, StripControl::Phase),
    ];
    for control in StripControl::ALL {
        absent.extend([gone, Node::Drums, Node::Fx].map(|node| C::Strip(node, *control)));
    }
    let settings = app.settings.clone();
    for c in absent {
        assert_eq!(app.control_read(&c), None, "{c} is there");
        assert!(!app.control_set(&c, 0.3), "{c} was set");
        assert!(!app.control_press(&c), "{c} was pressed");
        assert!(!app.control_words(&c).is_empty(), "{c} has no name in the list");
    }
    assert!(app.settings == settings, "something was made for a control that is not there");
}

/// A face that belongs to the unit that stood in the bay before is not the
/// new one's: they arrive a frame apart.
///
/// Bites: without the comparison the new unit's knob 0 was the old one's.
#[test]
fn another_units_face_is_not_this_ones() {
    let (_ctx, mut app) = desk("doors-tenant");
    app.settings.plugins.insert(AMP_BAY, "@tangent-eq".to_owned());
    let c = ControlName::Param { bay: AMP_BAY, id: TREBLE };
    assert_eq!(app.control_read(&c), None);
    assert!(!app.control_set(&c, 0.9));
}

/// **The strips have what the desk draws on them**, no more and no less.
///
/// Bites: with the arm offered on every row, the folder and the two buses had
/// one the desk does not draw.
#[test]
fn a_strip_has_the_controls_the_desk_draws() {
    let (_ctx, app) = desk("doors-desk");
    let view = app.mixer_view();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1800.0, 900.0));
    let drawn: Vec<DeskHit> =
        crate::mixer_panel::Layout::new(rect, &view).targets().into_iter().map(|(_, hit)| hit).collect();
    let nodes = [Node::Click, Node::Master].into_iter().chain(app.settings.rows.iter().map(|r| Node::Track(r.id)));
    for node in nodes {
        let col = app.strip_column(node).expect("a strip");
        for control in StripControl::ALL {
            let hit = match control {
                StripControl::Gain => DeskHit::Fader(col),
                StripControl::Pan => DeskHit::Pan(col),
                StripControl::Send => DeskHit::Send(col),
                StripControl::Mute => DeskHit::Mute(col),
                StripControl::Solo => DeskHit::Solo(col),
                StripControl::Arm => DeskHit::Arm(col),
                StripControl::Phase => DeskHit::Phase(col),
                StripControl::Mono => DeskHit::Mono(col),
                StripControl::Theory => DeskHit::ToTheory(col),
                StripControl::Folder => DeskHit::Folder(col),
            };
            let there = app.strip_hit(node, *control);
            assert_eq!(there.is_some(), drawn.contains(&hit), "{node} {control:?}: {there:?}");
            assert!(there.is_none_or(|h| h == hit), "{node} {control:?} is {there:?}");
        }
    }
}

/// **A press is one undo step where it is pressed**, and throws the switch;
/// a level has no press.
///
/// Bites: without `settle_press` the switch went over with no step.
#[test]
fn a_press_throws_the_switch_and_is_one_step() {
    let (_ctx, mut app) = desk("doors-press");
    for c in switches(&app) {
        let (was, at) = (app.control_read(&c).expect("a switch"), app.hist_at);
        assert!(app.control_press(&c), "{c}");
        assert_eq!(app.control_read(&c), Some(1.0 - was), "{c} did not go over");
        // A unit's knob is in the engine's keeping and in no undo step, by a
        // hand's click as well.
        if matches!(c, ControlName::Param { .. }) {
            assert_eq!(app.hist_at, at, "{c}");
        } else {
            assert_eq!(app.hist_at, at + 1, "{c} is not one step");
            app.undo();
            assert_eq!(app.control_read(&c), Some(was), "{c}: the undo did not take it back");
            app.redo();
        }
    }
    let at = app.hist_at;
    for c in levels(&app) {
        let was = app.control_read(&c);
        assert!(!app.control_press(&c), "{c} is a level");
        assert_eq!(app.control_read(&c), was, "{c}");
    }
    assert_eq!(app.hist_at, at, "a press that did nothing is a step");
}

/// A press on a parameter of three steps goes one on and round, as a click on
/// its row does.
///
/// Bites: without going round it stayed at the last.
#[test]
fn a_press_steps_a_parameter_round() {
    let (_ctx, mut app) = desk("doors-round");
    let c = ControlName::Param { bay: AMP_BAY, id: CHANNEL };
    for stands in [0.5, 1.0, 0.0, 0.5] {
        assert!(app.control_press(&c));
        assert_eq!(app.control_read(&c), Some(stands));
    }
}

/// **An armed row writes what the controller does**, a fader's, the master's
/// and a plugin's knob, without a step for each value.
///
/// Bites: without `write_armed` in `level_set` the fader's curve stayed
/// empty. Without asking whether the row is being written, the knob's first
/// point refused the second value.
#[test]
fn an_armed_row_is_written() {
    let (_ctx, mut app) = desk("doors-armed");
    let knob_row = app.param_row(AMP_BAY, TREBLE).expect("a row");
    let rows = [
        (ControlName::Strip(Node::Track(BASS), StripControl::Gain), (AutoLane::Row(0), AutoParam::Gain)),
        (ControlName::Master, (AutoLane::Master, AutoParam::Gain)),
        (ControlName::Param { bay: AMP_BAY, id: TREBLE }, knob_row),
    ];
    let points = |app: &TangentApp, (lane, param): (AutoLane, AutoParam)| {
        app.arrangement.automation.get(lane, param).map_or(0, |c| c.points().len())
    };
    // Rolling and not armed is mixing, and writes nothing.
    app.recorder.playing = true;
    for (c, row) in rows {
        assert!(app.control_set(&c, 0.2));
        assert_eq!(points(&app, row), 0, "{c} was written with no row armed");
    }
    app.settle_controls();
    let at = app.hist_at;
    for (c, row) in rows {
        let armed = app.auto_row(row.0, row.1).expect("a row");
        app.arr_auto_armed.insert(armed);
        app.clips_dirty = false;
        for k in 1..=5 {
            app.recorder.position_s = f64::from(k);
            assert!(app.control_set(&c, 0.2 + 0.1 * k as f32), "{c} refused value {k}");
            assert_eq!(app.hist_at, at, "{c} took a step for value {k}");
        }
        assert_eq!(points(&app, row), 5, "{c}");
        assert!(app.clips_dirty, "{c}: the host is not told to play the new curve");
        let last = app.arrangement.automation.get(row.0, row.1).and_then(|c| c.value_at(5.0));
        assert!(last.is_some_and(|v| (v - 0.7).abs() < 1.0e-4), "{c} wrote {last:?}");
    }
    app.settle_controls();
    assert_eq!(app.hist_at, at + 1, "the three are not one step");
}

/// **A plugin of somebody else's goes by the same doors**: a level is set and
/// not pressed, a switch is thrown and steps go round by the plugin's own
/// count, and a row that is being written is not refused by its own curve.
///
/// Bites, each undone alone: with only the faces asked, none of them was
/// there; with the plugin's count taken for a face's, the switch had one
/// position; with the curve's hold not lifted for its writer, the second
/// value was refused.
#[test]
fn somebody_elses_plugin_moves_by_the_same_doors() {
    use crate::ports::{FxParam, FxParams, HostedHold, HostedReading};
    let (_ctx, mut app) = desk("doors-hosted");
    let bay = SeatBay::new(Node::Track(GUITAR), Rack::Chain(0), 2);
    app.settings.plugins.insert(bay, "/room.vst3".to_owned());
    let param = |id, step_count| FxParam {
        id,
        title: format!("P{id}"),
        units: String::new(),
        default_normalised: 0.0,
        step_count,
    };
    let mut bays: [FxParams; recorder::INSERTS] = Default::default();
    bays[2].params = vec![param(7, 0), param(8, 1), param(9, 2)];
    app.set_rack_fx_params(bay.seat, bays);
    let c = |id| ControlName::Param { bay, id };
    let stand = |app: &mut TangentApp, value, hold| {
        app.set_hosted_readings([7, 8, 9].map(|id| (bay, id, HostedReading { value, hold })).to_vec());
    };
    assert_eq!(app.control_read(&c(7)), None, "the host has not said yet");
    stand(&mut app, 0.0, HostedHold::Free);
    while app.take_recorder_request().is_some() {}
    assert!(app.control_set(&c(7), 0.6));
    assert_eq!(app.control_read(&c(7)), Some(0.6));
    let asked = app.take_recorder_request();
    assert!(
        matches!(asked, Some(RecorderRequest::SetInsertParam { bay: b, id: 7, value }) if b == bay && value == 0.6),
        "{asked:?}"
    );
    assert!(!app.control_press(&c(7)), "a level was pressed");
    for (id, stands) in [(8, [1.0, 0.0, 1.0]), (9, [0.5, 1.0, 0.0])] {
        for v in stands {
            assert!(app.control_press(&c(id)), "{id}");
            assert_eq!(app.control_read(&c(id)), Some(v), "{id}");
        }
    }

    // A curve on it holds it, but not from the hand that writes the curve.
    stand(&mut app, 0.0, HostedHold::Curve);
    assert!(!app.control_set(&c(7), 0.3));
    let (lane, param) = app.param_row(bay, 7).expect("a row");
    let row = app.auto_row(lane, param).expect("a row");
    app.arr_auto_armed.insert(row);
    app.recorder.playing = true;
    for k in 1..=3 {
        app.recorder.position_s = f64::from(k);
        assert!(app.control_set(&c(7), 0.2 * k as f32), "value {k} was refused");
    }
    assert_eq!(app.arrangement.automation.get(lane, param).map_or(0, |c| c.points().len()), 3);
}

/// **A base node follows the fader it is the level of**, the master's too.
///
/// Bites: with the band's own `SetMaster` for the master, its node stayed and
/// the fader was dead.
#[test]
fn a_lone_base_node_follows() {
    let (_ctx, mut app) = desk("doors-base");
    for (c, lane) in [
        (ControlName::Master, AutoLane::Master),
        (ControlName::Strip(Node::Track(BASS), StripControl::Gain), AutoLane::Row(0)),
    ] {
        let curve = app.arrangement.automation.entry(lane, AutoParam::Gain);
        curve.put(Point { at_s: 0.0, value: 0.1, shape: Shape::Linear });
        assert!(app.control_set(&c, 0.6));
        let base = app.arrangement.automation.get(lane, AutoParam::Gain).and_then(|c| c.value_at(0.0));
        assert!(base.is_some_and(|v| (v - 0.6).abs() < 1.0e-4), "{c}: the base node stands at {base:?}");
    }
}

/// **The transport's buttons ask the host for what they say**, Record for the
/// arrangement's and never for a take, and none of them is a step.
///
/// Bites: with `BandHit::Capture` for Record the take was asked for.
#[test]
fn the_transport_is_asked_for() {
    let (_ctx, mut app) = desk("doors-transport");
    while app.take_recorder_request().is_some() {}
    let at = app.hist_at;
    for (action, want) in [
        (Action::Play, RecorderRequest::Play),
        (Action::Stop, RecorderRequest::Stop),
        (Action::Pause, RecorderRequest::Pause),
        (Action::Record, RecorderRequest::Toggle),
    ] {
        let c = ControlName::Do(action);
        assert_eq!(app.control_read(&c), None, "{c} has no value");
        assert!(!app.control_set(&c, 1.0), "{c} is only ever pressed");
        assert!(app.take_recorder_request().is_none(), "{c} was set and did something");
        assert!(app.control_press(&c), "{c}");
        assert_eq!(app.take_recorder_request().map(|r| format!("{r:?}")), Some(format!("{want:?}")), "{c}");
        assert!(app.take_recorder_request().is_none(), "{c} asked twice");
    }
    assert_eq!(app.hist_at, at, "the transport is a step");
    // A host with nothing to play through has no transport.
    app.caps.capture_devices = false;
    assert!(!app.control_press(&ControlName::Do(Action::Play)));
    assert!(!app.control_press(&ControlName::Do(Action::MarkerNext)));
}

/// **The nearest marker on each side**, by time and not by the order they
/// were made in, and none past the last.
///
/// Bites: with the first in the list taken, "next" from 0 went to 9.
#[test]
fn markers_are_gone_to_by_their_place() {
    let (_ctx, mut app) = desk("doors-markers");
    for at_s in [9.0, 3.0, 6.0] {
        app.arrangement.markers.push(ArrMarker { at_s, name: String::new() });
    }
    while app.take_recorder_request().is_some() {}
    let mut from = |at: f64, playing: bool, action: Action| {
        app.recorder.position_s = at;
        app.recorder.playing = playing;
        let done = app.control_press(&ControlName::Do(action));
        let to = match app.take_recorder_request() {
            Some(RecorderRequest::Locate(s)) => Some(s),
            Some(other) => panic!("{other:?}"),
            None => None,
        };
        assert_eq!(done, to.is_some(), "the answer is not what happened");
        to
    };
    let (next, prev) = (Action::MarkerNext, Action::MarkerPrev);
    assert_eq!(from(0.0, false, next), Some(3.0));
    assert_eq!(from(3.0, false, next), Some(6.0), "it stands on 3 already");
    assert_eq!(from(9.0, false, next), None);
    assert_eq!(from(9.0, false, prev), Some(6.0));
    assert_eq!(from(6.2, false, prev), Some(6.0));
    assert_eq!(from(3.0, false, prev), None);
    // Rolling, the marker just gone to is already behind.
    assert_eq!(from(6.2, true, prev), Some(3.0));
    assert_eq!(from(6.8, true, prev), Some(6.0));
}

/// Transpose moves by a semitone and is a step; at the end of its range it
/// answers that nothing happened.
///
/// Bites: with `true` answered always, the last one claimed to have moved.
#[test]
fn transpose_steps_and_stops_at_its_end() {
    let (_ctx, mut app) = desk("doors-transpose");
    let at = app.hist_at;
    assert!(app.control_press(&ControlName::Do(Action::TransposeUp)));
    assert_eq!((app.settings.transpose, app.hist_at), (1, at + 1));
    assert!(app.control_press(&ControlName::Do(Action::TransposeDown)));
    assert_eq!((app.settings.transpose, app.hist_at), (0, at + 2));
    app.settings.transpose = crate::settings::TRANSPOSE_MAX;
    assert!(!app.control_press(&ControlName::Do(Action::TransposeUp)));
}

/// **Tapping sets the tempo**, one step for each tap that moved it.
///
/// Bites: with the flag raised for a tap and nobody to settle it, the second
/// tap was no step.
#[test]
fn tapping_sets_the_tempo() {
    let (_ctx, mut app) = desk("doors-tap");
    app.apply_recorder_hit(BandHit::SetTempo(77.0));
    app.undo_reset();
    let tap = ControlName::Do(Action::Tap);
    assert!(app.control_press(&tap));
    assert_eq!((app.tap_times.len(), app.tempo_bpm()), (1, 77.0), "one tap is no tempo");
    let at = app.hist_at;
    assert!(app.control_press(&tap));
    assert_ne!(app.tempo_bpm(), 77.0, "two taps set nothing");
    assert_eq!(app.hist_at, at + 1);
    assert!(!app.controls.owed.tempo);
}

/// **A preset name on what has no presets to step says that nothing
/// happened**: an empty bay, somebody else's plugin, the drum pad and the FM
/// instrument, whose steps go through what their own windows show, and any
/// plugin of a frozen track. What does happen is `app_presets_tests.rs`'s to
/// prove.
///
/// Bites: with `tie_presets` answering `true` for all, a press that did nothing
/// was told as done.
#[test]
fn a_preset_name_with_nothing_to_step_says_so() {
    let (_ctx, mut app) = desk("doors-presets");
    let at = |track, bay| SeatBay::new(Node::Track(track), Rack::Chain(0), bay);
    let (hosted, fm) = (at(BASS, 1), at(BASS, 0));
    app.set_plugin(hosted, Some("/plugins/Hall.vst3"));
    app.set_plugin(fm, Some(dialogs::BUILTIN_PATH));
    let press = |app: &mut TangentApp, bay| {
        [ControlName::PresetNext(bay), ControlName::PresetPrev(bay)].map(|c| app.control_press(&c))
    };
    for (what, bay) in [("an empty bay", at(BASS, 3)), ("a hosted one", hosted), ("the FM", fm), ("the pads", at(DRUMS, 0))] {
        assert_eq!(press(&mut app, bay), [false; 2], "{what}");
    }
    for bay in [AMP_BAY, at(PIANO, 0)] {
        assert_eq!(press(&mut app, bay), [true; 2], "{bay}: fixture, it has presets");
    }
    for row in app.settings.rows.iter_mut() {
        row.frozen = Some(Frozen { path: "media/frozen.wav".to_owned(), len_s: 1.0 });
    }
    assert_eq!(press(&mut app, AMP_BAY), [false; 2], "on a frozen track");
}

/// **What a person reads in the list.** An assignment is named by the unit it
/// was made for, whatever stands in the bay now.
///
/// Bites: with `control_words` for an assignment, the one that waits was
/// named "Tangent EQ".
#[test]
fn the_words_are_a_persons() {
    use crate::control_name::{Source, Way};
    use ControlName as C;
    let (_ctx, mut app) = desk("doors-words");
    let verb = bus(&app, "Verb");
    let sum = bus(&app, "Sum");
    let treble = C::Param { bay: AMP_BAY, id: TREBLE };
    let sound = dialogs::KEYS_PATCH_NAMES[0].0;
    for (c, words) in [
        (C::Do(Action::Play), "Play".to_owned()),
        (C::Tempo, "Tempo".to_owned()),
        (C::Master, "Master, volume".to_owned()),
        (C::Strip(Node::Track(BASS), StripControl::Gain), "Bass, volume".to_owned()),
        (C::Strip(Node::Click, StripControl::Mute), "Click, mute".to_owned()),
        (C::Send { from: Node::Track(BASS), to: verb }, "Bass, send to Verb".to_owned()),
        (C::Route { from: Node::Track(GUITAR), to: sum }, "Guitar, level into Sum".to_owned()),
        (treble, "Tangent Amp on Guitar, treble".to_owned()),
        (C::Bypass(AMP_BAY), "Tangent Amp on Guitar, bypass".to_owned()),
        (C::PresetNext(AMP_BAY), "Tangent Amp on Guitar, next preset".to_owned()),
        (C::Keys { track: PIANO, sound: 0, knob: 2 }, format!("Tangent Keys on Piano, {sound}, decay")),
        (C::Pad { track: DRUMS, pad: KICK, knob: PadKnob::Tune }, "Drums, pad C2, tune".to_owned()),
        (
            C::Strip(Node::Track(TrackId(9_999)), StripControl::Pan),
            "a removed track, pan".to_owned(),
        ),
    ] {
        assert_eq!(app.control_words(&c), words);
    }
    app.settings.rows[0].name.clear();
    assert_eq!(app.control_words(&C::Strip(Node::Track(BASS), StripControl::Solo)), "Track 1, solo");
    let all = levels(&app).into_iter().chain(switches(&app)).chain(Action::ALL.iter().map(|a| C::Do(*a)));
    let mut said: Vec<String> = all.map(|c| app.control_words(&c)).collect();
    let dash = char::from_u32(0x2014).expect("a dash");
    assert!(said.iter().all(|w| !w.is_empty() && !w.contains(dash)), "{said:?}");
    // The two switches among the actions are in both lists.
    let two = [C::Do(Action::Metronome), C::Do(Action::Snap)].map(|c| app.control_words(&c));
    said.sort();
    let double: Vec<&String> = said.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
    assert!(double.iter().all(|w| two.contains(w)), "two controls read the same: {double:?}");

    let mut a = Assignment::new("Knobs", 0, Source::Cc(21), treble, Way::Pickup);
    a.tenant = AMP.to_owned();
    assert_eq!(app.assignment_words(&a), "Tangent Amp on Guitar, treble");
    app.settings.plugins.insert(AMP_BAY, "@tangent-eq".to_owned());
    assert_eq!(app.assignment_words(&a), "Tangent Amp on Guitar, parameter 0", "the list names whoever is there now");
    assert_eq!(app.control_words(&treble), "Tangent EQ on Guitar, parameter 0");
}
