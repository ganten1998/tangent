//! The Melody window in the app: the chip that opens it, the surface it is
//! on, what it writes and how many moments that is, whose keys are whose, and
//! what the machine remembers.
//!
//! Nothing here reaches a real home, on the terms `app_arrange_tests.rs`
//! states, and the notes are the synthetic singer's.

use super::*;
use crate::arrangement::{ArrClip, ClipKind};
use crate::desk_id::{Rack, SeatBay};
use crate::desk_model::{RowKind, TrackRow};
use crate::melody::{Heard, Hearing};
use egui::{Event, Key, Modifiers};
use std::sync::Arc;
use tangent_melody::model::TrackMacros;
use tangent_melody::scale::{KeyScale, Mode};
use tangent_melody::synth::{sing, VoiceSpec};

const QUIET: Caps = Caps { persist_global_settings: false, ..Caps::DESKTOP };
const SCREEN: Vec2 = Vec2::new(1300.0, 900.0);

/// Three audio tracks, ids from 700; the first two have a Melody and a clip
/// of four sung notes each, and the window is not open.
pub(crate) fn song(tag: &str) -> (egui::Context, TangentApp) {
    let mut s = Settings { show_welcome: false, show_recorder: true, ..Settings::default() };
    s.plugins.clear();
    s.rows = (0..3)
        .map(|k| {
            let mut r = TrackRow::vacant(TrackId(700 + k));
            (r.kind, r.added, r.name) = (Some(RowKind::Audio), true, format!("T{k}"));
            r
        })
        .collect();
    s.next_track_id = 703;
    s.arm_unsaid = false;
    let ctx = egui::Context::default();
    let mut app = TangentApp::with_license(&ctx, s, QUIET, tiers::free(tag));
    let spec = VoiceSpec::new(48_000).notes(&[(6020.0, 0.5), (6370.0, 0.5), (6710.0, 0.5), (6900.0, 0.5)], 0.1);
    let a = Arc::new(sing(&spec).1.to_analysis(48_000));
    let mut heard = HashMap::new();
    for lane in 0..2 {
        let id = lane as u64 + 1;
        app.set_plugin(bay(lane), Some(melody::UNIT));
        app.arrangement.clips.push(ArrClip {
            id,
            lane,
            kind: ClipKind::Audio,
            path: "take.wav".to_owned(),
            len_s: a.frames as f64 / 48_000.0,
            ..ArrClip::default()
        });
        heard.insert(id, Heard { analysis: Some(Arc::clone(&a)), hearing: Hearing::Ready });
    }
    app.set_melody_heard(heard);
    app.arrangement_open = true;
    app.undo_reset();
    frame(&ctx, &mut app, vec![], Look::MAIN);
    frame(&ctx, &mut app, vec![], Look::MAIN);
    (ctx, app)
}

pub(crate) fn bay(lane: usize) -> SeatBay {
    SeatBay::new(Node::Track(TrackId(700 + lane as u32)), Rack::Chain(0), 0)
}

/// How the host finds the main window: with the focus, or without it, as it
/// is while another window has it; and filling the screen.
#[derive(Clone, Copy)]
struct Look {
    focused: bool,
    fullscreen: bool,
}

impl Look {
    const MAIN: Self = Self { focused: true, fullscreen: false };
    const AWAY: Self = Self { focused: false, fullscreen: false };
    const FULL: Self = Self { focused: true, fullscreen: true };
}

fn frame(ctx: &egui::Context, app: &mut TangentApp, events: Vec<Event>, look: Look) {
    let held = events.iter().find_map(|e| match e {
        Event::Key { modifiers, .. } => Some(*modifiers),
        _ => None,
    });
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
        modifiers: held.unwrap_or_default(),
        focused: look.focused,
        events,
        ..Default::default()
    };
    if let Some(vp) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
        (vp.fullscreen, vp.focused) = (Some(look.fullscreen), Some(look.focused));
    }
    let _ = ctx.run(input, |ctx| app.frame(ctx));
}

fn key(ctx: &egui::Context, app: &mut TangentApp, key: Key, modifiers: Modifiers, look: Look) {
    for pressed in [true, false] {
        frame(ctx, app, vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }], look);
    }
    frame(ctx, app, vec![], look);
}

fn press(ctx: &egui::Context, app: &mut TangentApp, pos: Pos2, pressed: bool, look: Look) {
    let button = egui::PointerButton::Primary;
    frame(ctx, app, vec![Event::PointerMoved(pos), Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }], look);
}

/// Take hold at `a`, go to `b`, let go.
fn drag(ctx: &egui::Context, app: &mut TangentApp, a: Pos2, b: Pos2, look: Look) {
    press(ctx, app, a, true, look);
    for i in 1..=5 {
        frame(ctx, app, vec![Event::PointerMoved(a + (b - a) * (i as f32 / 5.0))], look);
    }
    press(ctx, app, b, false, look);
    frame(ctx, app, vec![], look);
}

/// The middle of note `i` of the picked track's clip, and a semitone's height,
/// on whichever surface it is.
fn note(app: &mut TangentApp, i: usize) -> (Pos2, f32) {
    let r = app.melody_ui.rect.or(app.melody_ui.window_rect).expect("it was drawn");
    app.with_melody(|p, song| {
        let node = p.note_at_screen(song, r, i);
        (node.0.center(), node.1)
    })
    .expect("it is open")
}

fn picked(app: &TangentApp) -> TrackId {
    app.melody_ui.panel.as_ref().expect("it is open").track
}

/// **The chip of a seated Melody opens the window on its track**, from the
/// desk's own road for a bay and from the road a unit's face takes, never a
/// face; pressed again from another track, the same window turns to that one
/// and is raised; and on the master a word says there is nothing there to
/// edit.
///
/// Revert check, performed: with the arm out of `open_bay_face` no window
/// opened. With the guard out of `open_unit_face`, that road raised none.
#[test]
fn the_chip_opens_the_window_on_its_track() {
    let (ctx, mut app) = song("melody-chip");
    while app.take_recorder_request().is_some() {}
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::MAIN);
    assert!(app.melody_windowed() && crate::detached::up(&ctx, MELODY_WINDOW), "no window");
    assert!(app.dialog.is_none(), "a face opened as well");
    assert!(app.take_recorder_request().is_none(), "the host was asked for a window of its own");
    assert_eq!(picked(&app), TrackId(700));
    app.open_unit_face(bay(1));
    assert!(app.dialog.is_none() && app.melody_ui.raise, "the window was not raised");
    assert_eq!(picked(&app), TrackId(701));
    app.close_melody();
    frame(&ctx, &mut app, vec![], Look::MAIN);
    assert!(!crate::detached::up(&ctx, MELODY_WINDOW), "closed, the window stands");
    let master = SeatBay::new(Node::Master, Rack::Chain(0), 0);
    app.set_plugin(master, Some(melody::UNIT));
    app.open_bay_face(master);
    assert!(app.melody_ui.panel.is_none() && app.dialog.is_none());
}

/// **A drag is one undo moment, and it is in the document**: undo takes it
/// back, redo brings it, the song reads back as it was written, and a drag
/// that ends where it began is no moment.
///
/// Revert check, performed: with `arr_save_edits` called for each clip of a
/// write and not once, a drag of two clips was two moments; with the
/// write left out, it was none.
#[test]
fn a_gesture_is_one_undo_moment() {
    let (ctx, mut app) = song("melody-undo");
    // A second clip on the first track, so that one gesture is of two.
    let mut two = app.arrangement.clips[0].clone();
    (two.id, two.start_s) = (9, two.len_s);
    app.arrangement.clips.push(two);
    let heard = app.melody_heard[&1].clone();
    app.melody_heard.insert(9, heard);
    app.undo_reset();
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::AWAY);
    frame(&ctx, &mut app, vec![], Look::AWAY);
    key(&ctx, &mut app, Key::A, Modifiers::COMMAND, Look::AWAY);
    let was = app.hist_at;
    let (at, h) = note(&mut app, 0);
    drag(&ctx, &mut app, at, at - Vec2::new(0.0, h * 2.0), Look::AWAY);
    assert_eq!(app.hist_at, was + 1, "a drag of two clips is not one moment");
    let shifts = |app: &TangentApp| -> Vec<Option<i32>> {
        app.arrangement.clips.iter().filter(|c| c.lane == 0).map(|c| melody::edits(c).map(|e| e.notes[0].shift_c)).collect()
    };
    // The one in the hand lands on its semitone; the other goes by as many
    // and is as sharp as it was sung.
    assert_eq!(shifts(&app), [Some(180), Some(200)]);
    let now = app.arrangement.to_json();
    assert_eq!(crate::arrangement::Arrangement::from_json(&now).to_json(), now, "the document is not a fixed point");
    key(&ctx, &mut app, Key::Z, Modifiers::COMMAND, Look::AWAY);
    assert_eq!((app.hist_at, shifts(&app)), (was, vec![None; 2]), "undo did not take it back");
    key(&ctx, &mut app, Key::Z, Modifiers { shift: true, ..Modifiers::COMMAND }, Look::AWAY);
    assert_eq!((app.hist_at, app.arrangement.to_json()), (was + 1, now.clone()), "redo did not bring it back as it was");
    let (at, h) = note(&mut app, 1);
    press(&ctx, &mut app, at, true, Look::AWAY);
    frame(&ctx, &mut app, vec![Event::PointerMoved(at - Vec2::new(0.0, h * 4.0))], Look::AWAY);
    frame(&ctx, &mut app, vec![Event::PointerMoved(at)], Look::AWAY);
    press(&ctx, &mut app, at, false, Look::AWAY);
    assert_eq!((app.hist_at, app.arrangement.to_json()), (was + 1, now), "a drag that came home was a moment");
}

/// **The window's keys are its own and the desk's come back to the desk**:
/// Delete marks the note and leaves the clip that is also picked on the
/// timeline; G is the window's magnet and not the timeline's; Space plays
/// once; Escape lets go of the notes and then closes.
///
/// Revert check, performed: with `melody_windowed` out of
/// `dialog_blocks_keys`, G turned the timeline's magnet over too.
#[test]
fn the_windows_keys_are_its_own() {
    let (ctx, mut app) = song("melody-keys");
    app.arr_selected = Some(1);
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::AWAY);
    frame(&ctx, &mut app, vec![], Look::AWAY);
    let (at, _) = note(&mut app, 2);
    drag(&ctx, &mut app, at, at, Look::AWAY);
    key(&ctx, &mut app, Key::Delete, Modifiers::NONE, Look::AWAY);
    assert_eq!(app.arrangement.clips.len(), 2, "Delete took a clip");
    let e = melody::edits(&app.arrangement.clips[0]).expect("an edit");
    assert_ne!(e.notes[2].flags & tangent_melody::model::NOT_A_NOTE, 0);
    let (snap, arr_snap) = (app.settings.melody_snap, app.settings.arr_snap);
    key(&ctx, &mut app, Key::G, Modifiers::NONE, Look::AWAY);
    assert_eq!((app.settings.melody_snap, app.settings.arr_snap), (!snap, arr_snap));
    while app.take_recorder_request().is_some() {}
    key(&ctx, &mut app, Key::Space, Modifiers::NONE, Look::AWAY);
    let plays = std::iter::from_fn(|| app.take_recorder_request()).filter(|r| matches!(r, recorder::RecorderRequest::Play)).count();
    assert_eq!(plays, 1, "Space in the window did not play once");
    key(&ctx, &mut app, Key::Escape, Modifiers::NONE, Look::AWAY);
    assert!(app.melody_ui.panel.as_ref().is_some_and(|p| p.selected.is_empty()), "Escape did not let go of the notes first");
    key(&ctx, &mut app, Key::Escape, Modifiers::NONE, Look::AWAY);
    assert!(app.melody_ui.panel.is_none(), "Escape did not close it");
}

/// **In fullscreen it is a panel over the canvas**, and nothing under it hears
/// what is done on it: a note dragged is not a clip dragged, Delete is the
/// note's, and Escape is spent on it. Back out of fullscreen, it is in its
/// window again.
///
/// Revert check, performed: with `melody_owns` out of `dialog_blocks_pointer`,
/// the press moved the timeline's playhead too. With the keys taken in the
/// panel's own pass and not at the frame's start, G turned the timeline's
/// magnet over.
#[test]
fn in_fullscreen_it_is_a_panel_and_owns_what_is_done_on_it() {
    let (ctx, mut app) = song("melody-full");
    app.arr_selected = Some(1);
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::FULL);
    frame(&ctx, &mut app, vec![], Look::FULL);
    assert!(app.melody_on_canvas() && !crate::detached::up(&ctx, MELODY_WINDOW));
    while app.take_recorder_request().is_some() {}
    let (at, h) = note(&mut app, 1);
    let start = app.arrangement.clips[0].start_s;
    drag(&ctx, &mut app, at, at + Vec2::new(0.0, h * 3.0), Look::FULL);
    assert_eq!(melody::edits(&app.arrangement.clips[0]).expect("an edit").notes[1].shift_c, -270);
    assert!((app.arrangement.clips[0].start_s, app.arrangement.clips[0].lane) == (start, 0), "the clip under it moved");
    let asked: Vec<_> = std::iter::from_fn(|| app.take_recorder_request()).collect();
    assert!(!asked.iter().any(|r| matches!(r, recorder::RecorderRequest::Locate(_))), "the timeline under it heard the press: {asked:?}");
    // With the pointer off the panel, where the timeline would listen.
    frame(&ctx, &mut app, vec![Event::PointerMoved(Pos2::new(4.0, SCREEN.y * 0.5))], Look::FULL);
    let picked = app.arr_selected;
    key(&ctx, &mut app, Key::Delete, Modifiers::NONE, Look::FULL);
    assert_eq!((app.arrangement.clips.len(), app.arr_selected), (2, picked), "Delete took a clip");
    assert!(melody::edits(&app.arrangement.clips[0]).is_some_and(|e| e.notes[1].flags != 0), "Delete did not reach the note");
    let (ours, theirs) = (app.settings.melody_snap, app.settings.arr_snap);
    key(&ctx, &mut app, Key::G, Modifiers::NONE, Look::FULL);
    assert_eq!((app.settings.melody_snap, app.settings.arr_snap), (!ours, theirs), "G was the timeline's magnet");
    key(&ctx, &mut app, Key::J, Modifiers::NONE, Look::FULL);
    assert!(!app.reader_mode(), "J was reader mode's");
    frame(&ctx, &mut app, vec![], Look::MAIN);
    assert!(app.melody_windowed(), "out of fullscreen it stayed in the canvas");
    frame(&ctx, &mut app, vec![], Look::FULL);
    key(&ctx, &mut app, Key::Escape, Modifiers::NONE, Look::FULL);
    key(&ctx, &mut app, Key::Escape, Modifiers::NONE, Look::FULL);
    assert!(app.melody_ui.panel.is_none());
}

/// Where a control of the panel is, by the id it has on both surfaces.
fn control(ctx: &egui::Context, id: egui::Id) -> Pos2 {
    ctx.read_response(id).unwrap_or_else(|| panic!("{id:?} is not on the panel")).rect.center()
}

/// **The panel's controls answer the mouse on both surfaces**: a dial turns,
/// SNAP and STACK turn over, and X closes.
///
/// Revert check, performed: with the panel drawn before
/// `handle_main_interaction`, which lays one widget over the whole canvas, the
/// PITCH dial of the fullscreen panel stood at 0 under a drag of 48 points.
#[test]
fn the_panels_controls_answer_on_both_surfaces() {
    let chip = |tip: &'static str| egui::Id::new(("melody chip", tip));
    for (look, tag) in [(Look::FULL, "melody-press-full"), (Look::AWAY, "melody-press-window")] {
        let (ctx, mut app) = song(tag);
        app.open_bay_face(bay(0));
        frame(&ctx, &mut app, vec![], look);
        frame(&ctx, &mut app, vec![], look);
        assert_eq!(app.melody_on_canvas(), look.fullscreen);
        let was = app.hist_at;
        let dial = control(&ctx, egui::Id::new(("melody dial", 0_usize)));
        drag(&ctx, &mut app, dial, dial - Vec2::new(0.0, 48.0), look);
        let center = melody::macros(&melody::doc(&app.arrangement), TrackId(700)).center;
        assert!(center > 0.1, "the PITCH dial stands at {center} (fullscreen {})", look.fullscreen);
        assert_eq!(app.hist_at, was + 1);
        for (tip, read) in [
            ("notes moved in time land on the grid (G)", (|s| s.melody_snap) as fn(&Settings) -> bool),
            ("each track in a lane of its own", |s| s.melody_stacked),
        ] {
            let (at, was) = (control(&ctx, chip(tip)), read(&app.settings));
            drag(&ctx, &mut app, at, at, look);
            assert_ne!(read(&app.settings), was, "{tip:?} did not turn over (fullscreen {})", look.fullscreen);
        }
        let x = control(&ctx, egui::Id::new("melody close"));
        drag(&ctx, &mut app, x, x, look);
        assert!(app.melody_ui.panel.is_none(), "X did not close it (fullscreen {})", look.fullscreen);
    }
}

/// **Under the panel nothing hears a key**, wherever the pointer is: not the
/// clip that is picked, the track, the playhead or a question of the
/// timeline's, and not the mixer. Each key is first shown to do its work with
/// no panel there, and undo and Space, which are no surface's, still do theirs
/// with one.
///
/// Revert check, performed: with the shortcut table let through, S was heard
/// with the pointer on the panel; with `melody_on_canvas` out of
/// `dialog_blocks_keys`, Q was with the pointer in the margin.
#[test]
fn under_the_panel_nothing_hears_a_key() {
    let down = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let keys: [(&str, Event); 8] = [
        ("S", down(Key::S, Modifiers::NONE)),
        ("Q", down(Key::Q, Modifiers::NONE)),
        ("cut", Event::Cut),
        ("paste", Event::Paste(String::new())),
        ("Cmd+T", down(Key::T, Modifiers::COMMAND)),
        ("Shift+Delete", down(Key::Delete, Modifiers::SHIFT)),
        ("Alt+Backspace", down(Key::Backspace, Modifiers::ALT)),
        ("Shift+Right", down(Key::ArrowRight, Modifiers::SHIFT)),
    ];
    // The song, its rows, its moments, and whether a question or the playhead
    // was moved by the key.
    let hit = |ctx: &egui::Context, app: &mut TangentApp, event: &Event| {
        let state = |app: &TangentApp| (app.arrangement.to_json(), app.settings.rows.len(), app.hist_at);
        while app.take_recorder_request().is_some() {}
        let was = state(app);
        frame(ctx, app, vec![event.clone()], Look::FULL);
        frame(ctx, app, vec![], Look::FULL);
        let sought = std::iter::from_fn(|| app.take_recorder_request()).any(|r| matches!(r, recorder::RecorderRequest::Locate(_)));
        state(app) != was || app.dialog.is_some() || sought
    };
    let ready = |tag: &str, at: Option<Pos2>, open: bool, mixer: bool| {
        let (ctx, mut app) = song(tag);
        (app.arr_selected, app.recorder.position_s) = (Some(1), 1.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(SCREEN.to_pos2() * 0.5)], Look::FULL);
        frame(&ctx, &mut app, vec![Event::Copy], Look::FULL);
        if open {
            app.open_bay_face(bay(0));
        }
        (app.mixer_open, app.arrangement_open) = (mixer, !mixer);
        let moved = at.map_or(Event::PointerGone, Event::PointerMoved);
        frame(&ctx, &mut app, vec![moved], Look::FULL);
        frame(&ctx, &mut app, vec![], Look::FULL);
        assert_eq!(app.melody_on_canvas(), open);
        (ctx, app)
    };
    let (middle, margin) = (Some(SCREEN.to_pos2() * 0.5), Some(Pos2::new(4.0, SCREEN.y * 0.5)));
    for (word, event) in &keys {
        let (ctx, mut app) = ready("melody-under-0", middle, false, false);
        assert!(hit(&ctx, &mut app, event), "fixture: {word} does nothing with no panel there");
        for mixer in [false, true] {
            for at in [middle, margin, None] {
                let (ctx, mut app) = ready("melody-under-1", at, true, mixer);
                assert!(!hit(&ctx, &mut app, event), "{word} was heard under the panel, pointer {at:?}, mixer {mixer}");
                assert_eq!(app.arr_selected, Some(1), "{word} changed what is picked under the panel");
            }
        }
    }
    for at in [middle, margin, None] {
        let (ctx, mut app) = ready("melody-under-2", at, true, false);
        let (n, h) = note(&mut app, 1);
        drag(&ctx, &mut app, n, n - Vec2::new(0.0, h * 2.0), Look::FULL);
        frame(&ctx, &mut app, vec![at.map_or(Event::PointerGone, Event::PointerMoved)], Look::FULL);
        let was = app.hist_at;
        key(&ctx, &mut app, Key::Z, Modifiers::COMMAND, Look::FULL);
        assert_eq!((app.hist_at, melody::edits(&app.arrangement.clips[0])), (was - 1, None), "undo was not heard, pointer {at:?}");
        while app.take_recorder_request().is_some() {}
        key(&ctx, &mut app, Key::Space, Modifiers::NONE, Look::FULL);
        let plays = std::iter::from_fn(|| app.take_recorder_request()).filter(|r| matches!(r, recorder::RecorderRequest::Play)).count();
        assert_eq!(plays, 1, "Space did not play once, pointer {at:?}");
    }
}

/// **Tab goes round the panel and nothing under it**: in reader mode the stops
/// are its controls and its notes, and an arrow on a dial turns the dial.
///
/// Revert check, performed: with `canvas_is_read` asking reader mode alone,
/// the first Tab was on a control of the canvas.
#[test]
fn tab_goes_round_the_panel_and_nothing_under_it() {
    let (ctx, mut app) = song("melody-tab");
    app.settings.screen_reader_mode = true;
    app.open_bay_face(bay(0));
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![], Look::MAIN);
    }
    assert!(app.melody_on_canvas(), "fixture: reader mode has it over the canvas");
    let mut stops = Vec::new();
    for _ in 0..60 {
        key(&ctx, &mut app, Key::Tab, Modifiers::NONE, Look::MAIN);
        assert!(app.a11y_on.is_none(), "Tab {} is on a control under the panel", stops.len() + 1);
        let Some(id) = ctx.memory(|m| m.focused()) else { continue };
        if stops.contains(&id) {
            break;
        }
        stops.push(id);
    }
    let r = app.melody_ui.rect.expect("it was drawn");
    for id in &stops {
        let at = control(&ctx, *id);
        assert!(r.contains(at), "a stop at {at:?} is outside the panel {r:?}");
    }
    let notes: Vec<_> = (0..4_usize).map(|i| egui::Id::new(("melody note", 1_u64, i))).collect();
    assert!(notes.iter().all(|n| stops.contains(n)), "{} stops, and not every note among them", stops.len());
    let dial = egui::Id::new(("melody dial", 0_usize));
    ctx.memory_mut(|m| m.request_focus(dial));
    frame(&ctx, &mut app, vec![], Look::MAIN);
    key(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE, Look::MAIN);
    frame(&ctx, &mut app, vec![], Look::MAIN);
    // Walking to a note picked it, so the dial is that note's.
    let e = melody::edits(&app.arrangement.clips[0]).expect("an arrow on the PITCH dial did nothing");
    let turned: Vec<_> = e.notes.iter().filter_map(|n| n.ovr.and_then(|o| o.center)).collect();
    assert!(turned.len() == 1 && turned[0] > 0.0, "the PITCH dial is at {turned:?}");
    assert!(e.notes.iter().all(|n| n.shift_c == 0), "the arrow moved a note from a dial");
}

/// **A double click cuts and does nothing else, however it slips**: up to as
/// far as a click may, on either press of it, it is one moment, and undoing
/// that leaves the song untouched. The cut is where it was aimed.
///
/// Revert check, performed: with a drag begun at 4 points, a second press that
/// slipped 5 put the note on its semitone, out from under the hand, and cut
/// nothing. With the cut made where the button came up, a press that slipped
/// sideways cut to the right of where it was aimed.
#[test]
fn a_double_click_that_slips_is_one_cut() {
    let (up, on) = (|y: f32| Vec2::new(0.0, -y), |x: f32| Vec2::new(x, 0.0));
    let mut cuts = Vec::new();
    for look in [Look::AWAY, Look::FULL] {
        for (first, second) in [(up(0.0), up(0.0)), (up(0.0), up(3.0)), (up(0.0), up(5.0)), (up(5.0), up(0.0)), (up(0.0), up(5.9)), (up(0.0), on(5.0))] {
            let (ctx, mut app) = song("melody-slip");
            app.open_bay_face(bay(0));
            frame(&ctx, &mut app, vec![], look);
            frame(&ctx, &mut app, vec![], look);
            let was = app.hist_at;
            let (at, _) = note(&mut app, 1);
            for slip in [first, second] {
                let to = at + slip;
                press(&ctx, &mut app, at, true, look);
                frame(&ctx, &mut app, vec![Event::PointerMoved(to)], look);
                press(&ctx, &mut app, to, false, look);
            }
            frame(&ctx, &mut app, vec![], look);
            let what = format!("slips {first:?} and {second:?}, fullscreen {}", look.fullscreen);
            assert_eq!(app.hist_at, was + 1, "{what}");
            let e = melody::edits(&app.arrangement.clips[0]).expect("a cut");
            assert_eq!((e.notes.len(), e.notes.iter().map(|n| n.shift_c).collect::<Vec<_>>()), (5, vec![0; 5]), "{what}");
            cuts.push((look.fullscreen, e.notes[2].start, what.clone()));
            key(&ctx, &mut app, Key::Z, Modifiers::COMMAND, look);
            assert_eq!(melody::edits(&app.arrangement.clips[0]), None, "{what}: undone, something is left");
        }
    }
    for (full, at, what) in &cuts {
        let aimed = cuts.iter().find(|c| c.0 == *full).expect("the one that did not slip").1;
        assert_eq!(*at, aimed, "{what}: cut somewhere else");
    }
}

/// **An undo under a held dial is not put back by letting go**, and neither is
/// anything written for a track that stopped being one to edit while the dial
/// was held: frozen, bypassed, or with its Melody taken off.
///
/// Revert check, performed: with only the clips' rows asked whether a draft
/// still stands, the key that was undone came back with the release; with the
/// hand still turning after it, the dial wrote a PITCH of its own. With the
/// track asked nowhere, the PITCH of a frozen one was written; not asked in
/// `refresh`, the window went on showing it; not asked in `let_go`, a window
/// closed at once wrote it. With the hand kept when the window went on to
/// another track, a dial pressed and not yet turned was that one's.
#[test]
fn a_dial_held_over_a_change_writes_nothing_of_it_back() {
    let macros = |app: &TangentApp, track| melody::macros(&melody::doc(&app.arrangement), TrackId(track));
    let held = |tag: &str, turned: &[f32]| {
        let (ctx, mut app) = song(tag);
        app.open_bay_face(bay(0));
        frame(&ctx, &mut app, vec![], Look::AWAY);
        frame(&ctx, &mut app, vec![], Look::AWAY);
        let key = KeyScale { tonic: 9, mode: Mode::Major };
        let ask = Ask::Write { clips: Vec::new(), macros: Some((TrackId(700), TrackMacros { key: Some(key), ..TrackMacros::default() })) };
        app.melody_answers(vec![ask]);
        frame(&ctx, &mut app, vec![], Look::AWAY);
        assert_eq!(macros(&app, 700).key, Some(key), "fixture: the key is not set");
        let dial = control(&ctx, egui::Id::new(("melody dial", 0_usize)));
        press(&ctx, &mut app, dial, true, Look::AWAY);
        for &y in turned {
            frame(&ctx, &mut app, vec![Event::PointerMoved(dial - Vec2::new(0.0, y))], Look::AWAY);
        }
        (ctx, app, dial - Vec2::new(0.0, turned.last().copied().unwrap_or(0.0)))
    };
    let (ctx, mut app, at) = held("melody-held-undo", &[10.0, 20.0]);
    let was = app.hist_at;
    key(&ctx, &mut app, Key::Z, Modifiers::COMMAND, Look::AWAY);
    assert_eq!(app.hist_at, was - 1);
    // The hand goes on, with the dial still under it.
    let at = at - Vec2::new(0.0, 15.0);
    frame(&ctx, &mut app, vec![Event::PointerMoved(at)], Look::AWAY);
    press(&ctx, &mut app, at, false, Look::AWAY);
    frame(&ctx, &mut app, vec![], Look::AWAY);
    assert_eq!((macros(&app, 700), app.hist_at), (TrackMacros::default(), was - 1), "letting go put back what was undone");
    let ends: [(&str, fn(&mut TangentApp)); 3] = [
        ("frozen", |app| app.settings.rows[0].frozen = Some(crate::desk_model::Frozen { path: "frozen.wav".to_owned(), len_s: 1.0 })),
        ("bypassed", |app| _ = app.set_bay_bypass(bay(0), true)),
        ("with its Melody taken off", |app| app.set_plugin(bay(0), None)),
    ];
    for (word, end) in ends {
        for turned in [&[10.0, 20.0][..], &[]] {
            let (ctx, mut app, at) = held("melody-held-end", turned);
            end(&mut app);
            app.undo_reset();
            let (was, second) = ((macros(&app, 700), app.hist_at), macros(&app, 701));
            frame(&ctx, &mut app, vec![Event::PointerMoved(at)], Look::AWAY);
            assert!(!app.melody_ui.panel.as_ref().expect("it is open").holds(), "a track {word} is still in the hand");
            let at = at - Vec2::new(0.0, 10.0);
            frame(&ctx, &mut app, vec![Event::PointerMoved(at)], Look::AWAY);
            press(&ctx, &mut app, at, false, Look::AWAY);
            frame(&ctx, &mut app, vec![], Look::AWAY);
            assert_eq!((macros(&app, 700), app.hist_at), was, "a track {word} was written");
            assert_eq!(macros(&app, 701), second, "a track {word}, and the hand went on to the next one's dial");
        }
        // The window closed before it has drawn again.
        let (_, mut app, _) = held("melody-held-close", &[10.0, 20.0]);
        end(&mut app);
        app.undo_reset();
        let was = (macros(&app, 700), app.hist_at);
        app.close_melody();
        assert_eq!((macros(&app, 700), app.hist_at), was, "a track {word} was written by the window closing");
    }
}

/// **A note let go of is drawn where it was put, on that very frame.**
///
/// Revert check, performed: with the frame of the release drawn from the
/// document as it was before the write, the note was back where it had begun
/// for one frame.
#[test]
fn a_note_let_go_of_does_not_flash_back() {
    for look in [Look::AWAY, Look::FULL] {
        let (ctx, mut app) = song("melody-flash");
        app.open_bay_face(bay(0));
        frame(&ctx, &mut app, vec![], look);
        frame(&ctx, &mut app, vec![], look);
        let (at, h) = note(&mut app, 0);
        press(&ctx, &mut app, at, true, look);
        let to = at - Vec2::new(0.0, h * 2.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(to)], look);
        let held = note(&mut app, 0).0;
        press(&ctx, &mut app, to, false, look);
        let landed = note(&mut app, 0).0;
        frame(&ctx, &mut app, vec![], look);
        assert!(held.y < at.y - h, "fixture: the drag did not take the note");
        assert_eq!((landed, note(&mut app, 0).0), (held, held), "fullscreen {}", look.fullscreen);
    }
}

/// **A gesture in the hand when its surface goes is let go where it was**, so
/// a window closed on it loses nothing.
///
/// Revert check, performed: with `close_melody` dropping the panel as it
/// stood, the drag was lost.
#[test]
fn a_window_closed_on_a_gesture_keeps_it() {
    let (ctx, mut app) = song("melody-close");
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::AWAY);
    frame(&ctx, &mut app, vec![], Look::AWAY);
    let was = app.hist_at;
    let (at, h) = note(&mut app, 0);
    press(&ctx, &mut app, at, true, Look::AWAY);
    frame(&ctx, &mut app, vec![Event::PointerMoved(at - Vec2::new(0.0, h * 2.0))], Look::AWAY);
    app.close_melody();
    assert_eq!(app.hist_at, was + 1);
    assert_eq!(melody::edits(&app.arrangement.clips[0]).expect("an edit").notes[0].shift_c, 180);
}

/// **What the window remembers is the machine's**: its place, size, zoom,
/// toggles and grid come back from the settings file as they went in, they
/// open the next window, and the song knows nothing of them.
///
/// Revert check, performed: with the read of `melody_across_s` taken out, a
/// file read and written again had lost the zoom.
#[test]
fn what_the_window_remembers_is_the_machines() {
    let (ctx, mut app) = song("melody-settings");
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::AWAY);
    let (moments, words) = (app.hist_at, app.arrangement.to_json());
    let want = Prefs {
        stacked: true,
        snap: false,
        grid: GridSnap { exp: -3, triplet: false, swing_pct: 0.667 },
        dark: false,
        across_s: 7.5,
    };
    app.melody_ui.panel.as_mut().expect("it is open").prefs = want;
    frame(&ctx, &mut app, vec![], Look::AWAY);
    let s = &mut app.settings;
    (s.melody_window_x, s.melody_window_y) = (Some(-40), Some(60));
    (s.melody_window_w, s.melody_window_h) = (Some(900), Some(480));
    assert!(!Settings::default().to_json().contains("\"melody_"), "a machine that never opened one carries its keys");
    let back = Settings::from_json(&s.to_json());
    assert_eq!(back.to_json(), s.to_json());
    assert_eq!(back.melody_window_pos(), Some(Pos2::new(-40.0, 60.0)));
    assert_eq!(back.melody_window_size(), Some(Vec2::new(900.0, 480.0)));
    app.settings = back;
    assert_eq!(app.melody_prefs(), want);
    assert_eq!((app.hist_at, app.arrangement.to_json()), (moments, words), "a toggle is in the song");
    app.close_melody();
    app.open_bay_face(bay(1));
    assert!((app.melody_ui.panel.as_ref().expect("it is open").view.len_s - 7.5).abs() < 1.0e-9, "it did not open as wide as it was left");
}

/// **A window left open asks for no frames.**
///
/// Revert check, performed: with a repaint asked for in every `show`, the
/// desk never settled.
#[test]
fn a_window_left_open_rests() {
    let (ctx, mut app) = song("melody-rest");
    app.open_bay_face(bay(0));
    let asks = |ctx: &egui::Context, app: &mut TangentApp| {
        frame(ctx, app, vec![], Look::AWAY);
        ctx.repaint_causes().iter().filter(|c| c.file.contains("melody")).count()
    };
    for _ in 0..400 {
        asks(&ctx, &mut app);
        std::thread::sleep(Duration::from_millis(1));
        if app.melody_ui.panel.as_ref().is_some_and(Panel::rested) {
            break;
        }
    }
    asks(&ctx, &mut app);
    assert_eq!(asks(&ctx, &mut app), 0, "an open window asks for frames: {:?}", ctx.repaint_causes());
}

/// **A note held down in the window is there for the host, and for as long as
/// it is held**: the note, its track and its clip, with nothing written and no
/// moment made. What the host says of it is news once.
///
/// Revert check, performed: with the hold not taken from the panel in
/// `draw_melody` the host never sees one.
#[test]
fn a_held_note_is_the_hosts_to_sound() {
    let (ctx, mut app) = song("melody-held");
    app.open_bay_face(bay(0));
    frame(&ctx, &mut app, vec![], Look::MAIN);
    frame(&ctx, &mut app, vec![], Look::MAIN);
    let (moments, words) = (app.hist_at, app.arrangement.to_json());
    let (at, _) = note(&mut app, 1);
    press(&ctx, &mut app, at, true, Look::MAIN);
    assert_eq!(app.melody_hold(), None, "a click would be heard");
    let first = app.melody_heard[&1].analysis.as_ref().expect("heard").notes[1];
    for _ in 0..12 {
        frame(&ctx, &mut app, vec![], Look::MAIN);
    }
    let held = app.melody_hold().cloned().expect("a note held down is not to be seen");
    assert_eq!((held.track, held.clip, held.note), (TrackId(700), 1, [first.start, first.vowel, first.end]));
    let sounds = melody::Sounding::Press(held.press);
    assert!(app.set_melody_sounding(sounds.clone()) && !app.set_melody_sounding(sounds), "the window is told once");
    press(&ctx, &mut app, at, false, Look::MAIN);
    assert_eq!(app.melody_hold(), None, "let go of, it stands");
    assert_eq!((app.hist_at, app.arrangement.to_json()), (moments, words), "listening is in the song");
}

/// **Whatever becomes of the window, the song or the track, the hold is gone
/// with it in the next frame**, and does not come back while the button stays
/// down.
///
/// Revert check, performed: with the hold kept from frame to frame and not
/// said anew, a Melody that is bypassed leaves its note standing.
#[test]
fn nothing_that_happens_leaves_a_note_held() {
    type Way = fn(&mut TangentApp);
    let ways: [(&str, Way); 9] = [
        ("the window closed", |a| a.close_melody()),
        ("Melody bypassed", |a| {
            a.toggle_bay_bypass(bay(0));
        }),
        ("Melody removed", |a| a.set_plugin(bay(0), None)),
        ("the song playing", |a| a.recorder.playing = true),
        ("a take", |a| a.recorder.arr_recording = true),
        ("the clip deleted", |a| a.arrangement.clips.retain(|c| c.id != 1)),
        ("the clip on another track", |a| a.arrangement.clips[0].lane = 2),
        ("the sound gone", |a| a.set_melody_heard(HashMap::new())),
        ("another song", |a| {
            a.arrangement = crate::arrangement::Arrangement::default();
            a.undo_reset();
        }),
    ];
    for (what, go) in ways {
        let (ctx, mut app) = song("melody-held-ends");
        // Another clip on its track, so that the track is one to edit still.
        let mut two = app.arrangement.clips[0].clone();
        (two.id, two.start_s) = (9, two.len_s);
        app.arrangement.clips.push(two);
        app.open_bay_face(bay(0));
        frame(&ctx, &mut app, vec![], Look::MAIN);
        frame(&ctx, &mut app, vec![], Look::MAIN);
        let (at, _) = note(&mut app, 1);
        press(&ctx, &mut app, at, true, Look::MAIN);
        for _ in 0..12 {
            frame(&ctx, &mut app, vec![], Look::MAIN);
        }
        assert!(app.melody_hold().is_some(), "{what}: nothing was held");
        go(&mut app);
        for i in 0..12 {
            frame(&ctx, &mut app, vec![], Look::MAIN);
            assert_eq!(app.melody_hold(), None, "{what}: held {i} frames on");
        }
    }
}

/// **A release nobody heard is a release.** In fullscreen Melody is drawn on
/// the canvas, and the cover of a save or a load keeps every button and key
/// from it: a note held when it comes up is over, by the mouse and by L, and
/// is not back when it goes. And where the host says no hand is on the button,
/// the note is let go whatever egui believes.
///
/// Revert check, performed: with the cover left out of what makes the canvas
/// live, both are still held two hundred frames after it is gone; with
/// `no_button_is_down` not called, so is the last.
#[test]
fn a_release_nobody_heard_ends_the_hold() {
    let l = |pressed| Event::Key { key: egui::Key::L, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    for (what, by_key, cover) in [("the mouse under the cover", false, true), ("L under the cover", true, true), ("the mouse, by the host", false, false)] {
        let (ctx, mut app) = song("melody-held-unheard");
        app.open_bay_face(bay(0));
        frame(&ctx, &mut app, vec![], Look::FULL);
        frame(&ctx, &mut app, vec![], Look::FULL);
        assert!(app.melody_on_canvas(), "{what}: it is not on the canvas");
        let (at, _) = note(&mut app, 1);
        press(&ctx, &mut app, at, true, Look::FULL);
        if by_key {
            press(&ctx, &mut app, at, false, Look::FULL);
            frame(&ctx, &mut app, vec![l(true)], Look::FULL);
        }
        for _ in 0..12 {
            frame(&ctx, &mut app, vec![], Look::FULL);
        }
        assert!(app.melody_hold().is_some(), "{what}: nothing was held");
        app.set_splash_up(cover);
        if !cover {
            app.set_host_gesture(crate::host::Gesture { mouse_known: true, mouse_down: false, ..Default::default() });
        }
        for i in 0..5 {
            frame(&ctx, &mut app, vec![], Look::FULL);
            assert_eq!(app.melody_hold(), None, "{what}: held {i} frames on");
        }
        app.set_splash_up(false);
        for i in 0..200 {
            frame(&ctx, &mut app, vec![Event::PointerMoved(at + egui::vec2((i % 7) as f32, 0.0))], Look::FULL);
            assert_eq!(app.melody_hold(), None, "{what}: it came back, {i} frames after");
        }
    }
}
