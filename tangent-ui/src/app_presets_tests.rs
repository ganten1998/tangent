//! **Presets by the bay** (`app_presets.rs`): which bay a load lands on, where
//! a step goes, and what one Cmd+Z takes back.

use super::tests::{headless, preset_answered, project_scratch};
use super::*;
use crate::control_name::{Assignment, ControlName, Source, StripControl, Way};
use crate::desk_id::SeatBay;
use crate::faces_amp::AMP_PATH;
use crate::ports::{BaySettings, BuiltinFace, BuiltinFaceParam, PresetLoaded, PresetSounds, SeatLoaded};
use crate::recorder::{RecorderRequest as R, StripRef};

const EQ: &str = "@tangent-eq";
const COMP: &str = "@tangent-comp";
const IR: &str = "@tangent-ir";

/// A face with two knobs, standing where it is told to.
fn face(path: &str, a: f32, b: f32) -> BuiltinFace {
    let knob = |id: u32, symbol: &str, value: f32| BuiltinFaceParam {
        id,
        symbol: symbol.to_owned(),
        name: symbol.to_owned(),
        units: String::new(),
        default: 0.5,
        reading: String::new(),
        choices: Vec::new(),
        steps: 0,
        value,
    };
    BuiltinFace { path: path.to_owned(), params: vec![knob(0, "a", a), knob(1, "b", b)], ..Default::default() }
}

/// `path` in the first bay of row `row`, standing at (0.7, 0.2), as somebody's
/// own setting that no preset here is.
fn seated(app: &mut TangentApp, row: usize, path: &str) -> SeatBay {
    let bay = app.strip_slot_bay(StripRef::Row(row), 0).expect("a first bay");
    app.set_plugin(bay, Some(path));
    app.set_bay_face(bay, face(path, 0.7, 0.2));
    bay
}

/// The path of the `n`th of a unit's presets here.
fn file(n: usize) -> String {
    format!("/Presets/{n:02}.tangentpreset")
}

/// `count` presets of `unit`: the `n`th puts `a` at n hundredths.
fn sounds(unit: &str, count: usize) -> PresetSounds {
    let row = |n: usize| PresetLoaded {
        unit: unit.to_owned(),
        name: format!("Number {n}"),
        values: vec![("a".to_owned(), n as f64 / 100.0), ("b".to_owned(), 0.9)],
        path: file(n),
        ..Default::default()
    };
    PresetSounds { start: None, saved: (0..count).map(row).collect() }
}

fn frame(ctx: &egui::Context, app: &mut TangentApp) {
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame(ctx));
}

/// What the host does between two frames: the settings it is handed are
/// played, and said back. Answers them.
fn host(app: &mut TangentApp) -> Vec<BaySettings> {
    let taken = app.take_bay_settings();
    for s in &taken {
        let extra = s.extra.clone();
        app.set_bay_face(s.bay, BuiltinFace { extra, ..face(&s.path, s.values[0].1, s.values[1].1) });
    }
    taken
}

/// A frame, and the host's half of it.
fn turn(ctx: &egui::Context, app: &mut TangentApp) -> Vec<BaySettings> {
    frame(ctx, app);
    host(app)
}

/// Where the plugin in `bay` has its two knobs.
fn at(app: &TangentApp, bay: SeatBay) -> (f32, f32) {
    let face = app.bay_face(bay).expect("a face");
    (face.params[0].value, face.params[1].value)
}

fn asked(app: &mut TangentApp) -> Vec<R> {
    std::iter::from_fn(|| app.take_recorder_request()).collect()
}

/// One of `unit` in row 0 with `count` presets behind it, no window open, and
/// a moment under everything.
fn one(unit: &str, count: usize) -> (egui::Context, TangentApp, SeatBay) {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let bay = seated(&mut app, 0, unit);
    app.set_preset_sounds(unit.to_owned(), sounds(unit, count));
    app.dialog = None;
    frame(&ctx, &mut app);
    app.commit_undo_moment();
    let _ = (asked(&mut app), app.take_bay_settings());
    (ctx, app, bay)
}

/// **Of two amps on two tracks, the one whose menu was used changes.** The
/// file says which unit it is for and both are that unit, so the answer landed
/// on whichever amp's window was open when it came back, and nowhere with none
/// open. The request names the bay now, and so does the answer: with the other
/// one's window open, with its own, and with every window shut.
///
/// Undone (the answer landed by its unit alone), the amp that asked does not
/// change and the other one does.
#[test]
fn of_two_amps_only_the_one_that_asked_changes() {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let amps = [0, 1].map(|row| seated(&mut app, row, AMP_PATH));
    let loaded = |a: f64| PresetLoaded {
        unit: AMP_PATH.to_owned(),
        name: "Tone".to_owned(),
        values: vec![("a".to_owned(), a), ("b".to_owned(), 0.3)],
        ..Default::default()
    };
    let window = |bay: Option<SeatBay>| bay.map(|bay| Dialog::InsertFace { bay, live: Box::default() });
    for (n, (which, open)) in [(0, None), (1, Some(0)), (0, Some(1)), (1, Some(1)), (1, None)].into_iter().enumerate() {
        let (asks, other) = (amps[which], amps[1 - which]);
        let stood = at(&app, other);
        app.dialog = window(Some(asks));
        let _ = asked(&mut app);
        let a = n as f64 / 10.0;
        preset_answered(&mut app, asks, loaded(a));
        assert!(
            matches!(asked(&mut app).as_slice(), [R::LoadPreset { bay, .. }] if *bay == asks),
            "the ask does not say whose it is"
        );
        app.dialog = window(open.map(|w: usize| amps[w]));
        let sent = turn(&ctx, &mut app);
        assert_eq!(at(&app, asks), (a as f32, 0.3), "case {n}: the amp that asked did not change");
        assert_eq!(at(&app, other), stood, "case {n}: the other amp changed");
        assert!(sent.iter().all(|s| s.bay == asks), "case {n}: {sent:?}");
    }
}

/// **A step lands with the window shut, and off the list the app holds**: no
/// file is asked for and no folder is read. The first step on a unit nobody
/// has opened has no list to go by; it asks for one, once however many steps
/// are waiting, and they land when it is here.
///
/// Undone (the landing kept for the open window, as it was), nothing moves.
#[test]
fn a_step_with_the_window_shut_lands_off_the_list_in_hand() {
    let (ctx, mut app, eq) = one(EQ, 4);
    app.preset_step(eq, 1);
    assert_eq!(at(&app, eq), (0.7, 0.2), "it landed before the frame");
    assert_eq!(app.animation_due(Instant::now()), Some(Duration::ZERO), "a resting window is owed no frame");
    let sent = turn(&ctx, &mut app);
    assert_eq!((at(&app, eq), sent.len()), ((0.0, 0.9), 1));
    assert!(!app.presets_woken, "the window is kept awake after the landing");
    assert!(!matches!(app.dialog, Some(Dialog::InsertFace { .. })), "fixture: a window is open");
    let to_the_disk = |r: &R| matches!(r, R::LoadPreset { .. } | R::ListPresets { .. });
    assert!(!asked(&mut app).iter().any(to_the_disk), "a step went to the disk");
    assert!(app.take_bay_settings().is_empty() && turn(&ctx, &mut app).is_empty(), "one step landed twice");

    let comp = seated(&mut app, 1, COMP);
    let _ = asked(&mut app);
    for _ in 0..3 {
        app.preset_step(comp, 1);
        let _ = turn(&ctx, &mut app);
    }
    assert_eq!(at(&app, comp), (0.7, 0.2));
    let lists: Vec<R> = asked(&mut app).into_iter().filter(to_the_disk).collect();
    assert_eq!(lists, [R::ListPresets { unit: COMP.to_owned() }], "the list was not asked for once");
    app.set_preset_sounds(COMP.to_owned(), sounds(COMP, 5));
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, comp), (0.02, 0.9), "three steps from nowhere are not the third row");

    // A row picked is owed the frame after the host has read it, too.
    assert!(!app.presets_woken);
    app.apply_dialog_action(DialogAction::FaceLoadPreset { bay: eq, unit: EQ.to_owned(), path: file(2) });
    assert_eq!(app.animation_due(Instant::now()), Some(Duration::ZERO));
    let _ = asked(&mut app);

    // A hosted plugin, and an empty bay, have no presets of ours to step.
    let hosted = app.strip_slot_bay(StripRef::Row(2), 0).expect("a bay");
    app.preset_step(hosted, 1);
    app.set_plugin(hosted, Some("/Library/Audio/Plug-Ins/VST3/Room.vst3"));
    app.preset_step(hosted, 1);
    assert!(!asked(&mut app).iter().any(to_the_disk));
}

/// **Ten steps in one frame end ten rows on, and are one undo moment.** Each
/// starts from where the one before it is going, not from where the panel
/// still stands, and only where they end is landed.
///
/// Undone (the pending row left out of `row_after`), all ten start from the
/// same place and end one row on.
#[test]
fn ten_steps_in_one_frame_end_ten_rows_on_and_are_one_moment() {
    let (ctx, mut app, eq) = one(EQ, 30);
    let moments = app.history.len();
    for _ in 0..10 {
        app.preset_step(eq, 1);
    }
    let sent = turn(&ctx, &mut app);
    assert_eq!((at(&app, eq), sent.len()), ((0.09, 0.9), 1));
    for _ in 0..10 {
        app.preset_step(eq, 1);
    }
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq), (0.19, 0.9), "ten rows on from the tenth");
    assert_eq!(app.history.len(), moments + 1, "a run of steps is not one moment");
    app.undo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq), (0.7, 0.2), "one step back did not go to where the run began");
    app.redo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq), (0.19, 0.9), "the step forward did not go to where it ended");
}

/// **A run of steps is one moment until something else happens**: a rest, a
/// step on another bay, an edit of any kind, a hand on one of its knobs, a
/// preset picked off the menu. Each of those leaves the run where it is and
/// the next step starts another. A run that has come back to the preset it
/// began on leaves nothing to undo.
///
/// Undone (`still_on` answering yes to everything), a track renamed between
/// two steps is taken away by the second.
#[test]
fn a_run_of_steps_ends_at_anything_else() {
    let (ctx, mut app, eq) = one(EQ, 30);
    let comp = seated(&mut app, 1, COMP);
    app.set_preset_sounds(COMP.to_owned(), sounds(COMP, 30));
    let _ = turn(&ctx, &mut app);
    app.commit_undo_moment();
    let step = |app: &mut TangentApp, bay: SeatBay, by: i32| {
        app.preset_step(bay, by);
        let _ = turn(&ctx, app);
    };
    step(&mut app, eq, 1);
    let run = app.history.len();
    step(&mut app, eq, 1);
    step(&mut app, eq, 1);
    assert_eq!((app.history.len(), at(&app, eq).0), (run, 0.02));

    type Between<'a> = (&'a str, usize, Box<dyn Fn(&mut TangentApp)>);
    let cases: [Between<'_>; 5] = [
        ("a rest", 0, Box::new(|app| {
            let (_, run) = app.preset_run.as_mut().expect("a run");
            *run = run.rested(Duration::from_secs(3));
        })),
        ("a step on another bay", 1, Box::new(move |app| {
            app.preset_step(comp, 1);
            app.land_presets();
        })),
        ("a track renamed", 1, Box::new(|app| {
            "Between".clone_into(&mut app.settings.rows[3].name);
            app.commit_undo_moment();
        })),
        ("a hand on a knob", 0, Box::new(move |app| app.set_bay_param(eq, 1, 0.33))),
        ("a preset off the menu", 1, Box::new(move |app| {
            preset_answered(app, eq, PresetLoaded {
                unit: EQ.to_owned(),
                name: "Picked".to_owned(),
                values: vec![("a".to_owned(), 0.55)],
                ..Default::default()
            });
            app.land_presets();
        })),
    ];
    for (what, moments, between) in cases {
        step(&mut app, eq, 1);
        let run = app.history.len();
        between(&mut app);
        let _ = host(&mut app);
        let stood = at(&app, eq);
        step(&mut app, eq, 1);
        assert_eq!(app.history.len(), run + moments + 1, "{what} did not end the run");
        app.undo();
        let _ = host(&mut app);
        assert_eq!(at(&app, eq), stood, "{what}: the step after it went back past it");
        app.redo();
        let _ = host(&mut app);
    }

    let (ctx, mut app, eq) = one(EQ, 5);
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    let (_, run) = app.preset_run.as_mut().expect("a run");
    *run = run.rested(Duration::from_secs(3));
    let moments = app.history.len();
    for by in [1, 1, -1, -1] {
        app.preset_step(eq, by);
        let _ = turn(&ctx, &mut app);
    }
    assert_eq!((app.history.len(), at(&app, eq).0), (moments, 0.0), "a run that came back is a moment");
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    assert_eq!(app.history.len(), moments + 1, "and the next step of it is none");
    app.undo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq).0, 0.0);
}

/// **A preset on the EQ is one step back, and every knob is where it was**, as
/// it was for the amp and for Keys alone: on every other unit Cmd+Z after a
/// load took back the edit before it and left the preset's knobs standing.
/// Init the same, on a unit that opens on no preset; one band put back is a
/// turn of its knobs, and no moment, as a turn by hand is none.
///
/// Undone (the settings left out of the moment in `land_preset`), the preset
/// turns the knobs and leaves no moment to go back to.
#[test]
fn an_undo_after_a_preset_on_the_eq_brings_every_knob_back() {
    let (ctx, mut app, eq) = one(EQ, 3);
    let moments = app.history.len();
    preset_answered(&mut app, eq, PresetLoaded {
        unit: EQ.to_owned(),
        name: "Air".to_owned(),
        values: vec![("a".to_owned(), 0.31), ("b".to_owned(), 0.62), ("newer".to_owned(), 1.0)],
        ..Default::default()
    });
    let _ = turn(&ctx, &mut app);
    assert_eq!((at(&app, eq), app.history.len()), ((0.31, 0.62), moments + 1));
    app.set_bay_param(eq, 1, 0.64);
    app.undo();
    let back = host(&mut app);
    assert_eq!((at(&app, eq), app.plugin(eq)), ((0.7, 0.2), Some(EQ)), "the undo did not bring the knobs back");
    assert_eq!(back.len(), 1, "the host was not told: {back:?}");
    app.redo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq), (0.31, 0.64), "the redo lost the knob turned after the preset");

    let _ = turn(&ctx, &mut app);
    let moments = app.history.len();
    app.apply_dialog_action(DialogAction::SetInsertParamsMany { bay: eq, sets: vec![(0, 0.5), (1, 0.5)] });
    let _ = turn(&ctx, &mut app);
    assert_eq!((at(&app, eq), app.history.len()), ((0.5, 0.5), moments + 1), "Init is not one moment");
    app.undo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq), (0.31, 0.64), "the undo of Init did not bring the knobs back");
    app.redo();
    let _ = host(&mut app);
    app.apply_dialog_action(DialogAction::SetInsertParamsMany { bay: eq, sets: vec![(1, 0.1)] });
    assert_eq!((at(&app, eq), app.history.len()), ((0.5, 0.1), moments + 1), "one band put back is an Init");
}

/// **A panel turned by hand steps from the preset it was turned from.** It
/// stands on none, so the step starts from the last one loaded or stepped to
/// on this bay. One that stands on a preset steps from that one, whatever was
/// loaded last: an undo, or a hand, may have put it there.
///
/// Undone (`last` left out of `row_after`), the step goes to the first row.
#[test]
fn a_hand_changed_panel_steps_from_the_last_one_loaded() {
    let (ctx, mut app, eq) = one(EQ, 30);
    let loaded = PresetLoaded { bay: Some(eq), ..sounds(EQ, 30).saved.swap_remove(12) };
    app.apply_dialog_action(DialogAction::FaceLoadPreset { bay: eq, unit: EQ.to_owned(), path: file(12) });
    app.set_preset_loaded(loaded);
    let _ = turn(&ctx, &mut app);
    assert_eq!(app.preset_standing_row(eq), Some(file(12)));
    app.set_bay_param(eq, 1, 0.44);
    assert_eq!(app.preset_standing_row(eq), None);
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq), (0.13, 0.9), "the step did not go on from the one loaded");
    app.set_bay_param(eq, 1, 0.44);
    app.preset_step(eq, -1);
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq).0, 0.12, "or back from the one stepped to");

    app.set_bay_param(eq, 0, 0.2);
    assert_eq!(app.preset_standing_row(eq), Some(file(20)), "fixture: it stands on another");
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq).0, 0.21, "the panel stands on one preset and stepped from another");
}

/// **The menu goes round at both ends**, and from no preset at all the next
/// one is the first row and the one before is the last. The rows are met in
/// the menu's order, the preset a fresh unit opens on once: it is a row like
/// the others, at the top.
///
/// Undone (the remainder left out of `row_after`), a step back from nowhere
/// finds no row.
#[test]
fn the_menu_goes_round_at_both_ends() {
    let (ctx, mut app, eq) = one(EQ, 3);
    let step = |app: &mut TangentApp, by: i32| {
        app.preset_step(eq, by);
        let _ = turn(&ctx, app);
        app.preset_standing_row(eq)
    };
    assert_eq!(step(&mut app, -1), Some(file(2)), "back from nowhere is the last");
    assert_eq!(step(&mut app, 1), Some(file(0)), "on from the last is the first");
    assert_eq!(step(&mut app, -1), Some(file(2)), "back from the first is the last");
    assert_eq!(step(&mut app, -7), Some(file(1)), "round more than once");
    let mut list = sounds(EQ, 3);
    list.start = Some(list.saved[0].clone());
    app.set_preset_sounds(EQ.to_owned(), list);
    let met: Vec<Option<String>> = (0..4).map(|_| step(&mut app, 1)).collect();
    assert_eq!(met, [2, 0, 1, 2].map(|n| Some(file(n))), "the start is not met once, in its place");

    // Two of one name are two rows, and the second is left for the third.
    let mut list = sounds(EQ, 3);
    for p in &mut list.saved {
        "One Name".clone_into(&mut p.name);
    }
    app.set_preset_sounds(EQ.to_owned(), list);
    assert_eq!([step(&mut app, 1), step(&mut app, 1), step(&mut app, 1)], [0, 1, 2].map(|n| Some(file(n))));

    // Nothing to step through is nowhere to go.
    app.set_preset_sounds(EQ.to_owned(), PresetSounds::default());
    let stood = at(&app, eq);
    assert_eq!((step(&mut app, 1), at(&app, eq)), (None, stood));
}

/// **A bay moved while a step is on its way takes the step along**: the plugin
/// dragged to another bay, its track moved among the others, its row given a
/// new id, and the same for a file the host was reading when it moved. And a
/// bay that has been given another unit by then takes nothing, whether the
/// step or the answer was the old one's.
///
/// Undone (`carry_presets` taken out of `send_relabels`), the step is dropped
/// with the bay it was pressed on.
#[test]
fn a_bay_moved_while_a_step_is_on_its_way_takes_it_along() {
    let answer = |bay: SeatBay| PresetLoaded { bay: Some(bay), ..sounds(EQ, 30).saved.swap_remove(25) };
    let ask = |app: &mut TangentApp, bay: SeatBay, step: bool| {
        if step {
            app.preset_step(bay, -5);
        } else {
            app.apply_dialog_action(DialogAction::FaceLoadPreset { bay, unit: EQ.to_owned(), path: file(25) });
        }
    };
    for step in [true, false] {
        // To the next bay along.
        let (ctx, mut app, eq) = one(EQ, 30);
        ask(&mut app, eq, step);
        let next = app.strip_slot_bay(StripRef::Row(0), 1).expect("the next bay");
        app.trade_bays(eq, next);
        app.set_bay_face(next, face(EQ, 0.7, 0.2));
        if !step {
            app.set_preset_loaded(answer(eq));
        }
        let sent = turn(&ctx, &mut app);
        assert_eq!((at(&app, next).0, app.plugin(eq)), (0.25, None), "step {step}: dragged along");
        assert!(sent.iter().all(|s| s.bay == next), "{sent:?}");

        // Among the tracks.
        let (ctx, mut app, eq) = one(EQ, 30);
        ask(&mut app, eq, step);
        app.move_channel(0, 2);
        if !step {
            app.set_preset_loaded(answer(eq));
        }
        let _ = turn(&ctx, &mut app);
        assert_eq!(at(&app, eq).0, 0.25, "step {step}: its track moved");
        assert_eq!(app.strip_slot_bay(StripRef::Row(2), 0), Some(eq), "fixture: the track did not move");

        // Another unit in the bay.
        let (ctx, mut app, eq) = one(EQ, 30);
        ask(&mut app, eq, step);
        app.set_plugin(eq, Some(COMP));
        app.set_bay_face(eq, face(COMP, 0.7, 0.2));
        if !step {
            app.set_preset_loaded(answer(eq));
        }
        let sent = turn(&ctx, &mut app);
        assert_eq!((at(&app, eq), sent.len()), ((0.7, 0.2), 0), "step {step}: another unit took it");
    }
    // Landed, and moved before the host had taken it.
    let (ctx, mut app, eq) = one(EQ, 30);
    app.preset_step(eq, -5);
    frame(&ctx, &mut app);
    let next = app.strip_slot_bay(StripRef::Row(0), 1).expect("the next bay");
    app.trade_bays(eq, next);
    assert!(app.take_bay_settings().iter().all(|s| s.bay == next && s.values[0].1 == 0.25), "sent to the bay it left");

    // A row that is another track by now, by its id, is the same row.
    let (ctx, mut app, eq) = one(EQ, 30);
    app.preset_step(eq, -5);
    app.mint_row_id(0);
    let now = app.strip_slot_bay(StripRef::Row(0), 0).expect("the bay");
    assert!(now != eq && app.plugin(now) == Some(EQ), "fixture: the row kept its id, or lost its EQ");
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, now).0, 0.25, "the row's new id lost the step");
}

/// **A Keys sound steps through its own presets, with its window shut**, and
/// says which of them it stands on: the track's knobs against each preset's,
/// a knob the file does not name at the sound's default. Another track on the
/// same sound is left alone, a run is one step back, and a sound chosen
/// meanwhile has a list of its own and is nowhere on it.
///
/// Undone (`keys_stand_on` answering no), the track stands on no row after the
/// step that landed one.
#[test]
fn a_keys_sound_steps_through_its_own_with_the_window_shut() {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let [keys, beside] = [2, 4].map(|row| {
        let bay = app.strip_slot_bay(StripRef::Row(row), 0).expect("a bay");
        app.set_plugin(bay, Some(dialogs::KEYS_PATH));
        app.set_keys_patch_of(row, 1);
        app.set_keys_param_of(row, 0, 0.93);
        bay
    });
    app.dialog = None;
    let unit = crate::preset::keys_unit(1);
    let default = |knob: usize| dialogs::KEYS_PARAM_SPECS[1][knob].2;
    let row = |n: usize| PresetLoaded {
        unit: unit.clone(),
        name: format!("Number {n}"),
        values: vec![(crate::preset::keys_symbol(0), n as f64 / 10.0), (crate::preset::keys_symbol(3), 0.4)],
        path: file(n),
        ..Default::default()
    };
    let _ = turn(&ctx, &mut app);
    app.commit_undo_moment();
    let _ = asked(&mut app);
    assert_eq!(app.preset_unit(keys), Some(unit.clone()));
    app.preset_step(keys, 1);
    assert_eq!(asked(&mut app), [R::ListPresets { unit: unit.clone() }], "nobody asked for the sound's list");
    app.set_preset_sounds(unit.clone(), PresetSounds { start: None, saved: (0..4).map(row).collect() });
    let (moments, were) = (app.history.len(), app.keys_params_of(4));
    let before = app.keys_params_of(2);
    frame(&ctx, &mut app);
    assert_eq!(app.preset_standing_row(keys), Some(file(0)));
    app.preset_step(keys, 2);
    frame(&ctx, &mut app);
    let knobs = app.keys_params_of(2);
    assert_eq!((knobs[0], knobs[3], knobs[5]), (0.2, 0.4, default(5)));
    assert_eq!((app.preset_standing(keys).as_deref(), app.preset_standing(beside)), (Some("Number 2"), None));
    assert_eq!(app.keys_params_of(4), were, "the other track on this sound was turned");
    assert_eq!(app.history.len(), moments + 1, "a run on Keys is not one moment");
    app.undo();
    assert_eq!(app.keys_params_of(2), before, "one step back did not go to where the run began");
    app.redo();
    assert_eq!(app.preset_standing_row(keys), Some(file(2)));

    // Another sound: its own list, and nowhere on it. The step pressed on the
    // sound before it does not follow it there.
    app.preset_step(keys, 1);
    app.set_keys_patch_of(2, 3);
    let other = app.keys_params_of(2);
    frame(&ctx, &mut app);
    assert_eq!(app.keys_params_of(2), other, "a step on one sound turned another");
    assert_eq!(app.preset_standing_row(keys), None);
    // And back: where it stood is read off the knobs.
    app.set_keys_patch_of(2, 1);
    frame(&ctx, &mut app);
    app.preset_step(keys, 1);
    frame(&ctx, &mut app);
    assert_eq!(app.preset_standing_row(keys), Some(file(3)));
}

/// **A run through two boards goes back to the pedals and the settings it
/// began with, and forward to the last ones**: a pedal the first preset
/// brought and the second took out again leaves nothing behind either way.
///
/// Undone (the second landing keeping its own `was` alone), the undo puts the
/// amp and the first pedal back at the settings the first preset gave them.
#[test]
fn a_run_on_an_amp_goes_back_to_the_board_it_began_with() {
    let (ctx, mut app, amp) = one(AMP_PATH, 0);
    let owner = pedal_board_of(amp).expect("a board");
    let pedal = pedal_bay(owner, 0).expect("a first pedal");
    for n in 0..recorder::AMP_PEDALS {
        app.set_plugin(pedal_bay(owner, n).expect("a pedal"), None);
    }
    app.set_plugin(pedal, Some(COMP));
    app.set_bay_face(pedal, face(COMP, 0.6, 0.4));
    app.commit_undo_moment();
    let _ = (asked(&mut app), app.take_bay_settings());
    let board = |path: &str, a: f64| {
        let mut board = vec![SeatLoaded::default(); recorder::AMP_PEDALS];
        let values = vec![("a".to_owned(), a), ("b".to_owned(), 0.5)];
        board[0] = SeatLoaded { path: path.to_owned(), on: true, values, extra: Vec::new() };
        Some(board)
    };
    let mut list = sounds(AMP_PATH, 3);
    list.saved[0].board = board(COMP, 0.11);
    list.saved[1].board = board(EQ, 0.12);
    "Tone: Gone is not on this machine.".clone_into(&mut list.saved[1].missing);
    // The third says nothing about the pedals and leaves the second's.
    app.set_preset_sounds(AMP_PATH.to_owned(), list);
    let moments = app.history.len();
    for _ in 0..3 {
        app.preset_step(amp, 1);
        let _ = turn(&ctx, &mut app);
    }
    assert_eq!((app.history.len(), at(&app, amp).0), (moments + 1, 0.02));
    assert_eq!((app.plugin(pedal), at(&app, pedal).0), (Some(EQ), 0.12));
    let said = app.said().notes().iter().filter(|n| n.text.contains("Gone")).count();
    assert_eq!(said, 1, "a pedal that is not here was passed over without a word");
    app.undo();
    let _ = host(&mut app);
    assert_eq!((at(&app, amp), app.plugin(pedal), at(&app, pedal)), ((0.7, 0.2), Some(COMP), (0.6, 0.4)));
    app.redo();
    let _ = host(&mut app);
    assert_eq!((at(&app, amp).0, app.plugin(pedal), at(&app, pedal).0), (0.02, Some(EQ), 0.12));
}

/// **What is on its way when Cmd+Z is pressed is what Cmd+Z takes back.** A
/// step pressed and not landed yet is landed first, so the undo goes back over
/// it and not over the edit before it; and a file the host was still reading
/// lands nowhere once the undo has been.
///
/// Undone (`land_presets` left out of `undo`), the undo takes the edit before
/// the step instead.
#[test]
fn an_undo_takes_back_the_step_that_is_on_its_way() {
    let (ctx, mut app, eq) = one(EQ, 30);
    "Before".clone_into(&mut app.settings.rows[3].name);
    app.commit_undo_moment();
    app.preset_step(eq, 1);
    app.undo();
    let _ = host(&mut app);
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq), (0.7, 0.2), "the step landed after the undo");
    assert_eq!(app.settings.rows[3].name, "Before", "the undo took the edit before the step");
    app.redo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq), (0.0, 0.9), "the step was no moment");

    app.apply_dialog_action(DialogAction::FaceLoadPreset { bay: eq, unit: EQ.to_owned(), path: file(25) });
    app.undo();
    let _ = host(&mut app);
    app.set_preset_loaded(PresetLoaded { bay: Some(eq), ..sounds(EQ, 30).saved.swap_remove(25) });
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq), (0.7, 0.2), "a file read before the undo landed after it");

    // One the host could not read is not on its way, so the next step does
    // not start from it.
    app.apply_dialog_action(DialogAction::FaceLoadPreset { bay: eq, unit: EQ.to_owned(), path: file(25) });
    app.preset_refused(eq, &file(25));
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq).0, 0.01, "the step went on from a preset that never came");
}

/// **What a preset left alone, its undo leaves alone.** A convolver's preset
/// that names no impulse turned the knobs and nothing else, so an impulse
/// picked in the bay since stays through the undo and the redo; one that did
/// bring an impulse has the old one put back with the knobs.
///
/// Undone (the settings crossed whole, as they were kept), the undo takes out
/// the impulse picked since.
#[test]
fn an_undo_leaves_a_file_picked_since_the_preset() {
    let root = std::env::temp_dir().join(format!("tangent-preset-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a shelf");
    let plate = root.join("Plate.wav");
    std::fs::write(&plate, b"RIFFplatWAVE").expect("an impulse");
    let plate = plate.to_string_lossy().into_owned();
    let (ctx, mut app, ir) = one(IR, 2);
    let holds = |path: &str| vec![("ir_path".to_owned(), path.to_owned())];
    let plays = |app: &mut TangentApp, path: &str| {
        let stands = app.bay_face(ir).expect("a face").clone();
        app.set_bay_face(ir, BuiltinFace { extra: holds(path), ..stands });
    };
    plays(&mut app, "/IRs/Hall.wav");
    let list = sounds(IR, 2).saved;
    preset_answered(&mut app, ir, list[0].clone());
    let sent = turn(&ctx, &mut app);
    assert_eq!(sent[0].extra, holds("/IRs/Hall.wav"), "a preset with no impulse is a rebuild");
    plays(&mut app, "/IRs/Room.wav");
    app.undo();
    let sent = host(&mut app);
    assert_eq!((at(&app, ir).0, &sent[0].extra), (0.7, &holds("/IRs/Room.wav")), "the undo took the impulse out");
    app.redo();
    assert_eq!(host(&mut app)[0].extra, holds("/IRs/Room.wav"), "the redo took the impulse out");

    let values = vec![("a".to_owned(), 0.8)];
    preset_answered(&mut app, ir, PresetLoaded {
        unit: IR.to_owned(),
        name: "Plate".to_owned(),
        values,
        impulse: plate.clone(),
        ..Default::default()
    });
    let _ = turn(&ctx, &mut app);
    plays(&mut app, &plate);
    app.undo();
    let back = host(&mut app);
    assert_eq!(back[0].extra, holds("/IRs/Room.wav"), "the undo left the preset's impulse in");
    app.redo();
    assert_eq!(host(&mut app)[0].extra, holds(&plate), "the redo did not bring it back");
    app.undo();
    let _ = (host(&mut app), asked(&mut app));

    // Pressed and undone before the host has bound it: it is not bound after.
    preset_answered(&mut app, ir, PresetLoaded { impulse: plate.clone(), ..list[0].clone() });
    app.undo();
    let _ = std::fs::remove_dir_all(&root);
    let binds = |r: &R| matches!(r, R::SetInsertIr { .. });
    assert!(!asked(&mut app).iter().any(binds), "the impulse is bound after the undo");
    assert_eq!(host(&mut app)[0].extra, holds("/IRs/Room.wav"));
    app.redo();
    assert_eq!(host(&mut app)[0].extra, holds(&plate), "and the redo has lost it");
}

/// **What an arrow of any strip asks for is done**, on the bay its window is
/// on: a unit's own window, a pedal's on the amp's board (which steps the
/// pedal's presets and leaves the amp where it is), and the Keys window, which
/// names its strip and not a bay. And each window says the preset it is on
/// now, by its name and by its file, which its menu marks the row by: two
/// files here wear one name.
///
/// Undone (the two arms of `apply_dialog_action` left empty, as they were
/// until the lanes met), the first window stays where it was; the file left
/// out of `refreshed_face`, the menu is told no row.
#[test]
fn the_strips_arrows_step_the_plugin_their_window_is_on() {
    let window = |bay| Some(Dialog::InsertFace { bay, live: Box::default() });
    let says = |app: &TangentApp| match &app.dialog {
        Some(Dialog::InsertFace { live, .. }) => (live.preset_on.clone(), live.preset_at.clone()),
        Some(Dialog::KeysPatch { preset_on, .. }) => preset_on.clone(),
        _ => panic!("the window closed"),
    };
    let twins = |unit: &str| {
        let mut list = sounds(unit, 4);
        "Number 1".clone_into(&mut list.saved[2].name);
        list
    };
    let on = |n: usize, name: &str| (name.to_owned(), file(n));

    let (ctx, mut app, eq) = one(EQ, 4);
    app.set_preset_sounds(EQ.to_owned(), twins(EQ));
    app.dialog = window(eq);
    for (by, (n, name)) in [(1, (0, "Number 0")), (1, (1, "Number 1")), (1, (2, "Number 1")), (-1, (1, "Number 1"))] {
        app.apply_dialog_action(DialogAction::FaceStepPreset { bay: eq, by });
        let _ = turn(&ctx, &mut app);
        assert_eq!((at(&app, eq).0, says(&app)), (n as f32 / 100.0, on(n, name)));
    }

    let (ctx, mut app, amp) = one(AMP_PATH, 4);
    let pedal = pedal_bay(pedal_board_of(amp).expect("a board"), 0).expect("a first pedal");
    app.set_plugin(pedal, Some(COMP));
    app.set_bay_face(pedal, face(COMP, 0.6, 0.4));
    app.set_preset_sounds(COMP.to_owned(), twins(COMP));
    app.dialog = window(pedal);
    app.apply_dialog_action(DialogAction::FaceStepPreset { bay: pedal, by: -1 });
    let _ = turn(&ctx, &mut app);
    assert_eq!((at(&app, pedal), at(&app, amp)), ((0.03, 0.9), (0.7, 0.2)), "the pedal's arrow turned the amp");
    assert_eq!(says(&app), on(3, "Number 3"));

    let (ctx, mut app) = headless(Caps::DESKTOP);
    let keys = app.strip_slot_bay(StripRef::Row(2), 0).expect("a bay");
    app.set_plugin(keys, Some(dialogs::KEYS_PATH));
    app.set_keys_patch_of(2, 1);
    let unit = crate::preset::keys_unit(1);
    let mut list = twins(&unit);
    for (n, p) in list.saved.iter_mut().enumerate() {
        p.values = vec![(crate::preset::keys_symbol(0), n as f64 / 10.0)];
    }
    app.set_preset_sounds(unit, list);
    app.open_keys_picker(2);
    let _ = turn(&ctx, &mut app);
    assert_eq!(says(&app), Default::default(), "a sound nobody has loaded a preset on is on one");
    for (by, (n, name)) in [(2, (1, "Number 1")), (1, (2, "Number 1")), (-3, (3, "Number 3"))] {
        app.apply_dialog_action(DialogAction::StepKeysPreset { slot: 2, by });
        let _ = turn(&ctx, &mut app);
        assert_eq!((app.keys_params_of(2)[0], says(&app)), (n as f32 / 10.0, on(n, name)));
    }
}

/// **The IR's arrows step its impulses, by the one road every step takes**: a
/// controller and a key get what the strip does, with the window shut as well.
/// More than one at once goes that far, and round; and a preset that is saved
/// for it is a row of the menu and never a step.
///
/// Undone (the IR left out of `preset_step`), the arrow lands the first of its
/// presets and turns the knobs.
#[test]
fn the_irs_arrows_step_impulses_on_the_same_road() {
    let root = project_scratch("irroad");
    for name in ["a.wav", "b.wav", "c.wav", "d.wav"] {
        std::fs::write(root.join(name), "impulse").expect("a file");
    }
    let holds = |name: &str| vec![("ir_path".to_owned(), root.join(name).to_string_lossy().into_owned())];
    let (ctx, mut app, ir) = one(IR, 3);
    app.set_bay_face(ir, BuiltinFace { extra: holds("a.wav"), ..face(IR, 0.7, 0.2) });
    let moments = app.history.len();
    for (by, want) in [(1, "b.wav"), (2, "d.wav"), (1, "a.wav"), (-1, "d.wav"), (-6, "b.wav"), (4, "b.wav")] {
        app.apply_dialog_action(DialogAction::FaceStepPreset { bay: ir, by });
        let _ = turn(&ctx, &mut app);
        let face = app.bay_face(ir).expect("a face");
        assert_eq!((&face.extra, at(&app, ir)), (&holds(want), (0.7, 0.2)), "{by} on");
    }
    assert_eq!(app.history.len(), moments + 1, "a run of impulses is not one moment");
    app.undo();
    let _ = host(&mut app);
    assert_eq!(app.bay_face(ir).expect("a face").extra, holds("a.wav"));
    let _ = std::fs::remove_dir_all(&root);
}

/// One controller that is plugged in, and no port behind it.
struct Pads;

impl MidiPorts for Pads {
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
        vec!["Pads".to_owned()]
    }
}

/// `source` of that controller on `target`, as a person would have put it.
fn assigned(app: &mut TangentApp, source: Source, target: ControlName, way: Way) {
    app.set_ports(Some(Box::new(Pads)));
    app.note_the_slots();
    let mut a = Assignment::new("Pads", 0, source, target, way);
    a.tenant = target.bay().and_then(|bay| app.plugin(bay)).unwrap_or_default().to_owned();
    app.assign_control(a);
}

/// What the host does with a message, between two frames.
fn heard(ctx: &egui::Context, app: &mut TangentApp, bytes: [u8; 3]) {
    app.hear_control(0, 1, &bytes, false);
    app.move_controls(ctx);
}

/// **A controller's press steps presets as the arrow does**, its window shut:
/// the same list, on and back, and however many presses it was, one undo goes
/// to where the run began. An IR steps its impulses, as its arrows do.
///
/// Undone (`tie_presets` doing nothing), the first press leaves the knobs where
/// they were. With the step taken in the middle of the message's own batch and
/// not where presets land, three presses on the IR were three moments.
#[test]
fn a_controllers_press_steps_as_the_arrow_does() {
    let (ctx, mut app, eq) = one(EQ, 4);
    let (next, prev) = (ControlName::PresetNext(eq), ControlName::PresetPrev(eq));
    assert_eq!(app.control_read(&next), None, "it stands nowhere");
    assert!(!app.control_set(&next, 1.0), "it is pressed and not set");
    assigned(&mut app, Source::Note(36), next, Way::Press);
    let press = |ctx: &egui::Context, app: &mut TangentApp| {
        // No question on the screen, under which a pad does nothing.
        app.dialog = None;
        heard(ctx, app, [0x90, 36, 100]);
        heard(ctx, app, [0x80, 36, 0]);
        let _ = turn(ctx, app);
    };
    let moments = app.history.len();
    for want in [0.0, 0.01, 0.02] {
        press(&ctx, &mut app);
        assert_eq!(at(&app, eq), (want, 0.9));
    }
    assert!(app.control_press(&prev));
    let _ = turn(&ctx, &mut app);
    assert_eq!(at(&app, eq), (0.01, 0.9));
    assert_eq!(app.history.len(), moments + 1, "a run of presses is not one moment");
    app.undo();
    let _ = host(&mut app);
    assert_eq!(at(&app, eq), (0.7, 0.2));

    let root = project_scratch("irpad");
    for name in ["a.wav", "b.wav", "c.wav", "d.wav"] {
        std::fs::write(root.join(name), "impulse").expect("a file");
    }
    let holds = |name: &str| vec![("ir_path".to_owned(), root.join(name).to_string_lossy().into_owned())];
    let (ctx, mut app, ir) = one(IR, 3);
    app.set_bay_face(ir, BuiltinFace { extra: holds("a.wav"), ..face(IR, 0.7, 0.2) });
    assigned(&mut app, Source::Note(36), ControlName::PresetNext(ir), Way::Press);
    let moments = app.history.len();
    for want in ["b.wav", "c.wav", "d.wav"] {
        press(&ctx, &mut app);
        assert_eq!(app.bay_face(ir).expect("a face").extra, holds(want));
    }
    assert_eq!(app.history.len(), moments + 1, "a run of impulses is not one moment");
    app.undo();
    let _ = host(&mut app);
    assert_eq!(app.bay_face(ir).expect("a face").extra, holds("a.wav"));
    let _ = std::fs::remove_dir_all(&root);
}

/// **A preset stepped to while a knob is still in motion is a step of its
/// own**, and what the knob has done until then is another: undo takes back the
/// preset and leaves the fader, and the next one takes back the fader.
///
/// Undone (`end_movement` left out of `land_preset`), one undo takes both.
#[test]
fn a_preset_in_the_middle_of_a_movement_is_a_step_of_its_own() {
    let (ctx, mut app, eq) = one(EQ, 4);
    let fader = ControlName::Strip(eq.seat.node, StripControl::Gain);
    let stood = app.control_read(&fader).expect("a fader");
    assigned(&mut app, Source::Cc(21), fader, Way::Jump);
    heard(&ctx, &mut app, [0xB0, 21, 40]);
    let swept = app.control_read(&fader).expect("a fader");
    assert!((swept - stood).abs() > 0.1 && app.controls.moving(), "fixture: no movement");
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    assert_eq!((at(&app, eq), app.control_read(&fader)), ((0.0, 0.9), Some(swept)));
    app.undo();
    let _ = host(&mut app);
    assert_eq!((at(&app, eq), app.control_read(&fader)), ((0.7, 0.2), Some(swept)), "the undo took the fader too");
    app.undo();
    assert_eq!(app.control_read(&fader), Some(stood));
}

/// **An impulse on its way goes where its plugin goes.** Until the host has it
/// the bay says what was asked for over what the host still pushes; dragged to
/// another bay meanwhile, the plugin takes that along, and the IR that took
/// its place says what the host says of it.
///
/// Undone (`Steps::carry` left out of `carry_presets`), the plugin's new bay
/// goes back to the impulse before the step.
#[test]
fn a_dragged_ir_takes_the_impulse_it_was_asked_for_along() {
    let root = project_scratch("ircarry");
    for name in ["a.wav", "b.wav"] {
        std::fs::write(root.join(name), "impulse").expect("a file");
    }
    let holds = |name: &str| vec![("ir_path".to_owned(), root.join(name).to_string_lossy().into_owned())];
    let (_, mut app, ir) = one(IR, 0);
    let says = |app: &mut TangentApp, bay: SeatBay, name: &str| {
        app.set_bay_face(bay, BuiltinFace { extra: holds(name), ..face(IR, 0.7, 0.2) });
        app.bay_face(bay).expect("a face").extra.clone()
    };
    let _ = says(&mut app, ir, "a.wav");
    app.preset_step(ir, 1);
    let next = app.strip_slot_bay(StripRef::Row(0), 1).expect("the next bay");
    app.set_plugin(next, Some(IR));
    let _ = says(&mut app, next, "a.wav");
    app.trade_bays(ir, next);
    assert_eq!(says(&mut app, next, "a.wav"), holds("b.wav"), "the step was lost on the way");
    assert_eq!(says(&mut app, ir, "a.wav"), holds("a.wav"), "the other IR says an impulse nobody asked it for");
    let _ = std::fs::remove_dir_all(&root);
}

/// **Two presets with the same settings are two stops of an arrow**, on and
/// back, and each says its own name and marks its own row while the panel is on
/// it. A copy saved without turning a knob is the ordinary way to have two, and
/// the arrow was stuck on it: the panel read as the first of the two, so the
/// next press landed the second once more, and nothing past it was reached.
///
/// Undone (the row last put on left out of `standing_preset`), the second press
/// lands Number 2 and says Number 1.
#[test]
fn two_presets_with_the_same_settings_are_two_stops() {
    let copies = |unit: &str| {
        let mut list = sounds(unit, 5);
        for n in [2, 3] {
            list.saved[n].values = list.saved[1].values.clone();
        }
        list
    };
    let on = |app: &TangentApp, bay: SeatBay| (app.preset_standing(bay), app.preset_standing_row(bay));
    let says = |n: usize| (Some(format!("Number {n}")), Some(file(n)));
    for unit in [EQ, COMP] {
        let (ctx, mut app, bay) = one(unit, 0);
        app.set_preset_sounds(unit.to_owned(), copies(unit));
        for (by, met) in [(1, [0, 1, 2, 3, 4, 0]), (-1, [4, 3, 2, 1, 0, 4])] {
            for n in met {
                app.preset_step(bay, by);
                let _ = turn(&ctx, &mut app);
                assert_eq!(on(&app, bay), says(n), "{unit}, {by} on");
            }
        }
        // Picked off the menu it is that row's too, and turned away from it and
        // back by hand it is still the one the hand came from.
        app.apply_dialog_action(DialogAction::FaceLoadPreset { bay, unit: unit.to_owned(), path: file(3) });
        app.set_preset_loaded(PresetLoaded { bay: Some(bay), ..copies(unit).saved.swap_remove(3) });
        let _ = turn(&ctx, &mut app);
        app.set_bay_param(bay, 0, 0.4);
        assert_eq!(on(&app, bay), (None, None));
        app.set_bay_param(bay, 0, 0.01);
        assert_eq!(on(&app, bay), says(3));
        // Nobody can know which it was once the song has been shut: the first.
        app.preset_places.clear();
        assert_eq!(on(&app, bay), says(1));
    }

    // Keys, whose knobs are its track's.
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let keys = app.strip_slot_bay(StripRef::Row(2), 0).expect("a bay");
    app.set_plugin(keys, Some(dialogs::KEYS_PATH));
    app.set_keys_patch_of(2, 1);
    let unit = crate::preset::keys_unit(1);
    let mut list = sounds(&unit, 4);
    for (n, p) in list.saved.iter_mut().enumerate() {
        p.values = vec![(crate::preset::keys_symbol(0), [0.2, 0.2, 0.2, 0.6][n])];
    }
    app.set_preset_sounds(unit, list);
    for (by, met) in [(1, [0, 1, 2, 3, 0]), (-1, [3, 2, 1, 0, 3])] {
        for n in met {
            app.preset_step(keys, by);
            frame(&ctx, &mut app);
            assert_eq!(on(&app, keys), says(n), "Keys, {by} on");
        }
    }
}

/// **A copy of the preset a fresh amp opens on is a stop as well**, and Init
/// goes back to the preset and not to the copy.
///
/// Undone (the row last put on left out of `standing_preset`), the first press
/// back lands My amp and says Front Door; `preset_put_on` left out of
/// `back_to_start`, Init says My amp.
#[test]
fn a_copy_of_the_start_preset_is_a_stop_and_init_is_not_it() {
    let (ctx, mut app, amp) = one(AMP_PATH, 0);
    let mut list = sounds(AMP_PATH, 4);
    "Front Door".clone_into(&mut list.saved[0].name);
    "My amp".clone_into(&mut list.saved[3].name);
    list.saved[3].values = list.saved[0].values.clone();
    list.start = Some(PresetLoaded { path: String::new(), ..list.saved[0].clone() });
    app.set_preset_sounds(AMP_PATH.to_owned(), list);
    app.set_bay_param(amp, 0, 0.0);
    app.set_bay_param(amp, 1, 0.9);
    let mut met = vec![app.preset_standing(amp)];
    for by in [-1, -1, 1, 1, 1] {
        app.preset_step(amp, by);
        let _ = turn(&ctx, &mut app);
        met.push(app.preset_standing(amp));
    }
    let met: Vec<&str> = met.iter().map(|m| m.as_deref().unwrap_or("none")).collect();
    assert_eq!(met, ["Front Door", "My amp", "Number 2", "My amp", "Front Door", "Number 1"]);
    app.preset_step(amp, 2);
    let _ = turn(&ctx, &mut app);
    assert_eq!(app.preset_standing(amp).as_deref(), Some("My amp"), "fixture");
    app.apply_dialog_action(DialogAction::FaceStart { bay: amp });
    let _ = turn(&ctx, &mut app);
    assert_eq!((app.preset_standing(amp).as_deref(), app.preset_standing_row(amp)), (Some("Front Door"), Some(file(0))));
}

/// **What was just saved is what the panel is on**, though another preset has
/// the very same settings, once the folder that holds it has been read. On Keys
/// the same. A list read before the file was written says nothing of it yet,
/// and a load meanwhile is where the panel is then.
///
/// Undone (`preset_saved_as` left out of the two saves), the strip goes on
/// saying the preset the copy was made from.
#[test]
fn what_was_just_saved_is_what_the_panel_is_on() {
    let (ctx, mut app, eq) = one(EQ, 4);
    let kept = |unit: &str, from: &PresetLoaded| {
        let mut list = sounds(unit, 4);
        list.saved[1] = from.clone();
        list.saved.push(PresetLoaded { name: "Mine".to_owned(), path: file(9), ..from.clone() });
        list
    };
    app.preset_step(eq, 2);
    let _ = turn(&ctx, &mut app);
    assert_eq!(app.preset_standing(eq).as_deref(), Some("Number 1"));
    app.apply_dialog_action(DialogAction::FaceSavePreset { bay: eq, name: " Mine ".to_owned() });
    app.set_preset_sounds(EQ.to_owned(), sounds(EQ, 4));
    assert_eq!(app.preset_standing(eq).as_deref(), Some("Number 1"), "it is on a preset with no file yet");
    let own = sounds(EQ, 4).saved.swap_remove(1);
    app.set_preset_sounds(EQ.to_owned(), kept(EQ, &own));
    assert_eq!(app.preset_standing(eq).as_deref(), Some("Mine"));
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    assert_eq!(app.preset_standing_row(eq), Some(file(0)), "the step did not go on from the one saved");

    app.apply_dialog_action(DialogAction::FaceSavePreset { bay: eq, name: "Mine".to_owned() });
    app.preset_step(eq, 1);
    let _ = turn(&ctx, &mut app);
    app.set_preset_sounds(EQ.to_owned(), kept(EQ, &own));
    assert_eq!(app.preset_standing(eq).as_deref(), Some("Number 1"), "a save took the panel off a later step");

    let keys = app.strip_slot_bay(StripRef::Row(2), 0).expect("a bay");
    app.set_plugin(keys, Some(dialogs::KEYS_PATH));
    let unit = crate::preset::keys_unit(app.keys_patch_of(2));
    let from = PresetLoaded { unit: unit.clone(), values: crate::preset::keys_values(&app.keys_params_of(2)), ..own };
    app.set_preset_sounds(unit.clone(), PresetSounds { start: None, saved: vec![from.clone()] });
    app.apply_dialog_action(DialogAction::SaveKeysPreset { slot: 2, name: "Mine".to_owned() });
    app.set_preset_sounds(unit.clone(), kept(&unit, &from));
    assert_eq!(app.preset_standing(keys).as_deref(), Some("Mine"));
}
