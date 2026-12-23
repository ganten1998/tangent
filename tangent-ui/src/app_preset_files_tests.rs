//! **What a preset holds that is no knob** (`app_preset_files.rs`): when a
//! sampler's preset is the one the panel is on, and a denoiser's learned
//! levels, back with the preset they were saved in.

use super::tests::{headless, preset_answered, project_scratch};
use super::*;
use crate::desk_id::SeatBay;
use crate::faces_sampler::SAMPLER_PATH;
use crate::ports::{BuiltinFace, BuiltinFaceParam, PresetLoaded, PresetSounds};
use std::path::Path;

const DENOISE: &str = "@tangent-denoise";

/// `path` in track 0's first bay with its window open, one knob at 0.5, and
/// `extra` beside it.
fn a_unit(app: &mut TangentApp, path: &str, extra: &[(&str, &str)]) -> SeatBay {
    let bay = app.strip_slot_bay(recorder::StripRef::Row(0), 0).expect("track 0's first bay");
    app.set_plugin(bay, Some(path));
    says(app, bay, path, extra);
    app.dialog = Some(Dialog::InsertFace { bay, live: Box::default() });
    app.commit_undo_moment();
    let _ = app.take_bay_settings();
    bay
}

/// The host says what `bay` holds.
fn says(app: &mut TangentApp, bay: SeatBay, path: &str, extra: &[(&str, &str)]) {
    let knob = BuiltinFaceParam {
        id: 0,
        symbol: "a".to_owned(),
        name: "a".to_owned(),
        units: String::new(),
        default: 0.5,
        reading: String::new(),
        choices: Vec::new(),
        steps: 0,
        value: 0.5,
    };
    let face = BuiltinFace { path: path.to_owned(), params: vec![knob], extra: lines(extra), ..Default::default() };
    app.set_bay_face(bay, face);
}

fn lines(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn preset(unit: &str, name: &str, a: f64) -> PresetLoaded {
    PresetLoaded { unit: unit.to_owned(), name: name.to_owned(), values: vec![("a".to_owned(), a)], ..Default::default() }
}

fn push(app: &mut TangentApp, unit: &str, saved: Vec<PresetLoaded>) {
    app.set_preset_sounds(unit.to_owned(), PresetSounds { start: None, saved });
}

/// **A sampler's preset is the one the panel is on while the bay plays its
/// file**: the very file, in the project the preset was saved in, and the copy
/// a load brought into any other. Another file with the preset's knobs is not
/// it, however much alike the two are.
///
/// Undone (`p.sample.is_empty()` back in `stands_on`), no sampler's preset is
/// ever named, and a step from one starts from the first.
#[test]
fn a_sampler_preset_stands_while_its_file_plays() {
    let root = project_scratch("samplerstands");
    let media = root.join("song").join("media");
    std::fs::create_dir_all(&media).expect("media");
    let doc = crate::arrangement::doc_in(&root.join("song"));
    crate::arrangement::Arrangement::default().save_to(&doc);
    let (_, mut app) = headless(Caps::DESKTOP);
    app.open_project(&doc);

    // Longer than both ends that are compared, so the middle is not read.
    let sound = |of: u8, at: usize| {
        let mut s = vec![7u8; 300_000];
        s[at] = of;
        s
    };
    let file = |at: &Path, bytes: Vec<u8>| {
        std::fs::write(at, bytes).expect("a file");
        at.to_string_lossy().into_owned()
    };
    let saved_from = file(&root.join("Bell.wav"), sound(1, 0));
    let _ = file(&media.join("Bell.wav"), sound(1, 0));
    let _ = file(&media.join("Head.wav"), sound(2, 0));
    let _ = file(&media.join("Tail.wav"), sound(2, 299_999));
    let _ = file(&media.join("Short.wav"), sound(1, 0)[..299_999].to_vec());
    let bay = a_unit(&mut app, SAMPLER_PATH, &[("sample_path", "media/Bell.wav"), ("sample_name", "Bell.wav")]);

    let bell = PresetLoaded { sample: saved_from.clone(), ..preset(SAMPLER_PATH, "Bell", 0.5) };
    let louder = PresetLoaded { sample: saved_from.clone(), ..preset(SAMPLER_PATH, "Bell Loud", 0.9) };
    push(&mut app, SAMPLER_PATH, vec![louder, bell.clone()]);
    assert_eq!(app.preset_standing(bay).as_deref(), Some("Bell"), "the copy a load made is not the preset's");
    for other in ["Head", "Tail", "Short", "Gone"] {
        says(&mut app, bay, SAMPLER_PATH, &[("sample_path", &format!("media/{other}.wav"))]);
        assert_eq!(app.preset_standing(bay), None, "{other}.wav was taken for the preset's file");
    }
    says(&mut app, bay, SAMPLER_PATH, &[]);
    assert_eq!(app.preset_standing(bay), None, "a sampler with nothing loaded is on a preset that plays a file");

    // Where it was saved, the path is the same one, and says so by itself.
    says(&mut app, bay, SAMPLER_PATH, &[("sample_path", &saved_from)]);
    assert_eq!(app.preset_standing(bay).as_deref(), Some("Bell"));

    // The disk is asked once: the strip asks every frame.
    says(&mut app, bay, SAMPLER_PATH, &[("sample_path", "media/Bell.wav")]);
    let _ = file(&media.join("Bell.wav"), sound(9, 0));
    assert_eq!(app.preset_standing(bay).as_deref(), Some("Bell"), "the files were read again for one frame");
    push(&mut app, SAMPLER_PATH, vec![bell]);
    assert_eq!(app.preset_standing(bay), None, "a file that changed is still taken for the preset's");
    let _ = std::fs::remove_dir_all(&root);
}

/// **A denoiser's preset brings back what it had learned**, with its knobs and
/// in their undo moment, and stands only while those levels do. One saved
/// before anything was learned leaves the track's own alone, both when it
/// lands and when it is asked whether it stands. Levels that stand already go
/// back to the host as the unit spells them: spelled another way they would
/// have it built again, for nothing.
///
/// Undone (`turn_unit` sending the bay's own `extra` on), the knobs land and
/// the levels do not; without the question whether they stand, the last load
/// respells them.
#[test]
fn a_denoise_preset_brings_its_levels_back() {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let own = [("t0", "-60.5"), ("k0", "0.25")];
    let bay = a_unit(&mut app, DENOISE, &own);
    let hum = PresetLoaded { extra: lines(&[("t0", "-48.25"), ("k0", "0.5")]), ..preset(DENOISE, "Room Hum", 0.5) };
    let plain = preset(DENOISE, "Plain", 0.5);
    push(&mut app, DENOISE, vec![hum.clone(), plain.clone()]);
    assert_eq!(app.preset_standing(bay).as_deref(), Some("Plain"), "another room's levels stand for this one's");

    let land = |app: &mut TangentApp, p: &PresetLoaded| {
        preset_answered(app, bay, p.clone());
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame(ctx));
        app.take_bay_settings()
    };
    let moments = app.history.len();
    let took = land(&mut app, &hum);
    assert_eq!(took.len(), 1, "the host was not asked for the levels");
    assert_eq!((took[0].bay, &took[0].extra), (bay, &hum.extra));
    assert_eq!(took[0].values, [("a".to_owned(), 0.5)]);
    assert_eq!(app.preset_standing(bay).as_deref(), Some("Room Hum"));
    // The levels alone are something to take back, for no knob moved here.
    assert_eq!(app.history.len(), moments + 1, "the levels are in no moment");
    app.undo();
    assert_eq!(app.take_bay_settings().pop().expect("the undo asks").extra, lines(&own), "the undo left them in");
    app.redo();
    assert_eq!(app.take_bay_settings().pop().expect("the redo asks").extra, hum.extra);

    // As the unit says them back, and once more: nothing new for the host.
    let spelled = [("t0", "-48.250004"), ("k0", "0.5")];
    says(&mut app, bay, DENOISE, &spelled);
    assert_eq!(app.preset_standing(bay).as_deref(), Some("Room Hum"));
    for (p, why) in [(&hum, "levels that stand rebuilt the unit"), (&plain, "a preset with no levels wiped the track's")] {
        let took = land(&mut app, p);
        assert!(took.iter().all(|s| s.extra == lines(&spelled)), "{why}: {took:?}");
        assert_eq!(app.bay_face(bay).expect("a face").extra, lines(&spelled), "{why}");
    }
    assert_eq!(app.history.len(), moments + 1, "a load that changed nothing is a moment");
}

/// **A room's own levels are nearer to it than a preset that names none.** A
/// shipped preset with a room learned over it, saved, was read as the shipped
/// one for ever: its knobs are the same and it says nothing of levels. In a
/// song just opened, with nothing to go by, the panel is on the one that has
/// them; and an arrow meets the two as two, both ways.
///
/// Undone (`first` the first that stands, whatever it says), the panel says
/// Hiss Light when the song is opened.
#[test]
fn a_room_learned_on_a_shipped_preset_is_its_own_preset() {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    let levels = [("t0", "-48.25"), ("k0", "0.5")];
    let bay = a_unit(&mut app, DENOISE, &levels);
    let named = |n: usize, name: &str, a: f64, extra: &[(&str, &str)]| {
        PresetLoaded { path: format!("/Presets/{n}"), extra: lines(extra), ..preset(DENOISE, name, a) }
    };
    let list = vec![
        named(0, "Hiss Light", 0.5, &[]),
        named(1, "Room Quiet", 0.25, &[]),
        named(2, "My Room", 0.5, &levels),
        named(3, "Other", 0.75, &[]),
    ];
    push(&mut app, DENOISE, list);
    assert_eq!(app.preset_standing(bay).as_deref(), Some("My Room"));
    let mut met = Vec::new();
    for by in [1, 1, 1, 1, 1, -1, -1, -1, -1] {
        app.preset_step(bay, by);
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame(ctx));
        for s in app.take_bay_settings() {
            let mut face = app.bay_face(bay).expect("a face").clone();
            (face.params[0].value, face.extra) = (s.values[0].1, s.extra);
            app.set_bay_face(bay, face);
        }
        met.push(app.preset_standing(bay).expect("it stands on one"));
    }
    let want = ["Other", "Hiss Light", "Room Quiet", "My Room", "Other", "My Room", "Room Quiet", "Hiss Light", "Other"];
    assert_eq!(met, want);
}

/// **A sampler's preset landed where it stands is no moment.** The host keeps
/// the bay's lines in one order and the landing had them in another, so the same
/// settings counted as a change: Cmd+Z after it did nothing anybody could see,
/// and had to be pressed again. A run through two and back leaves none either;
/// another file is one, and goes back.
///
/// Undone (the lines taken out and put at the end in `turn_unit`, and compared
/// in their order), landing it again is a moment.
#[test]
fn a_sampler_preset_landed_where_it_stands_is_no_moment() {
    let root = project_scratch("sampleragain");
    let media = root.join("song").join("media");
    std::fs::create_dir_all(&media).expect("media");
    let doc = crate::arrangement::doc_in(&root.join("song"));
    crate::arrangement::Arrangement::default().save_to(&doc);
    let (ctx, mut app) = headless(Caps::DESKTOP);
    app.open_project(&doc);
    let own = |name: &str| {
        let at = root.join(name);
        std::fs::write(&at, format!("RIFF {name}")).expect("a sample");
        std::fs::copy(&at, media.join(name)).expect("the project's copy");
        at.to_string_lossy().into_owned()
    };
    let bell = PresetLoaded { sample: own("Bell.wav"), path: "/Presets/a".to_owned(), ..preset(SAMPLER_PATH, "Bell", 0.5) };
    let drum = PresetLoaded { sample: own("Drum.wav"), path: "/Presets/b".to_owned(), ..preset(SAMPLER_PATH, "Drum", 0.5) };
    let holds = |name: &str| {
        lines(&[("sample_path", &format!("media/{name}")), ("sample_name", name), ("root_key", "60")])
    };
    let stands = [("sample_path", "media/Bell.wav"), ("sample_name", "Bell.wav"), ("root_key", "60")];
    let bay = a_unit(&mut app, SAMPLER_PATH, &stands);
    let step = |app: &mut TangentApp, by: i32| {
        app.preset_step(bay, by);
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.frame(ctx));
        let bound = app.take_sampler_load().map(|(_, path)| path.to_string_lossy().into_owned());
        let _ = app.take_bay_settings();
        bound
    };
    push(&mut app, SAMPLER_PATH, vec![bell.clone()]);
    let moments = app.history.len();
    assert_eq!(step(&mut app, 1).as_deref(), Some("media/Bell.wav"), "fixture: the step landed nothing");
    assert_eq!(app.bay_face(bay).expect("a face").extra, holds("Bell.wav"));
    assert_eq!(app.history.len(), moments, "the preset it stood on is a moment");

    push(&mut app, SAMPLER_PATH, vec![bell, drum]);
    let _ = step(&mut app, 1);
    let lands = app.history.get(app.hist_at).and_then(|m| m.settings.clone()).expect("the settings of the step");
    assert_eq!((&lands.was[0].extra, &lands.now[0].extra), (&holds("Bell.wav"), &holds("Drum.wav")));
    let drum = holds("Drum.wav");
    says(&mut app, bay, SAMPLER_PATH, &drum.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>());
    assert_eq!(app.history.len(), moments + 1, "another file is no moment");
    let _ = step(&mut app, -1);
    assert_eq!(app.history.len(), moments, "a run that came back is a moment");
    let _ = std::fs::remove_dir_all(&root);
}
