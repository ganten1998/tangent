//! **The preset menu**: the pair of arrows that step through what is saved,
//! the closed menu between them, and the list it opens.
//!
//! It is handed rows and says what a hand asked of them. It does not know the
//! app, the unit whose presets these are, or what a file holds: the strip that
//! wears it (`faces::preset_bar_on`) turns the answer into its own action.
//!
//! The arrows are a part of their own ([`arrows`]), because panels that have
//! no such menu step through things as well: the FM instrument its bank, the
//! drum pad its kits.

use crate::recorder_panel::Surface;
use egui::{Color32, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

/// How wide one arrow is. Narrower than a word's button and as tall as the
/// row, which is a target a hand finds at the edge of the menu it steps.
pub(crate) const ARROW_W: f32 = 20.0;

/// What a pair of arrows steps, as far as it has to say so.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Steps<'a> {
    /// What one of them is called: "preset", "patch", "kit", "impulse".
    pub what: &'a str,
    /// One more line under the words on hover, or nothing.
    pub note: &'a str,
    /// The one it stands on, or nothing: what a screen reader is told when a
    /// step has landed.
    pub on: &'a str,
    /// Whether there is anything to step.
    pub can: bool,
}

/// **The pair of arrows by itself**: two buttons that touch, in one outline,
/// `height` tall and twice [`ARROW_W`] wide. Answers -1 or 1 on the frame one
/// of them is pressed, and nothing while there is nothing to step.
///
/// The colours are the surface's, so a panel need not have dressed its `Ui`
/// first.
#[allow(dead_code)] // worn by the panels that have no preset strip
pub(crate) fn arrows(ui: &mut egui::Ui, s: &Surface, height: f32, steps: &Steps<'_>) -> Option<i32> {
    arrows_round(ui, s, height, 0.0, steps, |_, _| {})
}

/// [`arrows`] with something between them, `between` points wide: `middle` is
/// handed the rect and draws what it likes there. All three stand in one
/// outline with a line between each, so they read as one control.
pub(crate) fn arrows_round(
    ui: &mut egui::Ui,
    s: &Surface,
    height: f32,
    between: f32,
    steps: &Steps<'_>,
    middle: impl FnOnce(&mut egui::Ui, Rect),
) -> Option<i32> {
    let (_, whole) = ui.allocate_space(Vec2::new(ARROW_W * 2.0 + between, height));
    let back = Rect::from_min_max(whole.min, egui::pos2(whole.left() + ARROW_W, whole.bottom()));
    let on = Rect::from_min_max(egui::pos2(whole.right() - ARROW_W, whole.top()), whole.max);
    let was = arrow_at(ui, s, back, -1, steps);
    if between > 0.0 {
        middle(ui, Rect::from_min_max(back.right_top(), on.left_bottom()));
    }
    let is = arrow_at(ui, s, on, 1, steps);
    // The outline last, over all three grounds, so it is one line all round
    // whatever the pointer has lit.
    let line = Stroke::new(1.0_f32, s.edge);
    let painter = ui.painter();
    painter.rect_stroke(whole, 0.0, line, StrokeKind::Inside);
    painter.vline(back.right(), whole.y_range(), line);
    if between > 0.0 {
        painter.vline(on.left(), whole.y_range(), line);
    }
    if was {
        Some(-1)
    } else {
        is.then_some(1)
    }
}

/// **One arrow in a rect of the caller's**, `by` -1 for the one before and 1
/// for the one after: its ground, its triangle, its words, and whether it was
/// pressed. It paints no outline, which belongs to the pair.
pub(crate) fn arrow_at(ui: &mut egui::Ui, s: &Surface, rect: Rect, by: i32, steps: &Steps<'_>) -> bool {
    let id = ui.id().with(("step", steps.what, by));
    // A child, so that an arrow with nothing to step goes as faint as egui's
    // own buttons do and leaves what is beside it alone.
    let mut own = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if !steps.can {
        own.disable();
    }
    let hit = own.interact(rect, id, Sense::click());
    let down = hit.is_pointer_button_down_on();
    let ground = if down {
        s.well
    } else if hit.hovered() || hit.has_focus() {
        s.hover
    } else {
        s.raised
    };
    own.painter().rect_filled(rect, 0.0, ground);
    // A pressed arrow gives by half a point the way it points: enough to be
    // felt under the hand, not enough to be seen as a jump.
    let give = if down { by as f32 * 0.5 } else { 0.0 };
    paint_arrow(own.painter(), rect.translate(Vec2::new(give, 0.0)), by, s.ink);
    let says = format!("{} {}", if by < 0 { "previous" } else { "next" }, steps.what);
    // The one it stands on is the arrow's VALUE. A reader says a focused
    // control's value again when it changes, so a step is heard as the name
    // it landed on, without leaving the arrow.
    hit.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, steps.can, &says);
        info.current_text_value = (!steps.on.is_empty()).then(|| steps.on.to_owned());
        info
    });
    let pressed = hit.clicked();
    let words = |ui: &mut egui::Ui| {
        ui.label(&says);
        if !steps.note.is_empty() {
            ui.label(steps.note);
        }
    };
    hit.on_hover_ui(words).on_disabled_hover_ui(words);
    pressed
}

/// The arrow's triangle alone, in the middle of `rect`: for a panel that
/// paints its own grounds and asks where it was hit itself. A shape and not a
/// glyph, so it is the same in all three fonts.
pub(crate) fn paint_arrow(painter: &egui::Painter, rect: Rect, by: i32, ink: Color32) {
    let (c, side) = (rect.center(), if by < 0 { -1.0 } else { 1.0 });
    let at = |x: f32, y: f32| egui::pos2(c.x + x * side, c.y + y);
    painter.add(Shape::convex_polygon(
        vec![at(3.0, 0.0), at(-2.5, 4.5), at(-2.5, -4.5)],
        ink,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::fit;

    /// One frame of `body` in a window of `size`, and what it painted.
    fn frame(
        ctx: &egui::Context,
        size: Vec2,
        time: f64,
        events: Vec<egui::Event>,
        body: &mut dyn FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| body(ui));
            },
        )
    }

    fn button(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    const PRESETS: Steps<'static> = Steps { what: "preset", note: "", on: "", can: true };

    /// **The pair says which of the two was pressed, once a press**, and
    /// nothing at all while there is nothing to step.
    ///
    /// Undone (`own.disable()` taken out), an empty list is stepped.
    #[test]
    fn the_arrows_say_which_was_pressed() {
        let s = crate::recorder_panel::surface_of(Color32::from_rgb(0xE3, 0xD9, 0xBD));
        for can in [true, false] {
            let ctx = fit::a_ctx(crate::fonts::FontChoice::default());
            let mut t = 0.0;
            let mut press = |x: f32| {
                let mut asked = Vec::new();
                for events in [button(egui::pos2(x, 11.0), true), button(egui::pos2(x, 11.0), false), Vec::new()] {
                    t += 0.1;
                    let steps = Steps { can, ..PRESETS };
                    frame(&ctx, Vec2::new(200.0, 60.0), t, events, &mut |ui| {
                        asked.extend(arrows(ui, &s, 22.0, &steps));
                    });
                }
                asked
            };
            press(150.0);
            let want = |by: i32| if can { vec![by] } else { Vec::new() };
            assert_eq!(press(ARROW_W * 0.5), want(-1), "the left one, can {can}");
            assert_eq!(press(ARROW_W * 1.5), want(1), "the right one, can {can}");
            assert_eq!(press(ARROW_W * 2.5), Vec::<i32>::new(), "beside them, can {can}");
        }
    }
}
