//! **Tangent Verb, whole**: the app, the host's roads and the engine
//! together, wherever a bay can be. What the reverb sounds like is held in
//! `units::verb`, its dials and its state in `builtin_fx`, its panel in the
//! face's own crate; here is what only means something once all of them are
//! one plugin on a desk. The picker's half is the app's (`app_verb_tests`).
//!
//! **Nothing here touches the real home**: every bay's settings are handed in
//! or read from a shelf of the test's own, and an export is furnished from the
//! engine that plays.

use super::*;
use crate::builtin_fx::{spec_for, state_text, VERB_PATH};
use crate::units::verb::{picture, VerbParams};
use crate::units::verb_presets::{FACTORY, START};
use tangent_ui::dialogs::DialogAction;
use tangent_ui::ports::PresetSounds;
use tangent_ui::recorder::BusRole;

/// One of the shipped places, as its table has it.
fn place(name: &str) -> [f32; 16] {
    FACTORY.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{name} is gone")).set
}

fn state(set: &[f32]) -> Vec<u8> {
    state_text(spec_for(VERB_PATH).expect("the Verb"), set, &[]).into_bytes()
}

/// The dials the Verb in `sb` is playing at, in their order.
fn plays(p: &Bridge, e: &Engine, sb: SeatBay) -> Vec<f32> {
    let at = p.engine_bay(sb).expect("a bay with a lane");
    let (spec, v) = e.builtin_insert_at(at.0, at.1).expect("a built-in");
    assert_eq!(spec.path, VERB_PATH);
    v.to_vec()
}

/// Every word the app paints with whatever window is open: a window drawn in
/// the app's own canvas is measured on its first frame and seen after it.
fn painted(app: &mut TangentApp) -> Vec<String> {
    fn walk(shape: &egui::epaint::Shape, said: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t) => said.push(t.galley.text().to_owned()),
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, said)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    app.install_fonts(&ctx);
    let mut said = Vec::new();
    for _ in 0..4 {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1300.0, 900.0));
        let out = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| app.frame(ctx));
        said.clear();
        out.shapes.iter().for_each(|c| walk(&c.shape, &mut said));
    }
    said
}

/// The knobs a face or a preset asked for, turned as the host turns them
/// between two frames.
fn turned(app: &mut TangentApp, p: &Bridge, e: &mut Engine) {
    while let Some(r) = app.take_recorder_request() {
        if let tangent_ui::recorder::RecorderRequest::SetInsertParam { bay, id, value } = r {
            let at = p.engine_bay(bay).expect("a bay with a lane");
            assert!(e.set_insert_param_at(at.0, at.1, id, value), "dial {id}");
        }
    }
}

/// **A fresh Verb is the Sitting Room wherever it is put down; a preset out
/// of its file, a key under the hand and Init each do what they say; taken
/// out and brought back by Cmd+Z it is where its dials were**, through the
/// app, the host's landing and the engine.
///
/// A track's first rack and its second, a folder, a pad, a return and the
/// master: each plays the table's own numbers with nothing loaded, says
/// Sitting Room, and is handed the picture its kernel draws, which the face
/// reads. Then one of them, with its window open: what the window prints is
/// the engine's own reading and the kernel's own tail, before a preset and
/// after it, and its neighbours stay where they were.
///
/// A preset is one step back, and the arrows walk its menu, as on every unit.
///
/// Undone (no picture sent for the Verb, `desktop::face_curve`), the face has
/// nothing to read.
#[test]
fn a_fresh_verb_is_the_sitting_room_wherever_it_is_put_and_init_goes_back() {
    let dir = scratch("verb-start");
    let (shelf, presets) = (dir.join("state"), dir.join("presets"));
    let mut s = blank();
    kind(&mut s, &[0, 1, 2, 3], ChannelKind::Audio);
    s.rows[3].folder = true;
    let [track, second, pads, folder] = [0, 1, 2, 3].map(|n| row(&s, n));
    // An app with a host behind it, which is what takes a knob's asks.
    let caps = Caps { capture_devices: true, ..Caps::NONE };
    let mut app = TangentApp::with_license(&egui::Context::default(), s, caps, crate::composite::tiers::free("verb"));
    let bus = app.new_bus(BusRole::Return).and_then(|row| app.track_at(row)).map(Node::Track).expect("a return");
    let mut e = Engine::offline(RATE, Timebase::new()).expect("an offline engine");
    let mut p = Bridge::new();
    p.sync(&app, &mut e);
    let mut displaced = crate::shelf::DisplacedShelf::new();
    assert_eq!(crate::factory::seed(VERB_PATH, &presets), FACTORY.len());
    let sounds: PresetSounds = crate::desktop::preset_sounds_in(&presets, VERB_PATH, &|_| false);
    app.set_preset_rows(VERB_PATH.to_owned(), crate::desktop::preset_rows_in(&presets, VERB_PATH));
    app.set_preset_sounds(VERB_PATH.to_owned(), sounds.clone());
    let seats = [
        SeatBay::new(track, Rack::Chain(0), 0),
        SeatBay::new(second, Rack::Chain(1), 1),
        SeatBay::new(folder, Rack::Chain(0), 2),
        SeatBay::new(pads, Rack::Pad(36), 0),
        SeatBay::new(bus, Rack::Chain(0), 0),
        SeatBay::new(Node::Master, Rack::Chain(0), 0),
    ];
    for sb in seats {
        app.set_plugin(sb, Some(VERB_PATH));
    }
    let frame = |app: &mut TangentApp, p: &mut Bridge, e: &mut Engine, displaced: &mut crate::shelf::DisplacedShelf| {
        turned(app, p, e);
        // The six, those that are empty now as well, and then every face.
        p.sync(app, e);
        host_frame(app, p, e, displaced, &shelf, &seats);
        whole_frame(app, p, e, displaced, &shelf, track);
    };
    frame(&mut app, &mut p, &mut e, &mut displaced);
    let rest = spec_for(VERB_PATH).expect("the Verb").defaults();
    // What the panel was handed: the tail of exactly these dials, readable.
    let drawn = |app: &TangentApp, sb: SeatBay, set: &[f32]| {
        let face = app.bay_face(sb).expect("a face was pushed");
        assert_eq!(face.curve_db, picture(&VerbParams::from_values(set)), "{:?}: another tail", sb.seat);
        tangent_ui::faces_verb::Picture::read(&face.curve_db).expect("the face reads it").span
    };
    for sb in seats {
        assert_eq!(plays(&p, &e, sb), rest, "{:?} opens on something else", sb.seat);
        assert_eq!(app.preset_standing(sb).as_deref(), Some(START), "{:?}", sb.seat);
        assert_eq!(drawn(&app, sb, &rest), 3.0);
    }

    // Its window, over the first of them.
    let verb = seats[0];
    key(&mut app, egui::Key::F24, egui::Modifiers::NONE);
    key(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    app.commit_undo_moment();
    app.open_bay_face(verb);
    let shows = |app: &mut TangentApp, words: &[&str]| {
        let said = painted(app);
        for w in words {
            assert!(said.iter().any(|s| s == w), "the window does not say {w:?}: {said:?}");
        }
    };
    shows(&mut app, &["ROOM", "HALL", "DOME", "PLATE", "SPRING", "GATED", "REVERSE"]);
    shows(&mut app, &["700 ms after 8.0 ms", "7.0 kHz", "20%", "DISTANCE"]);

    // A preset, read off the file the app wrote.
    let cistern = sounds.saved.iter().find(|p| p.name == "Winter Cistern").expect("its file").clone();
    let (unit, path) = (VERB_PATH.to_owned(), cistern.path.clone());
    app.apply_dialog_action(DialogAction::FaceLoadPreset { bay: verb, unit, path });
    app.set_preset_loaded(tangent_ui::ports::PresetLoaded { bay: Some(verb), ..cistern });
    key(&mut app, egui::Key::F24, egui::Modifiers::NONE);
    frame(&mut app, &mut p, &mut e, &mut displaced);
    let set = place("Winter Cistern");
    assert_eq!(plays(&p, &e, verb), set);
    assert_eq!(app.preset_standing(verb).as_deref(), Some("Winter Cistern"));
    assert_eq!(drawn(&app, verb, &set), 21.0);
    shows(&mut app, &["13.20 s after 50 ms", "ECHO"]);
    for sb in &seats[1..] {
        assert_eq!(plays(&p, &e, *sb), rest, "{:?} took the preset too", sb.seat);
    }
    // One step back is the Sitting Room, one forward the cistern again.
    key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(plays(&p, &e, verb), rest, "one undo is not where it was before the preset");
    key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(plays(&p, &e, verb), set);
    // The arrows: on to the next in the menu, and back.
    let mut walk = |app: &mut TangentApp, by: i32| {
        app.preset_step(verb, by);
        key(app, egui::Key::F24, egui::Modifiers::NONE);
        frame(app, &mut p, &mut e, &mut displaced);
        (app.preset_standing(verb), plays(&p, &e, verb))
    };
    let (next, sound) = walk(&mut app, 1);
    let next = next.expect("the arrow landed on no preset");
    assert_ne!(next, "Winter Cistern");
    assert_eq!(sound, place(&next));
    assert_eq!(walk(&mut app, -1), (Some("Winter Cistern".to_owned()), set.to_vec()));

    // The SPRING key: no dial moves, and what they read is the spring's.
    let at = p.engine_bay(verb).expect("the Verb");
    assert!(e.set_insert_param_at(at.0, at.1, 0, 4.0 / 6.0), "the key");
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(app.preset_standing(verb), None, "the name outlived the sound");
    let spring = plays(&p, &e, verb);
    assert_eq!(spring[1..], set[1..], "the key moved a dial");
    drawn(&app, verb, &spring);
    shows(&mut app, &["5.28 s after 50 ms", "CHIRP"]);

    // Out of the bay, and back by one step of undo with its dials where they
    // were; out again by a step forward.
    app.commit_undo_moment();
    app.set_plugin(verb, None);
    app.commit_undo_moment();
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert!(e.builtin_insert_at(at.0, at.1).is_none(), "it is still seated");
    key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(app.plugin(verb), Some(VERB_PATH));
    assert_eq!(plays(&p, &e, verb), spring, "it came back on other dials");
    drawn(&app, verb, &spring);
    key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(app.plugin(verb), None, "a step forward did not take it out again");
    key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(plays(&p, &e, verb), spring);

    // Init.
    app.apply_dialog_action(DialogAction::FaceStart { bay: verb });
    frame(&mut app, &mut p, &mut e, &mut displaced);
    assert_eq!(plays(&p, &e, verb), rest, "Init is another sound");
    assert_eq!(app.preset_standing(verb).as_deref(), Some(START));
    assert_eq!(drawn(&app, verb, &rest), 3.0);
    let _ = std::fs::remove_dir_all(dir);
}

/// **The desk every render below is of.** A track with a clip, a folder with
/// a track in it, a kit, and a track that sends to a return: a second of
/// noise out of each, and then nothing. Beside it, the bay of
/// each of the five places a reverb is put.
fn a_desk(tag: &str, bays: &[(usize, &str)]) -> (PathBuf, TangentApp, [SeatBay; 5]) {
    let mut s = blank();
    kind(&mut s, &[0, 1, 2, 4], ChannelKind::Audio);
    kind(&mut s, &[3], ChannelKind::Midi);
    s.rows[1].folder = true;
    s.rows[2].in_folder = true;
    bay(&mut s, 3, 0, tangent_ui::dialogs::DRUMPAD_PATH);
    let [track, folder, pads] = [0, 1, 3].map(|n| row(&s, n));
    let mut doc = Arrangement::default();
    for lane in [0, 2, 4] {
        doc.add_clip(audio(lane, &format!("n{lane}.wav"), 0.0));
    }
    doc.add_clip(midi(3, &[(0.0, 36)]));
    let c = Corpus { name: "verb", settings: s, doc, live: vec![], kits: vec![(3, vec![(36, "kick.wav")])], freeze: vec![] };
    let dir = scratch(tag);
    let mut app = open(&c, &dir);
    let bus = app.new_bus(BusRole::Return).expect("a return");
    let ret = app.track_at(bus).map(Node::Track).expect("the return's track");
    assert!(app.add_send(StripRef::Row(4), bus));
    app.set_send_level(StripRef::Row(4), ret, false, 0.7, true);
    let seats = [
        SeatBay::new(track, Rack::Chain(0), 0),
        SeatBay::new(folder, Rack::Chain(0), 0),
        SeatBay::new(pads, Rack::Pad(36), 0),
        SeatBay::new(ret, Rack::Chain(0), 0),
        SeatBay::new(Node::Master, Rack::Chain(0), 0),
    ];
    for (at, unit) in bays {
        app.set_plugin(seats[*at], Some(unit));
    }
    (dir, app, seats)
}

/// The engine that plays `app`, each Verb in it on the settings it is given.
fn playing(app: &TangentApp, settings: impl Fn(SeatBay) -> Option<Vec<u8>>) -> (Engine, Bridge) {
    let (mut e, b) = live_with_clips(app);
    for (sb, _) in desk_bays(app).into_iter().filter(|(_, path)| path == VERB_PATH) {
        let at = b.engine_bay(sb).expect("a bay with a lane");
        e.load_insert_at(at.0, at.1, Some(Path::new(VERB_PATH)), settings(sb).as_deref())
            .expect("it loads")
            .expect("and is seated");
    }
    // The kit, as the host hands it to a drum lane.
    for (row, lane) in b.lanes_holding(app, tangent_ui::dialogs::DRUMPAD_PATH) {
        let mut kit = PadKit::default();
        for (slot, path) in kit.pads.iter_mut().zip(app.drumpad_paths_of(row)) {
            *slot = path.map(|p| Arc::new(tangent_record::decode::decode(&p, RATE).expect("a pad's sample")));
        }
        assert!(e.attach(lane.slot, lane.gen, LanePart::Kit(Box::new(kit))).is_ok(), "the kit is not taken");
        e.set_pad_params(lane.slot, &app.drum_kit_params_of(row));
    }
    take_handoffs(&mut e);
    (e, b)
}

/// The next `secs` of it, stereo, a block of 480 at a time: not a whole
/// number of the reverb's own chunks.
fn roll(e: &mut Engine, rate: u32, secs: f64) -> Vec<f32> {
    let mut heard = Vec::new();
    let mut block = [0.0f32; 480 * 2];
    let mut left = (secs * f64::from(rate)).round() as usize;
    while left > 0 {
        let out = &mut block[..left.min(480) * 2];
        out.fill(0.0);
        e.render_offline(out);
        heard.extend_from_slice(out);
        left -= out.len() / 2;
    }
    heard
}

/// **What an export of `app` at `rate` puts in the file**, from the top.
fn exported(app: &TangentApp, live: (&Engine, &Bridge), rate: u32, secs: f64) -> Vec<f32> {
    let mut ctx = Furnish { live: Some(live), ..Furnish::default() };
    let spec = ExportSpec { rate, ..Default::default() };
    let mut built = full_build_with(app, rate, Timebase::new(), BuildFor::Export(spec), &mut ctx).expect("an export");
    assert!(ctx.refused.is_empty() && ctx.unread.is_empty(), "{:?} {:?}", ctx.refused, ctx.unread);
    built.engine.set_transport(1, 0);
    built.engine.set_rolling(true);
    roll(&mut built.engine, rate, secs)
}

/// How loud `x` is from `from` to `to` seconds, dB of its mean square.
fn level_db(x: &[f32], rate: u32, from: f64, to: f64) -> f64 {
    let at = |s: f64| (s * f64::from(rate)) as usize * 2;
    let x = &x[at(from)..at(to)];
    10.0 * (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).max(1.0e-30).log10()
}

/// **It is heard on a track, a folder, a pad, a return and the master, and
/// an export hears it as the desk does.** Every source ends at one second, and
/// without the reverb the song is silent from there; with it, in each of the
/// five places by itself, the hall rings on, and what the live engine plays
/// and what the export writes are the same samples.
///
/// Undone (the unit a wire), nothing rings on.
#[test]
fn a_verb_is_heard_on_a_track_a_folder_a_pad_a_return_and_the_master() {
    let (dir, app, _) = a_desk("verb-none", &[]);
    let (mut e, b) = playing(&app, |_| None);
    let dry = exported(&app, (&e, &b), RATE, 1.8);
    assert!(level_db(&dry, RATE, 0.0, 1.0) > -40.0, "the desk is silent");
    assert_eq!(peak(&dry[(1.1 * f64::from(RATE)) as usize * 2..]), 0.0, "the desk rings with no reverb in it");
    e.set_transport(1, 0);
    e.set_rolling(true);
    assert_eq!(first_difference(&roll(&mut e, RATE, 1.8), &dry), None, "the desk and its export part with no reverb in it");
    let _ = std::fs::remove_dir_all(dir);
    for (at, name) in ["a track", "a folder", "a pad", "a return", "the master"].into_iter().enumerate() {
        let (dir, app, _) = a_desk("verb-heard", &[(at, VERB_PATH)]);
        let (mut e, b) = playing(&app, |_| Some(state(&place("Town Hall at Ten"))));
        let file = exported(&app, (&e, &b), RATE, 1.8);
        let tail = level_db(&file, RATE, 1.2, 1.4);
        eprintln!("on {name} the hall rings on at {tail:.1} dB");
        assert!((-70.0..-20.0).contains(&tail), "on {name}: {tail:.1} dB");
        e.set_transport(1, 0);
        e.set_rolling(true);
        let desk = roll(&mut e, RATE, 1.8);
        assert_eq!(first_difference(&desk, &file), None, "on {name} the export is not what the desk plays");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// **A long tail rings out on a stopped desk.** A stopped desk runs a track's
/// effects for eight seconds and no longer, which is past the tail of a hall
/// and not of a cistern: thirteen seconds in the preset, and longer for the
/// bottom. In each of the five places it is heard until it is under the
/// desk's own idea of silence, -80 dBFS, and is over then.
///
/// Undone (`instrument::rings_on` answering no), a track's stops dead 8.0 s
/// after the stop, at -69.7 dB.
#[test]
fn a_long_tail_rings_out_on_a_stopped_desk() {
    for (at, name) in ["a track", "a folder", "a pad", "a return", "the master"].into_iter().enumerate() {
        let (dir, app, _) = a_desk("verb-stopped", &[(at, VERB_PATH)]);
        let (mut e, _b) = playing(&app, |_| Some(state(&place("Winter Cistern"))));
        e.set_transport(1, 0);
        e.set_rolling(true);
        roll(&mut e, RATE, 1.0);
        e.set_rolling(false);
        let rang = roll(&mut e, RATE, 25.0);
        let until = rang.iter().rposition(|v| *v != 0.0).expect("it does not ring at all") as f64 / f64::from(2 * RATE);
        // The desk's own way down from a level is a hundredth of a second.
        let last = level_db(&rang, RATE, until - 0.3, until - 0.1);
        eprintln!("on {name} it is over {until:.1} s after the stop, at {last:.1} dB");
        assert!(until > 9.0 && last < -76.0, "on {name} it is cut off at {last:.1} dB, {until:.1} s after the stop");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// **A song with Verbs in it is saved, opened and played the same**, to the
/// bit: one in each of the five places, five kinds of space, one dial turned
/// past its preset, a curve on a MIX, one of them out of circuit. The desk is
/// saved by the app's own save, the dials by the host's shelf, and a second
/// app opens the folder with nothing else to go by. It is opened once more
/// without the dials and once with the switch thrown back, and each of those
/// is another sound.
///
/// Undone (the unit a wire), it plays the same with no settings.
#[test]
fn a_song_with_verbs_in_it_is_saved_opened_and_played_the_same() {
    let names = ["Slack Water Pier", "House Lights Down", "Lift Doors", "Ten Past Nine", "Canal at Dawn"];
    let mut sets = names.map(place);
    sets[4][13] = 0.31;
    let (dir, mut app, seats) = a_desk("verb-song", &[0, 1, 2, 3, 4].map(|at| (at, VERB_PATH)));
    let mix = AutoParam::Plugin { bay: 0, id: 15 };
    let mut doc = app.arrangement().clone();
    doc.automation = Automation::from_curves(vec![curve(0, mix, &[(0.0, 0.1, Shape::Linear), (0.9, 0.9, Shape::Linear)])]);
    let doc_path = app.clip_doc().expect("the song's document");
    doc.save_to(&doc_path);
    app.open_project(&doc_path);
    assert!(app.set_bay_bypass(seats[4], true));
    let of = |sb: SeatBay| state(&sets[seats.iter().position(|s| *s == sb).expect("one of the five")]);
    let (e, b) = playing(&app, |sb| Some(of(sb)));
    let was = exported(&app, (&e, &b), RATE, 2.0);

    app.save_project_doc();
    let shelf = dir.join("state");
    for sb in seats {
        let at = b.engine_bay(sb).expect("a bay with a lane");
        let blob = e.save_insert_state_at(at.0, at.1).expect("its settings");
        assert!(crate::shelf::write_state_in(&shelf, sb, VERB_PATH, &blob));
    }
    let mut again = app_with(blank());
    again.open_project(&doc_path);
    for (sb, set) in seats.iter().zip(&sets) {
        assert_eq!(again.plugin(*sb), Some(VERB_PATH), "{:?} opened empty", sb.seat);
        assert_eq!(again.bay_bypassed(*sb), *sb == seats[4], "{:?}: its switch", sb.seat);
        let kept = crate::shelf::read_state(&shelf, *sb, VERB_PATH).expect("its file");
        assert_eq!(crate::builtin_fx::values_from_state(spec_for(VERB_PATH).expect("the Verb"), &kept).expect("its state"), set);
    }
    let (e2, b2) = playing(&again, |sb| crate::shelf::read_state(&shelf, sb, VERB_PATH));
    assert_eq!(first_difference(&exported(&again, (&e2, &b2), RATE, 2.0), &was), None, "the song opened on another sound");
    // The two that could hide a mistake: the dials did matter, and so did
    // the switch.
    let (e3, b3) = playing(&again, |_| None);
    assert!(first_difference(&exported(&again, (&e3, &b3), RATE, 2.0), &was).is_some(), "it plays the same with no settings");
    assert!(again.set_bay_bypass(seats[4], false));
    let (e4, b4) = playing(&again, |sb| crate::shelf::read_state(&shelf, sb, VERB_PATH));
    assert!(first_difference(&exported(&again, (&e4, &b4), RATE, 2.0), &was).is_some(), "the switch does nothing");
    let _ = std::fs::remove_dir_all(dir);
}

/// **An export at another rate is the same space**: a hall over a track,
/// written at 44.1, 88.2, 96 and 192 kHz while the desk runs at 48. What
/// rings on after the clip is as loud, tenth of a second by tenth of a
/// second, as it is at the desk's own rate, and lasts as long.
///
/// Undone (the kernel told 48 kHz whatever the engine runs at), the hall at
/// 44.1 kHz is 1.8 dB louder.
#[test]
fn an_export_at_another_rate_is_the_same_space() {
    let (dir, app, _) = a_desk("verb-rates", &[(0, VERB_PATH)]);
    let (e, b) = playing(&app, |_| Some(state(&place("Town Hall at Ten"))));
    let tail = |rate: u32| {
        let x = exported(&app, (&e, &b), rate, 2.4);
        (11..24).map(|t| level_db(&x, rate, f64::from(t) / 10.0, f64::from(t + 1) / 10.0)).collect::<Vec<_>>()
    };
    let desk = tail(RATE);
    // Two seconds for 60 dB, so 1.2 s of them fall by 36.
    let fell = desk[0] - desk[12];
    eprintln!("the hall falls {fell:.1} dB in 1.2 s");
    assert!((30.0..42.0).contains(&fell), "{fell:.1} dB: {desk:.1?}");
    for rate in [44_100, 88_200, 96_000, 192_000] {
        let there = tail(rate);
        let apart: Vec<f64> = desk.iter().zip(&there).map(|(a, b)| b - a).collect();
        eprintln!("{rate}: {apart:.2?}");
        let mean = apart.iter().sum::<f64>() / apart.len() as f64;
        assert!(mean.abs() < 0.5, "at {rate} the hall is {mean:+.2} dB");
        assert!(apart.iter().all(|d| d.abs() < 1.5), "at {rate} the tail goes another way: {apart:.2?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// **Out of circuit it is a wire to the bit, and it comes back with nothing
/// from before.** The switch thrown while the hall rings, half a second of
/// noise through it, and the switch thrown back in the silence after that:
/// silence, to the bit, with a dial turned in between and with none. What it
/// is given next it answers as one that never heard the first.
///
/// Undone (a reverb out of circuit keeps what rang in it), the hall it was
/// switched out of is let out into the silence at 0.019 when it comes back.
#[test]
fn a_verb_goes_out_of_circuit_and_comes_back_with_nothing_old_in_it() {
    let desk = |tag: &str, bays: &[(usize, &str)]| {
        let (dir, mut app, seats) = a_desk(tag, bays);
        let mut doc = app.arrangement().clone();
        // Half a second for the wire to carry, and a second for the reverb
        // that is back.
        doc.add_clip(ArrClip { len_s: 0.5, ..audio(0, "n1.wav", 1.5) });
        doc.add_clip(audio(0, "n0.wav", 3.0));
        let at = app.clip_doc().expect("the song's document");
        doc.save_to(&at);
        app.open_project(&at);
        (dir, app, seats[0])
    };
    let start = |e: &mut Engine| {
        e.set_transport(1, 0);
        e.set_rolling(true);
    };
    let (wire_dir, wire_app, _) = desk("verb-wire", &[]);
    let (mut wire, _b) = playing(&wire_app, |_| None);
    start(&mut wire);
    let dry = roll(&mut wire, RATE, 4.5);
    let frame = |s: f64| (s * f64::from(RATE)) as usize * 2;
    for turned in [None, Some(4.0f32 / 6.0)] {
        let (dir, mut app, sb) = desk("verb-switch", &[(0, VERB_PATH)]);
        let (mut e, mut b) = playing(&app, |_| Some(state(&place("Town Hall at Ten"))));
        let at = b.engine_bay(sb).expect("the bay");
        let mut set = place("Town Hall at Ten");
        start(&mut e);
        let mut got = roll(&mut e, RATE, 1.2);
        assert!(level_db(&got, RATE, 1.1, 1.2) > -60.0, "the hall does not ring when the switch is thrown");
        assert!(level_db(&dry, RATE, 1.5, 2.0) > -40.0, "there is nothing for the wire to carry");
        assert!(app.set_bay_bypass(sb, true));
        b.sync(&app, &mut e);
        got.extend(roll(&mut e, RATE, 0.5));
        if let Some(kind) = turned {
            assert!(e.set_insert_param_at(at.0, at.1, 0, kind));
            set[0] = kind;
        }
        got.extend(roll(&mut e, RATE, 0.8));
        assert_eq!(first_difference(&got[frame(1.3)..frame(2.5)], &dry[frame(1.3)..frame(2.5)]), None, "it is not a wire");
        assert!(app.set_bay_bypass(sb, false));
        b.sync(&app, &mut e);
        got.extend(roll(&mut e, RATE, 2.0));
        assert_eq!(peak(&got[frame(2.5)..frame(3.0)]), 0.0, "what rang before the switch came back (a dial turned: {turned:?})");
        // And one on the same dials that was out from the first frame on.
        assert!(app.set_bay_bypass(sb, true));
        let (mut fresh, mut b) = playing(&app, |_| Some(state(&set)));
        start(&mut fresh);
        roll(&mut fresh, RATE, 2.5);
        assert!(app.set_bay_bypass(sb, false));
        b.sync(&app, &mut fresh);
        let want = roll(&mut fresh, RATE, 2.0);
        assert_eq!(first_difference(&got[frame(2.5)..], &want), None, "it is not as one that never heard the first");
        assert!(first_difference(&want, &dry[frame(2.5)..]).is_some(), "it did not come back at all");
        let _ = std::fs::remove_dir_all(dir);
    }
    let _ = std::fs::remove_dir_all(wire_dir);
}

/// **A hundred of them in one song.** Twenty-five tracks with four in a row
/// on each, every shipped place in turn, all of them sounding at once: none is
/// refused, every track rings on after its clip, nothing runs away, and two
/// renders are the same file.
///
/// Off-line. What one costs is held by
/// `units::verb::tests::the_verb_keeps_its_budget`; what a hundred do is in
/// the document.
///
/// Undone (the unit a wire), the first track does not ring on.
#[test]
fn a_hundred_verbs_play_in_one_song() {
    let mut s = blank();
    let rows: Vec<usize> = (0..25).collect();
    kind(&mut s, &rows, ChannelKind::Audio);
    let bays: Vec<SeatBay> = rows
        .iter()
        .flat_map(|r| {
            let track = row(&s, *r);
            [(0u16, 0u8), (0, 1), (0, 2), (1, 0)].map(|(rack, bay)| SeatBay::new(track, Rack::Chain(rack), bay))
        })
        .collect();
    assert_eq!(bays.len(), 100);
    for sb in &bays {
        s.plugins.insert(*sb, VERB_PATH.to_owned());
    }
    // A song's own levels: the sum of twenty-five bursts stays under full
    // scale without them.
    for r in &rows {
        s.rows[*r].gain = 0.2;
    }
    let mut doc = Arrangement::default();
    for r in &rows {
        doc.add_clip(audio(*r, &format!("n{}.wav", r % 5), 0.0));
    }
    let c = Corpus { name: "hundred", settings: s, doc, live: vec![], kits: vec![], freeze: vec![] };
    let dir = scratch("verb-hundred");
    let app = open(&c, &dir);
    let of = |sb: SeatBay| state(&FACTORY[bays.iter().position(|b| *b == sb).expect("one of them") % FACTORY.len()].set);
    let hear = || {
        let (mut e, b) = playing(&app, |sb| Some(of(sb)));
        for sb in &bays {
            let at = b.engine_bay(*sb).expect("a bay with a lane");
            assert_eq!(e.insert_at(at.0, at.1).map(|l| l.class.as_str()), Some("Tangent Verb"), "{sb:?}");
        }
        let slots: Vec<Slot> = rows.iter().map(|r| b.lane(*r).expect("a lane").slot).collect();
        arm_stem_tap(&e, true, &slots, false);
        e.set_transport(1, 0);
        e.set_rolling(true);
        let (mut master, mut stems) = (Vec::new(), Vec::new());
        let mut out = [0.0f32; 480 * 2];
        for _ in 0..120 {
            out.fill(0.0);
            e.render_offline(&mut out);
            master.extend_from_slice(&out);
            e.drain_stems(&mut stems);
        }
        let wide = e.stem_frame_width();
        let rings: Vec<f32> = slots
            .iter()
            .map(|slot| {
                let col = e.stem_column(*slot).expect("the tap was armed for it") * 2;
                stems.chunks_exact(wide).skip(RATE as usize * 11 / 10).fold(0.0f32, |m, f| m.max(f[col].abs()))
            })
            .collect();
        (master, rings)
    };
    let (master, rings) = hear();
    assert!(master.iter().all(|v| v.is_finite()) && peak(&master) < 4.0, "it peaks at {}", peak(&master));
    eprintln!("a hundred: peak {:.2}, the quietest tail {:.5}", peak(&master), rings.iter().fold(1.0f32, |m, v| m.min(*v)));
    for (r, ring) in rings.iter().enumerate() {
        assert!(*ring > 1.0e-5, "track {r} does not ring on: {ring}");
    }
    assert_eq!(first_difference(&master, &hear().0), None, "two renders of one song are two files");
    let _ = std::fs::remove_dir_all(dir);
}
