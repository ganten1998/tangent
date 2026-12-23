//! **Tangent Verb, from the picker to its window**, wherever a bay can be.
//! The panel by itself is `faces_verb`'s; what the host and the engine do
//! with the unit is `engine_bridge`'s (`verb_whole`).

use super::tests::headless_with;
use super::*;
use crate::desk_id::{Node, Rack, SeatBay};
use crate::faces_verb::{tests_support, VERB_PATH};

/// One frame of the whole app: every word it painted, and where.
fn frame(ctx: &egui::Context, app: &mut TangentApp, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
    fn walk(shape: &egui::epaint::Shape, clip: Rect, said: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let at = t.visual_bounding_rect().intersect(clip);
                if at.is_positive() {
                    said.push((t.galley.text().trim().to_owned(), at));
                }
            }
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, said)),
            _ => {}
        }
    }
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1300.0, 900.0)));
    let out = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| app.frame(ctx));
    let mut said = Vec::new();
    out.shapes.iter().for_each(|c| walk(&c.shape, c.clip_rect, &mut said));
    said
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

/// **The Verb is picked by typing its name, into any bay there is, and its
/// window opens on that bay**: a track's first rack and its second, a folder,
/// a pad, a return and the master. The panel is drawn in the window from
/// what the host pushes, and a key pressed on it is asked of that bay.
///
/// Undone (the Verb left out of `faces::SUITE_UNITS`), typing its name leaves
/// the picker nothing to load.
#[test]
fn the_verb_is_picked_into_any_bay_and_its_window_opens_there() {
    let mut settings = Settings { show_welcome: false, ..Settings::default() };
    settings.plugins.clear();
    // Windows drawn in the app's own canvas, where a test can see them, and
    // no settings file.
    let caps = Caps { child_windows: false, persist_global_settings: false, ..Caps::DESKTOP };
    let (ctx, mut app) = headless_with(caps, settings);
    app.install_fonts(&ctx);
    app.dialog = None;
    for row in 0..3 {
        app.add_bare_track(row);
    }
    app.set_is_folder(2, true);
    let bus = app.new_bus(recorder::BusRole::Return).expect("a return");
    let at = |app: &TangentApp, row: usize, rack: Rack, bay: u8| SeatBay::new(app.row_node(row), rack, bay);
    let bays = [
        at(&app, 0, Rack::Chain(0), 0),
        at(&app, 1, Rack::Chain(1), 1),
        at(&app, 2, Rack::Chain(0), 0),
        at(&app, 1, Rack::Pad(36), 0),
        at(&app, bus, Rack::Chain(0), 0),
        SeatBay::new(Node::Master, Rack::Chain(0), 0),
    ];
    for sb in bays {
        assert_eq!(app.plugin(sb), None);
        app.open_bay_face(sb);
        assert!(matches!(app.dialog, Some(Dialog::PluginPicker { .. })), "{sb:?}: an empty bay opens the picker");
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        frame(&ctx, &mut app, vec![egui::Event::Text("verb".to_owned())]);
        let said = frame(&ctx, &mut app, vec![]);
        assert!(said.iter().any(|(s, _)| s == "Tangent Verb"), "{sb:?}: the picker does not offer it: {said:?}");
        frame(&ctx, &mut app, vec![key(egui::Key::Enter)]);
        assert_eq!(app.plugin(sb), Some(VERB_PATH), "{sb:?}: the pick did not land");
        assert!(matches!(&app.dialog, Some(Dialog::InsertFace { bay, .. }) if *bay == sb), "{sb:?}: its window is not open");

        // The host's push, then a hand on the SPRING key.
        app.set_bay_face(sb, tests_support::a_verb(0).face);
        while app.take_recorder_request().is_some() {}
        let mut said = Vec::new();
        for _ in 0..4 {
            said = frame(&ctx, &mut app, vec![]);
        }
        let place = |word: &str| said.iter().find(|(s, _)| s == word).unwrap_or_else(|| panic!("{sb:?}: no {word}: {said:?}")).1;
        place("REVERSE");
        let pos = place("SPRING").center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
        frame(&ctx, &mut app, vec![button(true)]);
        frame(&ctx, &mut app, vec![button(false)]);
        frame(&ctx, &mut app, vec![]);
        let mut asked = Vec::new();
        while let Some(r) = app.take_recorder_request() {
            if let recorder::RecorderRequest::SetInsertParam { bay, id, value } = r {
                asked.push((bay, id, value));
            }
        }
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].0 == sb && asked[0].1 == 0 && (asked[0].2 - 4.0 / 6.0).abs() < 1.0e-6, "{asked:?}");
        app.dialog = None;
    }
}
