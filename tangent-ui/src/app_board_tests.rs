//! **The amp's preset and its board** (`app_board.rs`): what a save writes,
//! what a load lands, and what one Cmd+Z takes back. The host's half, where
//! the settings reach the plugins, is `engine_bridge`'s.

use super::tests::{headless, headless_with, preset_answered};
use super::*;
use crate::desk_id::SeatBay;
use crate::faces_amp::AMP_PATH;
use crate::ports::{BaySettings, BuiltinFace, BuiltinFaceParam, PresetLoaded, SeatLoaded};
use crate::preset::{board_key, board_of};

const COMP: &str = "@tangent-comp";
const DRIVE: &str = "@tangent-drive";
const ECHO: &str = "@tangent-echo";
const PLATE: &str = "@tangent-plate";
const HOSTED: &str = "/Library/Audio/Plug-Ins/VST3/Room.vst3";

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

fn settings(bay: SeatBay, path: &str, a: f32, b: f32) -> BaySettings {
    BaySettings { bay, path: path.to_owned(), values: vec![("a".to_owned(), a), ("b".to_owned(), b)], extra: Vec::new() }
}

fn seat(path: &str, on: bool, a: f64, b: f64) -> SeatLoaded {
    SeatLoaded { path: path.to_owned(), on, values: vec![("a".to_owned(), a), ("b".to_owned(), b)], extra: Vec::new() }
}

/// An amp in track 0's first bay with its window open: a comp in circuit on
/// its first pedal, an echo out of circuit on its second, a hosted plugin in
/// circuit on its third, nothing on the rest. The amp's bay, then the seven.
fn an_amp_with_a_board() -> (egui::Context, TangentApp, SeatBay, Vec<SeatBay>) {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let amp = app.strip_slot_bay(recorder::StripRef::Row(0), 0).expect("track 0's first bay");
    let owner = pedal_board_of(amp).expect("a track has a board");
    let pedals: Vec<SeatBay> = (0..recorder::AMP_PEDALS).filter_map(|n| pedal_bay(owner, n)).collect();
    app.set_plugin(amp, Some(AMP_PATH));
    for (n, path) in [Some(COMP), Some(ECHO), Some(HOSTED), None, None, None, None].into_iter().enumerate() {
        app.set_plugin(pedals[n], path);
        app.set_bay_bypass(pedals[n], n == 1);
    }
    app.set_bay_face(amp, face(AMP_PATH, 0.7, 0.2));
    app.set_bay_face(pedals[0], face(COMP, 0.6, 0.4));
    app.set_bay_face(pedals[1], face(ECHO, 0.3, 0.9));
    app.dialog = Some(Dialog::InsertFace { bay: amp, live: Box::default() });
    app.commit_undo_moment();
    let _ = app.take_bay_settings();
    (ctx, app, amp, pedals)
}

fn frame(ctx: &egui::Context, app: &mut TangentApp) {
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame(ctx));
}

/// What a host does with what it is handed: the bays it lands play it, and
/// say so.
fn host(app: &mut TangentApp) -> Vec<BaySettings> {
    let taken = app.take_bay_settings();
    for s in &taken {
        let at = |n: usize| s.values[n].1;
        app.set_bay_face(s.bay, face(&s.path, at(0), at(1)));
    }
    taken
}

/// **An amp's preset is saved with the board as it stands**: each pedal by
/// its path with its switch and its knobs, a hosted plugin by its path, and
/// an empty place as empty. With the board left out of `FaceSavePreset` the
/// request carried nothing but the amp's own knobs. Another unit's preset
/// carries none, and neither does an amp no board stands in front of.
#[test]
fn an_amps_preset_is_saved_with_the_board_as_it_stands() {
    let (_ctx, mut app, amp, _) = an_amp_with_a_board();
    let save = |app: &mut TangentApp, bay: SeatBay| {
        while app.take_recorder_request().is_some() {}
        app.apply_dialog_action(DialogAction::FaceSavePreset { bay, name: "Mine".to_owned() });
        match app.take_recorder_request() {
            Some(recorder::RecorderRequest::SavePreset { unit, extra, .. }) => (unit, extra),
            other => panic!("{other:?}"),
        }
    };
    let (unit, state) = save(&mut app, amp);
    assert_eq!(unit, AMP_PATH);
    let text = |n: usize| state.iter().find(|(k, _)| *k == board_key(n)).map(|(_, t)| t.as_str());
    assert_eq!(text(0), Some("@tangent-comp\non\na=0.6\nb=0.4\n"));
    assert_eq!(text(1), Some("@tangent-echo\noff\na=0.3\nb=0.9\n"));
    assert_eq!(text(2), Some("/Library/Audio/Plug-Ins/VST3/Room.vst3\non\n"));
    assert!((3..7).all(|n| text(n) == Some("")), "an empty place was not written as one: {state:?}");

    let master = app.strip_slot_bay(recorder::StripRef::Master, 0).expect("the master's first bay");
    app.set_plugin(master, Some(AMP_PATH));
    app.set_bay_face(master, face(AMP_PATH, 0.5, 0.5));
    assert_eq!(board_of(&save(&mut app, master).1), None, "the master's amp was saved with somebody's board");
    app.set_plugin(master, Some(COMP));
    app.set_bay_face(master, face(COMP, 0.5, 0.5));
    assert_eq!(board_of(&save(&mut app, master).1), None, "a comp was saved with a board");
}

/// **An amp preset lands on the amp and its pedals as one moment, and one
/// Cmd+Z puts back every one of them**: the pedal that stayed turned where
/// it is, the pedal that was replaced, the one switched, the place emptied.
/// The settings go to the host both ways (the moment's words name the pedals
/// and nothing of their knobs: without `Moment::settings` the undo sent
/// none, and the board came home at the preset's settings), and the redo
/// brings back what the hand had turned since.
#[test]
fn an_amp_preset_is_one_moment_and_undo_puts_back_the_amp_and_every_pedal() {
    let (ctx, mut app, amp, pedals) = an_amp_with_a_board();
    let standing = |app: &TangentApp| -> Vec<(Option<String>, bool)> {
        pedals.iter().map(|p| (app.plugin(*p).map(str::to_owned), app.bay_bypassed(*p))).collect()
    };
    let before = standing(&app);
    let moments = app.history.len();
    let mut board = vec![SeatLoaded::default(); recorder::AMP_PEDALS];
    board[0] = seat(COMP, false, 0.1, 0.4);
    board[1] = seat(DRIVE, true, 0.8, 0.5);
    preset_answered(&mut app, amp, PresetLoaded {
        unit: AMP_PATH.to_owned(),
        name: "Tone".to_owned(),
        values: vec![("a".to_owned(), 0.25), ("b".to_owned(), 0.2)],
        board: Some(board),
        ..Default::default()
    });
    frame(&ctx, &mut app);
    let after = standing(&app);
    assert_eq!(after[0], (Some(COMP.to_owned()), true));
    assert_eq!(after[1], (Some(DRIVE.to_owned()), false), "the pedal that came in is out of circuit");
    assert!(after[2..].iter().all(|s| *s == (None, false)), "a place the preset leaves empty is not");
    assert_eq!(app.history.len(), moments + 1, "one preset is not one moment");
    let landed = host(&mut app);
    assert_eq!(
        landed,
        [settings(amp, AMP_PATH, 0.25, 0.2), settings(pedals[0], COMP, 0.1, 0.4), settings(pedals[1], DRIVE, 0.8, 0.5)]
    );

    // A hand on the drive, and then everything back.
    app.set_bay_param(pedals[1], 0, 0.95);
    app.undo();
    assert_eq!(standing(&app), before, "the undo did not put the pedals back");
    let back = host(&mut app);
    assert_eq!(
        back,
        [settings(amp, AMP_PATH, 0.7, 0.2), settings(pedals[0], COMP, 0.6, 0.4), settings(pedals[1], ECHO, 0.3, 0.9)],
        "the undo did not put the settings back"
    );
    app.redo();
    assert_eq!(standing(&app), after, "the redo did not stand the preset's pedals again");
    assert_eq!(
        host(&mut app),
        [settings(amp, AMP_PATH, 0.25, 0.2), settings(pedals[0], COMP, 0.1, 0.4), settings(pedals[1], DRIVE, 0.95, 0.5)],
        "the redo lost the knob turned after the preset"
    );
}

/// **A preset that says nothing about the board leaves the pedals alone**,
/// which is every one saved before today, and it is a moment all the same: a
/// moment with the words of the one before it, which was dropped, so Cmd+Z
/// after it took away the edit before the preset instead of the preset.
/// The same preset again turns nothing, and is no moment.
#[test]
fn a_preset_with_no_board_turns_the_amp_and_leaves_the_pedals() {
    let (ctx, mut app, amp, pedals) = an_amp_with_a_board();
    let load = |app: &mut TangentApp| {
        preset_answered(app, amp, PresetLoaded {
            unit: AMP_PATH.to_owned(),
            values: vec![("a".to_owned(), 0.25), ("b".to_owned(), 0.2)],
            ..Default::default()
        });
        frame(&ctx, app);
        host(app)
    };
    let (moments, bays) = (app.history.len(), app.settings.plugins.clone());
    assert_eq!(load(&mut app), [settings(amp, AMP_PATH, 0.25, 0.2)]);
    assert_eq!(app.settings.plugins, bays, "a preset with no board moved a pedal");
    assert!(app.bay_bypassed(pedals[1]) && !app.bay_bypassed(pedals[0]));
    assert_eq!(app.history.len(), moments + 1, "a preset that only turns knobs is not a moment");
    let _ = load(&mut app);
    assert_eq!(app.history.len(), moments + 1, "a preset that turned nothing is a moment");
    app.undo();
    assert_eq!(host(&mut app), [settings(amp, AMP_PATH, 0.7, 0.2)]);
}

/// An amp with no board in front of it (the master's) takes a preset's knobs
/// and stands nothing anywhere.
#[test]
fn an_amp_with_no_board_takes_the_knobs_alone() {
    let (ctx, mut app) = headless_with(Caps::DESKTOP, Settings::default());
    let master = app.strip_slot_bay(recorder::StripRef::Master, 0).expect("the master's first bay");
    app.set_plugin(master, Some(AMP_PATH));
    app.set_bay_face(master, face(AMP_PATH, 0.7, 0.2));
    app.dialog = Some(Dialog::InsertFace { bay: master, live: Box::default() });
    let bays = app.settings.plugins.clone();
    preset_answered(&mut app, master, PresetLoaded {
        unit: AMP_PATH.to_owned(),
        values: vec![("a".to_owned(), 0.25)],
        board: Some(vec![seat(COMP, true, 0.5, 0.5); recorder::AMP_PEDALS]),
        ..Default::default()
    });
    frame(&ctx, &mut app);
    assert_eq!(app.settings.plugins, bays);
    assert_eq!(app.take_bay_settings().len(), 1);
}

/// **An amp that opens on `Start`**, on the board of [`an_amp_with_a_board`]:
/// what the host pushes for it, with `saved` in the folder.
fn a_start(saved: &[(&str, PresetLoaded)]) -> crate::ports::PresetSounds {
    let mut board = vec![SeatLoaded::default(); recorder::AMP_PEDALS];
    board[0] = seat(COMP, true, 0.6, 0.4);
    board[1] = seat(ECHO, false, 0.3, 0.9);
    board[2] = SeatLoaded { path: HOSTED.to_owned(), on: true, ..Default::default() };
    let start = PresetLoaded {
        unit: AMP_PATH.to_owned(),
        name: "Start".to_owned(),
        values: vec![("a".to_owned(), 0.7), ("b".to_owned(), 0.2)],
        board: Some(board),
        ..Default::default()
    };
    crate::ports::PresetSounds {
        saved: saved.iter().map(|(name, p)| PresetLoaded { name: (*name).to_owned(), ..p.clone() }).collect(),
        start: Some(start),
    }
}

/// **The strip names the preset the panel is on, by where it stands and not
/// by what was loaded last.** A knob, a pedal's switch, a pedal's knob or a
/// pedal gone takes the name away and putting it back brings it back; a move
/// to another bay of the track, with the undo of it, keeps it; and the
/// window says it. The start is said first, and with no file of its own; a
/// name the user gave its file is said instead, and a preset of the user's
/// that is called what it is called and is something else is not claimed.
///
/// Undone (the pedals left out of `stands_on`), a pedal switched in keeps
/// the name.
#[test]
fn the_strip_names_the_preset_the_panel_is_on() {
    let (ctx, mut app, amp, pedals) = an_amp_with_a_board();
    let on = |app: &TangentApp, bay: SeatBay| app.preset_standing(bay);
    assert_eq!(on(&app, amp), None, "a name before the host has pushed any");
    app.set_preset_sounds(AMP_PATH.to_owned(), a_start(&[]));
    let start = Some("Start".to_owned());
    assert_eq!(on(&app, amp), start, "no file, no name");

    app.set_bay_param(amp, 0, 0.71);
    assert_eq!(on(&app, amp), None, "a knob");
    app.set_bay_param(amp, 0, 0.7);
    assert_eq!(on(&app, amp), start);
    app.set_bay_bypass(pedals[1], false);
    assert_eq!(on(&app, amp), None, "a pedal switched in");
    app.set_bay_bypass(pedals[1], true);
    assert_eq!(on(&app, amp), start);
    app.set_bay_param(pedals[0], 1, 0.9);
    assert_eq!(on(&app, amp), None, "a pedal's knob");
    app.set_bay_param(pedals[0], 1, 0.4);
    assert_eq!(on(&app, amp), start);
    app.set_plugin(pedals[4], Some(DRIVE));
    assert_eq!(on(&app, amp), None, "a pedal more");
    app.set_plugin(pedals[4], None);
    assert_eq!(on(&app, amp), start);

    frame(&ctx, &mut app);
    let Some(Dialog::InsertFace { live, .. }) = &app.dialog else { panic!("the window closed") };
    assert_eq!((live.preset_on.as_str(), live.preset_start.as_str()), ("Start", "Start"), "the window does not say it");

    let loud = PresetLoaded { values: vec![("a".to_owned(), 0.9), ("b".to_owned(), 0.2)], ..a_start(&[]).start.expect("it") };
    let same = a_start(&[]).start.expect("it");
    let mut said = |saved: &[(&str, PresetLoaded)]| {
        app.set_preset_sounds(AMP_PATH.to_owned(), a_start(saved));
        on(&app, amp)
    };
    assert_eq!(said(&[("Loud", loud.clone()), ("Aardvark", same.clone()), ("Start", same.clone())]), start);
    assert_eq!(said(&[("Loud", loud.clone()), ("Mine", same.clone())]).as_deref(), Some("Mine"), "a file renamed");
    assert_eq!(said(&[("Start", loud.clone())]), None, "the user's own Start is something else");
    assert_eq!(said(&[("Loud", loud)]), start, "the file deleted");

    // Moved, with its knobs, to the next bay along, and back.
    let next = app.strip_slot_bay(recorder::StripRef::Row(0), 1).expect("the next bay");
    app.trade_bays(amp, next);
    app.set_bay_face(next, face(AMP_PATH, 0.7, 0.2));
    assert_eq!((on(&app, next), on(&app, amp)), (start.clone(), None), "a move lost the name");
    app.undo();
    app.set_bay_face(amp, face(AMP_PATH, 0.7, 0.2));
    assert_eq!((on(&app, amp), on(&app, next)), (start, None), "its undo lost the name");
}

/// **An amp from before the Verb is still on its preset**: a song keeps the
/// Plate its board was saved with, and while neither reverb is in circuit the
/// strip goes on saying the name. Switched in, or a knob of anything else
/// turned, or any other pedal in the Verb's place, and it does not; and a
/// preset with its Verb on is another sound than a Plate that is off.
///
/// Undone (the Plate not passed over in `stands_on`), every amp in every song
/// loses its name.
#[test]
fn an_older_boards_plate_does_not_take_the_presets_name_away() {
    use crate::faces_verb::VERB_PATH;
    let (_ctx, mut app, amp, pedals) = an_amp_with_a_board();
    let sounds = |verb_on: bool| {
        let mut sounds = a_start(&[]);
        let board = sounds.start.as_mut().and_then(|p| p.board.as_mut()).expect("a board");
        board[6] = seat(VERB_PATH, verb_on, 0.5, 0.5);
        sounds
    };
    app.set_preset_sounds(AMP_PATH.to_owned(), sounds(false));
    assert_eq!(app.preset_standing(amp), None, "nothing stands in the last place");
    app.set_plugin(pedals[6], Some(PLATE));
    app.set_bay_bypass(pedals[6], true);
    app.set_bay_face(pedals[6], face(PLATE, 0.34, 0.8));
    let start = Some("Start".to_owned());
    assert_eq!(app.preset_standing(amp), start);
    app.set_bay_bypass(pedals[6], false);
    assert_eq!(app.preset_standing(amp), None, "the Plate is heard");
    app.set_bay_bypass(pedals[6], true);
    app.set_bay_param(amp, 0, 0.71);
    assert_eq!(app.preset_standing(amp), None, "a knob of the amp");
    app.set_bay_param(amp, 0, 0.7);
    app.set_preset_sounds(AMP_PATH.to_owned(), sounds(true));
    assert_eq!(app.preset_standing(amp), None, "the preset's own reverb is on");
    app.set_preset_sounds(AMP_PATH.to_owned(), sounds(false));
    app.set_plugin(pedals[6], Some(DRIVE));
    app.set_bay_bypass(pedals[6], true);
    assert_eq!(app.preset_standing(amp), None, "a drive in the reverb's place");
    assert_eq!(app.plugin(pedals[6]), Some(DRIVE), "looking changed the board");
}

/// **Init on a unit that opens on a preset is that preset landed**: one
/// moment for the amp and its pedals, nothing at all when it is on it
/// already, and the knobs alone where there is no board. A unit of any other
/// kind has its own start's knobs put back.
///
/// Undone (`FaceStart` answered with the amp's knobs alone), the board stays
/// where the hand had it.
#[test]
fn init_lands_the_start_with_its_pedals_as_one_moment() {
    let (_ctx, mut app, amp, pedals) = an_amp_with_a_board();
    app.set_preset_sounds(AMP_PATH.to_owned(), a_start(&[]));
    let moments = app.history.len();
    let init = |app: &mut TangentApp, bay: SeatBay| app.apply_dialog_action(DialogAction::FaceStart { bay });
    init(&mut app, amp);
    assert_eq!(app.history.len(), moments, "an Init that changes nothing is a moment");

    app.set_bay_param(amp, 1, 0.95);
    app.set_bay_bypass(pedals[1], false);
    app.set_plugin(pedals[2], None);
    app.commit_undo_moment();
    let _ = host(&mut app);
    let moments = app.history.len();
    init(&mut app, amp);
    assert_eq!(app.preset_standing(amp).as_deref(), Some("Start"));
    assert_eq!(app.plugin(pedals[2]), Some(HOSTED));
    assert_eq!(app.history.len(), moments + 1, "one Init is not one moment");
    let _ = host(&mut app);
    app.undo();
    let _ = host(&mut app);
    assert_eq!(app.bay_face(amp).map(|f| f.params[1].value), Some(0.95));
    assert_eq!((app.bay_bypassed(pedals[1]), app.plugin(pedals[2])), (false, None), "half of it was undone");

    let master = app.strip_slot_bay(recorder::StripRef::Master, 0).expect("the master's first bay");
    app.set_plugin(master, Some(ECHO));
    app.set_bay_face(master, face(ECHO, 0.1, 0.1));
    init(&mut app, master);
    assert_eq!(app.bay_face(master).map(|f| f.params[0].value), Some(0.1), "a unit with no start was moved");
    let start = PresetLoaded { unit: ECHO.to_owned(), ..a_start(&[]).start.expect("it") };
    app.set_preset_sounds(ECHO.to_owned(), crate::ports::PresetSounds { start: Some(start), saved: Vec::new() });
    init(&mut app, master);
    assert_eq!(app.bay_face(master).map(|f| (f.params[0].value, f.params[1].value)), Some((0.7, 0.2)));
}

/// **Opening a row for one of an amp's knobs leaves the knob where it is.**
/// The row's first node is where the panel stands, so an amp from an older
/// song, whose knobs are not where a fresh one's are, sounds as it did; and
/// a double-click on the row's dial is what goes to where it ships. A hosted
/// plugin's knob, which cannot be read here, starts where it ships.
///
/// Undone (`auto_knob` answering with the shipped value, as a row did), the
/// amp's `a` jumps from 0.7 to 0.5 as its row is opened.
#[test]
fn a_row_opened_on_an_amps_knob_starts_where_the_knob_stands() {
    use crate::automation::AutoParam;
    let (_ctx, mut app, amp, _pedals) = an_amp_with_a_board();
    let hosted = app.strip_slot_bay(recorder::StripRef::Row(0), 1).expect("the next bay");
    app.set_plugin(hosted, Some(HOSTED));
    let ships = |id: u32| crate::ports::FxParam {
        id,
        title: format!("knob {id}"),
        units: String::new(),
        default_normalised: 0.5,
        step_count: 0,
    };
    let bay = || crate::ports::FxParams { params: vec![ships(0), ships(1)], ..Default::default() };
    app.set_rack_fx_params(amp.seat, [bay(), bay(), Default::default()]);
    let lane = AutoLane::Row(0);
    let first = |app: &TangentApp, param| app.arrangement.automation.get(lane, param).and_then(|c| c.points().first()).map(|p| p.value as f32);
    for (bay, id, stands) in [(0, 0, 0.7), (0, 1, 0.2), (1, 0, 0.5)] {
        let param = AutoParam::Plugin { bay, id };
        app.arr_toggle_automation_param(lane, param);
        assert_eq!(first(&app, param), Some(stands), "bay {bay}, knob {id}");
        assert_eq!(app.auto_shipped(lane, param), 0.5);
    }
    // Another amp's face in the bay, not pushed yet: nothing of it is read.
    app.set_plugin(amp, Some(DRIVE));
    assert_eq!(app.auto_resting(lane, AutoParam::Plugin { bay: 0, id: 0 }), 0.5, "the last tenant's knob");
}

/// **A bypassed amp's pedals are out of circuit and their switches are where
/// they were**: what the host publishes grows by the board, what the desk
/// saves, draws and writes into a preset does not. A second amp on the track
/// keeps the board in until it is out too; an amp where no board stands takes
/// nothing with it, and neither does another track's.
///
/// Revert check, performed: with `out_of_circuit` answering the switches
/// alone, the amp's bypass left the comp and the hosted plugin in circuit.
#[test]
fn a_bypassed_amp_stands_its_pedals_down_and_moves_no_switch() {
    let (_ctx, mut app, amp, pedals) = an_amp_with_a_board();
    let set = |bays: &[SeatBay]| bays.iter().copied().collect::<std::collections::BTreeSet<_>>();
    assert_eq!(*app.out_of_circuit(), set(&[pedals[1]]), "with the amp in circuit only the switch counts");

    app.toggle_bay_bypass(amp);
    assert_eq!(*app.out_of_circuit(), set(&[amp, pedals[0], pedals[1], pedals[2]]), "the board stayed in without its amp");
    assert_eq!(*app.bypass(), set(&[amp, pedals[1]]), "a pedal's own switch was moved");
    while app.take_recorder_request().is_some() {}
    app.apply_dialog_action(DialogAction::FaceSavePreset { bay: amp, name: "Mine".to_owned() });
    let Some(recorder::RecorderRequest::SavePreset { extra, .. }) = app.take_recorder_request() else {
        panic!("nothing was saved");
    };
    let word = |n: usize| extra.iter().find(|(k, _)| *k == board_key(n)).and_then(|(_, t)| t.lines().nth(1));
    assert_eq!((word(0), word(1), word(2)), (Some("on"), Some("off"), Some("on")), "the preset took the amp's switch for the pedals'");

    // A second amp in circuit is in front of the same board.
    let second = app.strip_slot_bay(recorder::StripRef::Row(0), 1).expect("track 0's second bay");
    app.set_plugin(second, Some(AMP_PATH));
    assert_eq!(*app.out_of_circuit(), set(&[amp, pedals[1]]), "the board stood down under an amp in circuit");
    app.toggle_bay_bypass(second);
    assert!(app.out_of_circuit().contains(&pedals[0]), "both amps are out and the board is in");
    app.toggle_bay_bypass(amp);
    app.toggle_bay_bypass(second);
    assert_eq!(*app.out_of_circuit(), set(&[pedals[1]]), "the pedals did not come back as they were");

    // An amp in the second row stands behind the same board, on a plain
    // track and on a folder.
    let below = SeatBay::new(amp.seat.node, crate::desk_id::Rack::Chain(1), 0);
    app.set_plugin(below, Some(AMP_PATH));
    app.set_plugin(second, None);
    app.toggle_bay_bypass(amp);
    for folder in [false, true] {
        app.settings.rows[0].folder = folder;
        assert_eq!(*app.out_of_circuit(), set(&[amp, pedals[1]]), "folder {folder}: the second row's amp is in and its board is out");
    }
    app.settings.rows[0].folder = false;
    app.set_plugin(below, None);
    app.toggle_bay_bypass(amp);

    // The master's amp has no board, and this one is not its.
    let master = app.strip_slot_bay(recorder::StripRef::Master, 0).expect("the master's first bay");
    app.set_plugin(master, Some(AMP_PATH));
    app.toggle_bay_bypass(master);
    assert_eq!(*app.out_of_circuit(), set(&[master, pedals[1]]), "another strip's amp took this board out");
}
