//! A panel in a window of its own.
//!
//! **The one road from a panel to an OS window that is not a dialog.**
//! `shell::surface` decides between a window and a layer for everything in
//! this crate; this module stands between it and any panel that is given a
//! window of its own, so that every such window gets the same answers to the
//! questions that went wrong in 4.82, when four bands could be popped out
//! from menu rows and were taken out again (`menu.rs`,
//! `nothing_can_be_detached_any_more`): a band on screen and in a window at
//! once, a window that outlived what it showed, children stacked behind a
//! fullscreen main window.
//!
//! What it owns, so no client can get it differently:
//!
//! * **Whether a window is allowed right now** ([`allowed`]): not in
//!   fullscreen, not in screen-reader mode, not under a host without child
//!   windows, and not where a window that is covered can stop the app
//!   (`Caps::panel_windows`: Wayland). A client asks this and nothing else,
//!   and draws its panel in the canvas when the answer is no. There is no
//!   layer fallback here: the panel's own canvas home is the fallback.
//! * **Its own id**, made from the client's name so it cannot be a dialog's,
//!   the stacked window's or the export window's (two immediate viewports
//!   under one id in one frame are one window).
//! * **Its level**: an ordinary application window, not floating, not bound
//!   to the main window, tiled by a tiling manager like any app window. A
//!   question still comes forward over it, because a question stands at
//!   `SurfaceTier::Asking`.
//! * **Where it opens, decided once** ([`birth_place`], [`hold`]) and handed
//!   to the builder unchanged for as long as the window lives.
//! * **Where it was**, read off the window itself and offered back for the
//!   client to remember ([`place_to_remember`]).
//! * **Its size**, the same way, for a client that asks for a window the
//!   hand may resize ([`Resizable`]): born once ([`birth_size`]), never
//!   echoed, no smaller than the client can draw in, and offered back only
//!   when the hand and not a window manager set it ([`size_to_remember`]).
//!   A client that does not ask has a window the size of its panel.
//! * **Escape is the body's**: the surface does not close on it.
//! * **The keys that belong to no surface**, carried back ([`carried_keys`]).
//! * **A question holds it**: the body goes on drawing, no key is carried,
//!   and a press is reported so the client can raise the question.
//! * **It asks for no frames**: the one reveal pass a newborn window needs is
//!   `shell::surface`'s, and nothing here asks for another.
//!
//! Nothing here names a client. The drumpad was the first and the MIDI editor
//! the second, and Melody's editor is meant to follow by the same road. The
//! plugin faces ask [`allowed`] and keep the dialogs' own road, because a
//! face floats and wears a bar and a window from here does neither
//! (`docs/design/detached-windows.md`).

use crate::host::Caps;
use crate::shell::{SurfaceSpec, SurfaceTier};
use egui::{Color32, Pos2, Rect, Vec2};

/// **Whether the main window fills the screen.**
///
/// The one place this is asked for a surface: the dialogs' placement clears
/// child windows on it (`TangentApp::paint`), and [`allowed`] refuses a
/// window on it, so the two cannot disagree about what fullscreen is. Asked
/// of the MAIN window's pass: inside a child window's own pass the context
/// answers for the child.
pub fn main_fills_the_screen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// [`allowed`] with every fact handed in, for the tests and for anyone who
/// already holds them.
pub fn allowed_when(caps: Caps, reader_mode: bool, fullscreen: bool) -> bool {
    // A fullscreen surface out-ranks any window the OS could give us: i3 and
    // Windows 11 both put a child behind the fullscreen draw. A screen reader
    // reads the root viewport only. A host without child windows has none to
    // give, whatever turned them off. And where a covered window holds up the
    // thread that paints them all, one press on the main window would freeze
    // the app.
    caps.child_windows && caps.panel_windows && !reader_mode && !fullscreen
}

/// **Whether a panel may have a window of its own right now.**
///
/// The one function a client asks. Called from the main window's pass, every
/// frame, because fullscreen can begin and end under it with no event of
/// ours: the answer going false is what brings a panel back into the canvas
/// on that frame, and going true again is what sends it back out.
pub fn allowed(ctx: &egui::Context, caps: Caps, reader_mode: bool) -> bool {
    allowed_when(caps, reader_mode, main_fills_the_screen(ctx))
}

/// What a client tells the helper about its window, every frame.
pub struct Spec<'a> {
    /// The client's own name for the window. The surface id is made from it
    /// (see [`surface_id`]), so a later client can have one window per
    /// instance by passing one name per instance.
    pub id: &'a str,
    /// What the OS calls the window. Kept constant: it is part of what a
    /// window manager remembers it by.
    pub title: &'a str,
    /// The body's size, which is the window's: there is no bar of ours on
    /// top. Held from the window's birth, so a size that changes while it
    /// lives (another monitor, say) does not resize it under the hand.
    pub size: Vec2,
    /// What a window the hand may resize needs. `None` is a window that is
    /// exactly `size` for as long as it lives.
    pub resizable: Option<Resizable>,
    /// Bring the window to the front on this pass, focus and all: the client
    /// was asked for from another window while this one stood behind it. For
    /// the one pass it is asked on, never held.
    pub raise: bool,
    /// Where the window stood last, per machine: its outer top-left, in
    /// monitor points. `None` opens it beside the main window as a dialog
    /// would be.
    pub remembered: Option<Pos2>,
    /// The main window's rect in monitor points, and the size of the display
    /// it is on: the two facts `dialogs::Placement` is handed for the same
    /// question.
    pub parent: Option<Rect>,
    pub monitor: Option<Vec2>,
    /// A field of the client's own is being typed into. The app's painted
    /// fields are not egui widgets, so egui cannot say so; while one is open
    /// no key is carried back, because a space in a name is a space.
    pub typing: bool,
    /// A question is up (a modal dialog). The body still draws; no key is
    /// carried and no Escape reported; a press is reported as
    /// [`Report::raise`].
    pub held: bool,
}

/// **A window the hand may resize**, beside its [`Spec::size`], which is then
/// the size it opens at when nothing is remembered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resizable {
    /// The smallest body the client can draw. The window manager is told it,
    /// the grip stops at it, and a remembered size is brought up to it.
    pub min: Vec2,
    /// The size it was last left at, per machine, in points.
    pub remembered: Option<Vec2>,
    /// The ink of the grip in its corner: the client's own theme, which
    /// nothing here is told.
    pub ink: Color32,
}

/// The keys pressed in the window that belong to no surface, which a
/// focused child window would otherwise keep from the desk: the main window
/// hears nothing while it is not focused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    /// Space: the transport. Asked with the transport ungated, as the chrome
    /// bar asks it; the app answers whether it is allowed.
    pub transport: bool,
    /// T: the next theme.
    pub cycle_theme: bool,
    pub undo: bool,
    pub redo: bool,
    pub save: bool,
}

impl Keys {
    pub fn any(self) -> bool {
        self.transport || self.cycle_theme || self.undo || self.redo || self.save
    }
}

/// What happened to the window this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// The OS asked the window to close (a close shortcut, a window
    /// manager's close). Escape is not one of these: see [`Self::escape`].
    pub close: bool,
    /// Escape was pressed in the window. The surface does not close on it;
    /// a body with layers of its own peels one and closes last. Never while
    /// a question holds the window.
    pub escape: bool,
    /// The keys carried back. See [`Keys`].
    pub keys: Keys,
    /// A press landed on the window while a question held it. The client
    /// raises the question, as a press on the main window does.
    pub raise: bool,
    /// Where the window stands now, its outer top-left in monitor points,
    /// for the client to remember. Only where the host lets the app size
    /// windows; see [`place_to_remember`].
    pub place: Option<Pos2>,
    /// The size the hand has given the window, for the client to remember.
    /// Only for a client that asked for a [`Resizable`] window, and only
    /// once the hand has resized it; see [`size_to_remember`].
    pub size: Option<Vec2>,
    /// Whether the window has the focus, as the host reports it.
    pub focused: Option<bool>,
}

/// **The surface id a client's window is drawn under.**
///
/// Made from the client's name with a prefix no other surface uses, so a
/// detached window can never share a viewport with the dialog slot, the
/// stacked window or the export window, whatever its client calls it.
pub fn surface_id(id: &str) -> String {
    format!("tangent-detached-{id}")
}

/// **The three chords every desk has that belong to no one surface**:
/// undo, redo and keep the session, read exactly as the main window's
/// `paint` reads them, so a chord cannot mean one thing in one window and
/// another in the next.
///
/// `paint` keeps its own spelling of them rather than calling this: the
/// help card's law (`keys::tests::every_key_row_names_a_key_the_view_handles`)
/// reads `paint` for the `Key::Z` it lists, and cannot follow a call. The
/// two are held to one answer by driving both
/// (`app::tests::the_window_reads_the_three_chords_as_paint_does`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chords {
    pub undo: bool,
    pub redo: bool,
    pub save: bool,
}

pub fn desk_chords(i: &egui::InputState) -> Chords {
    // Cmd works too, for the muscle that has it.
    let chord = i.modifiers.ctrl || i.modifiers.command;
    Chords {
        undo: chord && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
        redo: chord && i.modifiers.shift && i.key_pressed(egui::Key::Z),
        save: chord && !i.modifiers.shift && !i.modifiers.alt && i.key_pressed(egui::Key::S),
    }
}

/// **The keys this frame's input means, for the desk.**
///
/// Space and T through the one keymap, asked ONCE because `keys::pressed`
/// answers with the single action a press means, and with the transport
/// ungated: the table gates Space on the recorder band being shown, which is
/// state this window cannot see, so the window answers "which key" and the
/// app answers "is it allowed". The chords through [`desk_chords`].
///
/// Nothing while a field is being typed into, the client's own (`typing`)
/// or an egui widget in the window.
pub fn carried_keys(ctx: &egui::Context, typing: bool) -> Keys {
    if !typing {
        crate::control_lights::hear_the_chord(ctx);
    }
    if typing || ctx.wants_keyboard_input() {
        return Keys::default();
    }
    let key = crate::keys::pressed(
        ctx,
        crate::keys::Gates { recorder_shown: true, ..Default::default() },
    );
    let chords = ctx.input(desk_chords);
    Keys {
        transport: key == Some(crate::keys::KeyAction::StopRecording),
        cycle_theme: key == Some(crate::keys::KeyAction::CycleTheme),
        undo: chords.undo,
        redo: chords.redo,
        save: chords.save,
    }
}

/// **Where a window is born.**
///
/// At the remembered place when there is one, clamped onto the display the
/// main window is on, so a place remembered on a screen that has since gone
/// does not open a window nobody can reach. Otherwise beside the main
/// window's centre, exactly where a dialog would open
/// (`dialogs::Placement::position_for`). `None` only when nothing at all is
/// known yet, and then the OS places it.
///
/// The display is the one `dialogs::Placement::screen` works out: a box the
/// size of the main window's display, covering the main window. Nothing in
/// this crate is told where any OTHER display is, so a place remembered on a
/// second display while the main window is on the first is pulled onto the
/// first.
pub fn birth_place(
    remembered: Option<Pos2>,
    size: Vec2,
    parent: Option<Rect>,
    monitor: Option<Vec2>,
) -> Option<Pos2> {
    let placement = crate::dialogs::Placement { parent, monitor, ..Default::default() };
    match remembered.filter(|p| p.x.is_finite() && p.y.is_finite()) {
        Some(p) => Some(crate::dialogs::clamp_into(p, size, placement.screen())),
        None => placement.position_for(size),
    }
}

/// What a living window holds: the size and place it was born with, and the
/// last pass it was drawn on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub pass: u64,
    pub size: Vec2,
    pub pos: Option<Pos2>,
}

/// **The size and place a window holds this pass.**
///
/// A window drawn on the previous pass is the same window, and keeps what it
/// was born with, whatever the inputs say now. That is the whole rule:
/// egui turns a builder position that has changed into a move
/// (`ViewportBuilder::patch`, egui 0.33 `viewport.rs`, an `OuterPosition`
/// whenever the new position differs from the last), so handing the window
/// its own reported position back, or a place recomputed from a main window
/// that moved, is a window that fights the hand moving it.
///
/// A gap of a pass is a new window: not drawing a surface is what destroys
/// it, so it is born again where `born` says.
///
/// A window with no place has not been placed, and nothing is held for it:
/// `born` is asked again until it answers, which is what
/// `dialogs::held_geometry` does for the same reason (the first frames of a
/// launch know neither the main window nor the display).
pub fn hold(prev: Option<Held>, pass: u64, born: impl FnOnce() -> (Vec2, Option<Pos2>)) -> Held {
    match prev.filter(|h| pass.saturating_sub(h.pass) <= 1 && h.pos.is_some()) {
        Some(h) => Held { pass, ..h },
        None => {
            let (size, pos) = born();
            Held { pass, size, pos }
        }
    }
}

/// **Where the window stands, if it is the app's to remember.**
///
/// Read off the window itself, its outer rect inside its own pass. Only
/// where the host lets the app size windows and gives it child windows: an
/// embedded context reports the ROOT's rect from inside a "window", which is
/// not the window's, and a place remembered from it would open the next
/// window on top of the main one.
pub fn place_to_remember(caps: Caps, outer: Option<Rect>) -> Option<Pos2> {
    if !(caps.child_windows && caps.window_sizing) {
        return None;
    }
    outer
        .map(|r| r.min)
        .filter(|p| p.x.is_finite() && p.y.is_finite())
}

/// **The size a window is born with.**
///
/// The client's own size, or for a [`Resizable`] window the size it was left
/// at when there is one, no smaller than the client can draw in; and in
/// either case no larger than the display it opens on, so a size remembered
/// on a bigger screen does not open a window whose far corner nobody can
/// reach.
pub fn birth_size(size: Vec2, resizable: Option<Resizable>, monitor: Option<Vec2>) -> Vec2 {
    let want = match resizable {
        Some(r) => r
            .remembered
            .filter(|s| s.x.is_finite() && s.y.is_finite() && s.x > 0.0 && s.y > 0.0)
            .unwrap_or(size)
            .max(r.min),
        None => size,
    };
    crate::settings::clamp_size_to_monitor(want, monitor)
}

/// How long a newborn window's size is still being settled between us and
/// whatever manages windows here, in seconds.
const SETTLE_S: f64 = 1.0;

/// How far a size may be from another and still be the same one: rounding to
/// whole pixels, and a manager's idea of a cell.
const SAME_SIZE: f32 = 8.0;

/// What is known about who has been sizing a living window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sizing {
    /// When it was born, on the context's clock.
    pub since: f64,
    /// It never stood at the size it asked for: a tiling manager took it.
    pub managed: bool,
    /// The hand has resized it.
    pub by_hand: bool,
}

/// **The window's size, if it is the hand's and so the app's to remember.**
///
/// The place's rule first: only where the host gives child windows and lets
/// the app size them, because an embedded context reports the ROOT's rect
/// from inside a "window".
///
/// Then the question a place does not have. A tiling manager overrules the
/// size a window asks for, and recording that as a choice hands a third of a
/// tiled screen to every later session, which is how a chord panel once came
/// to be remembered 1377 points tall. Size alone cannot tell who did it, and
/// neither can we on any one frame, so it is asked of TIME: a window that is
/// some other size than it asked for within its first second was sized by a
/// manager, and nothing about its size is remembered for as long as it lives.
/// A drag of our own grip (`grip`) is the hand whatever came before it.
///
/// `None` until the hand has resized it, so a window that opened smaller than
/// it was left, because this display is smaller, does not forget the size it
/// had on the other one.
pub fn size_to_remember(
    caps: Caps,
    born: Vec2,
    inner: Option<Rect>,
    now_s: f64,
    grip: bool,
    sizing: &mut Sizing,
) -> Option<Vec2> {
    if !(caps.child_windows && caps.window_sizing) {
        return None;
    }
    let size = inner
        .map(|r| r.size())
        .filter(|s| s.x.is_finite() && s.y.is_finite() && s.x > 0.0 && s.y > 0.0)?;
    let changed = (size - born).abs().max_elem() > SAME_SIZE;
    if grip {
        sizing.managed = false;
        sizing.by_hand = true;
    } else if changed && now_s - sizing.since < SETTLE_S {
        sizing.managed |= !sizing.by_hand;
    } else if changed && !sizing.managed {
        sizing.by_hand = true;
    }
    (sizing.by_hand && !sizing.managed).then_some(size)
}

/// **The grip in the corner of a resizable window** whose body fills `body`.
///
/// A client that reads the raw pointer asks this before it answers a press:
/// the grip is drawn over the corner of its panel, and egui's own hit test
/// shields widgets from each other and nothing else.
pub fn grip_rect(body: Rect) -> Rect {
    Rect::from_min_max(body.max - Vec2::splat(crate::shell::CHROME_GRIP), body.max)
}

fn held_id(surface: &str) -> egui::Id {
    egui::Id::new((surface, "detached-held"))
}

/// What the window named `id` holds, if it was drawn on this pass or the
/// last.
pub fn held(ctx: &egui::Context, id: &str) -> Option<Held> {
    let pass = ctx.cumulative_pass_nr();
    ctx.memory(|m| m.data.get_temp::<Held>(held_id(&surface_id(id))))
        .filter(|h| pass.saturating_sub(h.pass) <= 1)
}

/// Whether the window named `id` was drawn on this pass or the last.
pub fn up(ctx: &egui::Context, id: &str) -> bool {
    held(ctx, id).is_some()
}

/// **Move the window from a press on the client's own bar.** A borderless
/// window has no bar its manager knows about, so the press has to say "this
/// is one": the same `StartDrag` the chrome bar and the borderless main
/// window send from their own press. Called from inside the window's pass.
pub fn drag_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
}

/// **Draw `body` into a window of its own.**
///
/// The client has already asked [`allowed`] and been told yes; this is not a
/// window-or-layer decision, and a client that calls it without child
/// windows has a bug (caught here in a debug build). `body` is handed a `Ui`
/// covering the whole window and draws the panel edge to edge, and reads the
/// window's own input through `ui.ctx()`.
///
/// The surface is thin on purpose: an ordinary, borderless window, at the
/// place and the size [`hold`] keeps, that does not close on Escape. It is
/// exactly its panel's size unless the client asked for a [`Resizable`] one,
/// which the hand resizes by the window's own edges where the platform gives
/// a borderless window any, and by a grip in its corner everywhere.
pub fn show(
    ctx: &egui::Context,
    caps: Caps,
    spec: &Spec<'_>,
    body: &mut dyn FnMut(&mut egui::Ui),
) -> Report {
    debug_assert!(
        caps.child_windows,
        "detached::show({}) without child windows: ask `allowed` first",
        spec.id
    );
    let id = surface_id(spec.id);
    // The MAIN window's pass, read here and not inside the window: a child's
    // own pass counter is its own.
    let pass = ctx.cumulative_pass_nr();
    let slot = held_id(&id);
    let prev = ctx.memory(|m| m.data.get_temp::<Held>(slot));
    let now = hold(prev, pass, || {
        let size = birth_size(spec.size, spec.resizable, spec.monitor);
        (size, birth_place(spec.remembered, size, spec.parent, spec.monitor))
    });
    ctx.memory_mut(|m| m.data.insert_temp(slot, now));
    // Who has been sizing it, for as long as it is the same window.
    let clock = ctx.input(|i| i.time);
    let sizing_slot = slot.with("sizing");
    let newborn = prev.is_none_or(|h| pass.saturating_sub(h.pass) > 1);
    let mut sizing = ctx
        .memory(|m| m.data.get_temp::<Sizing>(sizing_slot))
        .filter(|_| !newborn)
        .unwrap_or(Sizing { since: clock, ..Default::default() });
    let surface = SurfaceSpec {
        id: &id,
        title: spec.title,
        size: now.size,
        // What the window may shrink to: the panel's own size when it is not
        // to be resized, and never more than it was born with, or a small
        // display would be handed a minimum its window does not have.
        min_size: spec.resizable.map_or(now.size, |r| r.min.min(now.size)),
        pos: now.pos,
        // The window IS the panel: no OS bar and no bar of ours. A client
        // that wants one is the first reason to grow a field here.
        decorated: false,
        resizable: spec.resizable.is_some(),
        takes_focus: true,
        modal: false,
        // **An ordinary application window.** Not floating, so it is not
        // bound over the main window and a press on the main window can put
        // it behind; no X11 type hint, so a tiling manager tiles it like
        // any app window rather than floating it as a dialog.
        on_top: false,
        tier: SurfaceTier::Ordinary,
        window_type: None,
        chrome: None,
        escape_closes: false,
        raise: spec.raise,
        ..Default::default()
    };
    let mut report = Report::default();
    let r = crate::shell::surface(ctx, caps, &surface, &mut |ui, _close| {
        let (escape, pressed, outer, inner) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.pointer.any_pressed(),
                i.viewport().outer_rect,
                i.viewport().inner_rect,
            )
        });
        if spec.held {
            report.raise = pressed;
        } else {
            report.escape = escape;
            // Read before the body runs, against the typing the client saw
            // when it asked: a press that opens a field this frame was
            // aimed before the field existed.
            report.keys = carried_keys(ui.ctx(), spec.typing);
        }
        report.place = place_to_remember(caps, outer);
        body(ui);
        // Over the body, so its paint cannot cover it. A size is ASKED FOR,
        // as the chrome's grip asks: `BeginResize` does nothing on macOS.
        if let Some(r) = spec.resizable {
            let whole = ui.max_rect();
            let drag = crate::shell::resize_grip(ui, slot.with("grip"), grip_rect(whole), r.ink);
            if drag != Vec2::ZERO {
                let want = (whole.size() + drag).max(r.min.min(now.size));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
            }
            report.size =
                size_to_remember(caps, now.size, inner, clock, drag != Vec2::ZERO, &mut sizing);
        }
    });
    if spec.resizable.is_some() {
        ctx.memory_mut(|m| m.data.insert_temp(sizing_slot, sizing));
    }
    report.close = r.close;
    report.focused = r.focused;
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    /// **A window where the dialogs get one, and nowhere else.** The host's
    /// child windows, less fullscreen, less a screen reader and less a host
    /// where a covered window stops the app, every combination; and the
    /// context's fullscreen read off the main window's own viewport, which is
    /// where the dialogs' placement reads it.
    ///
    /// Revert-check performed: with `!fullscreen` dropped from
    /// `allowed_when`, the fullscreen rows failed. With `caps.panel_windows`
    /// dropped, the row of a host that has dialogs and no panel windows did.
    #[test]
    fn windows_are_allowed_only_where_the_dialogs_get_them() {
        let covered = Caps { panel_windows: false, ..Caps::DESKTOP };
        for (caps, gives) in [(Caps::DESKTOP, true), (Caps::MINIMAL, true), (covered, false), (Caps::NONE, false)] {
            for reader in [false, true] {
                for full in [false, true] {
                    let want = gives && !reader && !full;
                    assert_eq!(
                        allowed_when(caps, reader, full),
                        want,
                        "caps {caps:?}, reader {reader}, fullscreen {full}"
                    );
                }
            }
        }
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        for full in [None, Some(false), Some(true)] {
            let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            if let Some(vp) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
                vp.fullscreen = full;
            }
            let mut got = None;
            let _ = ctx.run(input, |ctx| {
                got = Some((allowed(ctx, Caps::DESKTOP, false), main_fills_the_screen(ctx)));
            });
            let (allowed, fills) = got.expect("the frame ran");
            assert_eq!(fills, full == Some(true));
            assert_eq!(allowed, full != Some(true), "fullscreen {full:?}");
        }
    }

    /// **Born where it was, on a screen that exists; else where a dialog
    /// would open.**
    ///
    /// Revert-check performed: with the remembered place handed back
    /// unclamped, the off-screen rows failed (the window was born at
    /// x = 5000).
    #[test]
    fn a_window_is_born_where_it_was_and_stays_on_a_screen() {
        let size = Vec2::new(600.0, 300.0);
        let monitor = Some(Vec2::new(1440.0, 900.0));
        let parent = Some(Rect::from_min_size(Pos2::new(100.0, 80.0), Vec2::new(1200.0, 700.0)));
        // A remembered place on the screen is kept to the point.
        assert_eq!(
            birth_place(Some(Pos2::new(300.0, 200.0)), size, parent, monitor),
            Some(Pos2::new(300.0, 200.0))
        );
        // One that has left it is brought back whole.
        for far in [Pos2::new(5000.0, 4000.0), Pos2::new(-3000.0, -900.0), Pos2::new(1400.0, 10.0)] {
            let p = birth_place(Some(far), size, parent, monitor).expect("a place");
            let r = Rect::from_min_size(p, size);
            assert!(
                Rect::from_min_size(Pos2::ZERO, monitor.unwrap()).contains_rect(r),
                "remembered at {far:?}, born at {r:?}, off the screen"
            );
        }
        // Nothing remembered: beside the main window's centre, as a dialog.
        let p = birth_place(None, size, parent, monitor).expect("a place");
        let centre = parent.unwrap().center();
        assert!(
            (Rect::from_min_size(p, size).center() - centre).length() < 1.0,
            "a fresh window opened at {p:?}, not over the main window's centre {centre:?}"
        );
        // Nothing known at all: the OS's to place.
        assert_eq!(birth_place(None, size, None, None), None);
        // A remembered place with no screen known is taken at its word.
        assert_eq!(birth_place(Some(Pos2::new(-50.0, 7.0)), size, None, None), Some(Pos2::new(-50.0, 7.0)));
    }

    /// **The place is decided on the pass the window is born and held
    /// while it lives**, whatever the inputs say after; a gap of a pass is a
    /// new window; and a window with no place yet keeps asking.
    ///
    /// Revert-check performed: with `hold` re-asking `born` on every pass,
    /// the "moved while it lived" assertion failed.
    #[test]
    fn a_window_holds_its_birth_place_while_it_lives() {
        let size = Vec2::new(400.0, 200.0);
        let born = hold(None, 10, || (size, Some(Pos2::new(50.0, 60.0))));
        assert_eq!(born, Held { pass: 10, size, pos: Some(Pos2::new(50.0, 60.0)) });
        let next = hold(Some(born), 11, || (Vec2::splat(9.0), Some(Pos2::new(900.0, 900.0))));
        assert_eq!(next.pos, born.pos, "the window moved while it lived");
        assert_eq!(next.size, born.size, "the window was resized while it lived");
        assert_eq!(next.pass, 11);
        let again = hold(Some(next), 13, || (size, Some(Pos2::new(7.0, 8.0))));
        assert_eq!(again.pos, Some(Pos2::new(7.0, 8.0)), "a window drawn again after a gap kept the old one's place");
        let unplaced = hold(None, 20, || (size, None));
        let asked = hold(Some(unplaced), 21, || (size, Some(Pos2::new(1.0, 2.0))));
        assert_eq!(asked.pos, Some(Pos2::new(1.0, 2.0)), "an unplaced window stopped asking");
    }

    /// One frame of `carried_keys` over `events`, with `mods` held.
    fn carried(events: Vec<egui::Event>, mods: egui::Modifiers, typing: bool) -> Keys {
        let ctx = egui::Context::default();
        let mut got = Keys::default();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0))),
                modifiers: mods,
                events,
                ..Default::default()
            },
            |ctx| got = carried_keys(ctx, typing),
        );
        got
    }

    /// **The keys a window carries back are the desk's own**: Space and T
    /// through the keymap, the three chords through the reading `paint`
    /// uses, each alone, and none of them while a field is typed into.
    ///
    /// Revert-check performed: with the chords read without the command
    /// modifier, a bare Z was carried as an undo and this failed.
    #[test]
    fn the_keys_a_window_carries_are_the_desks_own() {
        use egui::{Key, Modifiers};
        let none = Modifiers::NONE;
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers { shift: true, ..Modifiers::COMMAND };
        let cases = [
            (Key::Space, none, Keys { transport: true, ..Default::default() }),
            (Key::T, none, Keys { cycle_theme: true, ..Default::default() }),
            (Key::Z, cmd, Keys { undo: true, ..Default::default() }),
            (Key::Z, cmd_shift, Keys { redo: true, ..Default::default() }),
            (Key::S, cmd, Keys { save: true, ..Default::default() }),
            // A bare Z, a bare S and a modified Space mean nothing here.
            (Key::Z, none, Keys::default()),
            (Key::S, none, Keys::default()),
            (Key::Space, cmd, Keys::default()),
        ];
        for (k, mods, want) in cases {
            assert_eq!(carried(vec![key(k, mods)], mods, false), want, "{k:?} with {mods:?}");
            assert_eq!(
                carried(vec![key(k, mods)], mods, true),
                Keys::default(),
                "{k:?} with {mods:?} was carried while a field was typed into"
            );
        }
        assert!(!carried(vec![], none, false).any(), "an idle frame carried a key");
    }

    /// **A place is offered only where the app sizes its own windows.**
    ///
    /// Revert-check performed: with the `window_sizing` half of the gate
    /// dropped, the `window_sizing: false` row offered a place and failed.
    #[test]
    fn a_place_is_offered_only_where_the_app_sizes_windows() {
        let outer = Some(Rect::from_min_size(Pos2::new(-1200.0, 40.0), Vec2::new(600.0, 300.0)));
        assert_eq!(place_to_remember(Caps::DESKTOP, outer), Some(Pos2::new(-1200.0, 40.0)));
        assert_eq!(place_to_remember(Caps::DESKTOP, None), None);
        assert_eq!(place_to_remember(Caps { window_sizing: false, ..Caps::DESKTOP }, outer), None);
        assert_eq!(place_to_remember(Caps { child_windows: false, ..Caps::DESKTOP }, outer), None);
        assert_eq!(place_to_remember(Caps::NONE, outer), None);
    }

    /// **A resizable window is born the size it was left at, no smaller than
    /// its panel can be drawn and no larger than the display**; one that is
    /// not to be resized is its panel's size, whatever else is said.
    ///
    /// Revert check, performed: with the remembered size taken as it stands,
    /// the size from the bigger display opened a window 2400 points wide on
    /// one of 1440.
    #[test]
    fn a_resizable_window_is_born_at_the_size_it_was_left() {
        let own = Vec2::new(900.0, 500.0);
        let monitor = Some(Vec2::new(1440.0, 900.0));
        let r = |remembered: Option<Vec2>| {
            Some(Resizable { min: Vec2::new(560.0, 260.0), remembered, ink: Color32::WHITE })
        };
        assert_eq!(birth_size(own, None, monitor), own);
        assert_eq!(birth_size(own, r(None), monitor), own, "nothing remembered is not the client's own size");
        assert_eq!(birth_size(own, r(Some(Vec2::new(1000.0, 640.0))), monitor), Vec2::new(1000.0, 640.0));
        assert_eq!(
            birth_size(own, r(Some(Vec2::new(200.0, 90.0))), monitor),
            Vec2::new(560.0, 260.0),
            "born smaller than its panel can be drawn"
        );
        let far = birth_size(own, r(Some(Vec2::new(2400.0, 1500.0))), monitor);
        assert!(far.x <= 1440.0 && far.y <= 900.0, "born {far:?} on a 1440 by 900 display");
        for bad in [Vec2::new(f32::NAN, 500.0), Vec2::new(0.0, 0.0), Vec2::new(-900.0, 500.0)] {
            assert_eq!(birth_size(own, r(Some(bad)), monitor), own, "{bad:?} was taken for a size");
        }
        // A display nobody has measured clamps nothing.
        assert_eq!(birth_size(own, r(Some(Vec2::new(2400.0, 1500.0))), None), Vec2::new(2400.0, 1500.0));
    }

    /// **A size is remembered only when the hand set it.** Not where the app
    /// does not size windows; not the size it opened at; not one a tiling
    /// manager gave it in its first second, nor any it gives it later; and a
    /// drag of our own grip is the hand whatever came first.
    ///
    /// Revert check, performed: with the first second counted like any other,
    /// the tiled size, 853 by 1377, was offered to be remembered.
    #[test]
    fn a_size_is_offered_only_when_the_hand_set_it() {
        let born = Vec2::new(900.0, 500.0);
        let at = |s: Vec2| Some(Rect::from_min_size(Pos2::new(40.0, 40.0), s));
        let tiled = Vec2::new(853.0, 1377.0);
        let hand = Vec2::new(1100.0, 620.0);
        // Opened and left alone: nothing to remember, first second or later.
        let mut s = Sizing::default();
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(born), 0.1, false, &mut s), None);
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(born), 9.0, false, &mut s), None);
        // Resized by its edge, later on: the hand's, and so is a size it is
        // then put back to.
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(hand), 9.5, false, &mut s), Some(hand));
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(born), 9.9, false, &mut s), Some(born));
        assert_eq!(size_to_remember(Caps::DESKTOP, born, None, 10.0, false, &mut s), None, "a size nobody reported");
        // Tiled as it opened: never remembered, however long it lives or
        // whatever the manager gives it next.
        let mut s = Sizing::default();
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(tiled), 0.2, false, &mut s), None);
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(tiled), 9.0, false, &mut s), None, "a tiled size was remembered");
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(hand), 12.0, false, &mut s), None);
        // Until the grip is dragged, which only a hand does.
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(hand), 13.0, true, &mut s), Some(hand));
        assert_eq!(size_to_remember(Caps::DESKTOP, born, at(hand), 14.0, false, &mut s), Some(hand));
        // A host that does not size windows, and one without any.
        for caps in [
            Caps { window_sizing: false, ..Caps::DESKTOP },
            Caps { child_windows: false, ..Caps::DESKTOP },
            Caps::NONE,
        ] {
            let mut s = Sizing::default();
            assert_eq!(size_to_remember(caps, born, at(hand), 9.0, true, &mut s), None, "{caps:?}");
        }
    }

    /// **The grip asks for a size and the builder never does.** Through
    /// `show`: a drag of the corner sends `InnerSize`, stops at the minimum,
    /// and leaves what the window holds from its birth alone, because a
    /// builder size that follows the window is a second hand on it. A window
    /// that is not to be resized has no grip.
    ///
    /// Revert check, performed: with the grip's block taken out of `show`,
    /// no size was asked for.
    #[test]
    fn the_grip_asks_for_a_size_and_the_birth_size_stands() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
        for resizable in [true, false] {
            let ctx = egui::Context::default();
            let spec = Spec {
                id: "test-pane",
                title: "Pane",
                size: Vec2::new(500.0, 300.0),
                resizable: resizable.then_some(Resizable {
                    min: Vec2::new(400.0, 200.0),
                    remembered: None,
                    ink: Color32::WHITE,
                }),
                raise: false,
                remembered: None,
                parent: Some(screen),
                monitor: Some(screen.size()),
                typing: false,
                held: false,
            };
            let run = |events: Vec<egui::Event>| {
                let out = ctx.run(
                    egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                    |ctx| {
                        let _ = show(ctx, Caps::DESKTOP, &spec, &mut |_ui| {});
                    },
                );
                out.viewport_output
                    .values()
                    .flat_map(|v| v.commands.clone())
                    .filter_map(|c| match c {
                        egui::ViewportCommand::InnerSize(s) => Some(s),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let press = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = run(vec![]);
            let born = held(&ctx, "test-pane").expect("the window was not born");
            assert_eq!(born.size, Vec2::new(500.0, 300.0));
            // In a bare context the body is the whole screen, so that is
            // the window the grip stands in the corner of.
            let grip = grip_rect(screen).center();
            assert!(run(vec![egui::Event::PointerMoved(grip)]).is_empty());
            assert!(run(vec![press(grip, true)]).is_empty(), "a press on the grip resized the window");
            let _ = run(vec![egui::Event::PointerMoved(grip - Vec2::new(40.0, 30.0))]);
            let asked = run(vec![egui::Event::PointerMoved(grip - Vec2::new(90.0, 80.0))]);
            if !resizable {
                assert!(asked.is_empty(), "a fixed window was resized: {asked:?}");
                continue;
            }
            assert_eq!(asked.len(), 1, "the grip asked for {asked:?}");
            assert_eq!(asked[0], screen.size() - Vec2::new(50.0, 50.0), "not the size the hand asked for");
            // Past the smallest it can be, it stops there.
            let asked = run(vec![egui::Event::PointerMoved(Pos2::new(-900.0, -900.0))]);
            assert_eq!(asked, vec![Vec2::new(400.0, 200.0)], "the grip went under the minimum");
            assert_eq!(held(&ctx, "test-pane").map(|h| h.size), Some(born.size), "the drag moved the birth size");
        }
    }

    /// **An ordinary window of its own**, end to end through `show` in a bare
    /// context (where the window runs embedded, with the root's input): its
    /// id is no dialog's, it asks for the ordinary level and never the
    /// floating one, Escape does not close it but is reported, a question
    /// holds it (the body still draws, a press is reported, no key or Escape
    /// is), and only its birth asks for a frame.
    ///
    /// Revert-check performed: with `escape_closes` left at its default in
    /// `show`, the Escape assertion failed ("Escape closed the window").
    #[test]
    fn the_helper_opens_an_ordinary_window_of_its_own() {
        for name in ["tangent-dialog", "tangent-dialog-pedal", "tangent-export"] {
            assert_ne!(surface_id(name), name, "a detached id can be a dialog's");
            assert!(surface_id(name).starts_with("tangent-detached-"));
        }
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
        let spec = |held: bool| Spec {
            id: "test-pane",
            title: "Pane",
            size: Vec2::new(500.0, 300.0),
            resizable: None,
            raise: false,
            remembered: None,
            parent: Some(screen),
            monitor: Some(screen.size()),
            typing: false,
            held,
        };
        let run = |events: Vec<egui::Event>, held: bool| {
            let mut drew = false;
            let mut report = Report::default();
            let out = ctx.run(
                egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                |ctx| {
                    report = show(ctx, Caps::DESKTOP, &spec(held), &mut |_ui| drew = true);
                },
            );
            let vp = out.viewport_output.get(&egui::ViewportId::ROOT).cloned();
            (report, drew, vp)
        };
        let (_, drew, vp) = run(vec![], false);
        assert!(drew, "the body was not drawn");
        let vp = vp.expect("no root output");
        let levels: Vec<_> = vp
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::ViewportCommand::WindowLevel(l) => Some(*l),
                _ => None,
            })
            .collect();
        assert_eq!(levels, vec![egui::WindowLevel::Normal], "the window asked to float");
        assert!(vp.repaint_delay < std::time::Duration::from_secs(1), "a newborn window asked for no reveal pass");
        assert!(up(&ctx, "test-pane"), "the window is not up after it was drawn");
        // The reveal pass sends the level and the focus, and egui asks for a
        // frame for every viewport command it is handed
        // (`Context::send_viewport_cmd_to`), and two passes for every ask
        // ("each request results in two repaints", `request_repaint_after`),
        // so the birth and the reveal settle within a few passes. After
        // that, nothing.
        let (_, _, reveal) = run(vec![], false);
        let reveal = reveal.expect("no root output");
        assert!(
            reveal.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Focus)),
            "the window was not revealed on its second pass"
        );
        let mut settled = false;
        for _ in 0..4 {
            let (_, _, vp) = run(vec![], false);
            if vp.is_some_and(|v| v.repaint_delay >= std::time::Duration::from_secs(1)) {
                settled = true;
                break;
            }
        }
        assert!(settled, "the newborn window never stopped asking: {:?}", ctx.repaint_causes());
        for pass in 0..3 {
            let (_, _, vp) = run(vec![], false);
            let vp = vp.expect("no root output");
            assert!(
                vp.repaint_delay >= std::time::Duration::from_secs(1),
                "pass {pass} after the reveal: a window left alone asked for a frame in {:?}, by {:?}",
                vp.repaint_delay,
                ctx.repaint_causes()
            );
        }
        let esc = key(egui::Key::Escape, egui::Modifiers::NONE);
        let (r, _, _) = run(vec![esc.clone()], false);
        assert!(!r.close, "Escape closed the window");
        assert!(r.escape, "Escape was not reported");
        // Held: the body draws, a press is reported, nothing else is.
        let press = egui::Event::PointerButton {
            pos: screen.center(),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let (r, drew, _) = run(
            vec![egui::Event::PointerMoved(screen.center()), press, esc, key(egui::Key::Space, egui::Modifiers::NONE)],
            true,
        );
        assert!(drew, "a held window stopped drawing");
        assert!(r.raise, "a press on a held window was not reported");
        assert!(!r.escape && !r.keys.any(), "a held window carried a key: {r:?}");
        let (r, _, _) = run(vec![], true);
        assert!(!r.raise, "a held window reported a press nobody made");
        // In a bare context nothing may be remembered: `Caps::DESKTOP` may
        // size windows, but the root reports no outer rect here.
        assert_eq!(r.place, None);
    }
}
