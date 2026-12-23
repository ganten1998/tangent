//! **Assigning a controller, as a person sees and does it**
//! (`docs/design/midi-assign.md`): the mode, what is lit in it, the small
//! window that says what to do, and the list of what is assigned.
//!
//! What a knob means and where it is kept is `app_controls.rs`. What is drawn
//! and which press is taken is `control_lights.rs`, which knows no app: this
//! is what stands between the two. Once a frame, before anything is drawn, it
//! does what was pressed and says what the windows are to show; once more at
//! the end of the frame it lights the canvas.

use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Sense, Vec2, ViewportId, WidgetInfo, WidgetType};

use super::{MenuState, MenuView, TangentApp};
use crate::assign_panel::{self as panel, Draft, Line, LineIs, ListDo, Status, StatusDo};
use crate::control_brain::{Assigning, Sort};
use crate::control_lights::{self as lights, Did, Look, Sheet, Spot, Wait};
use crate::control_map::Entry;
use crate::control_name::{Assignment, ControlName, Home};
use crate::dialogs::{self, DialogAction, Placement};
use crate::midi_port_name::same_port;
use crate::ports::HostedHold;
use crate::shell::{self, Chrome, SurfaceSpec};

/// The two windows' names, which are their places in the window manager's
/// memory.
const STATUS_ID: &str = "tangent-assign";
const LIST_ID: &str = "tangent-assignments";

/// **How long the mark of a waiting knob stays** after its last turn. Long
/// enough to look from the box to the screen and turn on; it is no part of the
/// control and must not stay there.
const WAITS: Duration = Duration::from_millis(1600);

/// What this half keeps.
#[derive(Default)]
pub(super) struct AssignUi {
    /// The mode was on in the last frame.
    was_on: bool,
    /// The last press landed on nothing that is lit, and nothing was picked
    /// or turned since.
    pub(super) missed: bool,
    /// The assignment whose knob is on other controls too, and may be.
    both: Option<Assignment>,
    /// Where the small window was born, for as long as the mode is on.
    place: Option<Pos2>,
    /// The control the keyboard is on.
    focus: Option<ControlName>,
    /// The list is open.
    list: bool,
    /// And is to come to the front.
    list_raise: bool,
    /// Where the list was born.
    list_place: Option<Pos2>,
    /// A range that a hand is dragging in the list.
    draft: Option<Draft>,
    /// The controls whose knob was turned and has not reached them, and when.
    waits: Vec<(ControlName, Instant)>,
    /// The windows were told to say where their controls are.
    watching: bool,
}

// ── The mode ────────────────────────────────────────────────────────────────

impl TangentApp {
    /// **The menu's row and its key**: begin to assign, or stop.
    pub(super) fn toggle_assigning(&mut self) {
        if self.assigning().is_some() {
            self.stop_assigning();
        } else if self.caps.midi_ports {
            self.start_assigning();
        }
    }

    /// **The list, on screen** and in front.
    pub(super) fn open_assignments(&mut self) {
        let ui = &mut self.controls.ui;
        ui.list = true;
        ui.list_raise = true;
    }

    /// **Before the frame is drawn**: what was pressed while assigning is
    /// done, and the windows are told what they are to show.
    pub(super) fn tend_assigning(&mut self, ctx: &egui::Context) {
        if lights::take_the_chord(ctx) && !self.question_up() {
            self.toggle_assigning();
        }
        let on = self.assigning().is_some();
        if on != self.controls.ui.was_on {
            self.controls.ui.was_on = on;
            if on {
                self.clear_the_canvas();
            }
            let ui = &mut self.controls.ui;
            (ui.missed, ui.both, ui.place, ui.focus) = (false, None, None, None);
            // Everything is drawn anew, the windows that are not being looked
            // at as well.
            ctx.request_repaint();
        }
        if on {
            self.do_what_was_pressed(ctx);
        }
        let on = self.assigning().is_some();
        let waits = self.waits_now(ctx);
        // The plugins' windows keep a list of what they draw only for as long
        // as somebody reads it.
        let watch = on || !waits.is_empty();
        let was = std::mem::replace(&mut self.controls.ui.watching, watch);
        if watch != was {
            self.watch_controls(ctx, watch);
        }
        // Once more after the last of it, to take it down.
        if watch || was {
            let sheet = watch.then(|| self.sheet(on, waits));
            lights::say(ctx, sheet);
        }
    }

    /// **What lies over the canvas and would hide a control goes**, and so
    /// does whatever a hand had in it: from now on a press picks, and the
    /// release that would have ended a drag might not come to it.
    fn clear_the_canvas(&mut self) {
        self.end_drags_for_a_view_switch();
        self.setup_open = false;
        self.fx_open = None;
        self.vari_open = false;
        self.input_menu = None;
        self.swing_menu = None;
        self.note_menu = None;
        self.humanize_menu = None;
        self.mixer_fx_menu = None;
        self.pad_menu = None;
        self.arr_clip_menu = None;
        self.arr_flag_menu = None;
        self.arr_fx_menu = None;
        self.close_met_menu();
    }

    /// Whether something of the canvas's own is open over it and waits for a
    /// press. A key can open one while assigning.
    fn a_menu_waits(&self) -> bool {
        self.menu_state.is_some()
            || self.band_popup_owns()
            || self.input_menu.is_some()
            || self.swing_menu.is_some()
            || self.note_menu.is_some()
            || self.humanize_menu.is_some()
            || self.mixer_fx_menu.is_some()
            || self.pad_menu.is_some()
            || self.arr_clip_menu.is_some()
            || self.arr_flag_menu.is_some()
            || self.arr_fx_menu.is_some()
    }

    fn do_what_was_pressed(&mut self, ctx: &egui::Context) {
        for (window, did) in lights::done(ctx) {
            let menu = std::mem::take(&mut self.menu_state);
            match did {
                // In a window beside the main one: that puts the menu away,
                // as it does everywhere, and is spent on it.
                Did::Pick(_) | Did::Nothing if menu.is_some() => {}
                Did::Pick(c) => self.pick_control(c),
                Did::Nothing => self.controls.ui.missed = true,
                // The row that ends the mode is in there, and there is no
                // other way to it with the mouse.
                Did::Menu(at) => self.open_the_menu_in(ctx, window, at),
                Did::Leave => self.stop_assigning(),
            }
            ctx.request_repaint();
        }
    }

    /// The main menu, at `at` in this window's own points.
    fn open_the_menu_in(&mut self, ctx: &egui::Context, window: ViewportId, at: Pos2) {
        if window == ViewportId::ROOT {
            return self.open_global_menu_at(ctx, at);
        }
        let Some(r) = ctx.input(|i| i.raw.viewports.get(&window)?.inner_rect) else {
            return;
        };
        let view = MenuView { global_only: true, ..self.menu_view() };
        self.menu_state = Some(MenuState::open(ctx, view, at + r.min.to_vec2(), self.menu_screen()));
    }

    /// What the windows are to show in this frame.
    fn sheet(&self, on: bool, waits: Vec<Wait>) -> Sheet {
        let mut words: Vec<(ControlName, String)> = Vec::new();
        if on {
            for a in self.controls.map.iter().filter(|a| self.tenant_is_in(a)) {
                let word = panel::source_words(a.source);
                match words.iter_mut().find(|(c, _)| *c == a.target) {
                    // The rest are in the small window, once it is picked.
                    Some((_, w)) if !w.ends_with(" +") => w.push_str(" +"),
                    Some(_) => {}
                    None => words.push((a.target, word)),
                }
            }
        }
        Sheet {
            on,
            picked: self.assigning().and_then(|a| a.picked()),
            focus: self.controls.ui.focus,
            words,
            waits,
            keys: self.keys_track(),
            keys_bay: self.keys_bay(),
            look: Look {
                tag: Chrome::of(self.panel_face()),
                accent: self.settings.white_key_active_color.to_color32(),
            },
        }
    }

    // ── the knobs that wait ─────────────────────────────────────────────────

    /// **These knobs have just been turned**, and whether they moved anything
    /// is known: the ones that did not are shown where they stand.
    pub(super) fn note_the_waiting(&mut self, turned: &[ControlName], now: Instant) {
        for c in turned {
            self.controls.ui.waits.retain(|(w, _)| w != c);
            if self.control_waiting(c).is_some() {
                self.controls.ui.waits.push((*c, now));
            }
        }
    }

    /// The marks to draw, and the frame in which the last of them goes.
    fn waits_now(&mut self, ctx: &egui::Context) -> Vec<Wait> {
        if self.controls.ui.waits.is_empty() {
            return Vec::new();
        }
        let now = Instant::now();
        self.controls.ui.waits.retain(|(_, at)| now.saturating_duration_since(*at) < WAITS);
        let waits = self.controls.ui.waits.iter().filter_map(|(c, _)| {
            Some(Wait { on: *c, knob: self.control_waiting(c)?, control: self.control_read(c)? })
        });
        let waits = waits.collect();
        let next = self.controls.ui.waits.iter().map(|(_, at)| WAITS.saturating_sub(now.saturating_duration_since(*at)));
        if let Some(left) = next.min() {
            ctx.request_repaint_after(left);
        }
        waits
    }
}

// ── The canvas and the windows of its panels ────────────────────────────────

impl TangentApp {
    /// **The main window**, once everything in it is drawn: the canvas lit and
    /// shut, and in screen-reader mode every lit control a stop of the Tab
    /// key, those of the plugin windows too, which are in the canvas then.
    pub(super) fn light_the_canvas(&mut self, ui: &egui::Ui) {
        if !self.controls.ui.watching {
            return;
        }
        let ctx = ui.ctx().clone();
        let on = self.assigning().is_some();
        if on {
            // In a window drawn since the frame began.
            self.do_what_was_pressed(&ctx);
        }
        let spots = self.canvas_spots(&ctx);
        if on && self.reader_mode() {
            self.offer_the_lit(ui, &spots);
        }
        let whole = ctx.content_rect();
        if self.a_menu_waits() || self.question_up() {
            // Whatever waits for an answer gets the press, and the lights
            // stay, or they would blink under every menu.
            lights::picture(ui, whole, &spots);
            return;
        }
        lights::over(ui, whole, lights::CANVAS, spots);
        // A key can bring the metronome's panel up while assigning, and then
        // it lies over the desk with one way to be rid of it.
        if let Some(stage) = self.met_stage().filter(|_| self.met_menu.is_some()) {
            let l = crate::recorder_panel::met_close(stage, self.met_anchor(stage));
            lights::open(&ctx, l, lights::OVER, false);
        }
        for r in &self.notify_boxes {
            lights::open(&ctx, *r, lights::OVER, false);
        }
    }

    /// What the canvas shows, from below to above, without what another panel
    /// lies over.
    fn canvas_spots(&self, ctx: &egui::Context) -> Vec<Spot> {
        use super::Shown;
        let under = |spots: Vec<Spot>, over: Option<Rect>| -> Vec<Spot> {
            let Some(over) = over else {
                return spots;
            };
            spots.into_iter().filter_map(|(r, c)| Some((lights::uncovered(r, over)?, c))).collect()
        };
        let mut spots = self.controls_on_screen(ctx, Shown::Band);
        // The one name on the band that is wider than what it is the name of:
        // a light over half a word is a word cut in two. It goes up to its
        // neighbour's own light and no further.
        let word = crate::recorder_panel::vari_word_shown(self.last_band, &self.recorder_layout_view());
        let dial = spots.iter().position(|(_, c)| *c == ControlName::Pitch);
        if let (Some(dial), Some(word)) = (dial, word) {
            let r = spots[dial].0;
            let beside = spots.iter().map(|(o, _)| o.right() + 3.0).filter(|x| *x <= r.left()).fold(0.0, f32::max);
            let mut lit = r.union(word.expand2(Vec2::new(3.0, 0.0)));
            lit.min.x = lit.min.x.max(beside);
            spots[dial].0 = lit;
        }
        if self.melody_on_canvas() {
            return under(spots, self.melody_rect());
        }
        for on in [Shown::Desk, Shown::Arrangement, Shown::Metronome] {
            spots.extend(self.controls_on_screen(ctx, on));
        }
        if self.drumpad_on_canvas() {
            spots = under(spots, self.drumpad_rect);
            spots.extend(self.controls_on_screen(ctx, Shown::Pads));
        }
        spots
    }

    /// The drum pads in a window of their own.
    pub(super) fn light_the_pads(&self, ui: &egui::Ui) {
        if self.controls.ui.watching {
            use crate::drumpad_panel::Hit as H;
            let spots = self.controls_on_screen(ui.ctx(), super::Shown::Pads);
            let r = ui.max_rect();
            let strip = crate::drumpad_panel::Layout::new(r).strip;
            let tools: Vec<Rect> = crate::drumpad_panel::targets(r, &self.drumpad_view())
                .into_iter()
                .filter(|(r, hit)| strip.intersects(*r) && !matches!(hit, H::Close | H::Window))
                .map(|(r, _)| r)
                .collect();
            lights::under_its_strip(ui, strip, &tools, false, spots);
        }
    }

    /// Every stop of the Tab key while assigning, with what it is and what it
    /// has. Enter and Space pick it (`control_lights.rs` takes those keys),
    /// and so does a screen reader's own press.
    fn offer_the_lit(&mut self, ui: &egui::Ui, canvas: &[Spot]) {
        use super::Shown;
        let mut all = canvas.to_vec();
        for bay in self.open_face_bays() {
            all.extend(self.controls_on_screen(ui.ctx(), Shown::Face(bay)));
        }
        all.extend(self.controls_on_screen(ui.ctx(), Shown::Keys));
        let mut focus = None;
        let mut press = None;
        let mut seen: Vec<ControlName> = Vec::new();
        for (r, c) in all {
            let nth = seen.iter().filter(|s| **s == c).count();
            seen.push(c);
            let node = ui.interact(r, lights::node_id(c, nth), Sense::click());
            node.widget_info(|| WidgetInfo {
                label: Some(self.control_words(&c)),
                current_text_value: Some(self.state_words(&c)),
                ..WidgetInfo::new(WidgetType::Button)
            });
            if node.has_focus() {
                focus = Some(c);
            }
            // A reader's own press. The mouse's never comes to a node but as
            // the one that puts a menu away, and that picks nothing.
            if node.clicked() && !node.clicked_by(egui::PointerButton::Primary) {
                press = Some(c);
            }
        }
        if focus != self.controls.ui.focus {
            self.controls.ui.focus = focus;
            ui.ctx().request_repaint();
        }
        if let Some(c) = press {
            self.pick_control(c);
            ui.ctx().request_repaint();
        }
    }

    /// What a screen reader says of a lit control after its name.
    fn state_words(&self, c: &ControlName) -> String {
        let has: Vec<String> =
            self.controls_on(c).iter().map(|a| panel::knob_words(a.source, &a.device, a.channel)).collect();
        let has = if has.is_empty() { "not assigned".to_owned() } else { has.join(" and ") };
        if self.assigning().and_then(|a| a.picked()) == Some(*c) {
            format!("{has}. Picked: turn a knob or press a button for it")
        } else {
            has
        }
    }
}

// ── The two windows ─────────────────────────────────────────────────────────

impl TangentApp {
    /// Whether the pointer is over one of the two drawn in the canvas, where
    /// a press would otherwise reach what is under them.
    pub(super) fn assign_windows_own(&self, ctx: &egui::Context) -> bool {
        if !self.controls.ui.was_on && !self.controls.ui.list {
            return false;
        }
        let at = ctx.pointer_interact_pos();
        [STATUS_ID, LIST_ID]
            .into_iter()
            .filter_map(|id| shell::inline_rect(ctx, id))
            .any(|r| at.is_some_and(|p| r.contains(p)))
    }

    /// Whether the list is drawn in the canvas and has the keyboard: it has
    /// fields to type in.
    pub(super) fn the_list_has_the_keys(&self, ctx: &egui::Context) -> bool {
        self.controls.ui.list && shell::inline_rect(ctx, LIST_ID).is_some()
    }

    /// Draw the small window and the list, whichever is up.
    pub(super) fn show_assign_windows(&mut self, ctx: &egui::Context, placement: Placement) {
        // In the canvas a question lies on a scrim over everything, and
        // nothing of ours may lie over the question.
        if self.question_up() && !placement.caps.child_windows {
            return;
        }
        if self.assigning().is_some() {
            self.show_status(ctx, placement);
        }
        if self.controls.ui.list {
            self.show_list(ctx, placement);
        }
    }

    /// Where the small window opens: beside the main window, where the screen
    /// has the room, since there it covers nothing that could be picked, and
    /// otherwise in its bottom right corner, over the end of the timeline or
    /// the last strips and never over the band.
    fn status_place(&self, placement: &Placement, size: Vec2) -> Option<Pos2> {
        let main = placement.parent?;
        let size = size + Vec2::new(0.0, shell::CHROME_BAR_H);
        let screen = placement.screen();
        let beside = [
            Pos2::new(main.right() + 8.0, main.bottom() - size.y),
            Pos2::new(main.right() - size.x, main.bottom() + 8.0),
        ];
        let fits = |at: &Pos2| screen.is_some_and(|s| s.contains_rect(Rect::from_min_size(*at, size)));
        let beside = beside.into_iter().find(|at| placement.caps.child_windows && fits(at));
        Some(beside.unwrap_or_else(|| dialogs::clamp_into(main.max - size - Vec2::splat(14.0), size, screen)))
    }

    fn show_status(&mut self, ctx: &egui::Context, placement: Placement) {
        let inline = !placement.caps.child_windows;
        let size = if inline && ctx.content_rect().height() < 480.0 { panel::STATUS_SMALL } else { panel::STATUS_SIZE };
        if self.controls.ui.place.is_none() {
            self.controls.ui.place = self.status_place(&placement, size);
        }
        let Some(status) = self.status() else {
            return;
        };
        let face = self.panel_face();
        let spec = SurfaceSpec {
            id: STATUS_ID,
            title: "Assign MIDI",
            size,
            min_size: size,
            pos: self.controls.ui.place,
            // The keyboard stays where it is: the main window's keys go on
            // working, Escape among them.
            takes_focus: false,
            on_top: !placement.native_panel_up,
            window_type: Some(egui::X11WindowType::Dialog),
            chrome: Some(Chrome::of(face)),
            // `control_lights.rs` takes that key, in this window too.
            escape_closes: false,
            ..Default::default()
        };
        let held = self.question_up();
        let mut asked = None;
        let report = shell::surface(ctx, placement.caps, &spec, &mut |ui, _| {
            if held {
                ui.disable();
            }
            lights::open(ui.ctx(), ui.max_rect(), lights::WINDOW, false);
            let ink = dialogs::dress_panel(ui, face);
            asked = panel::status_body(ui, &ink, &status);
        });
        self.keys_of_a_window(ctx, inline, report);
        if report.close {
            asked = Some(StatusDo::Done);
        }
        let Some(asked) = asked else {
            return;
        };
        match asked {
            StatusDo::Remove(a) => {
                self.unassign_control(&a);
            }
            StatusDo::OnlyHere => {
                if let Some(a) = self.assigning().and_then(|s| s.made().cloned()) {
                    let others: Vec<Assignment> = self.same_knob_elsewhere(&a).into_iter().cloned().collect();
                    self.unassign_all(&others);
                }
            }
            StatusDo::Both => self.controls.ui.both = self.assigning().and_then(|s| s.made().cloned()),
            StatusDo::List => self.open_assignments(),
            StatusDo::Done => self.stop_assigning(),
        }
        ctx.request_repaint();
    }

    fn show_list(&mut self, ctx: &egui::Context, placement: Placement) {
        let inline = !placement.caps.child_windows;
        if self.controls.ui.list_place.is_none() {
            self.controls.ui.list_place = placement.position_for(panel::LIST_SIZE);
        }
        let face = self.panel_face();
        let (lines, unseen) = (self.assignment_lines(), self.unseen());
        let assigning = self.assigning().is_some();
        // Drawn in the canvas it has the main window's keyboard, but for the
        // frame in which it opens; and a dialog in there has them before it.
        let elsewhere = inline && (!self.the_list_has_the_keys(ctx) || dialogs::dialog_drawn_inline(ctx));
        let spec = SurfaceSpec {
            id: LIST_ID,
            title: "MIDI Assignments",
            size: panel::LIST_SIZE,
            min_size: panel::LIST_MIN,
            pos: self.controls.ui.list_place,
            resizable: true,
            on_top: !placement.native_panel_up,
            window_type: Some(egui::X11WindowType::Dialog),
            chrome: Some(Chrome::of(face)),
            raise: std::mem::take(&mut self.controls.ui.list_raise),
            ..Default::default()
        };
        let held = self.question_up();
        let mut draft = self.controls.ui.draft.take();
        let mut asked = None;
        let report = shell::surface(ctx, placement.caps, &spec, &mut |ui, _| {
            if held {
                ui.disable();
            }
            let ink = dialogs::dress_panel(ui, face);
            asked = panel::list_body(ui, &ink, &lines, &unseen, assigning, &mut draft);
        });
        self.controls.ui.draft = draft;
        self.keys_of_a_window(ctx, elsewhere, report);
        if report.close {
            let ui = &mut self.controls.ui;
            (ui.list, ui.list_place, ui.draft) = (false, None, None);
            ctx.request_repaint();
        }
        let Some(asked) = asked else {
            return;
        };
        match asked {
            ListDo::Remove(a) => {
                self.unassign_control(&a);
            }
            ListDo::RemoveUnread(home, nth) => self.unassign_unread(home, nth),
            ListDo::Change(a) => self.assign_control(a),
            ListDo::Assign => self.start_assigning(),
            ListDo::Pick(c) => {
                self.start_assigning();
                self.pick_control(c);
            }
        }
        ctx.request_repaint();
    }

    /// Space and T from a window of these, as from a plugin's, unless they were
    /// heard elsewhere: the small window leaves them to the main one when it
    /// is drawn in there.
    fn keys_of_a_window(&mut self, ctx: &egui::Context, elsewhere: bool, report: shell::SurfaceReport) {
        if elsewhere || self.question_up() {
            return;
        }
        if report.transport {
            self.apply_dialog_action(DialogAction::Transport);
        }
        if report.cycle_theme {
            self.apply_dialog_action(DialogAction::CycleTheme);
            ctx.request_repaint();
        }
    }

    // ── what they say ───────────────────────────────────────────────────────

    /// The words of the small window, or `None` when nobody is assigning.
    fn status(&self) -> Option<Status> {
        let now = self.assigning()?;
        let mut said = self.status_of(now);
        if self.controls.ui.missed {
            // What stood there goes on standing: the control is picked still,
            // with its knobs and their Remove, or the knob waits still.
            let still = if now.turned().is_some() {
                format!(" {} waits for its control.", said.head)
            } else if now.picked().is_some() {
                format!(" {} is picked still.", said.head)
            } else {
                String::new()
            };
            said.say =
                format!("Click one that is lit. A plugin's knobs light up in its own window, if it is open.{still}");
            said.head = "That one takes no controller".to_owned();
        } else if let Some(n) = self.controls.brain.barred() {
            said.say = panel::barred_words(n);
        }
        said.trouble = self.deaf_words();
        let hosted = self.settings.plugins.values().any(|p| !dialogs::is_builtin(p));
        if hosted {
            said.hint = "A plugin from another maker shows no lights: touch a knob in its window to pick it. Its \
                         place on the desk is its bypass."
                .to_owned();
        }
        if now.picked().is_none() {
            let more = "The next marker and the transposing are in MIDI Assignments.";
            said.hint = if hosted { format!("{} {more}", said.hint) } else { more.to_owned() };
        }
        Some(said)
    }

    /// **Why no knob is heard**, when that is so: nothing is plugged in, or
    /// another program has it. Whoever is told to turn a knob has to be told
    /// this too, or they turn it for ever.
    fn deaf_words(&self) -> Option<String> {
        if self.midi_ports_seen.is_empty() {
            return Some("No controller is connected. One that is plugged in now is heard in a few seconds.".to_owned());
        }
        let shut: Vec<String> = self.midi_open_failed.iter().map(|(name, why)| format!("{name} ({why})")).collect();
        if !shut.is_empty() {
            return Some(format!("Not heard, because it would not open: {}.", shut.join(", ")));
        }
        // A port is known by its name and by nothing else.
        let seen = &self.midi_ports_seen;
        let twice = seen.iter().enumerate().find(|(i, name)| seen[..*i].contains(name)).map(|(_, name)| name)?;
        Some(format!("Two controllers are called {twice}, and only one of them is heard."))
    }

    /// What is picked and turned, and what to do next.
    fn status_of(&self, now: &Assigning) -> Status {
        if let Some(l) = now.turned() {
            let on: Vec<String> = self
                .controls
                .map
                .iter()
                .filter(|a| same_port(&a.device, &l.device) && a.channel == l.channel && one_knob(a.source, l.source))
                .map(|a| self.assignment_words(a))
                .collect();
            let there = if on.is_empty() { String::new() } else { format!(" It is on {} now.", on.join(" and on ")) };
            return Status {
                head: panel::knob_words(l.source, &l.device, l.channel),
                say: format!("Click the control it is for.{there}"),
                ..Status::default()
            };
        }
        let Some(picked) = now.picked() else {
            return Status {
                head: "Click a control that is lit".to_owned(),
                say: "Then turn a knob or press a button on the controller. The other way round works too.".to_owned(),
                ..Status::default()
            };
        };
        let knobs: Vec<Assignment> = self.controls_on(&picked).into_iter().cloned().collect();
        let elsewhere = now.made().filter(|a| self.controls.ui.both.as_ref() != Some(*a)).and_then(|a| {
            let on: Vec<String> = self.same_knob_elsewhere(a).into_iter().map(|o| self.assignment_words(o)).collect();
            (!on.is_empty()).then(|| format!("{} is also on {}.", panel::source_words(a.source), on.join(" and on ")))
        });
        let say = if now.refused() && self.sort_of_control(&picked) == Sort::Action {
            "An endless knob never says that it was pressed. Turn another knob, or press a button.".to_owned()
        } else if now.refused() {
            "There is no plugin in that place now.".to_owned()
        } else if let Some(a) = now.made() {
            format!("{} moves it now ({}). Click the next one, or press Escape.", panel::source_words(a.source), panel::way_words(a.way))
        } else if knobs.is_empty() {
            "Now turn a knob or press a button for it.".to_owned()
        } else {
            "Turn another knob or press another button to add it.".to_owned()
        };
        Status { head: self.control_words(&picked), say, knobs, elsewhere, ..Status::default() }
    }

    /// **The controls that are nowhere on the screen**, to be picked in the
    /// list: they are keys and rows of a menu only.
    fn unseen(&self) -> Vec<(ControlName, String)> {
        use crate::control_name::Action as A;
        [A::MarkerPrev, A::MarkerNext, A::TransposeDown, A::TransposeUp]
            .map(ControlName::Do)
            .into_iter()
            .map(|c| (c, self.control_words(&c)))
            .collect()
    }

    /// Where else the knob of `a` is: every other control it is on, those that
    /// wait for their plugin too.
    fn same_knob_elsewhere(&self, a: &Assignment) -> Vec<&Assignment> {
        let same = |b: &&Assignment| {
            same_port(&b.device, &a.device) && b.channel == a.channel && one_knob(a.source, b.source) && b.target != a.target
        };
        self.controls.map.iter().filter(same).collect()
    }

    /// Every line of the list, the app's first, each list in the order its
    /// assignments were made.
    fn assignment_lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        for (home, list) in [(Home::App, &self.controls.map.app), (Home::Project, &self.controls.map.project)] {
            let mut unread = 0;
            for e in list.entries() {
                lines.push(match e {
                    Entry::Live(a) => Line {
                        home,
                        what: self.assignment_words(a),
                        rests: self.rests(a),
                        unplugged: !self.midi_ports_seen.iter().any(|p| same_port(&a.device, p)),
                        is: LineIs::Known(a.clone(), self.sort_of_control(&a.target)),
                    },
                    Entry::Idle(v) => {
                        unread += 1;
                        // One it can read all the same is in the wrong list,
                        // where only a hand can have put it.
                        let read = Assignment::from_value(v).ok();
                        let what = v.get("target").and_then(|t| t.as_str()).unwrap_or("An assignment");
                        let (what, why) = match read {
                            Some(a) => (
                                self.assignment_words(&a),
                                "Rests: the file has it in the wrong list. Remove it here and assign it again.",
                            ),
                            None => (what.to_owned(), "Made by a later version of Tangent. It is kept, and rests here."),
                        };
                        Line {
                            home,
                            what,
                            rests: Some(why.to_owned()),
                            unplugged: false,
                            is: LineIs::Unread(unread - 1),
                        }
                    }
                });
            }
        }
        lines
    }

    /// **Why an assignment does nothing now**, or `None` when it works.
    fn rests(&self, a: &Assignment) -> Option<String> {
        if let Some(bay) = a.target.bay() {
            let unit = super::control_doors::unit_words(&a.tenant);
            if !self.tenant_is_in(a) {
                return Some(match self.plugin(bay) {
                    Some(other) => format!(
                        "Rests: {} is in the place of {unit}, and it works again when {unit} is back.",
                        super::control_doors::unit_words(other)
                    ),
                    None => format!("Rests: {unit} was taken out, and it works again when {unit} is back."),
                });
            }
            if self.bay_frozen(bay) {
                return Some("Rests while its track is frozen.".to_owned());
            }
            if let ControlName::Param { id, .. } = a.target {
                let curve = if self.is_hosted_bay(bay) {
                    match self.hosted_param_hold(bay, id) {
                        Some(HostedHold::Full) => {
                            return Some("Rests: the plugin takes no more controllers until it is loaded again.".to_owned())
                        }
                        Some(HostedHold::Curve) => true,
                        Some(HostedHold::Free) => false,
                        None => return Some("Rests: the plugin does not say that it has this knob.".to_owned()),
                    }
                } else {
                    self.curve_has(bay, id)
                };
                if curve {
                    return Some("Rests: its automation moves it.".to_owned());
                }
            }
        }
        if let ControlName::Keys { track, .. } | ControlName::Pad { track, .. } = a.target {
            if self.track_frozen(track) {
                return Some("Rests while its track is frozen.".to_owned());
            }
            if self.row_of(track).is_some() && self.control_read(&a.target).is_none() {
                let why = if matches!(a.target, ControlName::Keys { .. }) {
                    "Rests: Tangent Keys is not on that track now."
                } else {
                    "Rests: that pad has no sample now."
                };
                return Some(why.to_owned());
            }
        }
        let acts = self.sort_of_control(&a.target) == Sort::Action;
        (!acts && self.control_read(&a.target).is_none()).then(|| "Rests: it is not in this project now.".to_owned())
    }
}

/// Whether two sources are the same knob on the box: themselves, or a pair and
/// one half of it.
fn one_knob(a: crate::control_name::Source, b: crate::control_name::Source) -> bool {
    use crate::control_brain::is_of;
    is_of(a, b) || is_of(b, a)
}

/// **The window of a plugin that has just been drawn**, lit: called by the
/// dialogs, which do not know the app. A window without controls of its own (a
/// picker, a list of presets) is dimmed and shut like the rest.
pub(crate) fn light_the_window(ui: &egui::Ui) {
    let spots = crate::control_report::drawn_last(ui.ctx()).map(|w| super::control_tables::window_spots(ui.ctx(), w)).unwrap_or_default();
    lights::over(ui, ui.max_rect(), lights::WINDOW, spots);
}

#[cfg(test)]
#[path = "app_assign_tests.rs"]
mod tests;

/// Pictures of all of it, for a person to look at.
#[cfg(test)]
#[path = "app_assign_shots.rs"]
mod shots;
