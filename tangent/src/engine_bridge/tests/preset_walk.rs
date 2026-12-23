//! **Every plugin of ours, stepped through what it has**: by the app's one
//! road for a step, the host's landing and the engine, off line. The table at
//! the end of `docs/design/presets-menu.md` is what the walk prints.

use super::*;
use crate::builtin_fx::{preset_values, spec_for, ANALOG_PATH, DENOISE_PATH, IR_PATH, MELODY_PATH};
use tangent_ui::ports::PresetLoaded;
use tangent_ui::preset::Preset;

/// One plugin in the first bay of a track, playing, with nothing on its way.
struct Desk {
    app: TangentApp,
    e: Engine,
    p: Bridge,
    displaced: crate::shelf::DisplacedShelf,
    shelf: PathBuf,
    track: Node,
    sb: SeatBay,
}

impl Desk {
    fn new(root: &Path, unit: &str, voice: bool, set: impl FnOnce(&mut Settings)) -> Self {
        let mut s = blank();
        kind(&mut s, &[0], if voice { ChannelKind::Midi } else { ChannelKind::Audio });
        set(&mut s);
        let track = row(&s, 0);
        let sb = SeatBay::new(track, Rack::Chain(0), 0);
        let mut app = app_with(s);
        let mut e = Engine::offline(RATE, Timebase::new()).expect("an offline engine");
        let mut p = Bridge::new();
        p.sync(&app, &mut e);
        app.set_plugin(sb, Some(unit));
        let shelf = root.join("state");
        let mut desk = Desk { app, e, p, displaced: Default::default(), shelf, track, sb };
        desk.frame(None);
        // The first thing an app shows goes away, and takes the key with it.
        desk.frame(Some((egui::Key::Escape, egui::Modifiers::NONE)));
        desk
    }

    /// A frame of the app, with a key in it or none, and the host's half until
    /// everything a preset brings is in its bay: an amp's pedals are seated one
    /// frame after the app has named them.
    fn frame(&mut self, press: Option<(egui::Key, egui::Modifiers)>) {
        let (k, m) = press.unwrap_or((egui::Key::F24, egui::Modifiers::NONE));
        key(&mut self.app, k, m);
        for _ in 0..2 {
            whole_frame(&mut self.app, &mut self.p, &mut self.e, &mut self.displaced, &self.shelf, self.track);
        }
    }

    fn step(&mut self, by: i32) {
        self.app.preset_step(self.sb, by);
        self.frame(None);
    }

    /// What the engine plays there: every knob, and what is no knob.
    fn plays(&self) -> (Vec<f32>, Vec<(String, String)>) {
        let at = self.p.engine_bay(self.sb).expect("a bay with a lane");
        let knobs = self.e.builtin_insert_at(at.0, at.1).expect("a built-in").1.to_vec();
        (knobs, self.e.builtin_extra_at(at.0, at.1).to_vec())
    }

    fn undo(&mut self) {
        self.frame(Some((egui::Key::Z, egui::Modifiers::COMMAND)));
    }

    fn redo(&mut self) {
        self.frame(Some((egui::Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT)));
    }
}

/// The unit's folder as somebody has it: what ships, and for a unit that ships
/// nothing two of their own. A Denoise has one of their own as well, saved
/// with the room it had learned. Answers how many ship, and all of them.
fn a_folder(root: &Path, spec: &crate::builtin_fx::UnitSpec) -> (usize, Vec<PresetLoaded>) {
    let dir = root.join(spec.class);
    let ships = crate::factory::seed(spec.path, &dir);
    let mine = |name: &str, v: f64, state: &[(&str, &str)]| {
        std::fs::create_dir_all(&dir).expect("the folder");
        let p = Preset {
            unit: spec.path.to_owned(),
            name: name.to_owned(),
            values: preset_values(spec.path, &[(spec.params[0].symbol.to_owned(), v)]).expect("a built-in"),
            state: state.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            ..Default::default()
        };
        std::fs::write(dir.join(format!("{name}.tangentpreset")), p.to_json()).expect("a preset");
    };
    if ships == 0 {
        mine("Mine", 0.2, &[]);
        mine("Mine Too", 0.8, &[]);
    }
    if spec.path == DENOISE_PATH {
        mine("The Kitchen", 0.3, &[("t0", "-48.25"), ("k0", "0.5")]);
    }
    (ships, crate::desktop::preset_sounds_in(&dir, spec.path, &|_| true).saved)
}

/// **Every plugin of ours has something for its arrows to step, and a step is
/// heard and taken back**: with its window shut, back from nowhere is the last
/// of its list, one undo puts every knob and every learned level back where a
/// hand had them, and going on goes through the whole list and round, each one
/// playing in the engine what its file says, to the last knob.
///
/// Three have no presets to step. Melody's edits are the song's and Trim is
/// one gain without a window, and neither wears a strip. The IR steps
/// impulses: see the test after this.
///
/// Undone (`preset_step` doing nothing), the EQ stays where it was.
#[test]
fn every_plugin_of_ours_steps_through_its_presets_and_back() {
    let root = scratch("walk");
    let mut report = Vec::new();
    for spec in crate::builtin_fx::UNITS {
        let unit = spec.path;
        if [TRIM_PATH, MELODY_PATH, IR_PATH].contains(&unit) {
            assert_eq!(crate::factory::seed(unit, &root.join("none")), 0, "{unit} ships presets and nothing steps them");
            continue;
        }
        let (ships, list) = a_folder(&root, spec);
        let count = list.len();
        let mut d = Desk::new(&root.join(spec.class), unit, spec.voice, |_| {});
        // A hand has been on it, so it stands on none of them.
        d.app.set_preset_sounds(
            unit.to_owned(),
            tangent_ui::ports::PresetSounds { start: None, saved: list.clone() },
        );
        let at = d.p.engine_bay(d.sb).expect("its bay");
        assert!(d.e.set_insert_param_at(at.0, at.1, spec.params[0].id, 0.4321), "{unit}: no first knob");
        d.frame(None);
        d.app.commit_undo_moment();
        let was = d.plays();
        assert_eq!(d.app.preset_standing_row(d.sb), None, "{unit}: fixture, it stands on a preset");

        let lands = |d: &Desk, p: &PresetLoaded| {
            let (knobs, extra) = d.plays();
            for (q, plays) in spec.params.iter().zip(&knobs) {
                let want = p.values.iter().find(|(s, _)| s == q.symbol).unwrap_or_else(|| panic!("{unit}: {}", q.symbol)).1;
                assert!((f64::from(*plays) - want).abs() < 1.0e-5, "{unit}, {}: {} plays at {plays}, not {want}", p.name, q.symbol);
            }
            assert!(p.extra.is_empty() || extra == p.extra, "{unit}, {}: it plays {extra:?}", p.name);
            assert_eq!(d.app.preset_standing_row(d.sb).as_ref(), Some(&p.path), "{unit}: the strip does not say {}", p.name);
        };
        d.step(-1);
        lands(&d, &list[count - 1]);
        d.undo();
        assert_eq!(d.app.plugin(d.sb), Some(unit), "{unit}: the undo took the plugin and not the preset");
        assert_eq!(d.plays(), was, "{unit}: one undo did not put it back");
        d.redo();
        lands(&d, &list[count - 1]);
        for p in &list {
            d.step(1);
            lands(&d, p);
        }
        let own = count - ships;
        report.push(format!("{:<16} {ships:>2} shipped, {own} of somebody's own; stepped, undone, redone", spec.class));
    }
    // The ones above are every plugin there is but for the three.
    assert_eq!(report.len(), crate::builtin_fx::UNITS.len() - 3);
    assert!(report.iter().any(|r| r.starts_with("Tangent Analog")), "{ANALOG_PATH} is not among them");
    println!("{}", report.join("\n"));
    let _ = std::fs::remove_dir_all(&root);
}

/// **The IR's arrows are heard**: from an IR with nothing in it through the
/// impulses that ship, round to the first, each of them in the engine a frame
/// later with the knobs where they were, and one undo empties it again.
///
/// Undone (`land_settings` taking an impulse for no reason to build the unit
/// again), it goes on playing nothing.
#[test]
fn the_irs_arrows_go_through_the_impulses_that_ship() {
    let root = scratch("walk-ir");
    let irs = root.join("IRs");
    let ships = crate::shipped::seed(&irs, crate::shipped::IRS);
    assert!(ships > 1, "nothing to step");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&irs).expect("the folder").flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "wav")).collect();
    files.sort_by_key(|f| f.to_string_lossy().to_lowercase());
    assert_eq!(files.len(), ships);
    let mut d = Desk::new(&root, IR_PATH, false, |s| s.irs_dir = Some(irs.to_string_lossy().into_owned()));
    d.app.commit_undo_moment();
    let was = d.plays();
    assert!(was.1.is_empty(), "fixture: a fresh IR plays {:?}", was.1);
    let holds = |f: &Path| vec![("ir_path".to_owned(), f.to_string_lossy().into_owned())];
    d.step(1);
    assert_eq!(d.plays(), (was.0.clone(), holds(&files[0])));
    d.undo();
    assert_eq!(d.plays(), was, "one undo did not take the impulse out");
    d.redo();
    for f in files.iter().skip(1).chain([&files[0]]) {
        d.step(1);
        assert_eq!(d.plays(), (was.0.clone(), holds(f)));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// **A sampler's preset on the heels of another plays its own sample.** The
/// first one's file has the bay waiting to be built again, so the second one's
/// knobs go in through the shelf; and what the shelf holds outranks the state
/// file, which is where the second one's sample is written.
///
/// The two halves of a frame are called as the host calls them. The binder
/// itself, `bind_insert_sample`, is a method of a window no test can open.
///
/// Undone (`bind_lines` not asking the shelf), it plays the first one's sample
/// at the second one's knobs.
#[test]
fn a_samplers_preset_on_the_heels_of_another_plays_its_own_sample() {
    let root = scratch("heels");
    let unit = SAMPLER_PATH;
    let spec = spec_for(unit).expect("a sampler");
    let mut d = Desk::new(&root, unit, true, |_| {});
    let at = d.p.engine_bay(d.sb).expect("its bay");
    let mut due = false;
    for (name, knob) in [("One", 0.2_f32), ("Two", 0.7)] {
        let (knobs, extra) = d.plays();
        let mut values: Vec<(String, f32)> = spec.params.iter().map(|p| p.symbol.to_owned()).zip(knobs).collect();
        values[0].1 = knob;
        let preset = tangent_ui::ports::BaySettings { bay: d.sb, path: unit.to_owned(), values, extra };
        let again = crate::board::land_settings(&mut d.app, &d.p, Some(&mut d.e), &mut d.displaced, |_| due, vec![preset]);
        assert!(again.is_empty(), "fixture: no line of it has moved, so nothing is built again for it");
        let (knobs, extra) = d.plays();
        let file = [("sample_path", format!("media/{name}.wav")), ("sample_name", name.to_owned())];
        let (extra, blob) = crate::board::bind_lines(&mut d.displaced, d.sb, spec, (&knobs, &extra), &file);
        assert!(crate::shelf::write_state_in(&d.shelf, d.sb, unit, &blob));
        d.e.set_builtin_extra_at(at.0, at.1, extra);
        due = true;
    }
    let state = crate::shelf::incoming_state(&d.displaced, &(d.sb, unit.to_owned()), || crate::shelf::read_state(&d.shelf, d.sb, unit));
    d.e.load_insert_at(at.0, at.1, Some(Path::new(unit)), state.as_deref()).expect("a sampler");
    let (knobs, extra) = d.plays();
    let line = |k: &str| extra.iter().find(|(l, _)| l == k).map(|(_, v)| v.as_str());
    assert_eq!((knobs[0], line("sample_path"), line("sample_name")), (0.7, Some("media/Two.wav"), Some("Two")));
    let _ = std::fs::remove_dir_all(&root);
}

/// **And Tangent Keys, each of its ten sounds through its own**: the track's
/// knobs go where the file has them, the strip has a name to say, and one undo
/// puts them back.
///
/// Undone (`preset_step` doing nothing), the first sound stands on none.
#[test]
fn every_keys_sound_steps_through_its_own_presets_and_back() {
    let root = scratch("walk-keys");
    let dir = root.join("Tangent Keys");
    let mut ships = 0;
    for sound in 0..tangent_ui::dialogs::KEYS_PATCH_NAMES.len() {
        let unit = tangent_ui::preset::keys_unit(sound);
        crate::factory::seed(&unit, &dir);
        let list = crate::desktop::preset_sounds_in(&dir, &unit, &|_| true).saved;
        assert!(list.len() > 1, "{unit} has nothing to step");
        ships += list.len();
        let mut s = blank();
        kind(&mut s, &[0], ChannelKind::Midi);
        let sb = SeatBay::new(row(&s, 0), Rack::Chain(0), 0);
        let mut app = app_with(s);
        app.set_plugin(sb, Some(tangent_ui::dialogs::KEYS_PATH));
        app.set_keys_patch_of(0, sound);
        app.set_keys_param_of(0, 0, 0.4321);
        app.set_preset_sounds(unit.clone(), tangent_ui::ports::PresetSounds { start: None, saved: list.clone() });
        let frame = |app: &mut TangentApp, k, m| key(app, k, m);
        frame(&mut app, egui::Key::F24, egui::Modifiers::NONE);
        frame(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
        app.commit_undo_moment();
        let was = app.keys_params_of(0);
        app.preset_step(sb, -1);
        frame(&mut app, egui::Key::F24, egui::Modifiers::NONE);
        assert_eq!(app.preset_standing_row(sb).as_ref(), list.last().map(|p| &p.path), "{unit}");
        frame(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(app.keys_params_of(0), was, "{unit}: one undo did not put it back");
        frame(&mut app, egui::Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
        for p in &list {
            app.preset_step(sb, 1);
            frame(&mut app, egui::Key::F24, egui::Modifiers::NONE);
            assert_eq!(app.preset_standing(sb).as_ref(), Some(&p.name), "{unit}");
        }
    }
    println!("Tangent Keys     {ships} shipped over ten sounds; stepped, undone, redone");
    let _ = std::fs::remove_dir_all(&root);
}

/// **Every menu written out**, a row a line, for the pictures `tangent-ui`
/// draws of the menus as they ship (`the_preset_menus_pictures`): the unit,
/// the preset a fresh one opens on, the name, the category, the line.
///
///     TANGENT_ROWS_OUT=<file> cargo test -p tangent every_menu_written_out -- --ignored
#[test]
#[ignore = "writes a file for the pictures"]
fn every_menu_written_out() {
    let Ok(to) = std::env::var("TANGENT_ROWS_OUT") else { return };
    let root = scratch("menus");
    let keys = (0..tangent_ui::dialogs::KEYS_PATCH_NAMES.len()).map(tangent_ui::preset::keys_unit);
    let mut out = String::new();
    for unit in crate::builtin_fx::UNITS.iter().map(|u| u.path.to_owned()).chain(keys) {
        let dir = root.join(if unit.starts_with("keys:") { "Tangent Keys" } else { &unit });
        crate::factory::seed(&unit, &dir);
        let start = crate::factory::start(&unit).map(|p| p.name).unwrap_or_default();
        for r in crate::desktop::preset_rows_in(&dir, &unit) {
            out += &[unit.as_str(), &start, &r.name, &r.category, &r.about].join("\t");
            out.push('\n');
        }
    }
    std::fs::write(to, out).expect("the file");
    let _ = std::fs::remove_dir_all(&root);
}
