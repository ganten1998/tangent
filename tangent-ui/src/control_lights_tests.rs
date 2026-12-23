//! What the lights cover, where the words go and which press is taken, with
//! no app. The app's own windows are in `app_assign_tests.rs`.

use super::*;

fn at_xywh(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
}

fn name(n: u32) -> ControlName {
    format!("t500-c0-b0:p:{n}").parse().expect("a control")
}

/// **Everything but the lit controls is dimmed, and once.** Holes that touch,
/// overlap, hang over the edge or fill a whole row, and none at all.
///
/// Bites: with `x` set to the hole's end instead of the farther of the two,
/// a control with another inside it was dimmed beside that one.
#[test]
fn the_shade_covers_all_but_the_controls_and_covers_it_once() {
    let whole = at_xywh(10.0, 10.0, 200.0, 100.0);
    let many = [
        at_xywh(20.0, 20.0, 60.0, 40.0),
        at_xywh(30.0, 30.0, 10.0, 10.0),
        at_xywh(60.0, 40.0, 60.0, 40.0),
        at_xywh(120.0, 40.0, 20.0, 40.0),
        at_xywh(190.0, 0.0, 60.0, 30.0),
        at_xywh(0.0, 90.0, 300.0, 5.0),
        at_xywh(400.0, 400.0, 5.0, 5.0),
    ];
    for holes in [&many[..], &many[..1], &[]] {
        let Shape::Mesh(mesh) = shade(whole, holes, Color32::from_black_alpha(100)) else {
            panic!("not one mesh");
        };
        let quads: Vec<Rect> = mesh
            .vertices
            .chunks_exact(4)
            .map(|v| v.iter().fold(Rect::NOTHING, |r, v| r.union(Rect::from_min_max(v.pos, v.pos))))
            .collect();
        for iy in 0..60 {
            for ix in 0..120 {
                let p = Pos2::new(ix as f32 * 2.0 + 0.7, iy as f32 * 2.0 + 0.7);
                let covers = quads.iter().filter(|q| q.contains(p)).count();
                let want = usize::from(whole.contains(p) && !holes.iter().any(|h| h.contains(p)));
                assert_eq!(covers, want, "{p:?} with {} holes", holes.len());
            }
        }
    }
}

/// **A word lies in the window, on no other word, and beside a small control
/// rather than on its neighbour.** A row of knobs as close as the arrangement's
/// headers have them, at the edge of the window.
///
/// Bites, each undone alone: with `free` always true two words lay on each
/// other; without the turn of the places the row's word lay under it.
#[test]
fn the_words_lie_apart_and_inside() {
    let ctx = crate::face::fit::a_ctx(fonts::FontChoice::Courier);
    let whole = at_xywh(0.0, 0.0, 300.0, 200.0);
    let mut spots: Vec<Spot> = (0..4u8).map(|i| (at_xywh(4.0 + f32::from(i) * 18.0, 60.0, 16.0, 16.0), name(u32::from(i)))).collect();
    spots.push((at_xywh(100.0, 100.0, 80.0, 90.0), name(9)));
    spots.push((at_xywh(200.0, 100.0, 90.0, 40.0), name(10)));
    spots.push((at_xywh(4.0, 10.0, 120.0, 14.0), name(11)));
    spots.push((at_xywh(200.0, 40.0, 60.0, 40.0), name(12)));
    let words: Vec<(ControlName, String)> = spots.iter().map(|(_, c)| (*c, "CC 120".to_owned())).collect();
    let mut placed = Vec::new();
    let _ = ctx.run(egui::RawInput { screen_rect: Some(whole), ..Default::default() }, |ctx| {
        placed = tags(&ctx.debug_painter(), whole, &spots, &words);
    });
    assert_eq!(placed.len(), spots.len());
    for (i, (r, _)) in placed.iter().enumerate() {
        assert!(whole.contains_rect(*r), "{r:?} is outside");
        for (o, _) in &placed[..i] {
            assert!(!o.shrink(0.5).intersects(r.shrink(0.5)), "{r:?} lies on {o:?}");
        }
    }
    // On its own control where that is large, and off the middle of a wide one.
    assert!(spots[4].0.contains_rect(placed[4].0));
    assert!(spots[5].0.contains_rect(placed[5].0) && placed[5].0.left() > spots[5].0.center().x);
    // Past the end of a row, and not on a wide one that has no corner free.
    assert!(placed[6].0.left() > spots[6].0.right(), "{:?}", placed[6]);
    assert!(!spots[7].0.intersects(placed[7].0), "{:?}", placed[7]);
}

/// Bites: with less than half kept too, a sliver of a covered fader was lit.
#[test]
fn a_control_that_something_lies_over_is_lit_where_it_shows() {
    let r = at_xywh(0.0, 0.0, 10.0, 100.0);
    assert_eq!(uncovered(r, at_xywh(20.0, 0.0, 10.0, 10.0)), Some(r));
    assert_eq!(uncovered(r, at_xywh(-5.0, 70.0, 50.0, 90.0)), Some(at_xywh(0.0, 0.0, 10.0, 70.0)));
    assert_eq!(uncovered(r, at_xywh(-5.0, 20.0, 50.0, 90.0)), None);
    assert_eq!(uncovered(r, at_xywh(-5.0, -5.0, 50.0, 200.0)), None);
}

/// **A word goes where nothing is written**, and is shortened where only the
/// control itself has room. Knobs as a header has them: a value over each and
/// a name under it, and boxes that are not lit.
///
/// Bites, each undone alone: with no texts read, and without the short words,
/// "CC 23 +" was written whole over what stands there; with no boxes read a word
/// lay on the button.
#[test]
fn a_word_keeps_off_what_is_written() {
    let ctx = crate::face::fit::a_ctx(fonts::FontChoice::Courier);
    let whole = at_xywh(0.0, 0.0, 300.0, 200.0);
    let knob = |i: u8| at_xywh(40.0 + f32::from(i) * 18.0, 60.0, 16.0, 16.0);
    let mut spots: Vec<Spot> = (0..3u8).map(|i| (knob(i), name(u32::from(i)))).collect();
    // Alone, with a button that is not lit under it.
    let alone = at_xywh(200.0, 60.0, 16.0, 16.0);
    let button = at_xywh(180.0, 78.0, 60.0, 14.0);
    spots.push((alone, name(9)));
    let words = vec![
        (name(0), "CC 22".to_owned()),
        (name(1), "CC 23 +".to_owned()),
        (name(2), "Note 40".to_owned()),
        (name(9), "CC 24".to_owned()),
    ];
    let (mut placed, mut texts) = (Vec::new(), Vec::new());
    let _ = ctx.run(egui::RawInput { screen_rect: Some(whole), ..Default::default() }, |ctx| {
        let painter = ctx.debug_painter();
        texts.clear();
        for i in 0..3 {
            for (at, word) in [(knob(i).center_top() - Vec2::new(0.0, 6.0), "+0.0"), (knob(i).center_bottom() + Vec2::new(0.0, 6.0), "PAN")] {
                texts.push(painter.text(at, Align2::CENTER_CENTER, word, FontId::new(8.0, fonts::courier_bold()), INK_DARK));
            }
        }
        painter.rect_filled(button, 2.0, INK_DARK);
        placed = tags(&painter, whole, &spots, &words);
    });
    let said: Vec<&str> = placed.iter().map(|(_, w)| w.as_str()).collect();
    assert_eq!(said, ["CC 22", "23+", "Note 40", "CC 24"]);
    assert_eq!(["CC 7", "Note 40", "Bend", "Bend +"].map(short), ["7", "n40", "B", "B+"]);
    for (r, word) in &placed {
        assert!(!texts.iter().any(|t| t.shrink(1.0).intersects(*r)), "{word} at {r:?} lies on a text");
        assert!(!button.shrink(1.0).intersects(*r), "{word} at {r:?} lies on a button");
    }
}

/// **The key is no letter that is typed**: with a field in hand it is the
/// field's, and with a button that has the focus it is the app's.
///
/// Bites, each undone alone: with no field asked for, it was heard while one was
/// typed into; with any focus taken for one, a button kept it from the app.
#[test]
fn the_key_is_not_heard_while_a_field_is_typed_into() {
    let ctx = egui::Context::default();
    let chord = egui::Modifiers { command: true, shift: true, ..egui::Modifiers::NONE };
    let mut text = String::new();
    // Let go of in the frames between, or the second is taken for a repeat.
    let mut frame = |field: bool, pressed: bool| {
        let events = vec![egui::Event::Key { key: Key::A, physical_key: None, pressed, repeat: false, modifiers: chord }];
        let input = egui::RawInput {
            screen_rect: Some(at_xywh(0.0, 0.0, 200.0, 200.0)),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (a, b) = (ui.button("one"), ui.text_edit_singleline(&mut text));
                if field { b } else { a }.request_focus();
                hear_the_chord(ui.ctx());
            });
        });
        (ctx.wants_keyboard_input(), take_the_chord(&ctx), take_the_chord(&ctx))
    };
    frame(false, false);
    assert_eq!(frame(false, true), (true, true, false));
    frame(true, false);
    assert_eq!(frame(true, true), (true, false, false));
}

fn a_sheet() -> Sheet {
    Sheet {
        on: true,
        picked: None,
        focus: None,
        words: Vec::new(),
        waits: Vec::new(),
        keys: None,
        keys_bay: None,
        look: Look { tag: Chrome::of(Color32::WHITE), accent: Color32::BLUE },
    }
}

fn button(at: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
}

/// **A release goes the way its press went**, also when the mode ended between
/// the two, and a hand that was on a fader when the mode began still lets go of
/// it.
///
/// Bites: with releases judged by where they land, the fader held when the
/// mode began was never let go.
#[test]
fn a_release_goes_with_its_press() {
    let ctx = egui::Context::default();
    let whole = at_xywh(0.0, 0.0, 100.0, 100.0);
    let frame = |sheet: Option<Sheet>, events: Vec<egui::Event>| {
        let mut came = Vec::new();
        let _ = ctx.run(egui::RawInput { screen_rect: Some(whole), events, ..Default::default() }, |ctx| {
            came = ctx.input(|i| i.events.clone());
            say(ctx, sheet.clone());
            shut(ctx, whole, CANVAS, vec![(at_xywh(10.0, 10.0, 20.0, 20.0), name(1))]);
        });
        (came.len(), done(&ctx).into_iter().map(|(_, d)| d).collect::<Vec<_>>())
    };
    let p = Pos2::new(15.0, 15.0);
    assert_eq!(frame(None, vec![button(p, true)]), (1, vec![]));
    assert_eq!(frame(Some(a_sheet()), vec![]), (0, vec![]));
    assert_eq!(frame(Some(a_sheet()), vec![button(p, false)]), (1, vec![]), "a fader that was held stays held");
    assert_eq!(frame(Some(a_sheet()), vec![button(p, true)]), (0, vec![Did::Pick(name(1))]));
    assert_eq!(frame(None, vec![]), (0, vec![]));
    assert_eq!(frame(None, vec![button(p, false)]), (0, vec![]), "a release of a press nobody saw");
    assert_eq!(frame(None, vec![button(p, true), button(p, false)]), (2, vec![]));
}
