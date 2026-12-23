//! **Each of the amp's presets there and back**: stepped to with the arrow,
//! saved in a song and in a file of the user's own, and opened again.

use super::amp_board::pick;
use super::*;
use crate::builtin_fx::{spec_for, AMP_PATH};
use tangent_ui::dialogs::DialogAction;
use tangent_ui::recorder::{RecorderRequest, AMP_DEFAULT_BOARD};

/// What the engine has in the amp's bay and in its seven places, in the order
/// the signal meets them: which unit, whether it is heard, and every knob.
type Stands = Vec<(String, bool, Vec<f32>)>;

/// An amp on the first track with a new amp's pedals, in a song that has a
/// file, and an engine that follows it.
struct Player {
    app: TangentApp,
    b: Bridge,
    e: Engine,
    displaced: crate::shelf::DisplacedShelf,
    shelf: PathBuf,
    bays: Vec<SeatBay>,
}

impl Player {
    fn open(app: TangentApp, bays: Vec<SeatBay>, shelf: PathBuf) -> Self {
        let e = Engine::offline(RATE, Timebase::new()).expect("an offline engine");
        let mut p = Player { app, b: Bridge::new(), e, displaced: Default::default(), shelf, bays };
        p.frames();
        p
    }

    /// Until everything that is on its way is there: a pedal is seated a frame
    /// after the app has named it, and let in one after that.
    fn frames(&mut self) {
        for _ in 0..4 {
            let track = self.bays[0].seat.node;
            whole_frame(&mut self.app, &mut self.b, &mut self.e, &mut self.displaced, &self.shelf, track);
            take_handoffs(&mut self.e);
        }
        self.b.sync(&self.app, &mut self.e);
    }

    fn stands(&self) -> Stands {
        let mut out = Vec::new();
        for sb in &self.bays {
            let at = self.b.engine_bay(*sb).expect("its bay");
            let (spec, values) = self.e.builtin_insert_at(at.0, at.1).expect("a unit of ours");
            assert_eq!(self.app.plugin(*sb), Some(spec.path), "the app and the engine have two different units there");
            out.push((spec.path.to_owned(), !self.e.insert_bypassed_at(at.0, at.1), values.to_vec()));
        }
        out
    }
}

/// What the table says a preset is.
fn as_shipped(f: &crate::factory::Sound) -> Stands {
    let in_order = |path: &str, values: &[(String, f64)]| -> Vec<f32> {
        let named = |s: &str| values.iter().find(|(k, _)| k == s).unwrap_or_else(|| panic!("{path} has no {s}")).1 as f32;
        spec_for(path).expect("a unit").params.iter().map(|p| named(p.symbol)).collect()
    };
    let board = crate::board::preset_board(&f.state, |_| false).expect("a board").0;
    std::iter::once((AMP_PATH.to_owned(), true, in_order(AMP_PATH, &f.values)))
        .chain(board.iter().map(|s| (s.path.clone(), s.on, in_order(&s.path, &s.values))))
        .collect()
}

fn same(what: &str, got: &Stands, want: &Stands) {
    let order = |s: &Stands| s.iter().map(|(p, on, _)| format!("{p} {}", if *on { "on" } else { "off" })).collect::<Vec<_>>();
    assert_eq!(order(got), order(want), "{what}: the pedals");
    for ((path, _, got), (_, _, want)) in got.iter().zip(want) {
        for (p, (g, w)) in spec_for(path).expect("a unit").params.iter().zip(got.iter().zip(want)) {
            assert!((g - w).abs() < 1.0e-6, "{what}: {path} {} is at {g} and not at {w}", p.symbol);
        }
    }
}

/// **Every one of the forty opens, is saved and comes back whole**, its pedals
/// in the order the signal meets them, the ones that are off as well, and every
/// knob of all eight units. By the arrow, from the first of the menu round to
/// the first again; out of the song it was saved in, opened in an app and an
/// engine that have never seen it; and out of a preset file saved over
/// somebody's own name, landed on an amp that stood on another.
///
/// Undone (every pedal written down as on, or the seven from the last to the
/// first, in `TangentApp::board_state`), the first of them is another board out
/// of its file.
#[test]
fn each_of_the_forty_comes_back_whole_from_a_song_and_from_a_file() {
    let dir = scratch("forty");
    let presets = dir.join("presets");
    let ships = crate::factory::amp_sounds();
    assert_eq!(crate::factory::seed(AMP_PATH, &presets), ships.len());
    let menu = crate::desktop::preset_sounds_in(&presets, AMP_PATH, &|_| false);
    assert_eq!(menu.saved.len(), ships.len());

    let mut s = blank();
    kind(&mut s, &[0], ChannelKind::Audio);
    let owner = row(&s, 0);
    let amp = SeatBay::new(owner, Rack::Chain(0), 0);
    let pedals = (0..7).map(|n| SeatBay::new(owner, Rack::Pedal(n), 0));
    let bays: Vec<SeatBay> = std::iter::once(amp).chain(pedals).collect();
    for (sb, path) in bays.iter().zip([AMP_PATH].into_iter().chain(AMP_DEFAULT_BOARD)) {
        s.plugins.insert(*sb, path.to_owned());
        if *sb != amp {
            s.bypass.insert(*sb);
        }
    }
    let mut doc = Arrangement::default();
    doc.add_clip(audio(0, "n0.wav", 0.0));
    let c = Corpus { name: "forty", settings: s, doc, live: vec![], kits: vec![], freeze: vec![] };
    // An app with a host behind it, which is what takes the ask to save.
    let file = open(&c, &dir).clip_doc().expect("the song's document");
    let caps = Caps { capture_devices: true, ..Caps::NONE };
    let mut app = TangentApp::with_license(&egui::Context::default(), c.settings.clone(), caps, crate::composite::tiers::free("forty"));
    app.open_project(&file);
    let mut p = Player::open(app, bays.clone(), dir.join("state"));
    p.app.set_preset_sounds(AMP_PATH.to_owned(), menu.clone());
    p.app.open_bay_face(amp);
    p.frames();

    // The first of the menu is where a new amp stands.
    let shipped = |name: &str| ships.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no {name}"));
    let mut walked = Vec::new();
    for n in 1..=menu.saved.len() {
        let want = &menu.saved[n % menu.saved.len()];
        p.app.preset_step(amp, 1);
        key(&mut p.app, egui::Key::F24, egui::Modifiers::NONE);
        p.frames();
        assert_eq!(p.app.preset_standing(amp).as_deref(), Some(want.name.as_str()), "the arrow went somewhere else");
        let whole = as_shipped(shipped(&want.name));
        same(&want.name, &p.stands(), &whole);
        walked.push(want.name.clone());

        // The song: what every bay holds beside its document, as the host
        // writes it, and both read by somebody else.
        let song = dir.join(format!("song {n}"));
        for sb in &bays {
            let at = p.b.engine_bay(*sb).expect("its bay");
            let state = p.e.save_insert_state_at(at.0, at.1).expect("its state");
            assert!(crate::shelf::write_state_in(&song, *sb, p.app.plugin(*sb).expect("a unit"), &state));
        }
        p.app.save_project_doc();
        let mut app = app_with(blank());
        app.open_project(&p.app.clip_doc().expect("the song's document"));
        app.set_preset_sounds(AMP_PATH.to_owned(), menu.clone());
        let mut again = Player::open(app, bays.clone(), song);
        same(&format!("{} out of its song", want.name), &again.stands(), &whole);
        assert_eq!(again.app.preset_standing(amp).as_deref(), Some(want.name.as_str()), "the song forgot its name");

        // The file: what the strip's save asks the host to write.
        while p.app.take_recorder_request().is_some() {}
        p.app.apply_dialog_action(DialogAction::FaceSavePreset { bay: amp, name: "My Own".to_owned() });
        let asked = std::iter::from_fn(|| p.app.take_recorder_request()).find_map(|r| match r {
            RecorderRequest::SavePreset { unit, name, values, extra } => Some((unit, name, values, extra)),
            _ => None,
        });
        let (unit, name, values, state) = asked.expect("nothing was to be saved");
        let version = tangent_ui::preset::PRESET_VERSION;
        let mine = tangent_ui::preset::Preset { version, unit, name, values, state, extra: Default::default() };
        let own = dir.join("own");
        crate::desktop::write_unit_preset(&own, &mine).expect("it is written");
        let saved = crate::desktop::preset_sounds_in(&own, AMP_PATH, &|_| false).saved;
        assert_eq!(saved.len(), 1);
        // Onto an amp that stands on the one across the menu.
        let far = &menu.saved[(n + menu.saved.len() / 2) % menu.saved.len()];
        again.app.open_bay_face(amp);
        again.frames();
        pick(&mut again.app, amp, far);
        again.frames();
        same(&format!("{} before the file", far.name), &again.stands(), &as_shipped(shipped(&far.name)));
        pick(&mut again.app, amp, &saved[0]);
        again.frames();
        same(&format!("{} out of a file", want.name), &again.stands(), &whole);
    }
    assert_eq!(walked.len(), 40);
    println!("{}", walked.join(", "));
    let _ = std::fs::remove_dir_all(&dir);
}
