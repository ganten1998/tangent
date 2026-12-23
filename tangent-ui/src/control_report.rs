//! **What a plugin window drew, control by control**, for whoever lights the
//! controls or picks one off the screen (`docs/design/midi-assign.md`).
//!
//! The three canvases can be asked where their controls are: each has a
//! layout and a list of targets. A plugin's window cannot. It is laid out as
//! it is drawn, so where a knob is is known while it is being drawn and at no
//! other time. So the widgets say it as they go, [`report`], and the last
//! frame's word is what [`drawn`] answers.
//!
//! **Only when asked.** Nothing is kept until [`ask`] says somebody wants it,
//! so a session that never assigns a control pays one look at a flag for each
//! knob it draws. The first answer is there a frame after the question.
//!
//! **By window**, because several can be open and all of them share one
//! `egui::Context`: two amps side by side draw the same parameter ids, and
//! one list would hold the second one's knobs under the first one's name.
//!
//! It speaks a widget's language: a parameter's number, a switch, a knob of a
//! sound. Which control of the desk that is is the app's to say
//! (`control_tables.rs`), since a widget does not know the bay it is in.

use egui::{Id, Rect};

use crate::desk_id::SeatBay;

/// What a widget is, as far as the widget knows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Drawn {
    /// A parameter of the unit, by the unit's own id.
    Param(u32),
    /// The switch that takes the unit out of circuit.
    Bypass,
    /// The footswitch of a pedal on the amp's board, counted from the left.
    PedalBypass(usize),
    /// A knob of one of the Keys instrument's sounds.
    Knob { sound: usize, knob: usize },
    /// An arrow of the preset menu: -1 for the preset before, 1 for the next.
    Step(i32),
}

/// Which window drew it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Window {
    /// The face of the unit in this bay.
    Face(SeatBay),
    /// The Keys instrument's. There is only ever one.
    Keys,
}

#[derive(Clone, Default)]
struct Kept {
    asked: bool,
    /// The window being drawn right now.
    open: Option<Window>,
    /// The one that was drawn last, until somebody asks.
    last: Option<Window>,
    windows: Vec<(Window, Vec<(Rect, Drawn)>)>,
}

fn key() -> Id {
    Id::new("control_report")
}

/// **Start keeping what is drawn, or stop.** Stopping forgets it all, so
/// nothing answers with a place from the last time somebody asked.
pub(crate) fn ask(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| {
        let kept = d.get_temp_mut_or_default::<Kept>(key());
        if kept.asked != on {
            *kept = Kept { asked: on, ..Kept::default() };
        }
    });
}

/// **Draw a window's body**, with everything it reports kept under `window`.
/// What it reported the frame before goes first, so a control that is not
/// drawn any more is not answered for.
pub(crate) fn within<R>(ctx: &egui::Context, window: Window, body: impl FnOnce() -> R) -> R {
    let turn = |to: Option<Window>| {
        ctx.data_mut(|d| {
            let kept = d.get_temp_mut_or_default::<Kept>(key());
            if !kept.asked {
                return;
            }
            kept.open = to;
            kept.last = to.is_none().then_some(window);
            if to.is_some() {
                kept.windows.retain(|(w, _)| *w != window);
                kept.windows.push((window, Vec::new()));
            }
        });
    };
    turn(Some(window));
    let out = body();
    turn(None);
    out
}

/// **`what` was drawn at `at`.** Only the part of it that shows is kept, in
/// the points of its own window, and nothing when it is scrolled away.
pub(crate) fn report(ui: &egui::Ui, what: Drawn, at: Rect) {
    let at = at.intersect(ui.clip_rect());
    if !at.is_positive() {
        return;
    }
    ui.data_mut(|d| {
        let kept = d.get_temp_mut_or_default::<Kept>(key());
        let (true, Some(open)) = (kept.asked, kept.open) else {
            return;
        };
        if let Some((_, list)) = kept.windows.iter_mut().find(|(w, _)| *w == open) {
            list.push((at, what));
        }
    });
}

/// **Which window has just been drawn**, once: for whoever draws the frame
/// round a body and is not told what the body was. `None` for one that has no
/// controls to report.
pub(crate) fn drawn_last(ctx: &egui::Context) -> Option<Window> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Kept>(key()).last.take())
}

/// What `window` reported when it was last drawn, in the order it drew it.
/// Whether the window is still open is the caller's to know.
pub(crate) fn drawn(ctx: &egui::Context, window: Window) -> Vec<(Rect, Drawn)> {
    ctx.data_mut(|d| {
        let kept = d.get_temp_mut_or_default::<Kept>(key());
        kept.windows.iter().find(|(w, _)| *w == window).map_or_else(Vec::new, |(_, list)| list.clone())
    })
}

#[cfg(test)]
#[path = "control_report_tests.rs"]
mod tests;
