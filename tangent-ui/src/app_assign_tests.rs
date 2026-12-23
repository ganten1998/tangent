//! **Assigning a controller with the mouse, the keys and a reader**, in the
//! app's own windows: the main one, a plugin's, the small one and the list.
//!
//! [`Rig`] stands where `eframe` stands, as `app_windrag_tests.rs`'s desk does,
//! and keeps what every window drew. No real window is opened, no port and no
//! device.

use super::super::tests::editor_in_its_window;
use super::super::*;
use super::*;
use crate::control_map::ControlList;
use crate::control_name::{Source, Way};
use crate::face::fit::Atlas;
use egui::epaint::ClippedShape;
use egui::{Event, Key, Modifiers, PointerButton, ViewportInfo};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// The desktop's capabilities without the settings file.
const QUIET: Caps = Caps { persist_global_settings: false, ..Caps::DESKTOP };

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
        vec!["Knobs 8".to_owned(), "Pads".to_owned()]
    }
}

/// A window as the backend holds it.
pub(super) struct Win {
    pub title: String,
    pub rect: Rect,
    pub events: Vec<Event>,
    pub shapes: Vec<ClippedShape>,
}

type Wins = Rc<RefCell<Vec<(ViewportId, Win)>>>;

pub(super) struct Rig {
    pub ctx: egui::Context,
    pub app: TangentApp,
    pub main: Rect,
    pub wins: Wins,
    pub atlas: Rc<RefCell<Atlas>>,
    pub events: Vec<Event>,
    pub modifiers: Modifiers,
    pub shapes: Vec<ClippedShape>,
    pub delay: Duration,
    /// What a reader was told the keyboard came to in the last frame.
    pub said: Vec<WidgetInfo>,
    /// How large the screen is: the main window with a rim, until a test says
    /// otherwise, so that nothing fits beside it.
    pub screen: Rc<RefCell<Vec2>>,
    time: Rc<RefCell<f64>>,
}

impl Rig {
    pub fn new(ctx: egui::Context, mut app: TangentApp, size: Vec2) -> Self {
        app.dialog = None;
        app.set_ports(Some(Box::new(Ports)));
        app.note_the_slots();
        app.midi_ports_seen = vec!["Knobs 8".to_owned(), "Pads".to_owned()];
        let main = Rect::from_min_size(Pos2::new(40.0, 40.0), size);
        let (wins, atlas, time) = (Wins::default(), Rc::new(RefCell::new(Atlas::default())), Rc::new(RefCell::new(0.0)));
        let screen = Rc::new(RefCell::new(size + Vec2::splat(80.0)));
        ctx.set_embed_viewports(false);
        let (w, a, t, s) = (Rc::clone(&wins), Rc::clone(&atlas), Rc::clone(&time), Rc::clone(&screen));
        egui::Context::set_immediate_viewport_renderer(move |ctx, v| {
            let egui::ImmediateViewport { ids, builder, mut viewport_ui_cb } = v;
            let input = {
                let mut wins = w.borrow_mut();
                if !wins.iter().any(|(id, _)| *id == ids.this) {
                    let rect = Rect::from_min_size(
                        builder.position.unwrap_or(Pos2::new(60.0, 60.0)),
                        builder.inner_size.unwrap_or(Vec2::splat(100.0)),
                    );
                    let title = builder.title.clone().unwrap_or_default();
                    wins.push((ids.this, Win { title, rect, events: Vec::new(), shapes: Vec::new() }));
                }
                let (_, win) = wins.iter_mut().find(|(id, _)| *id == ids.this).expect("just put there");
                let mut input = egui::RawInput {
                    viewport_id: ids.this,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, win.rect.size())),
                    time: Some(*t.borrow()),
                    events: std::mem::take(&mut win.events),
                    ..Default::default()
                };
                let screen = *s.borrow();
                input.viewports = wins.iter().map(|(id, w)| (*id, Self::info(w.rect, screen))).collect();
                input.viewports.insert(ViewportId::ROOT, Self::info(main, screen));
                input
            };
            let out = ctx.run(input, |ctx| viewport_ui_cb(ctx));
            a.borrow_mut().soak(&out.textures_delta);
            if let Some((_, win)) = w.borrow_mut().iter_mut().find(|(id, _)| *id == ids.this) {
                win.shapes = out.shapes;
            }
        });
        Rig {
            ctx,
            app,
            main,
            wins,
            atlas,
            events: Vec::new(),
            modifiers: Modifiers::NONE,
            shapes: Vec::new(),
            delay: Duration::MAX,
            said: Vec::new(),
            screen,
            time,
        }
    }

    fn info(rect: Rect, screen: Vec2) -> ViewportInfo {
        ViewportInfo {
            native_pixels_per_point: Some(2.0),
            monitor_size: Some(screen),
            inner_rect: Some(rect),
            outer_rect: Some(rect),
            fullscreen: Some(false),
            focused: Some(true),
            ..Default::default()
        }
    }

    pub fn frame(&mut self) {
        *self.time.borrow_mut() += 1.0 / 60.0;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.main.size())),
            time: Some(*self.time.borrow()),
            modifiers: self.modifiers,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let screen = *self.screen.borrow();
        input.viewports = self.wins.borrow().iter().map(|(id, w)| (*id, Self::info(w.rect, screen))).collect();
        input.viewports.insert(ViewportId::ROOT, Self::info(self.main, screen));
        let app = &mut self.app;
        let out = self.ctx.run(input, |ctx| app.frame(ctx));
        self.atlas.borrow_mut().soak(&out.textures_delta);
        self.shapes = out.shapes;
        self.delay = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        self.said = out
            .platform_output
            .events
            .into_iter()
            .filter_map(|e| match e {
                egui::output::OutputEvent::FocusGained(info) => Some(info),
                _ => None,
            })
            .collect();
        self.wins.borrow_mut().retain(|(id, _)| out.viewport_output.contains_key(id));
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// Give `events` to the main window, or to the one called `window`.
    pub fn send(&mut self, window: Option<&str>, events: Vec<Event>) {
        match window {
            None => self.events.extend(events),
            Some(title) => {
                let mut wins = self.wins.borrow_mut();
                let titles: Vec<String> = wins.iter().map(|(_, w)| w.title.clone()).collect();
                let (_, win) = wins
                    .iter_mut()
                    .find(|(_, w)| w.title.contains(title))
                    .unwrap_or_else(|| panic!("no window called {title}, of {titles:?}"));
                win.events.extend(events);
            }
        }
    }

    /// Press and let go, each in a frame of its own, and one more for what
    /// follows from it.
    pub fn press_with(&mut self, window: Option<&str>, at: Pos2, button: PointerButton) {
        let click = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        self.send(window, vec![Event::PointerMoved(at)]);
        self.frame();
        self.send(window, vec![click(true)]);
        self.frame();
        self.send(window, vec![click(false)]);
        self.frame();
        self.frame();
    }

    pub fn press(&mut self, window: Option<&str>, at: Pos2) {
        self.press_with(window, at, PointerButton::Primary);
    }

    pub fn key(&mut self, window: Option<&str>, key: Key, modifiers: Modifiers) {
        for (pressed, repeat) in [(true, false), (true, true), (false, false)] {
            self.modifiers = modifiers;
            // The key goes to the main window when its own is gone.
            let window = window.filter(|w| self.has_window(w));
            self.send(window, vec![Event::Key { key, physical_key: None, pressed, repeat, modifiers }]);
            self.frame();
        }
        self.modifiers = Modifiers::NONE;
        self.frame();
    }

    /// Turn a knob of the first controller.
    pub fn turn(&mut self, cc: u8, values: &[u8]) {
        for v in values {
            self.app.hear_control(0, 1, &[0xB0, cc, *v], false);
            let ctx = self.ctx.clone();
            self.app.move_controls(&ctx);
        }
        self.frame();
    }

    /// Where `word` is drawn, and in which window: `None` is the main one.
    pub fn word(&self, word: &str) -> (Option<String>, Pos2) {
        if let Some(at) = place_in(&self.shapes, word) {
            return (None, at);
        }
        let wins = self.wins.borrow();
        let found = wins.iter().find_map(|(_, w)| Some((Some(w.title.clone()), place_in(&w.shapes, word)?)));
        found.unwrap_or_else(|| panic!("no {word:?} in {:?}", wins.iter().map(|(_, w)| texts(&w.shapes)).collect::<Vec<_>>()))
    }

    pub fn has_window(&self, title: &str) -> bool {
        self.wins.borrow().iter().any(|(_, w)| w.title.contains(title))
    }

    pub fn canvas(&self) -> Vec<Spot> {
        self.app.canvas_spots(&self.ctx)
    }

    /// Where the control called `name` stands on the canvas.
    pub fn at(&self, name: &str) -> Pos2 {
        let spots = self.canvas();
        let found = spots.iter().find(|(_, c)| c.to_string() == name).map(|(r, _)| r.center());
        found.unwrap_or_else(|| panic!("no {name}, of {:?}", spots.iter().map(|(_, c)| c.to_string()).collect::<Vec<_>>()))
    }

    pub fn picked(&self) -> Option<String> {
        self.app.assigning().and_then(|a| a.picked()).map(|c| c.to_string())
    }
}

/// **A desk with something in every place**: a bass with an amp, a piano with
/// Keys, a drum track with a kit, a voice with a plugin of somebody else's,
/// a bus and a return.
pub(super) fn a_song(ctx: egui::Context, size: Vec2) -> Rig {
    use crate::desk_id::{Node, Rack, SeatBay, TrackId};
    use crate::desk_model::{RowKind, Send, TrackRow};
    use crate::routing::{Route, Routes, Target};
    let mut s = Settings { show_welcome: false, show_recorder: true, ..Settings::default() };
    let row = |id: u32, kind: RowKind, name: &str| {
        let mut r = TrackRow::vacant(TrackId(id));
        r.kind = Some(kind);
        r.added = true;
        r.name = name.to_owned();
        r
    };
    s.rows = vec![
        row(500, RowKind::Midi, "Bass"),
        row(501, RowKind::Midi, "Piano"),
        row(502, RowKind::Midi, "Drums"),
        row(503, RowKind::Audio, "Voice"),
        row(504, RowKind::Bus, "Room"),
    ];
    s.rows[3].sends = vec![Send { to: Node::Track(TrackId(504)), level: 0.5, pre: false }];
    s.next_track_id = 505;
    s.arm_unsaid = false;
    s.plugins.clear();
    s.bypass.clear();
    s.insert_keys = crate::routing::KeyEdges::default();
    s.routes = Routes(vec![Route::new(Node::Track(TrackId(500)), Target::Node(Node::Track(TrackId(504))))]);
    for (id, bay, path) in [
        (500, 1, crate::faces_amp::AMP_PATH),
        (500, 2, "@tangent-comp"),
        (501, 0, dialogs::KEYS_PATH),
        (502, 0, dialogs::DRUMPAD_PATH),
        (503, 1, "/plugins/Hall.vst3"),
    ] {
        s.plugins.insert(SeatBay::new(Node::Track(TrackId(id)), Rack::Chain(0), bay), path.to_owned());
    }
    let app = TangentApp::with_license(&ctx, s, QUIET, tiers::free("assign"));
    let mut rig = Rig::new(ctx, app, size);
    rig.app.mixer_open = true;
    rig.app.set_builtin_face_at(0, 1, crate::faces_amp::tests_support::an_amp(14).face);
    rig.app.set_builtin_face_at(0, 2, crate::face::fit::a_worst_case_face("@tangent-comp", 7, &[], false).face);
    rig.frames(3);
    rig.app.dialog = None;
    rig.app.undo_reset();
    rig
}

pub(super) fn on(target: &str, cc: u8) -> Assignment {
    Assignment::new("Knobs 8", 0, Source::Cc(cc), target.parse().expect("a control"), Way::Pickup)
}

pub(super) fn bay(s: &str) -> crate::desk_id::SeatBay {
    s.parse().expect("a bay")
}

/// Everything a press could have changed, in words. Not where the window is,
/// which is noted by the clock.
fn all_of_it(rig: &mut Rig) -> String {
    let asked: Vec<String> = std::iter::from_fn(|| rig.app.take_recorder_request()).map(|r| format!("{r:?}")).collect();
    let s = Settings { window_x: None, window_y: None, window_w: None, window_h: None, ..rig.app.settings.clone() };
    format!("{asked:?} {s:?}")
}

fn rig() -> Rig {
    a_song(egui::Context::default(), Vec2::new(1300.0, 860.0))
}

fn assigning() -> Rig {
    let mut rig = rig();
    rig.app.start_assigning();
    rig.frames(2);
    rig
}

// ── A press picks and does nothing else ─────────────────────────────────────

/// **Every place on the band and the desk, pressed while assigning**: a lit
/// control is picked, by its own name, and whatever is not lit does nothing.
/// Not Record, not the take button, not a door, not a bay, not a name. Nothing
/// is asked of the host and no setting is another one after it.
///
/// Bites, each undone alone: with `Lights::input_hook` keeping every event, a
/// press opened what it opens; with a press on what is not lit let through,
/// nobody said that nothing is there.
#[test]
fn a_press_while_assigning_picks_and_does_nothing_else() {
    let mut rig = assigning();
    let mut places: Vec<Rect> =
        recorder_panel::control_targets(rig.app.last_band, &rig.app.recorder_layout_view()).iter().map(|(r, _)| *r).collect();
    let desk = rig.app.mixer_rect.expect("the desk");
    places.extend(crate::mixer_panel::Layout::new(desk, &rig.app.mixer_view_in(desk)).targets().iter().map(|(r, _)| *r));
    // The small window lies over what is under it, and is a window of its own.
    assert!(places.len() > 100, "{} places", places.len());
    let before = all_of_it(&mut rig);
    let step = rig.app.hist_at;
    let (mut lit, mut dark) = (0, 0);
    for r in places {
        let at = r.center();
        let want = rig.canvas().iter().rev().find(|(s, _)| s.contains(at)).map(|(_, c)| c.to_string());
        let was = rig.picked();
        rig.press(None, at);
        match want {
            Some(want) => {
                lit += 1;
                assert_eq!(rig.picked(), Some(want), "at {at:?}");
                assert!(!rig.app.controls.ui.missed);
            }
            None => {
                dark += 1;
                assert_eq!(rig.picked(), was, "a dark place at {at:?} was picked");
                assert!(rig.app.controls.ui.missed, "at {at:?} nobody said that nothing is there");
            }
        }
        assert!(rig.app.dialog.is_none() && !rig.app.a_menu_waits(), "something opened at {at:?}");
    }
    assert!(lit > 40 && dark > 20, "{lit} lit, {dark} dark");
    assert_eq!(rig.app.hist_at, step, "a press while assigning is an undo step");
    assert_eq!(all_of_it(&mut rig), before);
}

/// **The same in a plugin's window**: a knob of it is picked and stays where
/// it is, the preset box does not open, and the bar of the window still
/// carries and closes it.
///
/// Bites, each undone alone: without `light_the_window` in
/// `show_dialog_viewport` nothing was picked; with a part that shuts the whole
/// window and none left open the close box was dead.
#[test]
fn a_plugins_window_is_lit_and_its_knobs_are_picked() {
    let mut rig = rig();
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.frames(4);
    rig.app.start_assigning();
    rig.frames(3);
    let spots = window_spots_of(&rig, "Amp");
    assert!(spots.len() >= 10, "{spots:?}");
    // What opening the window asked of the host goes first.
    all_of_it(&mut rig);
    let before = all_of_it(&mut rig);
    for (r, c) in &spots {
        rig.press(Some("Amp"), r.center());
        assert_eq!(rig.picked(), Some(c.to_string()));
    }
    // Dark: the strap line at the top, under the bar.
    let was = rig.picked();
    rig.press(Some("Amp"), Pos2::new(200.0, shell::CHROME_BAR_H + 18.0));
    assert!(rig.app.controls.ui.missed && rig.picked() == was);
    assert_eq!(all_of_it(&mut rig), before, "a press turned a knob");
    let width = rig.wins.borrow().iter().find(|(_, w)| w.title.contains("Amp")).expect("the amp").1.rect.width();
    rig.press(Some("Amp"), Pos2::new(width - 12.0, shell::CHROME_BAR_H * 0.5));
    assert!(!rig.has_window("Amp"), "its close box is dead");
    assert!(rig.app.assigning().is_some());
}

/// **The preset arrows of a window take a controller**, the amp's and the
/// Keys': lit like a knob, picked with a press that steps nothing, and named as
/// what they do. An arrow with no presets behind it is dark.
///
/// Bites: without the report in `preset_menu::arrow_at` no arrow was lit, and
/// without the Keys' bay on the sheet its arrows were dark.
#[test]
fn the_preset_arrows_of_a_window_are_lit_and_picked() {
    let arrows = |spots: &[Spot]| -> Vec<(Rect, String)> {
        let is = |c: &ControlName| matches!(c, ControlName::PresetNext(_) | ControlName::PresetPrev(_));
        spots.iter().filter(|(_, c)| is(c)).map(|(r, c)| (*r, c.to_string())).collect()
    };
    let presets = || -> Vec<crate::ports::PresetRow> {
        let row = |n: usize| crate::ports::PresetRow {
            name: format!("Number {n}"),
            path: format!("/Presets/{n}.tangentpreset"),
            ..Default::default()
        };
        (0..3).map(row).collect()
    };
    let mut rig = rig();
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.frames(4);
    rig.app.start_assigning();
    rig.frames(3);
    assert!(arrows(&window_spots_of(&rig, "Amp")).is_empty(), "an arrow with nothing to step is lit");
    rig.app.set_preset_rows(crate::faces_amp::AMP_PATH.to_owned(), presets());
    rig.frames(3);
    let lit = arrows(&window_spots_of(&rig, "Amp"));
    let names: Vec<&str> = lit.iter().map(|(_, c)| c.as_str()).collect();
    assert_eq!(names, ["t500-c0-b1:preset-prev", "t500-c0-b1:preset-next"]);
    all_of_it(&mut rig);
    let before = all_of_it(&mut rig);
    for (r, c) in &lit {
        rig.press(Some("Amp"), r.center());
        assert_eq!(rig.picked().as_deref(), Some(c.as_str()));
    }
    assert_eq!(all_of_it(&mut rig), before, "a press stepped a preset");
    assert_eq!(rig.app.status().expect("a status").head, "Tangent Amp on Bass, next preset");

    rig.app.stop_assigning();
    let keys = bay("t501-c0-b0");
    let unit = rig.app.preset_unit(keys).expect("a sound");
    rig.app.set_preset_rows(unit, presets());
    rig.app.open_keys_picker(1);
    rig.app.start_assigning();
    rig.frames(5);
    let lit = arrows(&rig.app.controls_on_screen(&rig.ctx, Shown::Keys));
    let names: Vec<&str> = lit.iter().map(|(_, c)| c.as_str()).collect();
    assert_eq!(names, ["t501-c0-b0:preset-prev", "t501-c0-b0:preset-next"]);
    let title = rig.wins.borrow().iter().map(|(_, w)| w.title.clone()).find(|t| t.contains("Keys")).expect("the Keys window");
    rig.press(Some(&title), lit[1].0.center());
    assert_eq!(rig.picked().as_deref(), Some("t501-c0-b0:preset-next"));
}

/// **The wheel turns nothing in a plugin's window while assigning.** An
/// equaliser's curve reads the wheel off the input and is no widget, so a
/// window that is asleep did not stop it.
///
/// Bites: without `is_enabled` in `face::eq_curve` a band was turned.
#[test]
fn the_wheel_turns_nothing_in_a_window_that_is_lit() {
    let eq = bay("t502-c0-b1");
    let mut rig = rig();
    rig.app.settings.plugins.insert(eq, "@tangent-eq".to_owned());
    rig.app.set_builtin_face_at(2, 1, crate::face::fit::a_worst_case_face("@tangent-eq", 20, &[], false).face);
    rig.app.open_unit_face(eq);
    rig.frames(4);
    // Over the whole window, for the dots of the curve are somewhere in it.
    let roll = |rig: &mut Rig| {
        all_of_it(rig);
        let before = all_of_it(rig);
        let size = rig.wins.borrow().iter().find(|(_, w)| w.title.contains("EQ")).expect("the equaliser").1.rect.size();
        for y in 2..(size.y / 12.0) as usize {
            for x in 1..(size.x / 12.0) as usize {
                let at = Pos2::new(x as f32 * 12.0, y as f32 * 12.0);
                let wheel = Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, 40.0),
                    modifiers: Modifiers::NONE,
                };
                rig.send(Some("EQ"), vec![Event::PointerMoved(at), wheel]);
                rig.frame();
            }
        }
        all_of_it(rig) != before
    };
    assert!(roll(&mut rig), "the fixture's curve does not hear the wheel at all");
    rig.app.start_assigning();
    rig.frames(3);
    assert!(!roll(&mut rig), "the wheel turned a band");
}

/// The lit places of a plugin's window, in that window's points.
fn window_spots_of(rig: &Rig, title: &str) -> Vec<Spot> {
    assert!(rig.has_window(title));
    rig.app
        .open_face_bays()
        .into_iter()
        .flat_map(|b| rig.app.controls_on_screen(&rig.ctx, Shown::Face(b)))
        .collect()
}

/// **Pick and turn, or turn and pick**: the word is on the control, and the
/// small window says what it has. Nothing moves.
///
/// Bites, each undone alone: with the words of `Sheet` left out the control
/// wore none; with `pick_control` left out of `do_what_was_pressed` nothing was
/// picked.
#[test]
fn a_click_and_a_turn_assign_in_either_order() {
    let mut rig = assigning();
    let gain = rig.app.control_read(&"t500:gain".parse().expect("a control"));
    rig.press(None, rig.at("t500:gain"));
    let s = rig.app.status().expect("a status");
    assert_eq!((s.head.as_str(), s.knobs.len()), ("Bass, volume", 0));
    rig.turn(21, &[60, 64, 70]);
    let s = rig.app.status().expect("a status");
    assert!(s.say.starts_with("CC 21 moves it now (pickup)"), "{}", s.say);
    assert_eq!(s.knobs.len(), 1);
    rig.frame();
    assert!(texts(&rig.shapes).contains(&"CC 21".to_owned()), "the control does not wear its word");
    rig.press(None, rig.at("t501:gain"));
    rig.turn(22, &[5, 9]);
    rig.turn(23, &[60, 64, 70]);
    let s = rig.app.status().expect("a status");
    assert_eq!(s.head, "CC 23, Knobs 8, channel 1");
    rig.press(None, rig.at("t502:pan"));
    let on: Vec<String> = rig.app.controls.map.iter().map(|a| format!("{} {}", a.source, a.target)).collect();
    assert_eq!(on, ["cc:21 t500:gain", "cc:22 t501:gain", "cc:23 t502:pan"]);
    assert_eq!(rig.app.control_read(&"t500:gain".parse().expect("a control")), gain);
}

/// Every word a window drew.
fn texts(shapes: &[ClippedShape]) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

// ── The way in and the ways out ─────────────────────────────────────────────

/// **The menu's row, the key, Escape, Done and the close box**, and a menu that
/// is opened while assigning is a menu.
///
/// Bites, each undone alone: with the press of the other button taken for
/// nothing no menu opened; with the canvas shut while a menu is open, a press
/// beside the menu picked and left it there; with a reader's node pressed by
/// the mouse too, the press that put the menu away picked; with the repeats of a held key let through,
/// the Escape that ended the mode closed the plugin's window; with the key
/// read from `key_pressed`, holding it began the mode and ended it.
#[test]
fn the_mode_is_entered_and_left_by_the_row_the_key_and_escape() {
    let mut rig = rig();
    let ctx = rig.ctx.clone();
    let chord = Modifiers { command: true, mac_cmd: true, shift: true, ..Modifiers::NONE };
    rig.key(None, Key::A, chord);
    assert!(rig.app.assigning().is_some(), "the key does not begin it");
    assert!(rig.has_window("Assign MIDI"), "nothing says that the mode is on");
    rig.key(None, Key::A, chord);
    assert!(rig.app.assigning().is_none(), "nor end it");
    assert!(!rig.has_window("Assign MIDI"));

    // The menu in a window of its own, and drawn in the canvas as it is with a
    // screen reader.
    for inline in [false, true] {
        if inline {
            rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
        }
        rig.app.apply_menu_action(&ctx, MenuAction::AssignMidi);
        rig.frames(2);
        assert!(rig.app.assigning().is_some());
        rig.press_with(None, rig.at("t500:gain"), PointerButton::Secondary);
        assert!(rig.app.menu_state.is_some(), "no menu, and the row to leave is in it");
        assert_eq!(rig.picked(), None);
        rig.frames(20);
        rig.press(None, rig.at("band:fx:reverb"));
        assert!(rig.app.menu_state.is_none(), "inline {inline}: a press beside the menu leaves it there");
        assert_eq!(rig.picked(), None, "inline {inline}: the press that puts a menu away picked something");
        rig.press_with(None, rig.at("t500:gain"), PointerButton::Secondary);
        rig.frames(20);
        let (window, at) = rig.word("Stop Assigning MIDI");
        assert_eq!(window.is_none(), inline);
        rig.press(window.as_deref(), at);
        assert!(rig.app.assigning().is_none(), "inline {inline}: the row in the menu is dead");
        assert_eq!(rig.picked(), None);
    }
    rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
    rig.frames(2);

    // Escape ends the mode, wherever the keyboard is, and nothing else: the
    // plugin's window, which closes on that key, is still there while it is
    // held, and closes on the next one.
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.frames(4);
    for window in [Some("Amp"), Some("Assign MIDI"), None] {
        rig.app.start_assigning();
        rig.frames(3);
        rig.key(window, Key::Escape, Modifiers::NONE);
        assert!(rig.app.assigning().is_none(), "Escape in {window:?}");
        assert!(rig.has_window("Amp"), "the Escape that ended the mode in {window:?} closed the amp");
    }
    rig.key(Some("Amp"), Key::Escape, Modifiers::NONE);
    assert!(!rig.has_window("Amp"), "the amp no longer closes on Escape");

    // The close box of the small window.
    rig.app.start_assigning();
    rig.frames(3);
    let width = panel::STATUS_SIZE.x;
    rig.press(Some("Assign MIDI"), Pos2::new(width - 12.0, shell::CHROME_BAR_H * 0.5));
    assert!(rig.app.assigning().is_none());
}

/// **A question has everything while it is up.** A press on it is its own,
/// also where it is drawn in the canvas over what is lit, and Escape answers
/// the question and leaves the mode on.
///
/// Bites: with the part that a surface lays open left out, the Escape of the
/// question drawn in the canvas ended the mode.
#[test]
fn a_question_that_comes_up_while_assigning_can_be_answered() {
    for inline in [false, true] {
        let mut rig = rig();
        if inline {
            let ctx = rig.ctx.clone();
            rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
        }
        rig.app.start_assigning();
        rig.frames(2);
        rig.app.dialog = Some(Dialog::About { supporter: false });
        rig.frames(3);
        assert!(rig.app.dialog.is_some());
        let titles: Vec<String> = rig.wins.borrow().iter().map(|(_, w)| w.title.clone()).collect();
        let question = titles.iter().find(|t| *t != "Assign MIDI").cloned().unwrap_or_default();
        assert_eq!(question.is_empty(), inline, "{titles:?}");
        if inline {
            rig.key(None, Key::Escape, Modifiers::NONE);
        } else {
            rig.key(Some(&question), Key::Escape, Modifiers::NONE);
        }
        assert!(rig.app.dialog.is_none(), "inline {inline}: the question did not hear Escape");
        assert!(rig.app.assigning().is_some(), "inline {inline}: its Escape ended the mode");
        rig.app.dialog = Some(Dialog::About { supporter: false });
        rig.frames(3);
        let picked = rig.picked();
        let (window, at) = rig.word("OK");
        rig.press(window.as_deref(), at);
        assert!(rig.app.dialog.is_none(), "inline {inline}: its button is dead");
        assert_eq!(rig.picked(), picked, "inline {inline}: the press went through it");
        assert!(rig.app.assigning().is_some());
    }
}

const CHORD: Modifiers = Modifiers { command: true, mac_cmd: true, shift: true, ..Modifiers::NONE };

/// **The key works wherever the keyboard is**, to begin and to end: in a
/// plugin's window and in the list. A question refuses it. With a reader:
/// [`a_plugins_knob_is_assigned_without_a_mouse`].
///
/// Bites: with `hear_the_chord` out of the bar it did not begin in the amp.
#[test]
fn the_key_is_heard_in_every_window() {
    let mut rig = rig();
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.app.open_assignments();
    rig.frames(4);
    for window in ["Amp", "MIDI Assignments"] {
        rig.key(Some(window), Key::A, CHORD);
        assert!(rig.app.assigning().is_some(), "it does not begin in {window}");
        rig.key(Some(window), Key::A, CHORD);
        assert!(rig.app.assigning().is_none(), "it does not end in {window}");
    }
    // A question refuses it.
    rig.app.dialog = Some(Dialog::About { supporter: false });
    rig.frames(3);
    rig.key(None, Key::A, CHORD);
    assert!(rig.app.assigning().is_none());
}

/// **A plugin's knob is assigned without a mouse**, from beginning to end, with
/// the plugin's window and the list open in the canvas.
///
/// Bites, each undone alone: with a widget that has the focus taken for a field
/// that is typed into, the mode did not begin; with `hear_the_chord` out of the
/// bar neither.
#[test]
fn a_plugins_knob_is_assigned_without_a_mouse() {
    for list in [false, true] {
        let mut rig = rig();
        let ctx = rig.ctx.clone();
        rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
        rig.app.open_unit_face(bay("t500-c0-b1"));
        if list {
            rig.app.open_assignments();
        }
        rig.frames(4);
        for pressed in [true, false] {
            rig.send(None, vec![tab(pressed)]);
            rig.frame();
        }
        assert!(ctx.wants_keyboard_input(), "the fixture gives nothing the focus");
        rig.key(None, Key::A, CHORD);
        assert!(rig.app.assigning().is_some(), "list {list}: it does not begin");
        rig.frames(2);
        let knob = |rig: &Rig| rig.picked().filter(|c| c.starts_with("t500-c0-b1:p:"));
        for _ in 0..200 {
            for pressed in [true, false] {
                rig.send(None, vec![tab(pressed)]);
                rig.frame();
            }
            let on = rig.app.controls.ui.focus.map(|c| c.to_string());
            if on.is_some_and(|c| c.starts_with("t500-c0-b1:p:")) {
                rig.key(None, Key::Enter, Modifiers::NONE);
                break;
            }
        }
        assert!(knob(&rig).is_some(), "list {list}: no knob of the amp is reached with Tab");
        rig.turn(21, &[60, 64, 70]);
        assert_eq!(rig.app.controls.map.iter().count(), 1);
        rig.key(None, Key::A, CHORD);
        assert!(rig.app.assigning().is_none(), "list {list}: it does not end");
    }
}

/// **Space and T go on from the list when it is drawn in the canvas**, where it
/// has the main window's keyboard: once a press, and not from the small window,
/// which leaves them to the main one.
///
/// Bites, each undone alone: with the list's own keys dropped in the canvas, as
/// they were, nothing was asked for; with the small window's taken there too,
/// two were.
#[test]
fn space_plays_from_the_list_in_the_canvas() {
    let mut rig = rig();
    let ctx = rig.ctx.clone();
    rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
    let asked = |rig: &mut Rig| {
        std::iter::from_fn(|| rig.app.take_recorder_request()).for_each(drop);
        for pressed in [true, false] {
            rig.send(None, vec![Event::Key { key: Key::Space, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
            rig.frame();
        }
        rig.frame();
        std::iter::from_fn(|| rig.app.take_recorder_request()).map(|r| format!("{r:?}")).collect::<Vec<_>>()
    };
    let plain = asked(&mut rig);
    assert_eq!(plain.len(), 1, "{plain:?}");
    rig.app.start_assigning();
    rig.frames(3);
    assert_eq!(asked(&mut rig), plain, "with the small window");
    rig.app.stop_assigning();
    rig.app.open_assignments();
    rig.frames(3);
    assert_eq!(asked(&mut rig), plain, "with the list");
}

/// **The other button opens the main menu in a plugin's window too**, where
/// the hand is, and a press beside it puts the menu away and is spent on that.
///
/// Bites, each undone alone: with `Did::Menu` for the main window alone nothing
/// opened; with a press picking under a menu that is up, a knob was picked.
#[test]
fn the_menu_opens_in_a_plugins_window_while_assigning() {
    let mut rig = rig();
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.frames(4);
    rig.app.start_assigning();
    rig.frames(3);
    let knob = window_spots_of(&rig, "Amp")[0].0.center();
    rig.press_with(Some("Amp"), knob, PointerButton::Secondary);
    assert!(rig.app.menu_state.is_some(), "no menu");
    rig.frames(20);
    let (window, _) = rig.word("Stop Assigning MIDI");
    assert!(window.is_some());
    rig.press(Some("Amp"), knob);
    assert!(rig.app.menu_state.is_none(), "a press in the plugin's window leaves the menu there");
    assert_eq!(rig.picked(), None, "the press that puts the menu away picked something");
    rig.press(Some("Amp"), knob);
    assert!(rig.picked().is_some());
}

/// A place on the desk that is not lit.
fn dark(rig: &Rig) -> Pos2 {
    let desk = rig.app.mixer_rect.expect("the desk");
    let spots = rig.canvas();
    crate::mixer_panel::Layout::new(desk, &rig.app.mixer_view_in(desk))
        .targets()
        .into_iter()
        .map(|(r, _)| r.center())
        .find(|p| !spots.iter().any(|(r, _)| r.expand(3.0).contains(*p)))
        .expect("all of the desk is lit")
}

/// **A press on something dark takes nothing away**: what was picked is picked
/// still and says so, with its knobs and their Remove, and the knob that waits
/// waits. The next turn or click ends it.
///
/// Bites, each undone alone: with the miss a status of its own, as it was, the
/// knobs were gone; without `missed` cleared in `a_knob_was_meant` the head was
/// "That one takes no controller" after the turn as well.
#[test]
fn a_press_on_something_dark_hides_nothing() {
    let mut rig = rig();
    rig.app.assign_control(on("t500:gain", 21));
    rig.app.assign_control(on("t501:pan", 22));
    rig.app.start_assigning();
    rig.frames(2);
    rig.press(None, rig.at("t500:gain"));
    rig.press(None, dark(&rig));
    let s = rig.app.status().expect("a status");
    assert_eq!(s.head, "That one takes no controller");
    assert!(s.say.ends_with("Bass, volume is picked still."), "{}", s.say);
    assert_eq!(s.knobs.len(), 1);
    rig.turn(22, &[60, 64, 70]);
    let s = rig.app.status().expect("a status");
    assert_eq!((s.head.as_str(), s.knobs.len()), ("Bass, volume", 2));
    // The question about the other place stays as well.
    assert!(s.elsewhere.is_some());
    rig.press(None, dark(&rig));
    assert!(rig.app.status().expect("a status").elsewhere.is_some());
    // The other way round: a knob first.
    rig.app.stop_assigning();
    rig.app.start_assigning();
    rig.frames(2);
    rig.turn(23, &[60, 64, 70]);
    rig.press(None, dark(&rig));
    let s = rig.app.status().expect("a status");
    assert!(s.say.ends_with("CC 23, Knobs 8, channel 1 waits for its control."), "{}", s.say);
    rig.press(None, rig.at("t502:gain"));
    assert_eq!(rig.app.status().expect("a status").head, "Drums, volume");
}

/// **Whoever is asked for a turn is told when none can be heard**: with nothing
/// plugged in, with a device that another program holds, with two of one name,
/// and after a pedal, which plays.
///
/// Bites, each undone alone: with `deaf_words` answering nothing the small
/// window asked for a turn for ever; without `barred` read the pedal was
/// refused in silence.
#[test]
fn it_says_why_no_knob_is_heard() {
    let mut rig = assigning();
    let trouble = |rig: &Rig| rig.app.status().expect("a status").trouble.unwrap_or_default();
    assert_eq!(trouble(&rig), "");
    let both = std::mem::take(&mut rig.app.midi_ports_seen);
    assert!(trouble(&rig).starts_with("No controller is connected."), "{}", trouble(&rig));
    rig.frame();
    let wins = |rig: &Rig| rig.wins.borrow().iter().flat_map(|(_, w)| texts(&w.shapes)).collect::<Vec<_>>();
    assert!(wins(&rig).iter().any(|t| t.starts_with("No controller")), "it is not drawn");
    rig.app.midi_ports_seen = both;
    rig.app.midi_open_failed = vec![("Pads".to_owned(), "in use".to_owned())];
    assert_eq!(trouble(&rig), "Not heard, because it would not open: Pads (in use).");
    rig.app.midi_open_failed.clear();
    rig.app.midi_ports_seen.push("Pads".to_owned());
    assert_eq!(trouble(&rig), "Two controllers are called Pads, and only one of them is heard.");
    rig.app.midi_ports_seen.pop();

    rig.press(None, rig.at("t500:gain"));
    let say = |rig: &Rig| rig.app.status().expect("a status").say;
    rig.turn(64, &[127, 0]);
    assert!(say(&rig).contains("sustain pedal"), "{}", say(&rig));
    assert_eq!(rig.app.controls.map.iter().count(), 0);
    rig.turn(21, &[60, 64, 70]);
    assert!(say(&rig).starts_with("CC 21 moves it now"), "{}", say(&rig));
}

/// **The metronome's panel**, which lies over the desk: put away when the mode
/// begins, and one that a key brings up in it closes with its cross.
///
/// Bites, each undone alone: without `close_met_menu` it lay there from before;
/// without the part laid open its cross was dead.
#[test]
fn the_metronomes_panel_can_be_closed_while_assigning() {
    let mut rig = rig();
    rig.app.met_menu = Some(());
    rig.frames(2);
    rig.app.start_assigning();
    rig.frames(2);
    assert!(rig.app.met_menu.is_none(), "it lies over what is lit");
    rig.app.met_menu = Some(());
    rig.frames(3);
    let stage = rig.app.met_stage().expect("a stage");
    rig.press(None, recorder_panel::met_close(stage, rig.app.met_anchor(stage)).center());
    assert!(rig.app.met_menu.is_none(), "its cross is dead");
    assert!(rig.app.assigning().is_some());
    assert_eq!(rig.picked(), None);
}

/// **A panel in a window of its own is closed by its strip while assigning**,
/// the drum pads, the MIDI editor and Melody, and what else is on the strip or
/// under it does nothing.
///
/// Bites, each undone alone: with the whole window shut the cross of the pads
/// was dead; with no tool shut on the open strip their chip for the live notes
/// was not dark; with a grip laid open in every window, their corner was not.
#[test]
fn a_panel_in_its_own_window_can_still_be_closed() {
    // One after the other: a thread has one place for what draws the windows.
    let pads = || {
        let mut rig = rig();
        rig.app.settings.drumpad_window = true;
        rig.app.set_drumpad_lane(2);
        rig.app.open_drumpad();
        rig.frames(4);
        let r = rig.app.drumpad_window_rect.expect("the window drew no panel");
        let l = crate::drumpad_panel::Layout::new(r);
        // Its corner is a panel's and no grip: this window has one size.
        let corner = Rect::from_min_max(r.max - Vec2::splat(6.0), r.max);
        (rig, l.close, vec![l.midi, l.def, l.save_kit, l.load_kit, corner])
    };
    let editor = || {
        let (ctx, app, _) = editor_in_its_window();
        let mut rig = Rig::new(ctx, app, Vec2::new(1300.0, 860.0));
        rig.frames(4);
        let r = rig.app.midi_edit_window_rect.expect("the window drew no editor");
        let l = crate::midi_editor::Layout::new(r);
        (rig, l.close, vec![l.tool_snap, l.tool_grid, l.tool_draw, r])
    };
    let melody = || {
        let (ctx, mut app) = app_melody::tests::song("assign-melody");
        app.open_bay_face(app_melody::tests::bay(0));
        let mut rig = Rig::new(ctx, app, Vec2::new(1300.0, 900.0));
        rig.frames(4);
        let r = Rect::from_min_size(Pos2::ZERO, rig.wins.borrow()[0].1.rect.size());
        let l = crate::melody_panel::Layout::new(r, 1, true);
        (rig, l.close, vec![l.grid, l.snap, r])
    };
    let made: [fn() -> (Rig, Rect, Vec<Rect>); 3] = [pads, editor, melody];
    for (mut rig, close, dark) in made.into_iter().map(|make| make()) {
        let titles: Vec<String> = rig.wins.borrow().iter().map(|(_, w)| w.title.clone()).collect();
        assert_eq!(titles.len(), 1, "{titles:?}");
        let title = titles[0].clone();
        rig.app.start_assigning();
        rig.frames(3);
        all_of_it(&mut rig);
        let before = all_of_it(&mut rig);
        for (i, r) in dark.into_iter().enumerate() {
            assert!(r.is_positive(), "{title}: {i} is not there");
            rig.press(Some(&title), r.center());
            assert!(rig.app.controls.ui.missed, "{title}: {i} is not dark");
            assert_eq!(all_of_it(&mut rig), before, "{title}: {i} does what it does");
            rig.app.controls.ui.missed = false;
        }
        assert!(rig.has_window(&title));
        rig.press(Some(&title), close.center());
        assert!(!rig.has_window(&title), "{title}: its cross is dead");
        assert!(rig.app.assigning().is_some());
    }
}

/// **The wheel does not turn the grid while assigning**, over its dark box or
/// anywhere with the two keys.
///
/// Bites: without the mode asked at the wheel the grid was coarser after it.
#[test]
fn the_wheel_leaves_the_grid_alone_while_assigning() {
    let mut rig = rig();
    rig.app.open_arrangement_for_shot();
    rig.frames(3);
    let r = rig.app.arrangement_rect.expect("no arrangement");
    let grid = timeline_target(&rig, r);
    let roll = |rig: &mut Rig| {
        rig.app.settings.arr_grid_exp = -2;
        for (at, modifiers) in [
            (grid, Modifiers::NONE),
            (r.center(), Modifiers { alt: true, ctrl: true, command: true, ..Modifiers::NONE }),
        ] {
            rig.modifiers = modifiers;
            rig.send(None, vec![
                Event::PointerMoved(at),
                Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, 40.0), modifiers },
            ]);
            rig.frames(3);
        }
        rig.modifiers = Modifiers::NONE;
        rig.app.settings.arr_grid_exp
    };
    assert!(roll(&mut rig) > -2, "the fixture's wheel does not turn the grid at all");
    rig.app.start_assigning();
    rig.frames(3);
    assert_eq!(roll(&mut rig), -2);
}

/// The middle of the box that shows the arrangement's grid.
fn timeline_target(rig: &Rig, r: Rect) -> Pos2 {
    crate::arrangement_panel::targets(r, &rig.app.arrange_view(&[]))
        .into_iter()
        .find(|(_, hit)| matches!(hit, crate::arrangement_panel::Hit::ToolGrid))
        .expect("no grid box")
        .0
        .center()
}

// ── Taken elsewhere ─────────────────────────────────────────────────────────

/// **A knob that is on another control already**: the small window says where,
/// and one press takes it off there, which is one undo step. Or it stays on
/// both and is not asked about again.
///
/// Bites: with `same_knob_elsewhere` answering nothing the line was gone; with
/// a step for every control in `unassign_all` one undo gave back half.
#[test]
fn a_knob_taken_elsewhere_is_said_and_the_person_chooses() {
    let mut rig = rig();
    for t in ["t500:gain", "t501:pan"] {
        rig.app.assign_control(on(t, 21));
    }
    rig.app.commit_view_change();
    rig.app.undo_reset();
    rig.app.start_assigning();
    rig.frames(2);
    rig.press(None, rig.at("t503:gain"));
    rig.turn(21, &[60, 64, 70]);
    let s = rig.app.status().expect("a status");
    assert_eq!(s.elsewhere.as_deref(), Some("CC 21 is also on Bass, volume and on Piano, pan."));
    rig.press(None, rig.at("t502:pan"));
    let step = rig.app.hist_at;
    rig.press(None, rig.at("t503:gain"));
    rig.turn(21, &[60, 64, 70]);
    rig.frame();
    // Drawn, and pressed where it is drawn.
    let at = place_of(&rig, "Assign MIDI", "Only here");
    rig.press(Some("Assign MIDI"), at);
    let left = |rig: &Rig| rig.app.controls.map.iter().map(|a| a.target.to_string()).collect::<Vec<_>>();
    assert_eq!(left(&rig), ["t503:gain"]);
    assert!(rig.app.status().expect("a status").elsewhere.is_none());
    rig.app.stop_assigning();
    assert_eq!(rig.app.hist_at, step + 1, "taking it off two controls is not one step");
    rig.app.undo();
    assert_eq!(left(&rig).len(), 3);

    rig.app.start_assigning();
    rig.frames(2);
    rig.press(None, rig.at("t502:gain"));
    rig.turn(21, &[60, 64, 70]);
    rig.frame();
    let at = place_of(&rig, "Assign MIDI", "Keep both");
    rig.press(Some("Assign MIDI"), at);
    assert!(rig.app.status().expect("a status").elsewhere.is_none());
    assert_eq!(left(&rig).len(), 4);
}

/// Where a word is drawn in a window, in that window's points.
fn place_of(rig: &Rig, window: &str, word: &str) -> Pos2 {
    let wins = rig.wins.borrow();
    let (_, w) = wins.iter().find(|(_, w)| w.title == window).unwrap_or_else(|| panic!("no {window}"));
    place_in(&w.shapes, word).unwrap_or_else(|| panic!("no {word:?} in {:?}", texts(&w.shapes)))
}

fn place_in(shapes: &[ClippedShape], word: &str) -> Option<Pos2> {
    fn walk(s: &egui::Shape, word: &str) -> Option<Pos2> {
        match s {
            egui::Shape::Text(t) if t.galley.text() == word => Some(t.pos + t.galley.size() * 0.5),
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, word)),
            _ => None,
        }
    }
    shapes.iter().find_map(|s| walk(&s.shape, word))
}

/// **What a picked control has can be taken off it**, there and in the list.
///
/// Bites: with `StatusDo::Remove` left without its arm's body it stayed.
#[test]
fn a_picked_control_shows_what_it_has_and_remove() {
    let mut rig = rig();
    rig.app.assign_control(on("t500:gain", 21));
    rig.app.assign_control(on("t501:gain", 22));
    rig.app.start_assigning();
    rig.frames(2);
    rig.press(None, rig.at("t500:gain"));
    rig.frame();
    let at = place_of(&rig, "Assign MIDI", "Remove");
    rig.press(Some("Assign MIDI"), at);
    assert_eq!(rig.app.controls.map.iter().count(), 1);
    let at = place_of(&rig, "Assign MIDI", "MIDI Assignments...");
    rig.press(Some("Assign MIDI"), at);
    rig.frames(2);
    let at = place_of(&rig, "MIDI Assignments", "Remove");
    rig.press(Some("MIDI Assignments"), at);
    assert_eq!(rig.app.controls.map.iter().count(), 0);
    let wins = rig.wins.borrow();
    let list = &wins.iter().find(|(_, w)| w.title == "MIDI Assignments").expect("the list").1;
    assert!(texts(&list.shapes).iter().any(|t| t == "Nothing is assigned."), "{:?}", texts(&list.shapes));
}

// ── The list ────────────────────────────────────────────────────────────────

/// **Every line says what holds it up**: the plugin that is out, the one in
/// its place, the frozen track, the curve that plays, the control that is not
/// here, the box that is not plugged in, and what a later version wrote. What
/// works says nothing.
///
/// Bites, each undone alone: with `rests` asking no tenant nothing was said of
/// the amp whose place another unit has; without `midi_ports_seen` the old box
/// looked plugged in; without `track_frozen` asked, nothing was said of the
/// frozen piano's knob.
#[test]
fn the_list_says_why_an_assignment_rests() {
    let mut rig = rig();
    let of = |target: &str, cc: u8, tenant: &str| {
        let mut a = on(target, cc);
        a.tenant = tenant.to_owned();
        a
    };
    let amp = crate::faces_amp::AMP_PATH;
    let later = serde_json::json!([{ "target": "t500:gain:sparkle", "source": "cc:9" }]);
    rig.app.settings.desk_midi_controls = ControlList::read(Some(&later), Home::Project);
    rig.app.adopt_controls();
    let mut far = of("t502:gain", 9, "");
    far.device = "Old box".to_owned();
    for a in [
        of("t500:gain", 1, ""),
        of("t500-c0-b1:p:2", 2, amp),
        of("t500-c0-b2:p:2", 3, amp),
        of("t501-c0-b2:p:2", 4, amp),
        far,
        of("t900:gain", 6, ""),
    ] {
        rig.app.assign_control(a);
    }
    let lines = rig.app.assignment_lines();
    let said: Vec<(&str, Option<&str>, bool)> =
        lines.iter().map(|l| (l.what.as_str(), l.rests.as_deref(), l.unplugged)).collect();
    assert_eq!(
        said,
        [
            ("t500:gain:sparkle", Some("Made by a later version of Tangent. It is kept, and rests here."), false),
            ("Bass, volume", None, false),
            ("Tangent Amp on Bass, treble", None, false),
            (
                "Tangent Amp on Bass, parameter 2",
                Some(
                    "Rests: Tangent Comp is in the place of Tangent Amp, and it works again when Tangent Amp is \
                     back."
                ),
                false
            ),
            (
                "Tangent Amp on Piano, parameter 2",
                Some("Rests: Tangent Amp was taken out, and it works again when Tangent Amp is back."),
                false
            ),
            ("Drums, volume", None, true),
            ("a removed track, volume", Some("Rests: it is not in this project now."), false),
        ]
    );
    // What holds a plugin's knob while the plugin stands there.
    let treble = |rig: &Rig| rig.app.assignment_lines()[2].rests.clone();
    let (lane, param) = rig.app.param_row(bay("t500-c0-b1"), 2).expect("a row");
    let point = crate::automation::Point { at_s: 1.0, value: 0.7, shape: crate::automation::Shape::Linear };
    rig.app.arrangement.automation.entry(lane, param).put(point);
    assert_eq!(treble(&rig).as_deref(), Some("Rests: its automation moves it."));
    rig.app.settings.rows[0].frozen =
        Some(crate::desk_model::Frozen { path: "media/frozen.wav".to_owned(), len_s: 1.0 });
    assert_eq!(treble(&rig).as_deref(), Some("Rests while its track is frozen."));
    // A knob of the Keys and one of a pad are in what a frozen track plays too.
    rig.app.settings.desk_midi_controls = ControlList::default();
    rig.app.adopt_controls();
    rig.app.drumpad_kits.entry(crate::desk_id::TrackId(502)).or_default().pads[36].path = "media/kick.wav".to_owned();
    rig.app.assign_control(on("t501:keys:0:2", 1));
    rig.app.assign_control(on("t502:pad:36:pan", 2));
    let why = |rig: &Rig| rig.app.assignment_lines().into_iter().map(|l| l.rests).collect::<Vec<_>>();
    assert_eq!(why(&rig), [None, None]);
    for row in [1, 2] {
        rig.app.settings.rows[row].frozen = rig.app.settings.rows[0].frozen.clone();
    }
    assert_eq!(why(&rig), vec![Some("Rests while its track is frozen.".to_owned()); 2]);
}

/// **What no click can pick is picked in the list**, which begins to assign
/// when nobody was.
///
/// Bites: with `unseen` empty there was no such button.
#[test]
fn what_is_not_on_the_screen_is_picked_in_the_list() {
    let mut rig = rig();
    rig.app.open_assignments();
    rig.frames(3);
    for (word, name) in [("Assign next marker", "do:marker-next"), ("Assign transpose down", "do:transpose-down")] {
        assert!(!rig.canvas().iter().any(|(_, c)| c.to_string() == name), "{name} is on the screen after all");
        let at = place_of(&rig, "MIDI Assignments", word);
        rig.press(Some("MIDI Assignments"), at);
        assert!(rig.app.assigning().is_some());
        assert_eq!(rig.picked().as_deref(), Some(name));
    }
    rig.app.hear_control(1, 1, &[0x99, 40, 127], false);
    let ctx = rig.ctx.clone();
    rig.app.move_controls(&ctx);
    assert_eq!(rig.app.controls.map.iter().map(|a| a.target.to_string()).collect::<Vec<_>>(), ["do:transpose-down"]);
}

/// **A plugin's knob keeps the name the plugin gave it**, for the list, while
/// the plugin is out. A knob of the Keys and one of a pad say what is missing
/// when their track is there and they are not.
///
/// Bites, each undone alone: with nothing noted in `assign_control` it was
/// "parameter 7"; without `control_read` asked in `rests` both were said to be
/// in no such project.
#[test]
fn what_is_out_is_named_and_says_what_is_missing() {
    let mut rig = rig();
    let hall = bay("t503-c0-b1");
    let mut bays: [crate::ports::FxParams; recorder::INSERTS] = Default::default();
    bays[1].params.push(crate::ports::FxParam {
        id: 7,
        title: "Size".into(),
        units: String::new(),
        default_normalised: 0.5,
        step_count: 0,
    });
    rig.app.set_rack_fx_params(hall.seat, bays);
    let mut size = on("t503-c0-b1:p:7", 30);
    size.tenant = "/plugins/Hall.vst3".to_owned();
    rig.app.assign_control(size);
    rig.app.assign_control(on("t501:keys:0:2", 1));
    rig.app.assign_control(on("t502:pad:36:pan", 2));
    // Through a file, as the next launch has it.
    let kept = rig.app.settings.desk_midi_controls.to_value();
    rig.app.settings.desk_midi_controls = ControlList::read(Some(&kept), Home::Project);
    rig.app.adopt_controls();
    for gone in [hall, bay("t501-c0-b0"), bay("t502-c0-b0")] {
        rig.app.settings.plugins.remove(&gone);
    }
    let lines = rig.app.assignment_lines();
    assert_eq!(lines[0].what, "Hall on Voice, size");
    let why: Vec<&str> = lines[1..].iter().filter_map(|l| l.rests.as_deref()).collect();
    assert_eq!(why, ["Rests: Tangent Keys is not on that track now.", "Rests: that pad has no sample now."]);
}

/// **A line this version cannot read is taken away as well**, that one and no
/// other.
///
/// Bites: with `remove_unread` counting from the live ones too the wrong one
/// went.
#[test]
fn a_line_from_a_later_version_can_be_removed() {
    let v = serde_json::json!([
        { "target": "one", "source": "cc:9" },
        { "device": "Knobs 8", "channel": 0, "source": "cc:21", "target": "t500:gain", "way": "pickup" },
        { "target": "two", "source": "cc:9" },
        { "target": "three", "source": "cc:9" },
    ]);
    let mut list = ControlList::read(Some(&v), Home::Project);
    let words = |l: &ControlList| -> Vec<String> {
        l.entries()
            .iter()
            .map(|e| match e {
                Entry::Live(a) => a.target.to_string(),
                Entry::Idle(v) => v["target"].as_str().unwrap_or("?").to_owned(),
            })
            .collect()
    };
    assert_eq!(words(&list), ["one", "t500:gain", "two", "three"]);
    list.remove_unread(1);
    assert_eq!(words(&list), ["one", "t500:gain", "three"]);
}

// ── A plugin that is not ours ───────────────────────────────────────────────

/// **The screen says how a hosted plugin is reached**, when there is one on
/// the desk, and a knob touched in its window is the one that is picked.
///
/// Bites: with `hint` never given nothing said so.
#[test]
fn a_hosted_plugins_knob_is_reached_by_touching_it() {
    let mut rig = assigning();
    assert!(rig.app.status().expect("a status").hint.contains("touch a knob"));
    let hall = bay("t503-c0-b1");
    let mut bays: [crate::ports::FxParams; recorder::INSERTS] = Default::default();
    bays[1].params.push(crate::ports::FxParam {
        id: 7,
        title: "Size".into(),
        units: String::new(),
        default_normalised: 0.5,
        step_count: 0,
    });
    rig.app.set_rack_fx_params(hall.seat, bays);
    assert!(rig.app.param_touched(hall, 7));
    rig.turn(30, &[]);
    let ctx = rig.ctx.clone();
    rig.app.move_controls(&ctx);
    rig.frame();
    assert_eq!(rig.app.status().expect("a status").head, "Hall on Voice, size");
    rig.turn(30, &[60, 64, 70]);
    assert_eq!(rig.app.controls.map.iter().map(|a| a.target.to_string()).collect::<Vec<_>>(), ["t503-c0-b1:p:7"]);
    // Without one there is nothing to say.
    rig.app.settings.plugins.remove(&hall);
    assert_eq!(rig.app.status().expect("a status").hint, "");
}

/// **The bypass of a plugin from another maker** is its place on the desk and
/// in the arrangement, since its own window cannot be lit. The place of one of
/// ours is not, which has its bypass in its window.
///
/// Bites: with a bay a door and nothing else, `at` found no such control.
#[test]
fn a_hosted_plugins_place_is_its_bypass() {
    let mut rig = rig();
    let hall = bay("t503-c0-b1");
    for timeline in [false, true] {
        if timeline {
            rig.app.open_arrangement_for_shot();
        }
        rig.app.start_assigning();
        rig.frames(3);
        rig.press(None, rig.at("t503-c0-b1:bypass"));
        assert_eq!(rig.app.status().expect("a status").head, "Hall on Voice, bypass");
        for (_, c) in rig.canvas() {
            let ControlName::Bypass(bay) = c else { continue };
            let path = rig.app.settings.plugins.get(&bay).cloned().unwrap_or_default();
            assert!(!path.is_empty() && !dialogs::is_builtin(&path), "timeline {timeline}: {c} of {path:?}");
        }
        assert!(rig.app.settings.plugins.values().any(|p| p == crate::faces_amp::AMP_PATH));
    }
    let press = |rig: &mut Rig| {
        for v in [127, 0] {
            rig.app.hear_control(1, 1, &[0x99, 40, v], false);
            let ctx = rig.ctx.clone();
            rig.app.move_controls(&ctx);
        }
        rig.frame();
    };
    press(&mut rig);
    rig.app.stop_assigning();
    rig.frames(2);
    let was = rig.app.settings.bypass.contains(&hall);
    press(&mut rig);
    assert_ne!(rig.app.settings.bypass.contains(&hall), was, "the pad does not bypass it");
}

// ── Without a mouse, and for a reader ───────────────────────────────────────

/// **With a screen reader, all of it with the keys**: Tab walks the lit
/// controls and says what each is and has, Enter picks it, and Space, which is
/// the transport's, picks as well and plays nothing.
///
/// Bites, each undone alone: without `offer_the_lit` nothing had a name; with
/// Space let through, playback was asked for.
#[test]
fn a_reader_hears_every_control_and_picks_with_the_keys() {
    let mut rig = rig();
    let ctx = rig.ctx.clone();
    rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
    rig.app.assign_control(on("t500:gain", 21));
    rig.app.start_assigning();
    rig.frames(3);
    let before = all_of_it(&mut rig);
    let mut told: Vec<(String, String)> = Vec::new();
    for _ in 0..140 {
        rig.send(None, vec![tab(true)]);
        rig.frame();
        for i in std::mem::take(&mut rig.said) {
            told.push((i.label.unwrap_or_default(), i.current_text_value.unwrap_or_default()));
        }
        rig.send(None, vec![tab(false)]);
        rig.frame();
        if told.last().is_some_and(|(l, _)| l == "Bass, volume") {
            break;
        }
    }
    assert_eq!(told.last(), Some(&("Bass, volume".to_owned(), "CC 21, Knobs 8, channel 1".to_owned())), "{told:?}");
    assert!(told.contains(&("Play".to_owned(), "not assigned".to_owned())), "{told:?}");
    for key in [Key::Enter, Key::Space] {
        rig.app.stop_assigning();
        rig.app.start_assigning();
        rig.frame();
        rig.key(None, key, Modifiers::NONE);
        assert_eq!(rig.picked().as_deref(), Some("t500:gain"), "{key:?}");
    }
    assert_eq!(all_of_it(&mut rig), before, "a key that picked did something else too");
    assert!(rig.app.state_words(&"t500:gain".parse().expect("a control")).contains("Picked"));
}

fn tab(pressed: bool) -> Event {
    Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}

// ── Outside the mode ────────────────────────────────────────────────────────

/// **Outside the mode nothing is drawn differently**, shape for shape, in the
/// main window and in a plugin's, before it, after it and with the list full;
/// no frame is asked for that was not asked for before, and nothing of this is
/// left behind that a frame would have to walk.
///
/// Bites: with the sheet kept after the mode ended (`say` never told `None`)
/// the windows still drew the veil.
#[test]
fn outside_the_mode_nothing_is_drawn_or_asked_for() {
    let mut rig = rig();
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.frames(8);
    let drawn = |rig: &mut Rig| {
        rig.app.settings_save_at.set(None);
        rig.app.geometry_save_at = None;
        rig.frame();
        let faces: Vec<String> = rig.wins.borrow().iter().map(|(_, w)| format!("{:?}", w.shapes)).collect();
        (format!("{:?}", rig.shapes), faces, rig.delay)
    };
    let before = drawn(&mut rig);
    assert!(rig.ctx.plugin_opt::<lights::Lights>().is_none(), "the lights are in the frame before anybody assigned");
    rig.app.assign_control(on("t500:gain", 21));
    rig.frames(4);
    assert!(drawn(&mut rig) == before, "an assignment is drawn outside the mode");
    rig.app.start_assigning();
    rig.frames(4);
    assert!(drawn(&mut rig).0 != before.0 && drawn(&mut rig).1 != before.1, "the mode shows nothing");
    rig.app.stop_assigning();
    rig.frames(6);
    let after = drawn(&mut rig);
    assert_eq!(after.1.len(), 1);
    assert!(after.0 == before.0, "the main window is not as it was");
    assert!(after.1 == before.1, "the amp is not as it was");
    assert_eq!(after.2, before.2, "it asks for other frames than before");
    assert!(crate::control_report::drawn_last(&rig.ctx).is_none(), "the windows still keep lists");
}

/// **A knob that has not reached its control is shown there**, outside the
/// mode, while it is turned and a moment longer, and then nothing is.
///
/// Bites: with `note_the_waiting` left out nothing was drawn; with `WAITS`
/// never over, the mark stayed.
#[test]
fn a_knob_that_waits_is_shown_where_it_stands() {
    let mut rig = rig();
    rig.app.assign_control(on("t500:gain", 21));
    rig.app.assign_control(on("t501:gain", 22));
    rig.frames(4);
    let before = rig.shapes.len();
    rig.turn(21, &[20, 22, 24]);
    let waits = rig.app.waits_now(&rig.ctx.clone());
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert!((waits[0].knob - 24.0 / 127.0).abs() < 0.01, "{waits:?}");
    rig.frame();
    assert!(rig.shapes.len() > before, "nothing is drawn of it");
    assert!(rig.delay <= WAITS, "nobody comes back to take it down");
    for (_, at) in &mut rig.app.controls.ui.waits {
        *at -= WAITS;
    }
    rig.frames(3);
    assert_eq!(rig.shapes.len(), before);
    // Once it has hold there is nothing to wait for.
    rig.turn(21, &[127, 90, 60, 20]);
    assert!(rig.app.waits_now(&rig.ctx.clone()).is_empty());
}

// ── Every size, every theme ─────────────────────────────────────────────────

/// **At the smallest window and at a large one**: something is lit, no word is
/// outside the window, and the small window is on the screen, beside the main
/// one where there is room for it, with its Done where a press finds it.
///
/// Bites: with `status_place` always answering the corner it covered the
/// controls of a window that had a whole screen beside it.
#[test]
fn it_is_there_at_every_size() {
    for (size, screen) in [
        (crate::settings::MIN_WINDOW, None),
        (crate::settings::MIN_WINDOW, Some(Vec2::new(2560.0, 1440.0))),
        (Vec2::new(3840.0, 2160.0), None),
    ] {
        for timeline in [false, true] {
            let mut rig = a_song(egui::Context::default(), size);
            if let Some(s) = screen {
                *rig.screen.borrow_mut() = s;
            }
            rig.app.mixer_open = !timeline;
            rig.app.arrangement_open = timeline;
            rig.app.assign_control(on("t500:gain", 21));
            rig.app.start_assigning();
            rig.frames(4);
            assert!(rig.canvas().len() > 15, "{size:?}: {} lit", rig.canvas().len());
            let whole = Rect::from_min_size(Pos2::ZERO, size);
            assert!(rig.canvas().iter().all(|(r, _)| whole.expand(1.0).contains_rect(*r)), "{size:?}");
            let small = rig.wins.borrow().iter().find(|(_, w)| w.title == "Assign MIDI").expect("the small window").1.rect;
            let room = Rect::from_min_size(Pos2::ZERO, *rig.screen.borrow());
            assert!(room.contains_rect(small), "{small:?} is off the screen");
            assert_eq!(small.intersects(rig.main), screen.is_none(), "{small:?} beside {:?}", rig.main);
            let done = place_of(&rig, "Assign MIDI", "Done");
            rig.press(Some("Assign MIDI"), done);
            assert!(rig.app.assigning().is_none(), "{size:?}: Done is not where it is drawn");
        }
    }
}

/// **No word of a knob lies on something that is written there**, on the desk
/// and on the timeline, at the least size and at a usual one, with a knob on
/// every other control.
///
/// Bites, each undone alone: with the texts left out of `cost` a word lay on TAP
/// and one on SEND; without the short words three lay on what a pan says; with
/// the empty texts counted, which say that they are everywhere, five lay on
/// labels.
#[test]
fn no_word_lies_on_a_label() {
    let sizes = [crate::settings::MIN_WINDOW, Vec2::new(1300.0, 860.0)];
    for (size, timeline) in sizes.into_iter().flat_map(|s| [(s, false), (s, true)]) {
        let mut rig = a_song(crate::face::fit::a_ctx(crate::fonts::FontChoice::Courier), size);
        if timeline {
            rig.app.open_arrangement_for_shot();
        }
        rig.frames(3);
        let before = text_rects(&rig.shapes);
        let names: BTreeSet<ControlName> = rig.canvas().into_iter().map(|(_, c)| c).collect();
        // One knob on every other control: as full as a desk can be and still
        // be read, and numbers that nothing else on it shows.
        for (n, c) in names.iter().filter(|c| !matches!(c, ControlName::Bypass(_))).step_by(2).enumerate() {
            rig.app.assign_control(on(&c.to_string(), 70 + (n % 50) as u8));
        }
        rig.app.start_assigning();
        rig.frames(3);
        let is_word = |t: &str| t.trim_start_matches("CC ").parse::<u8>().is_ok_and(|n| (70..120).contains(&n));
        let after = text_rects(&rig.shapes);
        // The words are drawn last.
        let words = &after[before.len()..];
        assert!(words.len() > 10 && words.iter().all(|(t, _)| is_word(t)), "{size:?} {timeline}: {words:?}");
        let mut on_text = Vec::new();
        for (word, at) in words {
            for (text, r) in before.iter().filter(|(_, r)| r.shrink(1.0).intersects(*at)) {
                on_text.push(format!("{word} at {at:?} on {text:?} at {r:?}"));
            }
        }
        assert!(on_text.is_empty(), "{size:?} timeline {timeline}: {} of {}: {on_text:#?}", on_text.len(), words.len());
    }
}

/// **A word of the desk stays off a panel that lies over it**, where it would
/// be read as one of the panel's own.
///
/// Bites: with no ground read, the pan's word lay on the banks of the pads.
#[test]
fn a_word_of_the_desk_stays_off_the_panel_over_it() {
    let mut rig = a_song(crate::face::fit::a_ctx(crate::fonts::FontChoice::Courier), Vec2::new(1000.0, 700.0));
    rig.app.assign_control(on("t500:pan", 77));
    rig.app.set_drumpad_lane(2);
    rig.app.open_drumpad_for_shot();
    // The lowest bank, so that nothing is drawn beside the pan that a word
    // keeps off for another reason.
    rig.app.drumpad_focus(4);
    rig.frames(4);
    rig.app.start_assigning();
    rig.frames(3);
    let pads = rig.app.drumpad_rect.expect("the pads are not in the canvas");
    let words: Vec<(String, Rect)> = text_rects(&rig.shapes).into_iter().filter(|(t, _)| t.ends_with("77")).collect();
    assert_eq!(words.len(), 1, "{words:?}");
    assert!(!words[0].1.intersects(pads), "{words:?} lies on the pads at {pads:?}");
}

/// **Where a window that is covered can stop the app, no panel is a window**
/// (`Caps::panel_windows` off, which is Wayland): the pads, the MIDI editor,
/// Melody, a plugin's face, the window over an amp's board and the two of this
/// mode are drawn in the canvas, and inside it. No chip offers a window, and
/// the choice and the places a person made elsewhere stay as they were. A
/// question is a window still, as it was before there were any of these.
///
/// Revert checks, performed, each undone alone: with `caps.panel_windows` out
/// of `detached::allowed_when` the pads' window came up; without
/// `panel_placement` at the slot, at the stack or at this mode's windows, the
/// face's, the board's or this mode's two did; and with a face still placed by
/// the display, the amp's was forty points off the middle.
#[test]
fn where_a_covered_window_stops_the_app_no_panel_is_a_window() {
    let held = |rig: &mut Rig| rig.app.caps.panel_windows = false;
    let titles = |rig: &Rig| rig.wins.borrow().iter().map(|(_, w)| w.title.clone()).collect::<Vec<_>>();
    let none: Vec<String> = Vec::new();
    // Placed by the canvas: a place on the display is forty points further on.
    let in_the_middle = |rig: &Rig, at: Option<Rect>, what: &str| {
        let at = at.unwrap_or_else(|| panic!("{what} is not in the canvas"));
        let canvas = Rect::from_min_size(Pos2::ZERO, rig.main.size());
        assert!(canvas.contains_rect(at), "{what} at {at:?} is not inside the canvas");
        let off = at.center() - rig.app.last_drawn.center();
        assert!(off.x.abs() < 2.0 && off.y.abs() <= shell::CHROME_BAR_H, "{what} is off the middle by {off:?}");
    };
    let the_places = |s: &Settings| {
        (s.drumpad_window, s.drumpad_window_x, s.midi_editor_window, s.midi_editor_window_x, s.melody_window_x)
    };

    // The pads, last left in a window.
    let mut rig = rig();
    held(&mut rig);
    rig.app.settings.drumpad_window = true;
    rig.app.settings.drumpad_window_x = Some(111);
    let was = the_places(&rig.app.settings);
    rig.app.set_drumpad_lane(2);
    rig.app.open_drumpad();
    rig.frames(4);
    assert_eq!(titles(&rig), none);
    assert!(rig.app.drumpad_rect.is_some(), "the pads are not in the canvas");
    assert_eq!(rig.app.drumpad_view().window, None, "the chip offers a window");
    assert_eq!(the_places(&rig.app.settings), was);

    // The MIDI editor, the same.
    let (ctx, app, _) = editor_in_its_window();
    let mut rig = Rig::new(ctx, app, Vec2::new(1300.0, 860.0));
    held(&mut rig);
    rig.app.settings.midi_editor_window_x = Some(222);
    let was = the_places(&rig.app.settings);
    rig.frames(4);
    assert_eq!(titles(&rig), none);
    assert!(rig.app.midi_edit_rect.is_some(), "the editor is not in the canvas");
    assert!(!rig.app.midi_edit_window_allowed, "the chip offers a window");
    assert!(was.2 && the_places(&rig.app.settings) == was);

    // Melody, which has no chip.
    let (ctx, mut app) = app_melody::tests::song("covered-melody");
    app.open_bay_face(app_melody::tests::bay(0));
    let mut rig = Rig::new(ctx, app, Vec2::new(1300.0, 900.0));
    held(&mut rig);
    rig.app.settings.melody_window_x = Some(333);
    let was = the_places(&rig.app.settings);
    rig.frames(4);
    assert_eq!(titles(&rig), none);
    assert!(rig.app.melody_on_canvas(), "Melody is not in the canvas");
    assert_eq!(the_places(&rig.app.settings), was);

    // A plugin's face, one at a time, and what stands over an amp's board.
    let mut rig = a_song(egui::Context::default(), Vec2::new(1300.0, 860.0));
    held(&mut rig);
    rig.app.open_unit_face(bay("t500-c0-b2"));
    rig.frames(4);
    rig.app.open_unit_face(bay("t500-c0-b1"));
    rig.frames(4);
    assert_eq!(titles(&rig), none);
    assert_eq!(rig.app.open_face_bays(), [bay("t500-c0-b1")]);
    in_the_middle(&rig, dialogs::inline_dialog_rect(&rig.ctx), "the amp");
    let amp = bay("t500-c0-b1");
    rig.app.open_pedal_window(amp, amp.seat.node, 0, false, false);
    rig.frames(4);
    assert!(rig.app.stacked_dialog().is_some(), "fixture: nothing over the board");
    assert_eq!(titles(&rig), none);
    assert!(dialogs::inline_stacked_rect(&rig.ctx).is_some(), "what stands over the board is not in the canvas");

    // This mode's two.
    let mut rig = a_song(egui::Context::default(), Vec2::new(1300.0, 860.0));
    held(&mut rig);
    rig.app.start_assigning();
    rig.app.open_assignments();
    rig.frames(4);
    assert_eq!(titles(&rig), none);
    let small = shell::inline_rect(&rig.ctx, STATUS_ID).expect("the small window is not in the canvas");
    let corner = rig.app.last_drawn.max - small.max;
    assert!(corner.min_elem() >= 0.0 && corner.max_elem() < 30.0, "the small window is {corner:?} from the corner");
    in_the_middle(&rig, shell::inline_rect(&rig.ctx, LIST_ID), "the list");

    // A question.
    let mut rig = a_song(egui::Context::default(), Vec2::new(1300.0, 860.0));
    held(&mut rig);
    rig.app.dialog = Some(Dialog::About { supporter: false });
    rig.frames(4);
    assert_eq!(titles(&rig).len(), 1, "a question lost its window");
    assert!(dialogs::inline_dialog_rect(&rig.ctx).is_none(), "a question came into the canvas");
}

/// Every text of a window, in the order it was drawn, where it shows.
fn text_rects(shapes: &[ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Text(t) if !t.galley.text().trim().is_empty() => {
                let r = t.visual_bounding_rect().intersect(clip);
                if r.is_positive() {
                    out.push((t.galley.text().to_owned(), r));
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
    out
}

/// **Drawn in the canvas**, as with a screen reader and in full screen, the
/// small window is no wider than the smallest canvas and takes its own
/// presses: Done works, and what lies under it is not picked.
///
/// Bites: with nothing laid open for it (`shell::surface` and `show_status`
/// both do) a press on it was a press on the canvas.
#[test]
fn drawn_in_the_canvas_the_small_window_takes_its_own_presses() {
    let mut rig = a_song(egui::Context::default(), crate::settings::MIN_WINDOW);
    let ctx = rig.ctx.clone();
    rig.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
    rig.app.start_assigning();
    rig.frames(4);
    assert!(rig.wins.borrow().is_empty(), "a window of its own");
    let at = shell::inline_rect(&rig.ctx, STATUS_ID).expect("it is drawn");
    assert!(Rect::from_min_size(Pos2::ZERO, rig.main.size()).contains_rect(at), "{at:?}");
    rig.press(None, at.center() + Vec2::new(0.0, 20.0));
    assert_eq!(rig.picked(), None, "a press on the small window went through it");
    assert!(!rig.app.controls.ui.missed);
    rig.press(None, at.max - Vec2::new(34.0, 20.0));
    assert!(rig.app.assigning().is_none(), "Done is dead");
}

/// **On every theme, light and dark, the words can be read**, one of the two
/// lines round a control shows on the ground it stands on, dimmed or not, and
/// what is dimmed can still be read.
///
/// Bites, each undone alone: with the words in the accent twenty-eight themes
/// were under 4.5 to 1; without the dark line four pale grounds had no line;
/// with twice the veil the words on the dimmed ground went out on every one.
#[test]
fn the_words_read_on_every_theme() {
    use crate::recorder_panel::contrast_ratio;
    let mut rig = rig();
    let mut bad = Vec::new();
    for t in crate::theme::factory() {
        for dark in [false, true] {
            t.apply(&mut rig.app.settings);
            rig.app.settings.dark_mode = dark;
            let look = rig.app.sheet(true, Vec::new()).look;
            let ratio = contrast_ratio(look.tag.ink, look.tag.bar);
            if ratio < 4.5 {
                bad.push(format!("{} dark {dark}: the word {ratio:.1}", t.name));
            }
            let veil = lights::veil(&look);
            let face = rig.app.panel_face();
            for ground in [face, face.blend(veil)] {
                let line = lights::hair_lines().into_iter().map(|l| contrast_ratio(ground.blend(l), ground)).fold(0.0, f32::max);
                if line < 1.6 {
                    bad.push(format!("{} dark {dark}: the line {line:.1}", t.name));
                }
            }
            let ratio = contrast_ratio(look.tag.ink.blend(veil), look.tag.bar.blend(veil));
            if ratio < 3.0 {
                bad.push(format!("{} dark {dark}: dimmed {ratio:.1}", t.name));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
