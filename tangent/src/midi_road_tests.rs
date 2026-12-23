//! **A controller's whole road, from its bytes to the sound**
//! (`docs/design/midi-assign.md`): the port's own thread, the app's frame and
//! the host's after it, each by the function the window runs, on an engine
//! with no device. No port, no window and no real home is opened.
//!
//! What each part does by itself is tested beside it. Here is what only the
//! whole can say: that a control of every kind moves by the bytes of a
//! surface, that the engine is told in the frame that heard them, that
//! nothing else moves and no instrument hears it, that one undo takes it
//! back, and that the project and the settings, opened again, do the same.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tangent_host::fake::{Fake, Knob};
use tangent_record::audio::Timebase;
use tangent_ui::app::TangentApp;
use tangent_ui::arrangement::Arrangement;
use tangent_ui::control_name::{Assignment, ControlName, Home, Source, Way};
use tangent_ui::desk_id::{Node, Rack, SeatBay, TrackId};
use tangent_ui::desk_model::{RowKind, TrackRow};
use tangent_ui::dialogs::KEYS_PATH;
use tangent_ui::ports::MidiPorts;
use tangent_ui::recorder::{fader_to_gain, RecorderRequest};
use tangent_ui::recorder_panel::knob_to_tempo;
use tangent_ui::settings::Settings;

use super::*;
use crate::builtin_fx::COMP_PATH;
use crate::desk_plan::LaneFlags;
use crate::desktop::DesktopApp;
use crate::engine_bridge::{push_band, Bridge};
use crate::hosted_watch::hosted_params;
use crate::instrument::Engine;
use crate::record::Session;
use crate::slot_gaps::{cleanup, open_saved, scratch, Host};

const RATE: u32 = 48_000;
const DOUBLE: &str = "/double.vst3";
/// The desk's tracks: Keys, two effects behind each other, and an empty one.
const TRACKS: [TrackId; 3] = [TrackId(700), TrackId(701), TrackId(702)];

const fn bay(track: TrackId, bay: u8) -> SeatBay {
    SeatBay::new(Node::Track(track), Rack::Chain(0), bay)
}

/// What is plugged in, and the slot each device got as it was opened.
#[derive(Default)]
struct Plugged {
    slots: Vec<String>,
    open: Vec<String>,
}

/// The machine's ports, with nothing behind them.
struct Ports(Arc<Mutex<Plugged>>);

impl Ports {
    fn look<T>(&self, f: impl FnOnce(&mut Plugged) -> T) -> T {
        f(&mut self.0.lock().expect("the ports"))
    }
}

impl MidiPorts for Ports {
    fn list(&self) -> Vec<String> {
        vec!["Keyboard".to_owned(), "Surface".to_owned()]
    }
    fn open_set(&mut self, names: &[String], _: mpsc::Sender<MidiEvent>) -> Vec<(String, String)> {
        self.look(|p| {
            p.open = names.to_vec();
            for n in names {
                if !p.slots.contains(n) {
                    p.slots.push(n.clone());
                }
            }
        });
        Vec::new()
    }
    fn open_ports(&self) -> Vec<String> {
        self.look(|p| p.open.clone())
    }
    fn source_slots(&self) -> Vec<String> {
        self.look(|p| p.slots.clone())
    }
}

/// **The app and its host in one room**, with a surface on the desk.
struct Room {
    ctx: egui::Context,
    app: TangentApp,
    plugged: Arc<Mutex<Plugged>>,
    tap: Arc<RawMidiTap>,
    lane: Arc<MidiFastLane>,
    session: Session,
    /// What the instruments are given: the read end of the one ring that
    /// leads to them.
    played: rtrb::Consumer<crate::instrument::MidiEvent>,
    /// What the record is told was played.
    kept: Vec<Vec<u8>>,
    engine: Engine,
    bridge: Bridge,
    host: Host,
    own: Fake,
    /// What the app asked of the host, a plugin's knob apart.
    asked: Vec<RecorderRequest>,
    /// The device's clock.
    stamp: u64,
}

impl Room {
    /// The document in `dir`, opened on `settings`, and a few frames of it.
    fn open(dir: &Path, settings: Settings) -> Self {
        let mut app = open_saved("midi-road", settings, &tangent_ui::arrangement::doc_in(dir));
        let ctx = egui::Context::default();
        app.install_fonts(&ctx);
        let plugged = Arc::new(Mutex::new(Plugged::default()));
        app.set_ports(Some(Box::new(Ports(Arc::clone(&plugged)))));
        app.midi_auto_connect();
        let tap = Arc::new(RawMidiTap::new(1024));
        let lane = Arc::new(MidiFastLane::new(app.control_table()));
        let (tx, played) = rtrb::RingBuffer::new(1024);
        lane.install(tx);
        let mut engine = Engine::offline(RATE, Timebase::new()).expect("an engine");
        let mut bridge = Bridge::new();
        bridge.sync(&app, &mut engine);
        let mut host = Host::at(dir);
        let at = bridge.engine_bay(bay(TRACKS[1], 1)).expect("a bay with a lane");
        let own = engine.seat_double_at(at, false, &[Knob::new(7, "Level")]);
        host.ledger.insert(at, DOUBLE.to_owned());
        app.select_tracks_for_test(&TRACKS);
        let session = Session::new(Arc::clone(&tap), Timebase::new());
        let mut room = Room {
            ctx,
            app,
            plugged,
            tap,
            lane,
            session,
            played,
            kept: Vec::new(),
            engine,
            bridge,
            host,
            own,
            asked: Vec::new(),
            stamp: 0,
        };
        for _ in 0..3 {
            room.frame(&[]);
        }
        room
    }

    /// The surface sends `messages`, and one frame hears them.
    fn frame(&mut self, messages: &[[u8; 3]]) {
        self.frame_with(messages, Vec::new());
    }

    /// The order is `DesktopApp`'s: the app's own frame, where the plugins
    /// stand, the ports, the desk to the engine, and what the app asked for.
    fn frame_with(&mut self, messages: &[[u8; 3]], events: Vec<egui::Event>) {
        for m in messages {
            self.stamp += 1_000;
            self.ears("Surface").hear(self.stamp, m);
        }
        let modifiers = if events.is_empty() { egui::Modifiers::NONE } else { egui::Modifiers::COMMAND };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1300.0, 900.0))),
            modifiers,
            events,
            ..Default::default()
        };
        let Self { ctx, app, session, kept, engine, bridge, host, asked, .. } = self;
        let _ = ctx.run(input, |ctx| app.frame(ctx));
        hosted_params(app, bridge, engine, None);
        hear_the_ports(app, session, ctx, |_, _, bytes| kept.push(bytes.to_vec()));
        host.frame(app, engine, bridge);
        push_band(app, engine);
        while let Some(r) = app.take_recorder_request() {
            match r {
                RecorderRequest::SetInsertParam { bay, id, value } => {
                    DesktopApp::set_insert_param(app, bridge, Some(&mut *engine), bay, id, value);
                }
                r => asked.push(r),
            }
        }
        engine.render_offline(&mut [0.0; 1024]);
    }

    fn ears(&self, device: &str) -> PortEars {
        let slots = &self.plugged.lock().expect("the ports").slots;
        PortEars {
            src: slots.iter().position(|n| n == device).expect("an open port") as u8,
            tx: mpsc::channel().0,
            ctx: self.ctx.clone(),
            tap: Arc::clone(&self.tap),
            lane: Arc::clone(&self.lane),
        }
    }

    /// Undo, by its keys.
    fn undo(&mut self) {
        let key = |pressed| egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        self.frame_with(&[], vec![key(true), key(false)]);
    }

    /// **What the engine was told**, everything a controller here can reach:
    /// see [`Case::at`].
    fn told(&self) -> Vec<f64> {
        let lane = |id| self.bridge.lane_of(id).expect("a lane");
        let muted = |id| {
            let plan = self.bridge.published_for_test().expect("a plan");
            let strip = plan.lanes.iter().find(|l| l.slot == lane(id).slot).expect("its strip");
            f64::from(u8::from(strip.flags.contains(LaneFlags::MUTED)))
        };
        let keys = self.engine.told(lane(TRACKS[0]).slot);
        let (rack, comp) = self.bridge.engine_bay(bay(TRACKS[1], 0)).expect("a bay");
        let mut told: Vec<f64> = TRACKS.iter().map(|id| f64::from(self.engine.told(lane(*id).slot).gain)).collect();
        told.extend(TRACKS.iter().map(|id| muted(*id)));
        told.extend([
            f64::from(keys.master),
            keys.bpm,
            f64::from(keys.reverb),
            f64::from(self.engine.builtin_insert_at(rack, comp).expect("the unit").1[0]),
            f64::from(u8::from(self.engine.insert_bypassed_at(rack, comp))),
            f64::from(keys.keys[2]),
            self.own.played(7).expect("the double's knob"),
        ]);
        told
    }
}

/// One control and what turning it must do.
struct Case {
    target: String,
    /// The unit it is made for, if it stands in a bay.
    unit: &'static str,
    /// Its place in [`Room::told`].
    at: usize,
    /// What the engine is told for a place on the control's travel. A button
    /// has none: it goes over.
    says: Option<fn(f32) -> f64>,
}

/// **A control of each kind.** Every track is selected the whole time.
fn cases() -> Vec<Case> {
    let case = |target: String, unit, at, says| Case { target, unit, at, says };
    let (fader, plain): (fn(f32) -> f64, fn(f32) -> f64) = (|v| f64::from(fader_to_gain(v)), f64::from);
    let comp = bay(TRACKS[1], 0);
    vec![
        case(format!("{}:gain", TRACKS[1]), "", 1, Some(fader)),
        case(format!("{}:mute", TRACKS[1]), "", 4, None),
        case("band:master".into(), "", 6, Some(fader)),
        case("band:tempo".into(), "", 7, Some(knob_to_tempo)),
        case("band:fx:reverb".into(), "", 8, Some(plain)),
        // Its window is shut: none is open in this room.
        case(format!("{comp}:p:0"), COMP_PATH, 9, Some(plain)),
        case(format!("{comp}:bypass"), COMP_PATH, 10, None),
        case(format!("{}:keys:0:2", TRACKS[0]), "", 11, Some(plain)),
        case(format!("{}:p:7", bay(TRACKS[1], 1)), DOUBLE, 12, Some(plain)),
    ]
}

/// Controller 20 on is the cases', in their order; 40 is Play and 41 Record.
fn assignments() -> Vec<Assignment> {
    let on = |n: usize, target: &str, unit: &str, way| {
        let target: ControlName = target.parse().expect("a control");
        let mut a = Assignment::new("Surface", 0, Source::Cc(n as u8), target, way);
        a.tenant = unit.to_owned();
        a
    };
    let way = |c: &Case| if c.says.is_some() { Way::Jump } else { Way::Press };
    let mut all: Vec<Assignment> =
        cases().iter().enumerate().map(|(i, c)| on(20 + i, &c.target, c.unit, way(c))).collect();
    all.push(on(40, "do:play", "", Way::Press));
    all.push(on(41, "do:record", "", Way::Press));
    all
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-4
}

/// Everything `room`'s surface can do, done, and what of it went wrong.
fn work_the_surface(room: &mut Room, when: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    for (i, case) in cases().iter().enumerate() {
        let c: ControlName = case.target.parse().expect("a control");
        let mut say = |what: String| wrong.push(format!("{when}, {c}: {what}"));
        let before = room.told();
        let values: &[u8] = if case.says.is_some() { &[20, 45, 90, 127, 101] } else { &[127] };
        for &v in values {
            room.frame(&[[0xB0, 20 + i as u8, v]]);
            let told = room.told();
            let want = case.says.map_or(1.0 - before[case.at], |says| says(f32::from(v) / 127.0));
            if !same(told[case.at], want) {
                say(format!("the engine is told {} for {v}, not {want}", told[case.at]));
            }
            let moved: Vec<usize> =
                (0..told.len()).filter(|n| *n != case.at && !same(told[*n], before[*n])).collect();
            if !moved.is_empty() {
                say(format!("{v} moved these as well: {moved:?}"));
            }
        }
        if case.says.is_none() {
            // The button comes up again, which is no second press.
            room.frame(&[[0xB0, 20 + i as u8, 0]]);
        }
        if c == ControlName::Tempo {
            // The hand comes off, and the movement is over by itself.
            std::thread::sleep(Duration::from_millis(700));
            room.frame(&[]);
        }
        // A plugin's knob is in its own keeping and in no undo step, by a
        // hand as well.
        let steps = !matches!(c, ControlName::Param { .. });
        if room.app.project_dirty() != steps {
            say(format!("the project has {}changed", if steps { "not " } else { "" }));
        }
        if steps {
            room.undo();
            let back = room.told();
            if !back.iter().zip(&before).all(|(a, b)| same(*a, *b)) {
                say(format!("one undo leaves {back:?} of {before:?}"));
            }
        }
    }
    room.asked.clear();
    room.frame(&[[0xB0, 40, 127], [0xB0, 40, 0], [0xB0, 41, 127], [0xB0, 41, 0]]);
    let asked = &room.asked;
    if !matches!(asked[..], [RecorderRequest::Play, RecorderRequest::Toggle]) {
        wrong.push(format!("{when}: Play and Record asked the host for {asked:?}"));
    }
    // Pressed twice while a file panel was up, and wanted no more.
    room.asked.clear();
    let old = Instant::now().checked_sub(Duration::from_secs(5)).expect("the machine has been up for longer");
    let src = room.ears("Surface").src;
    for v in [127, 0, 127, 0] {
        room.stamp += 1_000;
        room.tap.keep_since(old, src, room.stamp, &[0xB0, 40, v], For::Controls);
    }
    room.frame(&[]);
    if !room.asked.is_empty() {
        wrong.push(format!("{when}: what was pressed behind a file panel asked for {:?}", room.asked));
    }
    let played = std::iter::from_fn(|| room.played.pop().ok()).count();
    if played > 0 || !room.kept.is_empty() {
        wrong.push(format!("{when}: the instruments were given {played} and the record {}", room.kept.len()));
    }
    wrong
}

/// **The whole road, for a control of each kind, and again from the files.**
///
/// The surface is named by no track, so it is open for its assignments alone.
/// All three tracks are selected and one of them moves.
///
/// Bites, each undone alone: with the controls moved after the desk was pushed,
/// the engine was a value behind; without the tempo in `push_band` it stayed at
/// 120; with a set that spread over the selection the other two faders moved;
/// with an undo step for every frame, one undo left the value before the last;
/// with the slots never told, nothing moved; with the withheld bytes let
/// through, the instruments and the record were given all 43 of them; without
/// `waited` handed on, Play was pressed for each press that lay in the tap.
#[test]
fn a_surface_works_every_kind_of_control_and_the_files_keep_it() {
    let dir = scratch("midi-road");
    let mut s = Settings { show_welcome: false, ..Settings::default() };
    s.plugins.clear();
    s.bypass.clear();
    s.rows = TRACKS
        .iter()
        .zip([RowKind::Midi, RowKind::Midi, RowKind::Audio])
        .map(|(id, kind)| {
            let mut r = TrackRow::vacant(*id);
            r.kind = Some(kind);
            r.added = true;
            if kind == RowKind::Midi {
                // Armed, because the rack of a track with nothing to play does
                // not run, and a plugin in it hears its knob when it next does.
                r.arm = true;
                r.midi.devices = vec!["Keyboard".to_owned()];
                r.input = r.midi.legacy_spec();
            }
            r
        })
        .collect();
    s.next_track_id = 703;
    s.arm_unsaid = false;
    s.plugins.insert(bay(TRACKS[0], 0), KEYS_PATH.to_owned());
    s.plugins.insert(bay(TRACKS[1], 0), COMP_PATH.to_owned());
    s.plugins.insert(bay(TRACKS[1], 1), DOUBLE.to_owned());
    Arrangement::default().save_to(&tangent_ui::arrangement::doc_in(&dir));

    let mut room = Room::open(&dir, s);
    assert!(!room.plugged.lock().expect("the ports").open.contains(&"Surface".to_owned()), "fixture: a track names it");
    for a in assignments() {
        room.app.assign_control(a);
    }
    room.frame(&[]);
    // What is not assigned plays, and nothing else shows that the ring does.
    let strum = [[0x90, 60, 90], [0xB0, 1, 64], [0x80, 60, 0]];
    room.frame(&strum);
    let heard: Vec<u8> = std::iter::from_fn(|| room.played.pop().ok()).map(|e| e.status).collect();
    assert_eq!(heard, [0x90, 0xB0, 0x80], "fixture: the instruments are not given what is played");
    assert_eq!(std::mem::take(&mut room.kept), strum, "fixture: nor is the record");
    room.app.save_project_doc();
    assert!(!room.app.project_dirty());
    let mut wrong = work_the_surface(&mut room, "as assigned");
    drop(room);

    // The next launch: the document has the project's, the settings the app's.
    let mut s = Settings { show_welcome: false, ..Settings::default() };
    for a in assignments().into_iter().filter(|a| a.target.home() == Home::App) {
        s.midi_controls.add(a);
    }
    let s = Settings::from_json(&s.to_json());
    let doc = std::fs::read_to_string(tangent_ui::arrangement::doc_in(&dir)).expect("the document");
    let doc: serde_json::Value = serde_json::from_str(&doc).expect("json");
    let kept = doc["desk"]["midi_controls"].as_array().map_or(0, Vec::len);
    assert_eq!(kept + s.midi_controls.iter().count(), assignments().len(), "the files do not hold every assignment");
    let mut room = Room::open(&dir, s);
    wrong.extend(work_the_surface(&mut room, "opened again"));
    drop(room);
    cleanup(&dir, &["midi-road"]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
