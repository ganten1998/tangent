//! **Where a controller comes into the app**: the frame's messages arrive
//! here, go through the brain to the doors, and a movement ends here
//! (`docs/design/midi-assign.md`).
//!
//! The host calls twice a frame, after the app's own frame and before it
//! pushes the settings to the engine: [`TangentApp::hear_control`] for each
//! message the ports gave it, then [`TangentApp::move_controls`]. So a knob is
//! heard in the frame it arrives in, and drawn in the next one.

use super::control_doors::{band_button, Owed};
use super::TangentApp;
use crate::control_brain::{is_of, way_for, Assigning, ControlBrain, Deed, Heard, Learnt, Sort};
use crate::control_map::{ControlList, ControlMap, ControlTable};
use crate::control_name::{Action, Assignment, ControlName, Home, StripControl};
use crate::desk_id::BayRelabel;
use crate::dialogs::DialogAction;
use crate::midi_port_name::same_port;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// **How long a controller rests before its movement is over.** Long enough
/// for a hand that turns a knob, lets go and turns on, which is one thing
/// somebody did; short enough that Undo right after is of this and no more.
const REST: Duration = Duration::from_millis(600);

/// How long after its last word a hand on a plugin's window still has the
/// control. The windows say each move and never that the hand is still there.
const HAND: Duration = Duration::from_millis(250);

/// What the app holds of its controllers.
#[derive(Default)]
pub(super) struct Controls {
    /// What is assigned: the app's list, the project's, and the table the
    /// other threads read. A copy: see [`TangentApp::adopt_controls`].
    pub(super) map: ControlMap,
    pub(super) brain: ControlBrain,
    /// Which open ports are the controllers' and not the desk's
    /// (`app_control_ports.rs`).
    pub(super) ports: super::app_control_ports::Lent,
    /// The frame's messages, from [`TangentApp::hear_control`] until
    /// [`TangentApp::move_controls`] takes them.
    heard: Vec<Heard>,
    /// What the movement in hand has put off, which `settle_controls` pays.
    pub(super) owed: Owed,
    /// The device in each slot when the table was last written.
    slots: Vec<String>,
    /// The devices that were open in the last frame.
    open: Vec<String>,
    /// **One movement of a controller**, from the first value it sets until it
    /// has rested for [`REST`]: when the last one was, while it goes on.
    moved_at: Option<Instant>,
    /// While a person is assigning: what they have picked and turned.
    assigning: Option<Assigning>,
    /// An assignment was made and may still be made better by the same knob:
    /// its undo step is taken when it cannot be any more.
    owes_step: bool,
    /// The controls a hand moved in a plugin's window or in the Keys'.
    hands: Vec<Hand>,
    /// What a person sees of all this (`app_assign.rs`).
    pub(super) ui: super::app_assign::AssignUi,
}

/// **A hand on a control in a window that says each move of it** and never
/// that it is still there.
struct Hand {
    on: ControlName,
    /// Its last move.
    at: Instant,
    /// This move has not been looked at yet by [`TangentApp::note_the_presses`].
    new: bool,
    /// The press of the mouse it is part of, by its window and when it began.
    /// A hand that holds a knob still says nothing, and is there for as long
    /// as this press is.
    press: Option<(egui::ViewportId, f64)>,
}

impl Hand {
    fn is_there(&self, now: Instant) -> bool {
        self.press.is_some() || now.saturating_duration_since(self.at) < HAND
    }
}

impl Controls {
    /// **Whether a controller has something in hand**: from the first value it
    /// sets until it has rested for 600 ms.
    ///
    /// While it has, `commit_view_change` holds the frame's own commit back,
    /// as for any drag, or a key pressed meanwhile would keep the half-way
    /// state as a step of its own.
    pub(super) fn moving(&self) -> bool {
        self.moved_at.is_some()
    }

    /// **Whether what it has in hand is the tempo**, for which
    /// `retime_arrangement` puts off the save it makes at once otherwise: a
    /// sweep would be a save and an undo step a value. The door raises it
    /// before the first value, and `settle_controls` takes it down.
    pub(super) fn moves_tempo(&self) -> bool {
        self.owed.tempo
    }
}

// ── From the port to the doors ──────────────────────────────────────────────

impl TangentApp {
    /// **The table of what is assigned**, for the port's callback, which wakes
    /// the window by it, and for whoever withholds a message from the
    /// instruments and the take. The same one for the life of the app.
    pub fn control_table(&self) -> Arc<ControlTable> {
        self.controls.map.table()
    }

    /// **A message arrived**, from the device in slot `src`, played at `at_ns`
    /// on the host's clock. For every message, assigned or not: what nobody
    /// has assigned is not kept, unless a person is assigning. `waited` is of
    /// one that no frame came for: see [`Heard::waited`].
    pub fn hear_control(&mut self, src: u8, at_ns: i64, bytes: &[u8], waited: bool) {
        if self.controls.map.table().wakes(src, bytes) {
            self.controls.heard.extend(Heard::of(src, at_ns, bytes).map(|h| h.after_a_wait(waited)));
        }
    }

    /// **Do what the frame's messages come to**, once a frame, after the last
    /// of them.
    ///
    /// * While a person is assigning they say which knob is meant, and move
    ///   nothing. A knob taken in a plugin's own window is a control picked,
    ///   since no click in this app's windows can reach it.
    /// * While a question is on screen a press does nothing: Stop and Record
    ///   are not to be had behind "Save before closing?" with a key either.
    /// * What a hand holds goes on being the hand's.
    /// * What is set is one movement ([`Controls::moving`]) and is drawn by
    ///   the next frame, which this asks for.
    pub fn move_controls(&mut self, ctx: &egui::Context) {
        self.move_controls_at(ctx, Instant::now());
    }

    fn move_controls_at(&mut self, ctx: &egui::Context, now: Instant) {
        self.note_the_presses(ctx, now);
        if self.controls.assigning.is_some() {
            if let Some(touched) = self.take_touched_param() {
                self.pick_control(touched);
                ctx.request_repaint();
            }
        }
        if self.controls.heard.is_empty() {
            return;
        }
        let heard = std::mem::take(&mut self.controls.heard);
        // This frame is drawn already, and the mark of a knob that waits has
        // moved even when no control has.
        ctx.request_repaint();
        // Out of the app while it works: it reads the app through the doors.
        let mut brain = std::mem::take(&mut self.controls.brain);
        if self.controls.assigning.is_some() {
            let learnt = brain.learn(&self.controls.slots, &heard);
            self.controls.brain = brain;
            if let Some(l) = learnt {
                self.a_knob_was_meant(l);
            }
            return;
        }
        let assigned: Vec<&Assignment> = self.controls.map.iter().filter(|a| self.tenant_is_in(a)).collect();
        let slots = &self.controls.slots;
        let deeds = brain.frame(&assigned, slots, &heard, &|c| self.control_read(c));
        let is_turned = |a: &&&Assignment| {
            heard.iter().any(|h| {
                is_of(a.source, h.source())
                    && a.channel == h.channel
                    && slots.get(usize::from(h.device)).is_some_and(|d| same_port(&a.device, d))
            })
        };
        let turned: Vec<ControlName> = assigned.iter().filter(is_turned).map(|a| a.target).collect();
        self.controls.brain = brain;
        self.do_deeds(ctx, deeds, now);
        self.note_the_waiting(&turned, now);
    }

    /// **The deeds of one frame**, as one movement and one held batch: no
    /// door may commit half of it.
    ///
    /// Not `begin_one_moment`, whose release commits: the movement goes on
    /// after this frame and only [`Self::rest_controls`] ends it. The hold is
    /// taken off again here, on the one way out.
    fn do_deeds(&mut self, ctx: &egui::Context, deeds: Vec<Deed>, now: Instant) {
        let asked = self.question_up();
        let mut pressed = false;
        self.undo_hold = self.undo_hold.saturating_add(1);
        for deed in deeds {
            match deed {
                Deed::Set(c, v) => {
                    let done = !self.hand_is_on(&c, now) && self.control_set(&c, v);
                    let stands = if done { self.control_read(&c) } else { None };
                    self.controls.brain.landed(&c, stands);
                    if done {
                        self.controls.moved_at = Some(now);
                    }
                }
                Deed::Press(_) if asked => {}
                Deed::Press(c) => {
                    // Seen to go down as well, as under a key.
                    if let ControlName::Do(action) = c {
                        if let Some(button) = band_button(action) {
                            self.show_key_press(ctx, button);
                        }
                    }
                    pressed |= self.control_press(&c);
                }
            }
        }
        self.undo_hold = self.undo_hold.saturating_sub(1);
        // A press is a step of its own, unless something is in the middle of
        // one: then it is part of that, as a key pressed during a drag is.
        if pressed && !self.controls.moving() && !self.hand_carries() {
            self.undo_commit();
        }
    }

    /// Whether the plugin an assignment was made for stands in its bay, and
    /// `true` for one outside any bay. With another there it waits: the same
    /// number is another knob.
    pub(super) fn tenant_is_in(&self, a: &Assignment) -> bool {
        a.target.bay().is_none_or(|bay| self.plugin(bay) == Some(a.tenant.as_str()))
    }

    /// **A movement ends here**, once a frame and before the frame's own
    /// commit: when the controller has rested for 600 ms, all it did becomes
    /// one undo step and one save, the tempo's too (`settle_controls`). Until
    /// then this asks for the frame in which that will be so, because an idle
    /// window draws none.
    pub(super) fn rest_controls(&mut self, ctx: &egui::Context) {
        self.rest_controls_at(ctx, Instant::now());
    }

    fn rest_controls_at(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(last) = self.controls.moved_at else {
            return;
        };
        let left = REST.saturating_sub(now.saturating_duration_since(last));
        if left.is_zero() && !self.hand_carries() {
            self.end_movement();
            return;
        }
        // A hand in the middle of a drag commits at its release, and a step
        // now would cut that drag in two: looked at again in a moment.
        ctx.request_repaint_after(left.max(Duration::from_millis(50)));
    }

    /// **What the controller has in hand becomes one undo step**, now. For
    /// whatever cannot wait until it rests: an undo, another assignment.
    pub(super) fn end_movement(&mut self) {
        if self.controls.moved_at.take().is_some() {
            self.settle_controls();
            self.save_settings_soon();
        }
    }
}

// ── The hand ────────────────────────────────────────────────────────────────

impl TangentApp {
    /// **Whether a hand holds this control**, on whichever of its surfaces.
    /// The hand wins: two hands on one fader is a fader that shakes.
    fn hand_is_on(&self, c: &ControlName, now: Instant) -> bool {
        use crate::recorder_panel::Hit as B;
        use super::ArrDrag as D;
        let strip = |s, control| Some(ControlName::strip(self.strip_node(s), control));
        let band = self.grabbed.and_then(|g| match g.hit {
            B::SetTempo(_) => Some(ControlName::Tempo),
            B::SetMaster(_) => Some(ControlName::Master),
            B::SetVarispeed(_) => Some(ControlName::Pitch),
            B::SetFx(fx, _) => Some(ControlName::Fx(fx)),
            _ => None,
        });
        let header = self.arr_drag.and_then(|d| match d {
            D::Gain { lane, .. } => strip(lane.strip_ref(), StripControl::Gain),
            D::Send { lane, .. } => strip(crate::recorder::StripRef::Row(lane), StripControl::Send),
            D::HdrPan { lane, .. } => strip(crate::recorder::StripRef::Row(lane), StripControl::Pan),
            D::AutoDial { lane, param, .. } => self.curve_of(lane, param),
            _ => None,
        });
        let mixer = self.mixer_grab.and_then(|g| self.control_of_the_mixer(g.hit));
        let tempo = self.met_drag.then_some(ControlName::Tempo);
        let pad = self.drumpad_grab.as_ref().and_then(|g| {
            Some(ControlName::Pad {
                track: self.drumpad_track(),
                pad: u8::try_from(self.drumpad_sel).ok()?,
                knob: g.param,
            })
        });
        let window = self.controls.hands.iter().any(|h| h.on == *c && h.is_there(now));
        window || [band, header, mixer, tempo, pad].into_iter().flatten().any(|h| h == *c)
    }

    /// Which control a drag in the mixer is on, for the ones that are dragged.
    fn control_of_the_mixer(&self, hit: crate::mixer_panel::Hit) -> Option<ControlName> {
        use crate::mixer_panel::Hit as H;
        let node = self.strip_node(hit.column().strip_ref());
        match hit {
            H::Fader(_) => Some(ControlName::strip(node, StripControl::Gain)),
            H::Pan(_) => Some(ControlName::strip(node, StripControl::Pan)),
            H::Send(_) => Some(ControlName::strip(node, StripControl::Send)),
            H::SendLevel(col, k) => {
                self.strip_bus_send_at(col, k).map(|(_, send)| ControlName::Send { from: node, to: send.to })
            }
            H::RouteGain(_, k) => match self.settings.routes.from(node).get(k)?.1.target {
                crate::routing::Target::Node(to) => Some(ControlName::Route { from: node, to }),
                _ => None,
            },
            _ => None,
        }
    }

    /// **A hand moved something in a plugin's window or in the Keys'.** The
    /// other surfaces have a grab to ask; these say each move and no more.
    pub(super) fn note_the_hand(&mut self, action: &DialogAction) {
        let param = |bay, id| ControlName::Param { bay, id };
        let on = match *action {
            DialogAction::SetInsertParam { bay, id, .. } => [Some(param(bay, id)), None],
            DialogAction::SetInsertParamPair { bay, id_a, id_b, .. } => {
                [Some(param(bay, id_a)), Some(param(bay, id_b))]
            }
            DialogAction::SetKeysParam { slot, knob, .. } => {
                match (u8::try_from(self.keys_patch_of(slot)), u8::try_from(knob)) {
                    (Ok(sound), Ok(knob)) => {
                        [Some(ControlName::Keys { track: self.track_id_at(slot), sound, knob }), None]
                    }
                    _ => return,
                }
            }
            _ => return,
        };
        let at = Instant::now();
        self.controls.hands.retain(|h| h.is_there(at) && !on.contains(&Some(h.on)));
        self.controls.hands.extend(on.into_iter().flatten().map(|on| Hand { on, at, new: true, press: None }));
    }

    /// **Which press each of those hands is part of**, once a frame and in
    /// the frame they moved in: the mouse is down in one window at a time, and
    /// what moved in this frame moved under it.
    fn note_the_presses(&mut self, ctx: &egui::Context, now: Instant) {
        if self.controls.hands.is_empty() {
            return;
        }
        let windows: Vec<egui::ViewportId> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
        let down = |id| ctx.input_for(id, |i| i.pointer.press_start_time().filter(|_| i.pointer.primary_down()));
        let press = windows.into_iter().find_map(|id| Some((id, down(id)?)));
        for hand in &mut self.controls.hands {
            hand.press = if std::mem::take(&mut hand.new) { press } else { hand.press.filter(|p| Some(*p) == press) };
        }
        self.controls.hands.retain(|h| h.is_there(now));
    }
}

// ── What is assigned ────────────────────────────────────────────────────────

impl TangentApp {
    /// **The settings' lists, taken into use**: the copy the brain works
    /// from, and the table the other threads read.
    ///
    /// The settings are the truth, because it is them that a file is read
    /// into, a document's desk lands on and an undo puts back. So whatever
    /// writes one of the two lists there calls this, and nothing writes the
    /// copy. `controls_sentinel` holds that in the tests.
    pub(super) fn adopt_controls(&mut self) {
        let Controls { map, brain, assigning, .. } = &mut self.controls;
        map.app.clone_from(&self.settings.midi_controls);
        map.project.clone_from(&self.settings.desk_midi_controls);
        let is_there = |a: &Assignment| map.iter().any(|b| b.same_pair(a));
        brain.keep(is_there);
        if let Some(assigning) = assigning {
            if assigning.made().is_some_and(|a| !is_there(a)) {
                assigning.unmade();
                // Its knob is one for this control again. What it was known
                // by would keep it silent until another one is turned.
                brain.learn_anew();
            }
        }
        self.renew_the_control_table();
    }

    /// **The devices and their slots as they are now**, once a frame and after
    /// the ports: one that has just been opened has a slot, and what is
    /// assigned on it is not in the table yet. One that is not open any more
    /// keeps its slot, and the brain forgets where its knobs stood.
    pub(super) fn note_the_slots(&mut self) {
        let ports = self.ports.as_ref();
        let (open, slots) = ports.map(|p| (p.open_ports(), p.source_slots())).unwrap_or_default();
        if open != self.controls.open {
            let Controls { brain, slots, open: was, .. } = &mut self.controls;
            for gone in was.iter().filter(|d| !open.contains(d)) {
                if let Some(slot) = slots.iter().position(|s| s == gone).and_then(|s| u8::try_from(s).ok()) {
                    brain.lose(slot, gone);
                }
            }
            *was = open;
        }
        if slots != self.controls.slots {
            self.controls.slots = slots;
            self.renew_the_control_table();
        }
    }

    /// The table, written anew, for the lists and the slots as they are.
    fn renew_the_control_table(&mut self) {
        let Controls { map, brain, slots, assigning, .. } = &mut self.controls;
        map.publish(slots);
        // A knob nobody listens to is not heard, so where it stood is not
        // where it stands. While a person is assigning every one is heard.
        if assigning.is_none() {
            brain.listen_only_to(|slot, channel, source| {
                slots.get(usize::from(slot)).is_some_and(|device| {
                    map.iter().any(|a| a.channel == channel && same_port(&a.device, device) && is_of(a.source, source))
                })
            });
        }
    }

    /// **Another document, or the same one from the start**: no knob has hold
    /// of anything in it, what a knob did to the last one is no step of this
    /// one's, and nothing in it is picked.
    pub(super) fn forget_controls(&mut self) {
        self.controls.moved_at = None;
        self.controls.owed = Owed::default();
        self.controls.owes_step = false;
        self.controls.heard.clear();
        self.controls.hands.clear();
        self.controls.brain.forget();
        if let Some(assigning) = &mut self.controls.assigning {
            *assigning = Assigning::default();
        }
    }

    /// **Plugins were carried from bay to bay**, and what is assigned on them
    /// goes along. For the two gestures that carry them, once the plugins
    /// stand where they are going, and before the gesture's commit: an undo
    /// puts the list back with everything else, so it is not asked there.
    pub(super) fn controls_follow(&mut self, moves: &[BayRelabel]) {
        let plugins = &self.settings.plugins;
        self.settings
            .desk_midi_controls
            .relabel(moves, |bay| plugins.get(&bay).map(String::as_str));
        self.adopt_controls();
    }

    /// The copy and the settings are one, after every gesture of every test.
    #[cfg(test)]
    pub(super) fn controls_sentinel(&self) {
        assert!(
            self.controls.map.app == self.settings.midi_controls
                && self.controls.map.project == self.settings.desk_midi_controls,
            "a list of assignments was changed and not taken into use (`adopt_controls`)"
        );
    }

    /// **Change one of the lists**, saved and taken into use. Takes no undo
    /// step: the callers know when theirs is due.
    fn change_controls(&mut self, home: Home, change: impl FnOnce(&mut ControlList)) {
        // What the knobs did before this is a step of its own.
        self.end_movement();
        change(match home {
            Home::App => &mut self.settings.midi_controls,
            Home::Project => &mut self.settings.desk_midi_controls,
        });
        self.adopt_controls();
        self.save_settings_soon();
    }

    /// **Assign, or change how an assignment behaves**: its way and its
    /// range. The same knob on the same control is replaced. One undo step
    /// when it is the project's; the app's list is no part of a project and
    /// is not undone with one.
    pub fn assign_control(&mut self, mut a: Assignment) {
        self.settle_assignment();
        self.note_what_it_is_called(&mut a);
        self.change_controls(a.target.home(), |list| list.add(a));
        self.undo_commit();
    }

    /// **Take one assignment away.** One undo step, on the same terms.
    /// Answers whether it was there.
    pub fn unassign_control(&mut self, a: &Assignment) -> bool {
        self.settle_assignment();
        let mut was = false;
        self.change_controls(a.target.home(), |list| was = list.remove(a));
        self.undo_commit();
        was
    }

    /// **Take several away in one gesture**, which is one undo step.
    pub(super) fn unassign_all(&mut self, all: &[Assignment]) {
        self.settle_assignment();
        for a in all {
            self.change_controls(a.target.home(), |list| {
                list.remove(a);
            });
        }
        self.undo_commit();
    }

    /// **Take away the `nth` entry of a list that this build cannot read.**
    pub(super) fn unassign_unread(&mut self, home: Home, nth: usize) {
        self.settle_assignment();
        self.change_controls(home, |list| list.remove_unread(nth));
        self.undo_commit();
    }

    /// Everything on one control, for its badge and for Remove: those of the
    /// plugin that stands there, not the ones that wait for another.
    pub fn controls_on(&self, target: &ControlName) -> Vec<&Assignment> {
        self.controls.map.on(target).filter(|a| self.tenant_is_in(a)).collect()
    }

    /// **Where the knob stands while the control waits for it**, for the mark
    /// beside the control. See [`ControlBrain::waiting`].
    pub fn control_waiting(&self, target: &ControlName) -> Option<f32> {
        let any = self.controls.map.on(target).any(|a| self.tenant_is_in(a));
        any.then(|| self.controls.brain.waiting(target)).flatten()
    }
}

// ── Assigning ───────────────────────────────────────────────────────────────

impl TangentApp {
    /// **A person begins to assign.** From now on every knob is heard, and
    /// none moves anything.
    pub fn start_assigning(&mut self) {
        if self.controls.assigning.is_some() {
            return;
        }
        self.end_movement();
        self.controls.assigning = Some(Assigning::default());
        self.controls.brain.learn_anew();
        self.control_table().set_learning(true);
    }

    /// **And is done.** The knobs have been turned for another reason than to
    /// move something, so none has hold of its control.
    pub fn stop_assigning(&mut self) {
        if self.controls.assigning.take().is_none() {
            return;
        }
        self.settle_assignment();
        self.control_table().set_learning(false);
        self.controls.heard.clear();
        self.controls.brain.forget();
        self.renew_the_control_table();
    }

    /// What is picked and what was turned, while a person is assigning.
    pub fn assigning(&self) -> Option<&Assigning> {
        self.controls.assigning.as_ref()
    }

    /// **A control was clicked while assigning.** The knob that was turned
    /// last goes on it, if one waits for a control, or else the next one that
    /// is turned.
    pub fn pick_control(&mut self, target: ControlName) {
        self.settle_assignment();
        self.controls.ui.missed = false;
        let Some(assigning) = &mut self.controls.assigning else {
            return;
        };
        match assigning.pick(target) {
            Some(l) => self.give_control(l, target),
            // The same knob again is a knob for this one.
            None => self.controls.brain.learn_anew(),
        }
    }

    fn a_knob_was_meant(&mut self, l: Learnt) {
        // What a press on something dark had to be told is answered by now.
        self.controls.ui.missed = false;
        let target = self.controls.assigning.as_mut().and_then(|a| a.turn(l.clone()));
        if let Some(target) = target {
            self.give_control(l, target);
        }
    }

    /// **Put a knob on the picked control**, or put the same one on it again
    /// now that more is known of it: that takes the place of the first guess.
    fn give_control(&mut self, l: Learnt, target: ControlName) {
        // Out of the pick while it is made again: a list without it is no
        // sign that somebody took it away.
        let made = self.controls.assigning.as_mut().and_then(Assigning::unmade);
        let tenant = target.bay().map(|bay| self.plugin(bay).unwrap_or_default().to_owned());
        let way = way_for(l.way, self.sort_of_control(&target))
            // An empty bay has nothing to assign.
            .filter(|_| tenant.as_ref().is_none_or(|t| !t.is_empty()));
        let next = way.map(|way| {
            let mut next = Assignment::new(l.device, l.channel, l.source, target, way);
            next.tenant = tenant.unwrap_or_default();
            // The range somebody set stays when the knob is assigned again.
            let was = made.as_ref().or_else(|| self.controls.map.on(&target).find(|a| a.same_pair(&next)));
            if let Some(was) = was {
                (next.from, next.to, next.extra) = (was.from, was.to, was.extra.clone());
            }
            self.note_what_it_is_called(&mut next);
            next
        });
        self.change_controls(target.home(), |list| {
            // Gone when it is refused after all, and when the knob turned
            // out to be a pair and is called something else.
            if let Some(made) = made.filter(|m| !next.as_ref().is_some_and(|n| n.same_pair(m))) {
                list.remove(&made);
            }
            if let Some(next) = next.clone() {
                list.add(next);
            }
        });
        self.controls.owes_step = true;
        if let Some(assigning) = &mut self.controls.assigning {
            match next {
                Some(next) => assigning.done(next),
                None => assigning.refuse(),
            }
        }
    }

    /// **The assignment in hand is final**, so it is an undo step now: one,
    /// however often its knob was turned to tell what it is. Whatever else
    /// changes a list begins with this, or the two would be one step.
    fn settle_assignment(&mut self) {
        if std::mem::take(&mut self.controls.owes_step) {
            self.undo_commit();
        }
    }

    /// Whether it is a level, a switch or something that is done.
    pub(super) fn sort_of_control(&self, c: &ControlName) -> Sort {
        match c {
            // Two of the actions are switches: they are on or off.
            ControlName::Do(Action::Metronome | Action::Snap) | ControlName::Bypass(_) => Sort::Switch,
            ControlName::Do(_) | ControlName::PresetNext(_) | ControlName::PresetPrev(_) => Sort::Action,
            ControlName::Strip(_, control) => match control {
                StripControl::Gain | StripControl::Pan | StripControl::Send => Sort::Level,
                StripControl::Mute
                | StripControl::Solo
                | StripControl::Arm
                | StripControl::Phase
                | StripControl::Mono
                | StripControl::Theory
                | StripControl::Folder => Sort::Switch,
            },
            ControlName::Param { bay, id } => {
                if self.param_positions(*bay, *id) == 2 {
                    Sort::Switch
                } else {
                    Sort::Level
                }
            }
            ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel
            | ControlName::Send { .. }
            | ControlName::Route { .. }
            | ControlName::Keys { .. }
            | ControlName::Pad { .. } => Sort::Level,
        }
    }
}

#[cfg(test)]
#[path = "app_controls_tests.rs"]
mod gesture_tests;

#[cfg(test)]
mod tests {
    use super::super::tests::headless;
    use super::*;
    use crate::control_name::{ControlName, Source, StripControl, Way};
    use crate::desk_id::{Node, Rack, SeatBay};
    use crate::host::Caps;

    /// Bites: without asking the table, the first message was kept.
    #[test]
    fn a_message_nobody_assigned_is_not_kept() {
        let (ctx, mut app) = headless(Caps::DESKTOP);
        app.hear_control(0, 1, &[0xB0, 21, 5], false);
        assert!(app.controls.heard.is_empty(), "nothing is assigned, and a message was kept");
        app.control_table().fill([(0, 0, Source::Cc(21))]);
        app.hear_control(0, 2, &[0xB0, 21, 6], false);
        app.hear_control(0, 3, &[0xB0, 22, 6], false);
        app.hear_control(1, 4, &[0xB0, 21, 6], false);
        assert_eq!(app.controls.heard.iter().map(|h| h.at_ns).collect::<Vec<_>>(), [2]);
        app.move_controls(&ctx);
        assert!(app.controls.heard.is_empty(), "the next frame would hear it again");
    }

    /// Bites: with any plugin taken for the tenant, it did not wait.
    #[test]
    fn an_assignment_waits_while_another_plugin_is_in_its_bay() {
        let (_ctx, mut app) = headless(Caps::DESKTOP);
        let bay = SeatBay::new(Node::Master, Rack::Chain(0), 0);
        app.settings.plugins.clear();
        let mut a = Assignment::new("Knobs", 0, Source::Cc(21), ControlName::Param { bay, id: 3 }, Way::Pickup);
        a.tenant = "@tangent-amp".into();
        assert!(!app.tenant_is_in(&a), "the bay is empty");
        app.settings.plugins.insert(bay, "@tangent-tape".into());
        assert!(!app.tenant_is_in(&a), "another plugin is there");
        app.settings.plugins.insert(bay, "@tangent-amp".into());
        assert!(app.tenant_is_in(&a));
        a.target = ControlName::Strip(Node::Click, StripControl::Mute);
        assert!(app.tenant_is_in(&a), "a strip has no plugin to wait for");
    }
}
