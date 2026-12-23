//! **An amp's board on its way from the app to the engine**: what a preset
//! puts on it, and what a song from before the Verb had there.

use super::*;
use crate::builtin_fx::{spec_for, state_text, AMP_PATH, CHORUS_PATH, PHASER_PATH, PLATE_PATH};
use tangent_ui::dialogs::DialogAction;
use tangent_ui::ports::PresetLoaded;
use tangent_ui::recorder::AMP_DEFAULT_BOARD;

/// An amp with a new amp's pedals on the first track, every one of them off,
/// in the app and in an engine; and the shipped presets as the host reads
/// them off a folder it has just filled.
fn an_amp_and_its_presets(dir: &Path) -> (TangentApp, Bridge, Engine, SeatBay, Vec<SeatBay>, Vec<PresetLoaded>) {
    let mut s = blank();
    kind(&mut s, &[0], ChannelKind::Audio);
    let owner = row(&s, 0);
    let amp = SeatBay::new(owner, Rack::Chain(0), 0);
    let pedals: Vec<SeatBay> = (0..7).map(|n| SeatBay::new(owner, Rack::Pedal(n), 0)).collect();
    s.plugins.insert(amp, AMP_PATH.to_owned());
    for (sb, path) in pedals.iter().zip(AMP_DEFAULT_BOARD) {
        s.plugins.insert(*sb, path.to_owned());
        s.bypass.insert(*sb);
    }
    let mut app = app_with(s);
    let mut e = Engine::offline(RATE, Timebase::new()).expect("an offline engine");
    let mut b = Bridge::new();
    whole_frame(&mut app, &mut b, &mut e, &mut crate::shelf::DisplacedShelf::new(), &dir.join("state"), owner);
    let presets = dir.join("presets");
    assert_eq!(crate::factory::seed(AMP_PATH, &presets), crate::factory::amp_sounds().len());
    let sounds = crate::desktop::preset_sounds_in(&presets, AMP_PATH, &|_| false);
    app.set_preset_rows(AMP_PATH.to_owned(), crate::desktop::preset_rows_in(&presets, AMP_PATH));
    app.set_preset_sounds(AMP_PATH.to_owned(), sounds.clone());
    app.open_bay_face(amp);
    (app, b, e, amp, pedals, sounds.saved)
}

/// One of them picked in the amp's window, and landed.
pub(super) fn pick(app: &mut TangentApp, amp: SeatBay, preset: &PresetLoaded) {
    let (unit, path) = (AMP_PATH.to_owned(), preset.path.clone());
    app.apply_dialog_action(DialogAction::FaceLoadPreset { bay: amp, unit, path });
    app.set_preset_loaded(PresetLoaded { bay: Some(amp), ..preset.clone() });
    key(app, egui::Key::F24, egui::Modifiers::NONE);
}

/// **A pedal that comes in for another is not heard as that other.** Net
/// Curtains stands its Phaser where the Chorus stood switched off and
/// switches the place on: until the Phaser is the one there, the engine is
/// told that the place is out.
///
/// Undone (the switches sent as the app has them), the Chorus is in circuit
/// in the frame between.
#[test]
fn a_pedal_that_comes_in_for_another_is_not_heard_as_that_other() {
    let dir = scratch("comes-in");
    let (mut app, mut b, mut e, amp, pedals, presets) = an_amp_and_its_presets(&dir);
    let at = b.engine_bay(pedals[3]).expect("its bay");
    let there = |e: &Engine| e.builtin_insert_at(at.0, at.1).map(|(spec, _)| spec.path);
    assert_eq!((there(&e), e.insert_bypassed_at(at.0, at.1)), (Some(CHORUS_PATH), true));

    pick(&mut app, amp, presets.iter().find(|p| p.name == "Net Curtains").expect("it ships"));
    assert_eq!((app.plugin(pedals[3]), app.bay_bypassed(pedals[3])), (Some(PHASER_PATH), false));
    b.sync(&app, &mut e);
    assert_eq!((there(&e), e.insert_bypassed_at(at.0, at.1)), (Some(CHORUS_PATH), true), "the Chorus is heard");
    let mut displaced = crate::shelf::DisplacedShelf::new();
    whole_frame(&mut app, &mut b, &mut e, &mut displaced, &dir.join("state"), amp.seat.node);
    b.sync(&app, &mut e);
    assert_eq!((there(&e), e.insert_bypassed_at(at.0, at.1)), (Some(PHASER_PATH), false), "the Phaser is not");
    let _ = std::fs::remove_dir_all(dir);
}

/// **A preset says which pedals are on, never whether the amp is**: every one
/// that ships, picked on an amp that is switched off, leaves it off and its
/// pedals out of the sound, each with its own switch where the preset has it.
///
/// Undone (the amp switched in with its preset), the first one turns it on.
#[test]
fn a_preset_picked_on_an_amp_that_is_off_leaves_it_off() {
    let dir = scratch("stays-off");
    let (mut app, mut b, mut e, amp, pedals, presets) = an_amp_and_its_presets(&dir);
    app.toggle_bay_bypass(amp);
    let mut displaced = crate::shelf::DisplacedShelf::new();
    let mut on = 0;
    for p in &presets {
        pick(&mut app, amp, p);
        whole_frame(&mut app, &mut b, &mut e, &mut displaced, &dir.join("state"), amp.seat.node);
        b.sync(&app, &mut e);
        assert!(app.bay_bypassed(amp), "{} switched the amp on", p.name);
        for (sb, seat) in pedals.iter().zip(p.board.as_ref().expect("a board")) {
            assert_eq!((app.plugin(*sb), app.bay_bypassed(*sb)), (Some(seat.path.as_str()), !seat.on), "{}", p.name);
            let at = b.engine_bay(*sb).expect("its bay");
            assert!(e.insert_bypassed_at(at.0, at.1), "{}: {} is heard", p.name, seat.path);
            on += usize::from(seat.on);
        }
        take_handoffs(&mut e);
    }
    assert!(on > 40, "only {on} pedals were on in any of them");
    let _ = std::fs::remove_dir_all(dir);
}

/// **A song keeps the board it was saved with.** Front Door as it was, with
/// the Plate at the end of its board, once switched off and once on, opened by
/// the road a song's bays open by: the Plate stands there, its switch where it
/// was; the strip says Front Door where the Plate is off, which is what was
/// saved; it is saved again with the Plate; and what is heard is, to the bit,
/// those pedals and that amp put in their places by hand.
///
/// Undone (a Plate at the end of a board opened as a Verb), it is not there.
#[test]
fn a_song_from_before_the_verb_keeps_its_plate() {
    let start = crate::factory::start(AMP_PATH).expect("a start");
    let amp: Vec<f32> = start.values.iter().map(|(_, v)| *v as f32).collect();
    let board: Vec<&str> = AMP_DEFAULT_BOARD[..6].iter().copied().chain([PLATE_PATH]).collect();
    let mut renders: Vec<Vec<f32>> = Vec::new();
    for heard in [false, true] {
        let dir = scratch(if heard { "plate-on" } else { "plate-off" });
        let mut s = blank();
        kind(&mut s, &[0], ChannelKind::Audio);
        let owner = row(&s, 0);
        let bay = SeatBay::new(owner, Rack::Chain(0), 0);
        let pedals: Vec<SeatBay> = (0..7).map(|n| SeatBay::new(owner, Rack::Pedal(n), 0)).collect();
        let shelf = dir.join("state");
        let mut plate = spec_for(PLATE_PATH).expect("the plate").defaults();
        let mix = spec_for(PLATE_PATH).expect("the plate").params.iter().position(|p| p.symbol == "mix").expect("its mix");
        plate[mix] = 0.6;
        for (sb, unit) in std::iter::once((bay, AMP_PATH)).chain(pedals.iter().copied().zip(board.iter().copied())) {
            let spec = spec_for(unit).expect("a unit");
            let values = match unit {
                AMP_PATH => amp.clone(),
                PLATE_PATH => plate.clone(),
                _ => spec.defaults(),
            };
            s.plugins.insert(sb, unit.to_owned());
            assert!(crate::shelf::write_state_in(&shelf, sb, unit, state_text(spec, &values, &[]).as_bytes()));
            if sb != bay && !(heard && unit == PLATE_PATH) {
                s.bypass.insert(sb);
            }
        }
        let mut doc = Arrangement::default();
        doc.add_clip(audio(0, "n0.wav", 0.0));
        let c = Corpus { name: "older board", settings: s, doc, live: vec![], kits: vec![], freeze: vec![] };
        let mut app = open(&c, &dir);
        let (mut e, mut b) = live_with_clips(&app);
        let mut displaced = crate::shelf::DisplacedShelf::new();
        app.set_preset_sounds(AMP_PATH.to_owned(), crate::desktop::preset_sounds_in(&dir.join("none"), AMP_PATH, &|_| false));
        const FRAMES: usize = 3;
        for _ in 0..FRAMES {
            whole_frame(&mut app, &mut b, &mut e, &mut displaced, &shelf, owner);
        }
        assert_eq!(pedals.iter().map(|sb| app.plugin(*sb).unwrap_or("nothing")).collect::<Vec<_>>(), board);
        assert_eq!(app.bay_bypassed(pedals[6]), !heard);
        let at = b.engine_bay(pedals[6]).expect("its bay");
        let (spec, plays) = e.builtin_insert_at(at.0, at.1).expect("a pedal");
        assert_eq!((spec.path, plays), (PLATE_PATH, &plate[..]));
        let said = app.preset_standing(bay);
        assert_eq!(said.as_deref(), if heard { None } else { Some("Front Door") });

        // The clip through it, and through the same eight units seated by
        // hand in an engine that has never heard of a song.
        let mut by_hand = Engine::offline(RATE, Timebase::new()).expect("an offline engine");
        let seats = std::iter::once(0).chain((0..7).map(|n| tangent_ui::desk_legacy::amp_pedal_seat(0, n)));
        let units = std::iter::once((AMP_PATH, amp.clone())).chain(board.iter().map(|unit| {
            (*unit, if *unit == PLATE_PATH { plate.clone() } else { spec_for(unit).expect("a unit").defaults() })
        }));
        let mut out_of_circuit = Vec::new();
        for (seat, (unit, values)) in seats.zip(units) {
            let state = state_text(spec_for(unit).expect("a unit"), &values, &[]);
            by_hand.load_insert(seat, 0, Some(Path::new(unit)), Some(state.as_bytes())).expect("it loads").expect("its bay");
            if unit != AMP_PATH && !(heard && unit == PLATE_PATH) {
                out_of_circuit.push((seat, 0));
            }
        }
        by_hand.set_insert_bypass(&out_of_circuit);
        let clip = Arc::new(tangent_record::decode::decode(&dir.join("media/n0.wav"), RATE).expect("the clip"));
        let len = u64::from(RATE);
        // The Plate's own wander goes on from its first block, so this one
        // stands as many as the song's did.
        (0..FRAMES).for_each(|_| take_handoffs(&mut by_hand));
        by_hand.set_clips(vec![Placed { clip, strip: 0, start: 0, offset: 0, len, fade_in: 0, fade_out: 0, gain: 1.0 }]);
        let play = |e: &mut Engine| {
            e.set_transport(1, 0);
            e.set_rolling(true);
            let mut out = Vec::new();
            for _ in 0..RATE / 480 {
                let mut block = vec![0.0f32; 480 * 2];
                e.render_offline(&mut block);
                out.extend(block);
            }
            out
        };
        let (song, hand) = (play(&mut e), play(&mut by_hand));
        assert!(song.iter().any(|v| v.abs() > 0.01), "nothing is heard");
        assert_eq!(first_difference(&song, &hand), None, "it is another sound");
        renders.push(song);

        app.save_project_doc();
        let mut again = app_with(blank());
        again.open_project(&app.clip_doc().expect("the song's document"));
        assert_eq!(again.plugin(pedals[6]), Some(PLATE_PATH), "it was saved with something else");
        assert_eq!(again.bay_bypassed(pedals[6]), !heard);
        let _ = std::fs::remove_dir_all(dir);
    }
    assert!(first_difference(&renders[0], &renders[1]).is_some(), "the Plate is not heard where it is on");
}
