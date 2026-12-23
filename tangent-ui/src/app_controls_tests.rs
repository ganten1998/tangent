//! **A controller, from its message to the undo step it leaves**, and the
//! lists of what is assigned, through the app's own gestures. A child of
//! `app_controls`, so it can put other doors in the place of the app's
//! (`Doors`) and say what time it is.
//!
//! The doors here are the plainest that will do: a track's fader and mute,
//! the tempo through `retime_arrangement`, and a bay's bypass. What each of
//! the real ones does is `control_doors.rs`'s to prove.
//!
//! No test opens a port, a device or a window, and none reaches a real home.

use super::super::tests::project_scratch;
use super::super::*;
use super::{Doors, HAND, REST};
use crate::control_brain::Learnt;
use crate::control_map::{ControlList, Entry};
use crate::control_name::{Action, Assignment, ControlName, Encoder, Source, StripControl, Way};
use crate::desk_id::{Node, Rack, SeatBay, TrackId};
use crate::desk_model::{RowKind, TrackRow};
use crate::recorder::Column;
use crate::settings::ResetScope;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The desktop's capabilities without the settings file.
const QUIET: Caps = Caps { persist_global_settings: false, ..Caps::DESKTOP };

thread_local! {
    /// How often Play was pressed in this test.
    static PLAYED: Cell<u32> = const { Cell::new(0) };
}

const DOORS: Doors = Doors { read, set, press };

fn read(app: &TangentApp, c: &ControlName) -> Option<f32> {
    let row = |node: Node| app.row(app.row_of(node.track()?)?);
    match *c {
        ControlName::Tempo => Some(((app.settings.record_export.tempo_bpm - 60.0) / 120.0) as f32),
        ControlName::Strip(node, StripControl::Gain) => Some(recorder::gain_to_fader(row(node)?.gain as f32)),
        ControlName::Strip(node, StripControl::Mute) => Some(f32::from(u8::from(row(node)?.mute))),
        ControlName::Bypass(bay) => app.plugin(bay).map(|_| f32::from(u8::from(app.settings.bypass.contains(&bay)))),
        _ => None,
    }
}

fn set(app: &mut TangentApp, c: &ControlName, v: f32) -> bool {
    match *c {
        ControlName::Tempo => {
            let old = app.settings.record_export.tempo_bpm;
            let new = 60.0 + 120.0 * f64::from(v);
            app.settings.record_export.tempo_bpm = new;
            app.retime_arrangement(old, new);
        }
        ControlName::Strip(Node::Track(id), StripControl::Gain) => {
            let Some(row) = app.row_of(id).and_then(|n| app.row_mut(n)) else { return false };
            row.gain = f64::from(recorder::fader_to_gain(v));
        }
        _ => return false,
    }
    app.save_settings_soon();
    true
}

/// A door that commits on the way, as a panel's own would.
fn press(app: &mut TangentApp, c: &ControlName) -> bool {
    match *c {
        ControlName::Do(Action::Play) => PLAYED.with(|n| n.set(n.get() + 1)),
        ControlName::Strip(Node::Track(id), StripControl::Mute) => {
            let Some(row) = app.row_of(id).and_then(|n| app.row_mut(n)) else { return false };
            row.mute = !row.mute;
            app.undo_commit();
            if let Some(row) = app.row_of(id).and_then(|n| app.row_mut(n)) {
                row.theory = !row.theory;
            }
            app.undo_commit();
        }
        ControlName::Bypass(bay) if app.plugin(bay).is_some() => {
            let on = app.settings.bypass.contains(&bay);
            app.set_bay_bypass(bay, !on);
        }
        _ => return false,
    }
    true
}

/// Two controllers that are plugged in, and no port behind them.
struct Ports;

impl MidiPorts for Ports {
    fn list(&self) -> Vec<String> {
        self.source_slots()
    }
    fn open_set(&mut self, _: &[String], _: mpsc::Sender<MidiEvent>) -> Vec<(String, String)> {
        Vec::new()
    }
    fn open_ports(&self) -> Vec<String> {
        self.source_slots()
    }
    fn source_slots(&self) -> Vec<String> {
        vec!["Knobs".to_owned(), "Pads".to_owned()]
    }
}

fn name(s: &str) -> ControlName {
    s.parse().expect("a control")
}

/// Controller `n` of the first device on `target`, for the plugin `tenant`.
fn knob(n: u8, target: &str, tenant: &str, way: Way) -> Assignment {
    let mut a = Assignment::new("Knobs", 0, Source::Cc(n), name(target), way);
    a.tenant = tenant.to_owned();
    a
}

/// **A desk of three MIDI tracks**, ids from 500 so that none is the row it
/// stands on, with a clip on the first, and `list` assigned.
fn app_with(tag: &str, list: Vec<Assignment>) -> (egui::Context, TangentApp) {
    let mut s = Settings { show_welcome: false, ..Settings::default() };
    s.plugins.clear();
    s.bypass.clear();
    s.routes = crate::routing::Routes::default();
    s.insert_keys = crate::routing::KeyEdges::default();
    s.rows = (0..3)
        .map(|k| {
            let mut r = TrackRow::vacant(TrackId(500 + k));
            r.kind = Some(RowKind::Midi);
            r.added = true;
            r.name = format!("T{k}");
            r
        })
        .collect();
    s.next_track_id = 503;
    s.arm_unsaid = false;
    let ctx = egui::Context::default();
    let mut app = TangentApp::with_license(&ctx, s, QUIET, tiers::free(tag));
    app.dialog = None;
    app.set_ports(Some(Box::new(Ports)));
    app.arrangement.add_clip(crate::arrangement::ArrClip {
        kind: crate::arrangement::ClipKind::Midi,
        lane: 0,
        start_s: 4.0,
        len_s: 2.0,
        ..Default::default()
    });
    for a in list {
        app.assign_control(a);
    }
    app.control_table().fill(app.controls.map.iter().map(|a| (0, a.channel, a.source)).collect::<Vec<_>>());
    app.commit_view_change();
    app.undo_reset();
    (ctx, app)
}

/// What the host does with one frame's messages.
fn frame(ctx: &egui::Context, app: &mut TangentApp, bytes: &[[u8; 3]], now: Instant) {
    for b in bytes {
        app.hear_control(0, 1, b);
    }
    app.move_controls_through(ctx, DOORS, now);
}

const fn cc(n: u8, v: u8) -> [u8; 3] {
    [0xB0, n, v]
}

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The project's list, as the file has it.
fn project_list(app: &TangentApp) -> Vec<String> {
    app.settings.desk_midi_controls.iter().map(|a| format!("{} {}", a.source, a.target)).collect()
}

// ── One movement, one step ──────────────────────────────────────────────────

/// **A sweep is one undo step**, taken 600 ms after its last value and no
/// sooner, whichever control it is; the tempo's too, which carries the
/// timeline's clips with it and saves at once when anybody else moves it.
///
/// Bites, each undone alone: with [`super::Controls::moves_tempo`] always
/// false the document's desk was written anew at the first value; with the
/// undo step taken at the end of each frame the fader's first value was a
/// step; with `REST` at zero it was one too.
#[test]
fn a_sweep_is_one_undo_step_and_so_is_the_tempos() {
    for target in ["t500:gain", "band:tempo"] {
        let (ctx, mut app) = app_with("controls-sweep", vec![knob(21, target, "", Way::Jump)]);
        let c = name(target);
        let (before, at) = (read(&app, &c), app.hist_at);
        // The whole desk copied into the document, which the tempo's save
        // does: due once, when the movement is over.
        let written = |app: &TangentApp| app.arrangement.desk.as_ref().map(|d| d.tempo_bpm);
        let was_written = written(&app);
        let t0 = Instant::now();
        let mut last = t0;
        for v in 0..=127u8 {
            last = t0 + ms(16 * u64::from(v));
            frame(&ctx, &mut app, &[cc(21, v)], last);
            // The end of the frame that draws it.
            app.rest_controls_at(&ctx, last + ms(8));
            app.commit_view_change();
            assert_eq!(app.hist_at, at, "{target}: value {v} was a step of its own");
            assert!(app.controls.moving(), "{target}: it was over at {v}");
            assert_eq!(written(&app), was_written, "{target}: value {v} was saved by itself");
        }
        assert_eq!(read(&app, &c).map(|v| (v * 1000.0).round()), Some(1000.0), "{target}: it did not get there");
        assert!(app.project_dirty(), "{target}: a sweep left the project unchanged");
        app.rest_controls_at(&ctx, last + REST - ms(1));
        assert_eq!((app.hist_at, app.controls.moving()), (at, true), "{target}: over too soon");
        app.settings_save_at.set(None);
        app.rest_controls_at(&ctx, last + REST);
        app.commit_view_change();
        assert_eq!((app.hist_at, app.controls.moving()), (at + 1, false), "{target}: not one step");
        assert!(app.settings_save_at.get().is_some(), "{target}: it was not saved");
        if c == ControlName::Tempo {
            assert_eq!(written(&app), Some(app.settings.record_export.tempo_bpm), "the tempo's save never came");
        }

        app.undo();
        assert_eq!((app.hist_at, read(&app, &c)), (at, before), "{target}: one step back is not the start");
        assert!((app.arrangement.clips[0].start_s - 4.0).abs() < 1.0e-9, "{target}: the clip stayed where the tempo put it");
        app.redo();
        assert_eq!(read(&app, &c).map(|v| (v * 1000.0).round()), Some(1000.0), "{target}: the way forward");
    }
}

/// An idle window draws no frame, so the one in which a movement is over has
/// to be asked for, and so has the one that draws what a knob did.
///
/// Bites: without the `request_repaint_after` in `rest_controls_at` nothing
/// was asked for at all; without the `request_repaint` in
/// `move_controls_through` the second half found the same.
#[test]
fn the_frame_in_which_a_movement_ends_is_asked_for() {
    let (ctx, mut app) = app_with("controls-frame", vec![knob(21, "t500:gain", "", Way::Jump)]);
    let wait = |ctx: &egui::Context, f: &mut dyn FnMut(&egui::Context)| {
        ctx.run(egui::RawInput::default(), |ctx| f(ctx)).viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    let settle = |ctx: &egui::Context| {
        for _ in 0..4 {
            wait(ctx, &mut |_| {});
        }
        assert_eq!(wait(ctx, &mut |_| {}), Duration::MAX, "fixture: the window is not idle");
    };
    settle(&ctx);
    let t0 = Instant::now();
    let drawn = wait(&ctx, &mut |ctx| frame(ctx, &mut app, &[cc(21, 40)], t0));
    assert_eq!(drawn, Duration::ZERO, "nothing would draw what the knob did");
    settle(&ctx);
    let after = wait(&ctx, &mut |ctx| app.rest_controls_at(ctx, t0 + ms(100)));
    assert!(after > ms(400) && after <= ms(500), "the end of the movement is asked for in {after:?}");
    app.rest_controls_at(&ctx, t0 + REST);
    settle(&ctx);
    assert_eq!(wait(&ctx, &mut |ctx| app.rest_controls_at(ctx, t0 + REST)), Duration::MAX, "it goes on asking");
}

/// Bites: without `controls.moving()` in `commit_view_change`, the grid's
/// change kept the fader half-way as a step.
#[test]
fn what_else_changes_during_a_movement_waits_for_it() {
    let (ctx, mut app) = app_with("controls-view", vec![knob(21, "t500:gain", "", Way::Jump)]);
    let at = app.hist_at;
    let t0 = Instant::now();
    frame(&ctx, &mut app, &[cc(21, 40)], t0);
    app.settings.arr_grid_exp -= 1;
    app.commit_view_change();
    assert_eq!(app.hist_at, at);
    frame(&ctx, &mut app, &[cc(21, 90)], t0 + ms(100));
    app.rest_controls_at(&ctx, t0 + ms(100) + REST);
    app.commit_view_change();
    assert_eq!(app.hist_at, at + 1);

    // And a movement waits for a hand, whose drag is one step at its release.
    frame(&ctx, &mut app, &[cc(21, 20)], t0 + ms(2000));
    app.met_drag = true;
    app.rest_controls_at(&ctx, t0 + ms(9000));
    assert_eq!((app.hist_at, app.controls.moving()), (at + 1, true), "the hand's drag was cut in two");
    app.met_drag = false;
    app.rest_controls_at(&ctx, t0 + ms(9100));
    assert_eq!((app.hist_at, app.controls.moving()), (at + 2, false));
}

/// Undo in the middle of a sweep takes the sweep back, and the knob, which
/// is somewhere else now, does not bring it in again.
///
/// Bites, each undone alone: without `end_movement` in `undo`, the movement
/// was still open after it had been taken back; without it in `redo`, redo
/// threw the second sweep away for the step ahead of it.
#[test]
fn undo_during_a_sweep_takes_the_sweep_back() {
    let (ctx, mut app) = app_with("controls-undo", vec![knob(21, "t500:gain", "", Way::Pickup)]);
    let c = name("t500:gain");
    let (before, at) = (read(&app, &c).expect("a fader"), app.hist_at);
    let from = (before * 127.0).round() as u8;
    let t0 = Instant::now();
    let down = |ctx: &egui::Context, app: &mut TangentApp, to: u8| {
        for v in (to..=from).rev() {
            frame(ctx, app, &[cc(21, v)], t0);
        }
        assert!(read(app, &c).is_some_and(|v| v < 0.25), "fixture: the knob did not take hold");
    };
    down(&ctx, &mut app, 30);
    app.undo();
    assert_eq!((app.hist_at, read(&app, &c), app.controls.moving()), (at, Some(before), false));
    frame(&ctx, &mut app, &[cc(21, 29)], t0 + ms(20));
    assert_eq!(read(&app, &c), Some(before), "the knob took the control back after the undo");
    assert!(app.control_waiting(&c).is_some_and(|v| v < 0.25), "nothing says where the knob is");
    app.rest_controls_at(&ctx, t0 + ms(5000));
    assert_eq!(app.history.len(), at + 2);

    // A step lies ahead. A new sweep takes its place, as any edit does.
    frame(&ctx, &mut app, &[cc(21, from)], t0);
    down(&ctx, &mut app, 10);
    let swept = read(&app, &c);
    app.redo();
    assert_eq!((app.hist_at, read(&app, &c)), (at + 1, swept), "redo threw a sweep away");
}

/// Bites, each undone alone: without `hand_is_on` in `do_deeds`, the
/// controller moved each of them under the hand; without `note_the_hand` in
/// `apply_dialog_action`, no window's knob was ever held.
#[test]
fn a_hand_on_a_control_keeps_it() {
    let list = vec![knob(21, "t500:gain", "", Way::Jump), knob(22, "band:tempo", "", Way::Jump)];
    let (ctx, mut app) = app_with("controls-hand", list);
    let t0 = Instant::now();
    let stands = |app: &TangentApp| (read(app, &name("t500:gain")), read(app, &name("band:tempo")));
    let before = stands(&app);
    let both = |ctx: &egui::Context, app: &mut TangentApp| frame(ctx, app, &[cc(21, 9), cc(22, 9)], t0);
    app.mixer_grab = Some(MixerGrab {
        hit: crate::mixer_panel::Hit::Fader(Column::Track(0)),
        from: Pos2::ZERO,
        moved: true,
        from_value: 0.0,
    });
    app.met_drag = true;
    both(&ctx, &mut app);
    assert_eq!(stands(&app), before);
    assert!(!app.controls.moving(), "nothing moved and a movement is open");
    app.mixer_grab = None;
    app.arr_drag = Some(ArrDrag::Gain { lane: Column::Track(0), from_y: 0.0, from: 0.0 });
    app.met_drag = false;
    app.grabbed = Some(Grab {
        hit: recorder_panel::Hit::SetTempo(0.4),
        from: Pos2::ZERO,
        moved: true,
        from_value: 0.0,
    });
    both(&ctx, &mut app);
    assert_eq!(stands(&app), before);
    // The hand on another track's fader is on another control.
    app.arr_drag = Some(ArrDrag::Gain { lane: Column::Track(1), from_y: 0.0, from: 0.0 });
    app.grabbed = None;
    both(&ctx, &mut app);
    assert!(stands(&app).0 != before.0 && stands(&app).1 != before.1);

    // A plugin's window says each move and not that the hand is still there.
    let bay = SeatBay::new(Node::Master, Rack::Chain(0), 0);
    app.apply_dialog_action(DialogAction::SetInsertParam { bay, id: 3, value: 0.5 });
    app.apply_dialog_action(DialogAction::SetKeysParam { slot: 0, knob: 2, value: 0.5, done: false, double: false });
    let now = Instant::now();
    let keys = ControlName::Keys { track: TrackId(500), sound: app.keys_patch_of(0) as u8, knob: 2 };
    for c in [ControlName::Param { bay, id: 3 }, keys] {
        assert!(app.hand_is_on(&c, now), "{c}");
        assert!(!app.hand_is_on(&c, now + HAND), "{c}: held for ever");
    }
    assert!(!app.hand_is_on(&ControlName::Param { bay, id: 4 }, now));
}

/// A knob nobody listens to may be turned meanwhile, so where it stood is no
/// place it can have come from: the control does not leap to it.
///
/// Bites: without `listen_only_to` in `renew_the_control_table`, the first
/// message of the knob that was assigned again passed the control.
#[test]
fn a_knob_that_was_not_listened_to_has_no_place() {
    let a = knob(21, "t500:gain", "", Way::Pickup);
    let (ctx, mut app) = app_with("controls-deaf", vec![a.clone()]);
    let c = name("t500:gain");
    let before = read(&app, &c);
    frame(&ctx, &mut app, &[cc(21, 0)], Instant::now());
    assert!(app.unassign_control(&a));
    app.assign_control(a);
    frame(&ctx, &mut app, &[cc(21, 127)], Instant::now());
    assert_eq!(read(&app, &c), before);
    // From here on it has one.
    frame(&ctx, &mut app, &[cc(21, 0)], Instant::now());
    assert_eq!(read(&app, &c), Some(0.0));
}

/// Bites, each undone alone: with no hold raised in `do_deeds` the mute was
/// two steps; without the commit at its end it was none; without the question
/// asked, Play was pressed behind the window.
#[test]
fn a_press_is_a_step_and_none_is_pressed_behind_a_question() {
    let list = vec![
        knob(21, "t500:mute", "", Way::Press),
        knob(22, "do:play", "", Way::Press),
        knob(23, "t500:gain", "", Way::Jump),
    ];
    let (ctx, mut app) = app_with("controls-press", list);
    let (at, t0) = (app.hist_at, Instant::now());
    let mute = |app: &TangentApp| app.settings.rows[0].mute;
    frame(&ctx, &mut app, &[cc(21, 127)], t0);
    assert_eq!((mute(&app), app.hist_at, app.undo_hold), (true, at + 1, 0));
    frame(&ctx, &mut app, &[cc(21, 0), cc(21, 127), cc(21, 0), cc(21, 127), cc(22, 127), cc(22, 0), cc(22, 127)], t0);
    assert_eq!((mute(&app), PLAYED.get()), (true, 2), "a press inside one frame was lost");
    app.undo();
    assert!(!mute(&app));

    // Part of the movement it is made in.
    let at = app.hist_at;
    frame(&ctx, &mut app, &[cc(23, 60)], t0);
    frame(&ctx, &mut app, &[cc(21, 0), cc(21, 127)], t0);
    frame(&ctx, &mut app, &[cc(23, 70)], t0);
    assert_eq!((mute(&app), app.hist_at), (true, at));
    app.rest_controls_at(&ctx, t0 + REST);
    assert_eq!(app.hist_at, at + 1);

    app.dialog = Some(Dialog::Cheated);
    assert!(app.question_up(), "fixture: this asks nothing");
    let gain = read(&app, &name("t500:gain"));
    frame(&ctx, &mut app, &[cc(22, 0), cc(22, 127), cc(21, 0), cc(21, 127), cc(23, 10)], t0 + REST);
    assert_eq!((mute(&app), PLAYED.get()), (true, 2), "a button worked behind a question");
    assert_ne!(read(&app, &name("t500:gain")), gain, "a fader is no answer to a question");
}

// ── The lists follow ────────────────────────────────────────────────────────

/// Bites: with the assignment kept by its row instead of its track (a name
/// made from the row's place), the knob moved the track that had come to
/// stand there.
#[test]
fn an_assignment_follows_its_track_through_a_reorder() {
    let (ctx, mut app) = app_with("controls-reorder", vec![knob(21, "t500:gain", "", Way::Jump)]);
    app.reorder_channels(&[2, 0, 1]);
    assert_eq!(app.row_of(TrackId(500)), Some(1), "fixture: the track did not move");
    frame(&ctx, &mut app, &[cc(21, 0)], Instant::now());
    let silent: Vec<&str> = app.settings.rows.iter().filter(|r| r.gain == 0.0).map(|r| r.name.as_str()).collect();
    assert_eq!(silent, ["T0"]);
    assert_eq!(project_list(&app), ["cc:21 t500:gain"]);
}

/// **A plugin carried to another bay takes its knobs along**, and one that
/// waits in that bay for a third plugin stays: in the bays' trade and in the
/// pads', one step each, and back and forth with undo and redo.
///
/// Bites, each undone alone: without `controls_follow` in `trade_bays` the
/// knobs stayed, and in `swap_pads` too; with the tenant not asked the one
/// that waits went along; with it put after the commit, redo brought the
/// list of before the trade.
#[test]
fn an_assignment_follows_its_plugin_to_another_bay() {
    let bay = |s: &str| s.parse::<SeatBay>().expect("a bay");
    let list = vec![
        knob(21, "t500-c0-b1:bypass", "@tangent-comp", Way::Press),
        knob(22, "t501-c0-b0:p:3", "@tangent-tape", Way::Pickup),
        knob(23, "t500-c0-b1:p:3", "@tangent-eq", Way::Pickup),
        knob(24, "t501:gain", "", Way::Pickup),
    ];
    let (ctx, mut app) = app_with("controls-trade", list);
    app.settings.plugins.insert(bay("t500-c0-b1"), "@tangent-comp".into());
    app.settings.plugins.insert(bay("t501-c0-b0"), "@tangent-tape".into());
    app.undo_reset();
    let before = project_list(&app);
    let after =
        ["cc:21 t501-c0-b0:bypass", "cc:22 t500-c0-b1:p:3", "cc:23 t500-c0-b1:p:3", "cc:24 t501:gain"];
    let at = app.hist_at;
    app.trade_bays(bay("t500-c0-b1"), bay("t501-c0-b0"));
    assert_eq!(project_list(&app), after);
    assert_eq!(app.hist_at, at + 1, "the trade is not one step");
    // And works there.
    frame(&ctx, &mut app, &[cc(21, 127)], Instant::now());
    assert!(app.settings.bypass.contains(&bay("t501-c0-b0")), "the button did not go with its plugin");
    app.undo();
    app.undo();
    assert_eq!((project_list(&app), app.hist_at), (before, at));
    app.redo();
    assert_eq!(project_list(&app), after);
    app.controls_sentinel();

    // A pad's own bays, on the drum panel's track.
    let owner = app.drumpad_track();
    let pad = |n| SeatBay::new(Node::Track(owner), Rack::Pad(n), 0);
    app.settings.plugins.insert(pad(36), "@tangent-comp".into());
    app.assign_control(Assignment {
        tenant: "@tangent-comp".into(),
        ..Assignment::new("Knobs", 0, Source::Cc(30), ControlName::Bypass(pad(36)), Way::Press)
    });
    let there = |app: &TangentApp| app.settings.desk_midi_controls.iter().last().map(|a| a.target);
    assert_eq!(there(&app), Some(ControlName::Bypass(pad(36))));
    app.swap_pads(36, 38);
    assert_eq!(there(&app), Some(ControlName::Bypass(pad(38))), "the knob stayed on the other pad");
    app.undo();
    assert_eq!(there(&app), Some(ControlName::Bypass(pad(36))));
}

/// Bites, each undone alone: with any plugin taken for the tenant, the button
/// that was made for the first bypassed the second; with the tenant left out
/// of `same_pair`, the second one's button took the place of the first one's.
#[test]
fn an_assignment_waits_for_its_plugin_and_wakes_when_it_is_back() {
    let bay: SeatBay = "t500-c0-b1".parse().expect("a bay");
    let (ctx, mut app) =
        app_with("controls-wait", vec![knob(21, "t500-c0-b1:bypass", "@tangent-comp", Way::Press)]);
    let list = project_list(&app);
    let c = ControlName::Bypass(bay);
    for (path, works) in [
        (Some("@tangent-comp"), true),
        (Some("@tangent-tape"), false),
        (None, false),
        (Some("@tangent-comp"), true),
    ] {
        app.set_plugin(bay, path);
        frame(&ctx, &mut app, &[cc(21, 0), cc(21, 127)], Instant::now());
        assert_eq!(app.settings.bypass.contains(&bay), works, "{path:?}");
        assert_eq!(app.controls_on(&c).len(), usize::from(works), "{path:?}: its badge");
        assert_eq!(project_list(&app), list, "{path:?}: the list was changed");
    }
    // A knob for the second plugin, while the first one's waits: both stay.
    app.set_plugin(bay, Some("@tangent-tape"));
    app.assign_control(knob(21, "t500-c0-b1:bypass", "@tangent-tape", Way::Press));
    assert_eq!(app.settings.desk_midi_controls.iter().count(), 2);
}

/// Bites: with the assignments of a removed track taken out of the list, and
/// the list left out of the moment, undo brought back a track without them.
#[test]
fn an_assignment_comes_back_with_its_track() {
    let (ctx, mut app) = app_with("controls-remove", vec![knob(21, "t500:mute", "", Way::Press)]);
    app.remove_channel(0);
    assert_eq!(app.row_of(TrackId(500)), None, "fixture: the track is still there");
    frame(&ctx, &mut app, &[cc(21, 127), cc(21, 0)], Instant::now());
    assert!(app.settings.rows.iter().all(|r| !r.mute), "the knob moved another track");
    app.undo();
    frame(&ctx, &mut app, &[cc(21, 127)], Instant::now());
    assert!(app.settings.rows[0].mute);
}

/// **A row that gets a new id is the same row**, and every kind of name that
/// holds a track is taken across.
///
/// Bites: without the line in `retarget_row`, all of them named a track that
/// was not there.
#[test]
fn an_assignment_follows_its_row_to_a_new_id() {
    let targets = [
        "t500:gain",
        "t501:send:t500",
        "t500:route:t501",
        "t500-c0-b1:p:3",
        "t500:keys:2:5",
        "t500:pad:36:gain",
    ];
    let list = targets.iter().zip(30..).map(|(t, n)| knob(n, t, "", Way::Pickup)).collect();
    let (_ctx, mut app) = app_with("controls-rekey", list);
    app.mint_row_id(0);
    let id = app.settings.rows[0].id;
    assert_ne!(id, TrackId(500), "fixture: the row kept its id");
    let want: Vec<String> =
        targets.iter().zip(30..).map(|(t, n)| format!("cc:{n} {}", t.replace("t500", &id.to_string()))).collect();
    assert_eq!(project_list(&app), want);
    app.controls_sentinel();
}

// ── The lists are kept ──────────────────────────────────────────────────────

/// **Each project has its own list and the app has one for all of them**:
/// one with none has none after one that has; an older build's file has none;
/// a document without a desk has none; and what this build cannot read is in
/// the file again after a save.
///
/// Bites, each undone alone: with the list left out of `apply_desk_snapshot`
/// the project that has one opened with none, and so with it left out of the
/// document's reader; without `forget_controls` in `undo_reset` a knob was
/// still in the middle of the last project; with the list left out of
/// `inhabit_document` the document without a desk did; with the reader
/// dropping what it cannot read, the save lost the entry; with `adopt_controls`
/// left out of the constructor, a launch did not take the list into use.
#[test]
fn a_project_opens_with_its_own_assignments_and_no_others() {
    let root = project_scratch("controls-open");
    let (ctx, mut app) = app_with("controls-open", vec![knob(20, "band:tempo", "", Way::Pickup)]);
    let write = |name: &str, desk: Option<serde_json::Value>| {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("media")).expect("a project folder");
        let doc = crate::arrangement::doc_in(&dir);
        let mut arr = crate::arrangement::Arrangement::default();
        arr.desk = Some(TangentApp::template_desk());
        arr.save_to(&doc);
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&doc).expect("the document")).expect("json");
        assert!(v["desk"].get("midi_controls").is_none(), "a project without a list was written with one");
        match desk {
            Some(list) => v["desk"]["midi_controls"] = list,
            None if name == "Bare" => drop(v.as_object_mut().and_then(|m| m.shift_remove("desk"))),
            None => {}
        }
        std::fs::write(&doc, v.to_string()).expect("write");
        doc
    };
    let later = serde_json::json!({ "device": "Knobs", "target": "t1:warmth", "curve": [0, 1] });
    let with = write("With", Some(serde_json::json!([knob(21, "t1:gain", "", Way::Jump).to_value(), later])));
    let (without, bare) = (write("Without", None), write("Bare", None));

    for other in [&without, &bare] {
        app.open_project(&with);
        assert_eq!(project_list(&app), ["cc:21 t1:gain"]);
        assert!(!app.project_dirty(), "a project was changed by being opened");
        app.controls_sentinel();
        // A knob that has hold of something in it.
        app.control_table().fill([(0, 0, Source::Cc(21))]);
        frame(&ctx, &mut app, &[cc(21, 40)], Instant::now());
        app.open_project(other);
        assert!(app.settings.desk_midi_controls.is_empty(), "{}: the last project's", other.display());
        assert!(!app.controls.moving(), "a knob is still moving the last project");
        assert_eq!(app.settings.midi_controls.iter().count(), 1, "the app's own list went with a project");
        app.controls_sentinel();
    }

    app.open_project(&with);
    app.assign_control(knob(22, "t2:gain", "", Way::Jump));
    assert!(app.project_dirty(), "an assignment is no change to the project");
    app.save_project_doc();
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&with).expect("the document")).expect("json");
    assert_eq!(saved["desk"]["midi_controls"][1], later, "an entry of a later build was lost by a save");
    assert_eq!(saved["desk"]["midi_controls"].as_array().map(Vec::len), Some(3));

    // A launch goes on from the settings, which are the open project's desk.
    let next = TangentApp::with_license(&ctx, app.settings.clone(), QUIET, tiers::free("controls-open"));
    next.controls_sentinel();
    assert_eq!(next.controls.map.project.entries().len(), 3);
    assert!(matches!(next.controls.map.project.entries()[1], Entry::Idle(_)));
    let _ = std::fs::remove_dir_all(&root);
}

/// Bites, each undone alone: without `adopt_controls` in `reset_settings`,
/// the knobs still worked from the list of before; without the lines in
/// `Settings::take_desk` and `take_devices`, each reset left its list.
#[test]
fn a_reset_takes_the_list_that_belongs_to_it() {
    let list = || vec![knob(20, "band:tempo", "", Way::Jump), knob(21, "t500:gain", "", Way::Jump)];
    for (scope, app_left, project_left) in
        [(ResetScope::Desk, 1, 0), (ResetScope::Devices, 0, 1), (ResetScope::Colours, 1, 1)]
    {
        let (ctx, mut app) = app_with("controls-reset", list());
        app.reset_settings(&ctx, scope);
        app.controls_sentinel();
        let map = &app.controls.map;
        assert_eq!((map.app.iter().count(), map.project.iter().count()), (app_left, project_left), "{scope:?}");
    }
}

// ── Assigning ───────────────────────────────────────────────────────────────

/// **Pick and turn, in either order**, and nothing moves meanwhile. One undo
/// step an assignment, however often its knob is turned to show what it is.
///
/// Bites, each undone alone: with the step taken in `give_control` the
/// encoder left two before it was known; with the messages given to the doors
/// too the fader moved, and that was a step; without `learn_anew` in `pick_control` the knob that was on the
/// first control could not be put on the second.
#[test]
fn a_person_assigns_by_picking_and_turning_in_either_order() {
    let (ctx, mut app) = app_with("controls-assign", vec![knob(21, "t500:gain", "", Way::Jump)]);
    let (at, t0) = (app.hist_at, Instant::now());
    let gain = read(&app, &name("t500:gain"));
    let turn = |app: &mut TangentApp, n: u8, values: &[u8]| {
        for v in values {
            frame(&ctx, app, &[cc(n, *v)], t0);
        }
    };
    app.start_assigning();
    app.pick_control(name("t501:gain"));
    turn(&mut app, 40, &[127, 127, 1, 1]);
    assert_eq!(app.hist_at, at, "a step before it is known what the knob is");
    let on = |app: &TangentApp, t: &str| app.controls_on(&name(t)).iter().map(|a| (a.source, a.way)).collect::<Vec<_>>();
    assert_eq!(on(&app, "t501:gain"), [(Source::Cc(40), Way::Relative(Encoder::Twos))]);
    // The next knob, and then its control.
    turn(&mut app, 21, &[60, 70]);
    assert_eq!(app.assigning().and_then(|a| a.turned()).map(|l: &Learnt| l.source), Some(Source::Cc(21)));
    app.pick_control(name("t502:gain"));
    assert_eq!(app.hist_at, at + 1, "the first assignment is not one step");
    assert_eq!(on(&app, "t502:gain"), [(Source::Cc(21), Way::Pickup)]);
    // The same knob on another control as well.
    app.pick_control(name("t502:pan"));
    turn(&mut app, 21, &[80, 90]);
    assert_eq!(on(&app, "t502:pan"), [(Source::Cc(21), Way::Pickup)]);
    app.stop_assigning();
    assert_eq!(app.hist_at, at + 3);
    assert_eq!(read(&app, &name("t500:gain")), gain, "a knob moved something while it was being assigned");
    assert!(app.assigning().is_none());
    for left in [3, 2, 1] {
        assert_eq!(app.settings.desk_midi_controls.iter().count(), left + 1);
        app.undo();
        app.controls_sentinel();
    }
    assert_eq!((project_list(&app), app.hist_at), (vec!["cc:21 t500:gain".to_owned()], at));

    // Undo while the pick stands takes the assignment and leaves the pick.
    app.start_assigning();
    app.pick_control(name("t501:gain"));
    turn(&mut app, 41, &[10, 20]);
    assert!(app.assigning().is_some_and(|a| a.made().is_some()));
    app.undo();
    assert!(app.assigning().is_some_and(|a| a.made().is_none() && a.picked().is_some()));
}

/// Bites: with an encoder let onto an action the list held one that can do
/// nothing; with the range not taken along, the second go lost it.
#[test]
fn a_knob_that_cannot_work_a_control_is_not_put_on_it() {
    let (ctx, mut app) = app_with("controls-refuse", Vec::new());
    let turn = |app: &mut TangentApp, n: u8, values: &[u8]| {
        for v in values {
            frame(&ctx, app, &[cc(n, *v)], Instant::now());
        }
    };
    app.start_assigning();
    app.pick_control(name("do:play"));
    // Taken for a button at first.
    turn(&mut app, 40, &[127]);
    assert_eq!(app.settings.midi_controls.iter().count(), 1);
    turn(&mut app, 40, &[127, 1, 1]);
    assert!(app.settings.midi_controls.is_empty(), "Play has an encoder on it");
    assert!(app.assigning().is_some_and(|a| a.refused() && a.picked() == Some(name("do:play"))));
    turn(&mut app, 41, &[127]);
    assert_eq!(app.settings.midi_controls.iter().map(|a| (a.source, a.way)).collect::<Vec<_>>(), [(Source::Cc(41), Way::Press)]);
    // An empty bay has nothing to assign.
    app.pick_control(name("t500-c0-b1:p:3"));
    turn(&mut app, 42, &[10, 20]);
    assert!(app.assigning().is_some_and(|a| a.refused()) && app.settings.desk_midi_controls.is_empty());
    // A switch follows a knob and is pressed by a button; and a range that
    // was set stays when the knob is put there again.
    app.pick_control(name("t500:mute"));
    turn(&mut app, 43, &[10, 20]);
    let first = app.controls_on(&name("t500:mute"))[0].clone();
    assert_eq!(first.way, Way::Follow);
    app.assign_control(Assignment { from: 1.0, to: 0.0, ..first });
    app.pick_control(name("t500:mute"));
    turn(&mut app, 43, &[30, 40]);
    let again: Vec<(f32, f32)> = app.controls_on(&name("t500:mute")).iter().map(|a| (a.from, a.to)).collect();
    assert_eq!(again, [(1.0, 0.0)]);
    let last = app.controls_on(&name("t500:mute"))[0].clone();
    assert!(app.unassign_control(&last) && !app.unassign_control(&last));
    assert_eq!(app.settings.desk_midi_controls, ControlList::default());
    app.stop_assigning();
}
