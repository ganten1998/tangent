//! The arrows of the FM instrument and the IR in their own windows, drawn by
//! [`show`] itself: what a press asks for, when there is nothing to press, and
//! the pictures. The strip's arrows have tests of their own.

use super::*;
use crate::face::fit;

/// A window as large as the screen it is on, which is how an OS window looks
/// to what is drawn in it, and a hand at it.
struct Window {
    ctx: egui::Context,
    dialog: Option<Dialog>,
    face: Color32,
    size: Vec2,
    clock: f64,
    shapes: Vec<egui::epaint::ClippedShape>,
}

/// On a desktop, whose windows a bare context hands the whole screen to: what
/// is drawn has the size the test says, as in a window of that size.
fn here() -> Placement {
    Placement { caps: crate::host::Caps::DESKTOP, ..Placement::default() }
}

fn a_ctx(set: &crate::settings::Settings) -> egui::Context {
    let ctx = fit::a_ctx(fonts::FontChoice::default());
    let p = crate::recorder_panel::palette(set);
    remember_lcd(&ctx, p.lcd, p.lcd_face);
    ctx
}

impl Window {
    fn new(set: &crate::settings::Settings, dialog: Dialog, size: Vec2) -> Self {
        let (ctx, face) = (a_ctx(set), crate::recorder_panel::panel_face(set));
        let mut w = Window { ctx, dialog: Some(dialog), face, size, clock: 0.0, shapes: Vec::new() };
        for _ in 0..3 {
            w.frame(Vec::new());
        }
        w
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Option<DialogAction> {
        self.clock += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.clock),
            events,
            ..Default::default()
        };
        let (dialog, face) = (&mut self.dialog, self.face);
        let mut asked = None;
        let out = self.ctx.run(input, |ctx| asked = show(ctx, dialog, face, here()).or(asked.take()));
        self.shapes = out.shapes;
        asked
    }

    /// The two arrows, by their triangles: the upper pair, because a preset
    /// strip at a window's foot has two of its own.
    fn arrows(&self) -> [Pos2; 2] {
        let mut at: Vec<Pos2> = self
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Path(p) if p.closed && p.points.len() == 3 => {
                    let r = Rect::from_points(&p.points);
                    ((r.height() - 9.0).abs() < 0.5 && r.width() < 7.0).then(|| r.center())
                }
                _ => None,
            })
            .collect();
        let top = at.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        at.retain(|p| p.y - top < 0.5);
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        let [back, on] = at[..] else { panic!("{} arrows on one line of the window", at.len()) };
        [back, on]
    }

    fn press(&mut self, pos: Pos2) -> Option<DialogAction> {
        let mut asked = self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
            asked = asked.or(self.frame(vec![egui::Event::PointerButton { pos, button, pressed, modifiers }]));
        }
        asked.or(self.frame(Vec::new()))
    }

    /// What each of the two asks for, by the way it said.
    fn steps(&mut self) -> [Option<i32>; 2] {
        self.arrows().map(|at| match self.press(at) {
            Some(DialogAction::StepPatch { slot: 2, by }) => Some(by),
            // The IR has a preset strip, and its arrows are that one's.
            Some(DialogAction::FaceStepPreset { by, .. }) => Some(by),
            Some(_) => panic!("an arrow asked for something else"),
            None => None,
        })
    }
}

fn settings_of(theme: &str) -> crate::settings::Settings {
    let mut set = crate::settings::Settings::default();
    crate::theme::factory().into_iter().find(|t| t.name == theme).expect("no such theme").apply(&mut set);
    set
}

/// A bank whose last eight places are blank, on its fourth patch.
fn a_picker() -> Dialog {
    let names = [
        "BRASS   1", "BRASS   2", "STRINGS 1", "STRINGS 2", "PIANO   1", "PIANO   2", "E.PIANO 1", "GUITAR  1", "SYN-LEAD", "BASS    1",
        "BASS    2", "E.ORGAN 1", "PIPES   1", "HARPSICH1", "CLAV    1", "VIBE    1", "MARIMBA", "KOTO", "FLUTE   1", "ORCH-CHIME",
        "TUB BELLS", "STEEL DRUM", "TIMPANI", "REFS WHISL",
    ];
    let mut voices: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    voices.resize(32, "INIT VOICE".to_owned());
    let mut staged = vec![None; 32];
    staged[0] = Some("BRASS   3".to_owned());
    let mut d = Dialog::patch_picker(2, "FACTORY A".to_owned(), false, true, voices, Some(3), staged);
    if let Dialog::PatchPicker { blank, .. } = &mut d {
        *blank = (24..32).collect();
    }
    d
}

fn an_editor(steps: bool) -> Dialog {
    let page = |title: &str| crate::ports::PatchGroup {
        title: title.to_owned(),
        params: (0..21)
            .map(|i| crate::ports::PatchParam {
                name: format!("Rate {}", i + 1),
                value: 60 + i,
                max: 99,
                choices: Vec::new(),
                unit: String::new(),
            })
            .collect(),
    };
    Dialog::PatchEditor {
        slot: 2,
        patch: crate::ports::PatchEdit {
            name: "STRINGS 2".to_owned(),
            algorithm: 4,
            routing: [0, 1, 0, 3, 0, 5],
            feedback_op: 6,
            groups: ["OP1", "OP2", "OP3", "OP4", "OP5", "OP6", "PATCH"].map(page).into(),
            bank_path: "staged bank, slot 1".to_owned(),
            stuck: false,
        },
        group: 0,
        name: "STRINGS 2".to_owned(),
        note: String::new(),
        staged: None,
        steps,
    }
}

fn an_ir(files: usize) -> Dialog {
    let mut live = fit::a_worst_case_face("@tangent-ir", 2, &[], false);
    live.ir_entries.truncate(files);
    live.ir_entries.insert(0, crate::faces::IrEntry { name: "Rooms".to_owned(), dir: true, seconds: 0.0 });
    live.face.extra = vec![("ir_path".to_owned(), "/m/IRs/cab-03.wav".to_owned())];
    let track = crate::desk_id::Node::Track(crate::desk_id::TrackId(3));
    let bay = crate::desk_id::SeatBay::new(track, crate::desk_id::Rack::Chain(0), 1);
    Dialog::InsertFace { bay, live: Box::new(live) }
}

/// **Each window's arrows ask for a step, the left one back and the right one
/// on**, at the window's usual size and at the smallest it can be dragged to;
/// and an arrow with nothing to go to asks nothing.
///
/// Undone (`can` answering true everywhere), the empty ones step.
#[test]
fn the_arrows_ask_for_a_step() {
    let set = crate::settings::Settings::default();
    let ir = face_window_size("@tangent-ir", None);
    type Made = fn() -> Dialog;
    let windows: [(&str, Made, [Vec2; 2]); 3] = [
        ("the picker", a_picker, [Vec2::new(PATCH_DIALOG_W, PATCH_DIALOG_H), Vec2::new(600.0, 380.0)]),
        ("the editor", || an_editor(true), [Vec2::new(EDITOR_W, EDITOR_H), Vec2::new(420.0, 400.0)]),
        ("the IR", || an_ir(12), [ir, fit::drag_minimum("@tangent-ir")]),
    ];
    for (which, made, sizes) in windows {
        for size in sizes {
            let mut w = Window::new(&set, made(), size);
            let [back, on] = w.arrows();
            assert!(on.x < size.x - 10.0 && back.x > 10.0, "{which} at {size}: the arrows leave the window");
            assert_eq!(w.steps(), [Some(-1), Some(1)], "{which} at {size}");
        }
    }
    let mut hidden = a_picker();
    if let Dialog::PatchPicker { filter, .. } = &mut hidden {
        // Only the blank ones are called that.
        *filter = "init".to_owned();
    }
    for (which, dialog) in [("a filter over blanks", hidden), ("no bank", an_editor(false)), ("a folder of folders", an_ir(0))] {
        assert_eq!(Window::new(&set, dialog, Vec2::new(760.0, 520.0)).steps(), [None, None], "{which}");
    }
}

/// **The picker's foot stays on its window**: Done is as far from the edge as
/// Load bank above it.
///
/// Undone (the panes sized without the gaps between them), the row of panes is
/// wider than the window and Done is cut off by its edge.
#[test]
fn the_pickers_foot_stays_on_its_window() {
    let set = crate::settings::Settings::default();
    for size in [Vec2::new(PATCH_DIALOG_W, PATCH_DIALOG_H), Vec2::new(600.0, 380.0)] {
        let w = Window::new(&set, a_picker(), size);
        let right = |word: &str| {
            let of = |cs: &egui::epaint::ClippedShape| match &cs.shape {
                egui::Shape::Text(t) if t.galley.text() == word => Some(t.pos.x + t.galley.rect.width()),
                _ => None,
            };
            w.shapes.iter().find_map(of).unwrap_or_else(|| panic!("no {word:?} at {size}"))
        };
        let (done, load) = (right("Done"), right("Load bank..."));
        assert!((done - load).abs() < 6.0 && done < size.x - 12.0, "Done ends at {done} and Load bank at {load}, of {size}");
    }
}

/// **The row a step lands on is scrolled to**, in the left pane and the right.
///
/// Undone (`show_lit` never true), the lit row stays where the list was not
/// looking.
#[test]
fn the_row_stepped_to_is_shown() {
    let set = crate::settings::Settings::default();
    let mut w = Window::new(&set, a_picker(), Vec2::new(600.0, 380.0));
    let seen = |w: &Window, word: &str| {
        w.shapes.iter().any(|cs| match &cs.shape {
            egui::Shape::Text(t) => {
                t.galley.text().contains(word) && cs.clip_rect.contains(t.pos + t.galley.rect.size() / 2.0)
            }
            _ => false,
        })
    };
    assert!(!seen(&w, "TIMPANI"), "fixture: the whole bank is on the window");
    if let Some(Dialog::PatchPicker { selected, reveal, .. }) = &mut w.dialog {
        (*selected, *reveal) = (Some(22), true);
    }
    for _ in 0..20 {
        w.frame(Vec::new());
    }
    assert!(seen(&w, "TIMPANI"), "the row stepped to is off the list");
}

/// **The pictures**: each window at its usual size and at its smallest, on two
/// themes whose windows are pale and two whose windows are dark. Drawn only where `TANGENT_SHOT_DIR` says to
/// put them.
#[test]
fn the_arrows_pictures() {
    let Ok(dir) = std::env::var("TANGENT_SHOT_DIR") else { return };
    let ir = face_window_size("@tangent-ir", None);
    for theme in ["Default", "Sandstone", "Urushi", "Stillwater"] {
        let set = settings_of(theme);
        let shots: [(&str, Dialog, Vec2); 7] = [
            ("fm-picker", a_picker(), Vec2::new(PATCH_DIALOG_W, PATCH_DIALOG_H)),
            ("fm-picker-small", a_picker(), Vec2::new(600.0, 380.0)),
            ("fm-editor", an_editor(true), Vec2::new(EDITOR_W, EDITOR_H)),
            ("fm-editor-small", an_editor(true), Vec2::new(420.0, 400.0)),
            ("fm-editor-none", an_editor(false), Vec2::new(420.0, 400.0)),
            ("ir", an_ir(12), ir),
            ("ir-small", an_ir(12), fit::drag_minimum("@tangent-ir")),
        ];
        for (name, dialog, size) in shots {
            // A context of its own: the picture is made of what the fonts'
            // atlas is sent on its first two frames.
            let (ctx, face) = (a_ctx(&set), crate::recorder_panel::panel_face(&set));
            // The window's panel lies over the picture's own, by the same id.
            ctx.options_mut(|o| o.warn_on_id_clash = false);
            let mut dialog = Some(dialog);
            let s = crate::recorder_panel::surface_of(face);
            let room = size + Vec2::new(0.0, crate::shell::CHROME_BAR_H);
            let (wide, high, px) = fit::shoot(&ctx, room, "", &s, &mut |ui| {
                let _ = show(ui.ctx(), &mut dialog, face, here());
            });
            fit::write_png(&Path::new(&dir).join(format!("{name}-{theme}.png")), &px, wide, high);
        }
    }
}
