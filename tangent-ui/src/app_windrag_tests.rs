//! **A window under the hand**: the plugin faces, Melody and the drumpad as
//! real child windows, carried and resized a step at a time.
//!
//! A bare context draws every child inside the main window. Here the child
//! windows are real ones as far as egui can tell: [`Desk`] stands where
//! `eframe` stands. It keeps a window for each viewport, patches its builder
//! the way `eframe` does, runs each child's pass with that window's own
//! input, and writes down every command a window was sent.

use super::tests::headless;
use super::*;
use egui::{ImmediateViewport, ViewportBuilder, ViewportCommand, ViewportId, ViewportInfo};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

const SCREEN: Vec2 = Vec2::new(2560.0, 1440.0);

/// One window as the backend holds it.
struct Win {
    title: String,
    builder: ViewportBuilder,
    rect: Rect,
    focused: bool,
    /// Pointer and key events waiting for its next pass.
    events: Vec<egui::Event>,
    sent: Vec<ViewportCommand>,
    recreated: usize,
    passes: usize,
    shapes: usize,
    vertices: usize,
    textures: usize,
    delay: Option<Duration>,
}

impl Win {
    fn at(rect: Rect) -> Self {
        Self {
            title: String::new(),
            builder: ViewportBuilder::default(),
            rect,
            focused: false,
            events: Vec::new(),
            sent: Vec::new(),
            recreated: 0,
            passes: 0,
            shapes: 0,
            vertices: 0,
            textures: 0,
            delay: None,
        }
    }

    fn obey(&mut self, cmd: ViewportCommand) {
        match &cmd {
            ViewportCommand::OuterPosition(p) => self.rect = Rect::from_min_size(*p, self.rect.size()),
            ViewportCommand::InnerSize(s) => self.rect = Rect::from_min_size(self.rect.min, *s),
            _ => {}
        }
        self.sent.push(cmd);
    }

    fn info(&self) -> ViewportInfo {
        ViewportInfo {
            parent: Some(ViewportId::ROOT),
            title: Some(self.title.clone()),
            native_pixels_per_point: Some(2.0),
            monitor_size: Some(SCREEN),
            inner_rect: Some(self.rect),
            outer_rect: Some(self.rect),
            fullscreen: Some(false),
            focused: Some(self.focused),
            ..Default::default()
        }
    }
}

type Wins = Rc<RefCell<BTreeMap<ViewportId, Win>>>;

struct Desk {
    ctx: egui::Context,
    app: TangentApp,
    main: Rect,
    wins: Wins,
    clock: Rc<RefCell<f64>>,
    root: Win,
}

impl Desk {
    fn new(ctx: egui::Context, app: TangentApp) -> Self {
        let main = Rect::from_min_size(Pos2::new(200.0, 60.0), Vec2::new(1500.0, 1000.0));
        let wins: Wins = Rc::default();
        let clock = Rc::new(RefCell::new(0.0));
        ctx.set_embed_viewports(false);
        let (held, time) = (Rc::clone(&wins), Rc::clone(&clock));
        egui::Context::set_immediate_viewport_renderer(move |ctx, v| Self::child(ctx, v, &held, *time.borrow(), main));
        Self { ctx, app, main, wins, clock, root: Win { focused: true, ..Win::at(main) } }
    }

    /// `eframe`'s `render_immediate_viewport`.
    fn child(ctx: &egui::Context, v: ImmediateViewport<'_>, wins: &Wins, time: f64, main: Rect) {
        let ImmediateViewport { ids, builder, mut viewport_ui_cb } = v;
        let input = {
            let mut wins = wins.borrow_mut();
            let w = wins.entry(ids.this).or_insert_with(|| Win::at(Rect::ZERO));
            if w.passes == 0 {
                w.title = builder.title.clone().unwrap_or_default();
                w.rect = Rect::from_min_size(
                    builder.position.unwrap_or(Pos2::ZERO),
                    builder.inner_size.unwrap_or(Vec2::splat(100.0)),
                );
                w.builder = builder;
            } else {
                let (cmds, recreate) = w.builder.patch(builder);
                w.recreated += usize::from(recreate);
                cmds.into_iter().for_each(|c| w.obey(c));
            }
            w.passes += 1;
            let mut input = egui::RawInput {
                viewport_id: ids.this,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.rect.size())),
                time: Some(time),
                focused: w.focused,
                events: std::mem::take(&mut w.events),
                ..Default::default()
            };
            input.viewports = wins.iter().map(|(id, w)| (*id, w.info())).collect();
            input.viewports.insert(ViewportId::ROOT, Self::main_info(main));
            input
        };
        let out = ctx.run(input, |ctx| viewport_ui_cb(ctx));
        Self::tally(ctx, wins.borrow_mut().get_mut(&ids.this).expect("it is up"), out.shapes, &out.textures_delta);
    }

    fn main_info(main: Rect) -> ViewportInfo {
        ViewportInfo {
            native_pixels_per_point: Some(2.0),
            monitor_size: Some(SCREEN),
            inner_rect: Some(main),
            outer_rect: Some(main),
            fullscreen: Some(false),
            focused: Some(false),
            ..Default::default()
        }
    }

    fn tally(ctx: &egui::Context, w: &mut Win, shapes: Vec<egui::epaint::ClippedShape>, tex: &egui::TexturesDelta) {
        w.shapes = shapes.len();
        w.textures += tex.set.len();
        w.vertices = ctx
            .tessellate(shapes, 2.0)
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum();
    }

    /// One pass of the main window, and of every child inside it.
    fn frame(&mut self) {
        *self.clock.borrow_mut() += 1.0 / 240.0;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.main.size())),
            time: Some(*self.clock.borrow()),
            focused: self.root.focused,
            events: std::mem::take(&mut self.root.events),
            ..Default::default()
        };
        input.viewports = self.wins.borrow().iter().map(|(id, w)| (*id, w.info())).collect();
        input.viewports.insert(ViewportId::ROOT, Self::main_info(self.main));
        let app = &mut self.app;
        let out = self.ctx.run(input, |ctx| app.frame(ctx));
        self.root.passes += 1;
        self.root.delay = out.viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay);
        Self::tally(&self.ctx, &mut self.root, out.shapes, &out.textures_delta);
        let mut wins = self.wins.borrow_mut();
        wins.retain(|id, _| out.viewport_output.contains_key(id));
        for (id, v) in out.viewport_output {
            let w = if id == ViewportId::ROOT { Some(&mut self.root) } else { wins.get_mut(&id) };
            if let Some(w) = w {
                v.commands.into_iter().for_each(|c| w.obey(c));
                if id != ViewportId::ROOT {
                    w.delay = Some(v.repaint_delay);
                }
            }
        }
    }
}

fn knobs(path: &str, n: usize) -> crate::ports::BuiltinFace {
    crate::ports::BuiltinFace {
        path: path.to_owned(),
        params: (0..n)
            .map(|i| crate::ports::BuiltinFaceParam {
                id: i as u32,
                symbol: format!("p{i}"),
                name: format!("Knob {i}"),
                units: "%".to_owned(),
                default: 0.25,
                reading: "50%".to_owned(),
                choices: Vec::new(),
                steps: 0,
                value: 0.5,
            })
            .collect(),
        curve_db: if path == "@tangent-eq" { vec![0.0; crate::face::CURVE_POINTS] } else { Vec::new() },
        ..Default::default()
    }
}

fn a_face(path: &str) -> Desk {
    let (ctx, mut app) = headless(Caps::DESKTOP);
    app.settings.show_welcome = false;
    app.dialog = None;
    app.set_insert(0, 0, Some(path));
    let face = if path == crate::faces_amp::AMP_PATH { crate::faces_amp::tests_support::an_amp(14).face } else { knobs(path, 12) };
    app.set_builtin_face_at(0, 0, face);
    app.mixer_open = true;
    let mut d = Desk::new(ctx, app);
    d.frame();
    d.app.dialog = None;
    let bay = d.app.legacy_bay(0, 0).expect("a bay");
    d.app.open_unit_face(bay);
    for _ in 0..6 {
        d.frame();
    }
    d
}

fn melody() -> Desk {
    let (ctx, mut app) = app_melody::tests::song("windrag");
    app.open_bay_face(app_melody::tests::bay(0));
    let mut d = Desk::new(ctx, app);
    for _ in 0..30 {
        d.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    d
}

/// Every kind of window the tests carry: Melody's, and faces from the
/// lightest to the heaviest.
const FACES: [&str; 5] = ["@tangent-amp", "@tangent-comp", "@tangent-eq", "@tangent-tape", "@tangent-analog"];

impl Desk {
    /// The one child window, with the keyboard and nothing sent to it yet.
    fn only(&mut self) -> std::cell::RefMut<'_, Win> {
        let wins = self.wins.borrow_mut();
        assert_eq!(wins.len(), 1, "one window is open");
        std::cell::RefMut::map(wins, |w| w.values_mut().next().expect("counted"))
    }

    fn button(&mut self, at: Pos2, pressed: bool) {
        self.only().events.extend([
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
        ]);
        self.frame();
    }

    fn settle(mut self) -> Self {
        {
            let mut w = self.only();
            w.focused = true;
            w.sent.clear();
            w.passes = 0;
        }
        self.root.sent.clear();
        self.root.passes = 0;
        self
    }
}

/// What a window is sent while its bar is pressed, it is carried for sixty
/// steps with a pass at every one, and it is let go; and its passes.
fn carried(mut d: Desk) -> (Vec<ViewportCommand>, usize) {
    let grab = {
        let size = d.only().rect.size();
        let bar = crate::shell::chrome_layout(Rect::from_min_size(Pos2::ZERO, size), true).drag;
        Pos2::new(size.x * 0.6, bar.center().y)
    };
    let from = d.only().rect;
    d.button(grab, true);
    for i in 0..60 {
        let mut w = d.only();
        w.rect = w.rect.translate(Vec2::new(3.0, (i % 3) as f32));
        drop(w);
        d.frame();
    }
    d.button(grab, false);
    let w = d.only();
    assert_eq!(w.rect, from.translate(Vec2::new(180.0, 60.0)), "{}: left where the hand left it", w.title);
    assert_eq!(w.recreated, 0, "{}: the same window all the way", w.title);
    let told = (w.sent.clone(), w.passes);
    drop(w);
    assert!(d.root.sent.is_empty(), "the main window was sent {:?}", d.root.sent);
    told
}

/// **A face under the hand is sent what Melody's window is sent: one
/// `StartDrag`.** No place, no size, no level, no title, at any of sixty
/// steps, and one pass of its own for each of the main window's.
///
/// The owner: "the windows for MOST plugins, including the amp remodel are
/// laggy when dragged, the new melody plugin is interestingly an exception".
/// The window server carries a window it has been handed. A place sent back
/// is a second hand on it. Revert check, performed: with
/// `dialogs::held_geometry` handing back the window's own place each frame,
/// a face was sent an `OuterPosition` at every step here.
#[test]
fn a_face_is_carried_with_the_one_command_melodys_window_is() {
    let first = carried(melody().settle());
    assert_eq!(first, (vec![ViewportCommand::StartDrag], 62), "Melody's window");
    for path in FACES {
        assert_eq!(carried(a_face(path).settle()), first, "{path}");
    }
}

/// **The corner grip is one size a step, on a face as on Melody's window**,
/// and nothing besides. Revert check, performed: with the bar's grip asking
/// twice a step, a face was sent 40 sizes to Melody's 20.
#[test]
fn a_grip_sizes_a_face_as_it_sizes_melodys_window() {
    let sized = |d: Desk| {
        let mut d = d.settle();
        let mut at = d.only().rect.size().to_pos2() - Vec2::splat(5.0);
        d.button(at, true);
        for _ in 0..20 {
            at += Vec2::splat(4.0);
            d.only().events.push(egui::Event::PointerMoved(at));
            d.frame();
        }
        d.button(at, false);
        let w = d.only();
        assert!(w.sent.iter().all(|c| matches!(c, ViewportCommand::InnerSize(_))), "{} was sent {:?}", w.title, w.sent);
        (w.sent.len(), w.rect.size())
    };
    let wide = melody().settle().only().rect.size();
    let (steps, size) = sized(melody());
    assert!((19..=20).contains(&steps) && size.x > wide.x + 60.0, "Melody's window: {steps} sizes, {size:?}");
    for path in FACES {
        assert_eq!(sized(a_face(path)).0, steps, "{path}");
    }
}

impl Desk {
    /// How many passes one second of a drag comes to, when the only passes
    /// are the ones the desk itself asks for. `tangent::macwin` holds the
    /// window's moves back until it stands still, so on macOS there are no
    /// others.
    fn passes_a_second(mut self, carried: bool) -> usize {
        self.app.set_host_gesture(crate::host::Gesture {
            mouse_down: carried,
            mouse_known: true,
            resize_known: true,
            carried,
            ..Default::default()
        });
        // What opening the window left behind is over long before anybody
        // drags anything: the deadlines that run on the wall clock, and a
        // thread of Melody's that wakes the desk when it has its answer.
        for _ in 0..40 {
            self.app.decor_nudge_until = None;
            self.app.settings_save_at.set(None);
            self.app.geometry_save_at = None;
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        let (mut at, mut passes) = (0.0, 0);
        loop {
            at += self.root.delay.map_or(f64::MAX, |d| d.as_secs_f64().max(1.0 / 240.0));
            if at >= 1.0 {
                return passes;
            }
            {
                let mut w = self.only();
                w.rect = w.rect.translate(Vec2::new(3.0, 1.0));
            }
            self.frame();
            passes += 1;
        }
    }
}

/// **A face in the hand asks for no more frames than Melody's window: none.**
///
/// A pass paints the main window and every window open. With nothing playing,
/// a face used to ask for sixty of them a second through its whole drag, for
/// the sake of its meters. Out of the hand it still does. Revert check,
/// performed: with `refreshed_face` asking whatever the hand is doing, the
/// Amp's window made 61 passes here to Melody's none.
#[test]
fn a_face_in_the_hand_asks_for_no_frames_as_melodys_window_asks_for_none() {
    assert_eq!(melody().settle().passes_a_second(true), 0, "Melody's window");
    for path in FACES {
        assert_eq!(a_face(path).settle().passes_a_second(true), 0, "{path}, in the hand");
        let resting = a_face(path).settle().passes_a_second(false);
        assert!((25..=70).contains(&resting), "{path}: the meters breathe again once it is let go, {resting} a second");
    }
}
