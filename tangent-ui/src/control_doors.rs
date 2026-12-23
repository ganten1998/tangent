//! **One control, by its name, from outside the hand**: read it, set it,
//! press it, say it (`docs/design/midi-assign.md`).
//!
//! The panels' own doors were made for a hand. They spread a move over the
//! selected tracks, read Alt and Shift, toggle where a controller sets, and
//! take an undo step when the button comes up. These do none of that:
//!
//! * **One control moves**, the named one, whatever is selected and whatever
//!   key is down.
//! * **A set is absolute.** Setting a switch to where it is does nothing.
//! * **No undo step and no save at once.** One movement is one step, and only
//!   the caller knows when it is over (`app_controls.rs`), so it says so with
//!   [`TangentApp::settle_controls`]. The trailing save, `save_settings_soon`,
//!   is the only one to use on the way.
//! * **A control that is not there answers so**: a track that is gone, an
//!   empty bay, a pan on a strip without one. Nothing is made for it.
//!
//! Every match over [`ControlName`] here is written out, with no catch-all
//! arm, so a new kind of name does not compile until it has its doors.

use super::{plugin_display_name, AutoLane, TangentApp, EXPERIMENTAL_SUFFIX};
use crate::automation::AutoParam;
use crate::control_name::{Action, Assignment, ControlName, PadKnob, StripControl};
use crate::desk_id::{Node, Rack, SeatBay, TrackId};
use crate::dialogs::{self, KEYS_PARAMS, KEYS_PATCHES};
use crate::mixer_panel::Hit as DeskHit;
use crate::ports::BuiltinFaceParam;
use crate::recorder::{self, Column, StripRef};
use crate::recorder_panel::{self, Fx, Hit as BandHit};
use crate::routing::Target;
use crate::settings::StripSwitch;

/// **What a movement still owes the document.** Each is something a hand's
/// gesture writes down as it ends, put off here from the first value until
/// [`TangentApp::settle_controls`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Owed {
    /// The tempo moved, and the clips with it. `retime_arrangement` leaves its
    /// save until this is paid, as it does for a hand on the dial: it is up
    /// BEFORE the first value goes through.
    pub(super) tempo: bool,
    /// Points were written into an armed automation row.
    pub(super) curves: bool,
    /// A drum pad's knob moved. The kits are a file of their own.
    kits: bool,
}

/// How far behind the playhead a marker has to be for "previous" to mean it
/// while the song rolls. Without it the second press would find the marker it
/// has just gone to, again and again.
const MARKER_GRACE_S: f64 = 0.5;

/// Two places nearer than this are one place: the playhead stands ON the
/// marker it was sent to.
const SAME_PLACE_S: f64 = 1.0e-3;

/// A switch's place on the 0 to 1 travel every control has here.
const fn throw(on: bool) -> f32 {
    if on {
        1.0
    } else {
        0.0
    }
}

/// The nearest place a control with `steps` positions can stand in, as the
/// faces count them. Fewer than two is a control without steps.
fn on_a_step(v: f32, steps: i32) -> f32 {
    if steps < 2 {
        return v;
    }
    let last = (steps - 1) as f32;
    (v * last).round() / last
}

/// A name in the middle of a sentence. "Treble" is a word and "HPF" is not,
/// and only a word loses its capital.
fn inside(name: &str) -> String {
    let mut letters = name.chars();
    match (letters.next(), letters.next()) {
        (Some(a), Some(b)) if b.is_lowercase() => a.to_lowercase().chain(name.chars().skip(1)).collect(),
        _ => name.to_owned(),
    }
}

/// A unit's name in a sentence. The voices' are drawn in capitals on their
/// panels, and a list in capitals shouts.
pub(super) fn unit_words(path: &str) -> String {
    let name = plugin_display_name(path);
    let name = name.strip_suffix(EXPERIMENTAL_SUFFIX).unwrap_or(name);
    let Some(own) = name.strip_prefix("TANGENT ") else {
        return name.to_owned();
    };
    if own.chars().any(|c| !c.is_ascii_uppercase()) {
        return format!("Tangent {own}");
    }
    let (first, rest) = own.split_at(own.len().min(1));
    format!("Tangent {first}{}", rest.to_lowercase())
}

fn action_words(action: Action) -> &'static str {
    match action {
        Action::Play => "Play",
        Action::Stop => "Stop",
        Action::Pause => "Pause",
        Action::Record => "Record",
        Action::Tap => "Tap tempo",
        Action::Metronome => "Metronome",
        Action::MarkerNext => "Next marker",
        Action::MarkerPrev => "Previous marker",
        Action::TransposeUp => "Transpose up",
        Action::TransposeDown => "Transpose down",
        Action::Snap => "Snap to the grid",
    }
}

fn fx_words(fx: Fx) -> &'static str {
    match fx {
        Fx::Reverb => "Reverb",
        Fx::Delay => "Delay",
        Fx::Chorus => "Chorus",
        Fx::Phaser => "Phaser",
        Fx::Hpf => "High-pass filter",
        Fx::Lpf => "Low-pass filter",
        Fx::Gain => "Gain into the limiter",
        Fx::Limiter => "Limiter",
    }
}

fn strip_words(control: StripControl) -> &'static str {
    match control {
        StripControl::Gain => "volume",
        StripControl::Pan => "pan",
        StripControl::Send => "send to the effects",
        StripControl::Mute => "mute",
        StripControl::Solo => "solo",
        StripControl::Arm => "record arm",
        StripControl::Phase => "polarity",
        StripControl::Mono => "mono",
        StripControl::Theory => "notes to the theory view",
        StripControl::Folder => "folder open",
    }
}

fn pad_words(knob: PadKnob) -> &'static str {
    match knob {
        PadKnob::Gain => "volume",
        PadKnob::Pan => "pan",
        PadKnob::Tune => "tune",
    }
}

/// The band's own button for an action, if it has one: what is pressed, and
/// what is seen to go down (`show_key_press`).
pub(super) fn band_button(action: Action) -> Option<BandHit> {
    match action {
        Action::Play => Some(BandHit::Play),
        Action::Stop => Some(BandHit::Stop),
        Action::Pause => Some(BandHit::Pause),
        Action::Record => Some(BandHit::Record),
        Action::Tap => Some(BandHit::TapTempo),
        Action::Metronome
        | Action::MarkerNext
        | Action::MarkerPrev
        | Action::TransposeUp
        | Action::TransposeDown
        | Action::Snap => None,
    }
}

impl TangentApp {
    /// **Where the control stands**, 0 to 1 on its own travel: a fader by its
    /// position, a pan with its centre at 0.5, the tempo as its knob shows it,
    /// a switch at 0 or 1, a stepped parameter at its step.
    ///
    /// `None`: it is not there now, or it is an action, which has no value.
    /// The metronome and the arrangement's snap are named with the actions and
    /// are switches, so they read 0 or 1 and can be set. What the control IS
    /// and not what a curve is making of it.
    ///
    /// **It is where the control came to stand, not what it was sent.** The
    /// tempo stands on whole beats, the varispeed holds on to its centre and a
    /// stepped parameter to its steps. So a run of steps smaller than those
    /// has to be added up by whoever makes them: read back after each, it
    /// would never leave.
    pub fn control_read(&self, c: &ControlName) -> Option<f32> {
        match *c {
            ControlName::Do(action) => self.action_read(action),
            ControlName::Tempo => Some(recorder_panel::tempo_knob_position(self.tempo_bpm())),
            ControlName::Master => self.strip_read(Node::Master, StripControl::Gain),
            ControlName::Pitch => Some(self.settings.varispeed.pos()),
            ControlName::Fx(fx) => Some(self.fx_value(fx)),
            ControlName::MetLevel => self.strip_read(Node::Click, StripControl::Gain),
            ControlName::Strip(node, control) => self.strip_read(node, control),
            ControlName::Send { from, to } => self.named_send(from, to).map(|(_, level)| level),
            ControlName::Route { from, to } => self.named_route(from, to).map(|(_, level)| level),
            ControlName::Param { bay, id } => self.param_read(bay, id),
            ControlName::Bypass(bay) => self.bay_filled(bay).then(|| throw(self.bay_bypassed(bay))),
            ControlName::PresetNext(_) | ControlName::PresetPrev(_) => None,
            ControlName::Keys { track, sound, knob } => {
                let (row, at) = self.keys_knob(track, sound, knob)?;
                let kept = self.row(row)?.keys.params.get(at).copied()?;
                Some(kept.clamp(0.0, 1.0) as f32)
            }
            ControlName::Pad { track, pad, knob } => {
                let params = &self.filled_pad(track, pad)?.params;
                let (lo, hi) = knob.range();
                let v = match knob {
                    PadKnob::Gain => params.gain,
                    PadKnob::Pan => params.pan,
                    PadKnob::Tune => params.tune,
                };
                Some(((v - lo) / (hi - lo)).clamp(0.0, 1.0))
            }
        }
    }

    /// **Put the control at `v`**, 0 to 1 and clamped to that. A switch is on
    /// from 0.5 up. Answers whether it was allowed to, so a value it already
    /// had is `true`.
    ///
    /// `false`, without a word: it is not there, a frozen track holds it (what
    /// is in the rack, for the desk of a frozen track is live), its tempo is
    /// held (`band_refuses`), a curve has it (`face_param_automated`, and with
    /// no window open the document's own), a plugin of somebody else's has no
    /// place left for it (`hosted_param_set`) or it is an action, which is only
    /// ever pressed. A sweep would say a refusal a hundred times. An armed
    /// automation row is written, as a header's dial writes it. A window that
    /// shows the control follows.
    pub fn control_set(&mut self, c: &ControlName, v: f32) -> bool {
        if !v.is_finite() {
            return false;
        }
        let v = v.clamp(0.0, 1.0);
        match *c {
            ControlName::Do(action) => self.action_set(action, v >= 0.5),
            ControlName::Tempo => self.tempo_set(v),
            // The desk's fader and not the band's knob, which are one number:
            // only the desk's road keeps the master's base node beside it.
            ControlName::Master => self.strip_set(Node::Master, StripControl::Gain, v),
            ControlName::Pitch => self.band_set(BandHit::SetVarispeed(v)),
            ControlName::Fx(fx) => self.band_set(BandHit::SetFx(fx, v)),
            ControlName::MetLevel => self.strip_set(Node::Click, StripControl::Gain, v),
            ControlName::Strip(node, control) => self.strip_set(node, control, v),
            ControlName::Send { from, to } => self.named_send(from, to).is_some_and(|(hit, _)| self.level_set(hit, v)),
            ControlName::Route { from, to } => {
                self.named_route(from, to).is_some_and(|(hit, _)| self.level_set(hit, v))
            }
            ControlName::Param { bay, id } => self.param_set(bay, id, v),
            ControlName::Bypass(bay) => self.bypass_set(bay, v >= 0.5),
            ControlName::PresetNext(_) | ControlName::PresetPrev(_) => false,
            ControlName::Keys { track, sound, knob } => self.keys_set(track, sound, knob, v),
            ControlName::Pad { track, pad, knob } => self.pad_set(track, pad, knob, v),
        }
    }

    /// **Press it**: a switch goes over, a stepped parameter goes one step on
    /// and round, an action is done. Answers whether anything happened, so a
    /// level is always `false`.
    ///
    /// A press is an undo step where it is pressed, as a click on the same
    /// switch is. Under a movement that is not over it becomes part of that
    /// one: two steps would keep the half-way state between them.
    pub fn control_press(&mut self, c: &ControlName) -> bool {
        match *c {
            ControlName::Do(action) => self.action_press(action),
            ControlName::Strip(_, control) => match control {
                StripControl::Gain | StripControl::Pan | StripControl::Send => false,
                StripControl::Mute
                | StripControl::Solo
                | StripControl::Arm
                | StripControl::Phase
                | StripControl::Mono
                | StripControl::Theory
                | StripControl::Folder => self.press_over(c),
            },
            ControlName::Bypass(_) => self.press_over(c),
            ControlName::Param { bay, id } => self.param_press(bay, id),
            ControlName::PresetNext(bay) => self.tie_presets(bay, 1),
            ControlName::PresetPrev(bay) => self.tie_presets(bay, -1),
            ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel
            | ControlName::Send { .. }
            | ControlName::Route { .. }
            | ControlName::Keys { .. }
            | ControlName::Pad { .. } => false,
        }
    }

    /// **What a person calls it**: "Bass, volume", "Tangent Amp on Guitar,
    /// treble", "Play". For the list and for a screen reader. A control that
    /// is not there is named as well as it can be, since the list holds the
    /// ones that wait.
    ///
    /// A plugin's control is named by what stands in the bay NOW. An
    /// assignment knows better whose it is: [`TangentApp::assignment_words`].
    pub fn control_words(&self, c: &ControlName) -> String {
        self.words_with(c, c.bay().and_then(|bay| self.plugin(bay)))
    }

    /// **What an assignment moves, in words**: the unit it was made for, also
    /// while another one stands in its bay.
    pub fn assignment_words(&self, a: &Assignment) -> String {
        let unit = Some(a.tenant.as_str()).filter(|t| !t.is_empty());
        match a.target {
            ControlName::Param { bay, id } if !a.called.is_empty() && self.param_title(bay, id, unit).is_none() => {
                format!("{}, {}", self.bay_words(bay, unit), inside(&a.called))
            }
            _ => self.words_with(&a.target, unit),
        }
    }

    /// Write down what the plugin calls the control, for when it is not there
    /// to ask. What was written before stays while it is away.
    pub(super) fn note_what_it_is_called(&self, a: &mut Assignment) {
        if let ControlName::Param { bay, id } = a.target {
            if let Some(name) = self.param_title(bay, id, Some(a.tenant.as_str())) {
                a.called = name.to_owned();
            }
        }
    }

    /// **The movement is over**: what it put off is written down and all of it
    /// is one undo step. For a movement that changed nothing it is no step at
    /// all.
    pub(super) fn settle_controls(&mut self) {
        let owed = std::mem::take(&mut self.controls.owed);
        if owed.kits {
            self.drumpad_save();
        }
        if owed.tempo || owed.curves {
            self.arr_save_edits();
        } else {
            self.undo_commit();
        }
    }

    /// **One step along a unit's presets**, forward or back, on the road its
    /// window's arrows take (`preset_step`), so that a pad and a click walk
    /// one list and one Cmd+Z takes back either's run. The window may be shut.
    ///
    /// Not the FM instrument's patches and the drum pad's kits: those steps go
    /// through what their own window shows.
    fn tie_presets(&mut self, bay: SeatBay, by: i32) -> bool {
        let unit = self.preset_unit(bay).filter(|u| ![dialogs::BUILTIN_PATH, dialogs::DRUMPAD_PATH].contains(&u.as_str()));
        if unit.is_none() || !self.bay_filled(bay) || self.bay_frozen(bay) {
            return false;
        }
        self.step_soon(bay, by);
        true
    }

    // ── What is pressed ──────────────────────────────────────────────────

    /// After a press: its undo step, unless a movement is under way, which
    /// takes the press along.
    fn settle_press(&mut self) {
        if !self.controls.moving() {
            self.settle_controls();
        }
    }

    /// Throw a switch to its other side.
    fn press_over(&mut self, c: &ControlName) -> bool {
        let Some(now) = self.control_read(c) else {
            return false;
        };
        let done = self.control_set(c, throw(now < 0.5));
        if done {
            self.settle_press();
        }
        done
    }

    fn action_press(&mut self, action: Action) -> bool {
        match action {
            Action::Play | Action::Stop | Action::Pause | Action::Record => {
                band_button(action).is_some_and(|hit| self.transport_press(hit))
            }
            Action::Tap => {
                if self.band_refuses(BandHit::TapTempo) {
                    return false;
                }
                // Under a movement the tapped tempo waits for its end too.
                self.controls.owed.tempo |= self.controls.moving();
                self.apply_recorder_hit(BandHit::TapTempo);
                self.settle_press();
                true
            }
            Action::Metronome | Action::Snap => self.press_over(&ControlName::Do(action)),
            Action::MarkerNext => self.marker_press(true),
            Action::MarkerPrev => self.marker_press(false),
            Action::TransposeUp => self.transpose_press(1),
            Action::TransposeDown => self.transpose_press(-1),
        }
    }

    /// The transport's buttons ask the host, and what it does with them is
    /// its own to say. They change nothing of the document, so no step.
    fn transport_press(&mut self, hit: BandHit) -> bool {
        if self.band_refuses(hit) {
            return false;
        }
        self.apply_recorder_hit(hit);
        true
    }

    /// Go to the nearest marker on one side of the playhead. The list is in
    /// the order they were made, so the nearest is looked for.
    fn marker_press(&mut self, next: bool) -> bool {
        // Nothing to play with is nothing to move the playhead of.
        if self.band_refuses(BandHit::Play) {
            return false;
        }
        let at = self.playhead_s();
        let behind = if self.recorder.playing { MARKER_GRACE_S } else { SAME_PLACE_S };
        let places = self.arrangement.markers.iter().enumerate().map(|(i, m)| (i, m.at_s.max(0.0)));
        let to = if next {
            places.filter(|(_, s)| *s > at + SAME_PLACE_S).min_by(|a, b| a.1.total_cmp(&b.1))
        } else {
            places.filter(|(_, s)| *s < at - behind).max_by(|a, b| a.1.total_cmp(&b.1))
        };
        let Some((i, _)) = to else {
            return false;
        };
        self.arr_locate_marker(i);
        true
    }

    /// One semitone, if every note can come along (`transpose_by`).
    fn transpose_press(&mut self, by: i64) -> bool {
        let was = self.settings.transpose;
        self.transpose_by(by);
        let moved = self.settings.transpose != was;
        if moved {
            self.settle_press();
        }
        moved
    }

    // ── The two switches among the actions ───────────────────────────────

    fn action_read(&self, action: Action) -> Option<f32> {
        match action {
            Action::Metronome => Some(throw(self.settings.metronome_on)),
            Action::Snap => Some(throw(self.settings.arr_snap)),
            Action::Play
            | Action::Stop
            | Action::Pause
            | Action::Record
            | Action::Tap
            | Action::MarkerNext
            | Action::MarkerPrev
            | Action::TransposeUp
            | Action::TransposeDown => None,
        }
    }

    fn action_set(&mut self, action: Action, on: bool) -> bool {
        let switch = match action {
            Action::Metronome => &mut self.settings.metronome_on,
            Action::Snap => &mut self.settings.arr_snap,
            Action::Play
            | Action::Stop
            | Action::Pause
            | Action::Record
            | Action::Tap
            | Action::MarkerNext
            | Action::MarkerPrev
            | Action::TransposeUp
            | Action::TransposeDown => return false,
        };
        if *switch != on {
            *switch = on;
            self.save_settings_soon();
        }
        true
    }

    // ── The band ─────────────────────────────────────────────────────────

    fn band_set(&mut self, hit: BandHit) -> bool {
        if self.band_refuses(hit) {
            return false;
        }
        self.apply_recorder_hit(hit);
        true
    }

    /// The tempo's dial, on whole beats as under a hand. Every clip is moved
    /// with it, and `retime_arrangement` writes the document at once unless a
    /// drag is on: the flag goes up before the first value for that reason.
    fn tempo_set(&mut self, v: f32) -> bool {
        let hit = BandHit::SetTempo(recorder_panel::knob_to_tempo(v));
        if self.band_refuses(hit) {
            return false;
        }
        if hit != BandHit::SetTempo(self.tempo_bpm()) {
            self.controls.owed.tempo = true;
            self.apply_recorder_hit(hit);
        }
        true
    }

    // ── The desk ─────────────────────────────────────────────────────────

    /// The column a node's strip stands in now. None for a track that is gone
    /// and for an empty slot, whose strip is a plus sign; and none for the
    /// drum bus and the effects return, which have settings and no strip
    /// anybody can see.
    fn strip_column(&self, node: Node) -> Option<Column> {
        match node {
            Node::Track(id) => self.row_of(id).filter(|row| self.channel_used(*row)).map(Column::Track),
            Node::Click => Some(Column::Click),
            Node::Master => Some(Column::Master),
            Node::Drums | Node::Fx => None,
        }
    }

    /// **The desk's own control behind a strip's word**, or `None` where that
    /// strip has none. The one place that says which strip has what, and it
    /// says what `mixer_panel::Layout` draws.
    fn strip_hit(&self, node: Node, control: StripControl) -> Option<DeskHit> {
        let col = self.strip_column(node)?;
        let row = col.row();
        // A folder and a bus take no input: there is nothing to record and no
        // notes to show.
        let takes_input = row.is_some_and(|r| !self.is_folder(r) && !self.is_bus(r));
        match control {
            StripControl::Gain => Some(DeskHit::Fader(col)),
            StripControl::Pan => row.map(|_| DeskHit::Pan(col)),
            StripControl::Send => row.map(|_| DeskHit::Send(col)),
            StripControl::Mute => Some(DeskHit::Mute(col)),
            StripControl::Solo => Some(DeskHit::Solo(col)),
            StripControl::Arm => takes_input.then_some(DeskHit::Arm(col)),
            StripControl::Theory => takes_input.then_some(DeskHit::ToTheory(col)),
            // Neither means anything on the sum of everything.
            StripControl::Phase => (col != Column::Master).then_some(DeskHit::Phase(col)),
            StripControl::Mono => (col == Column::Master).then_some(DeskHit::Mono(col)),
            StripControl::Folder => row.filter(|r| self.is_folder(*r)).map(|_| DeskHit::Folder(col)),
        }
    }

    fn strip_read(&self, node: Node, control: StripControl) -> Option<f32> {
        let strip = self.strip_hit(node, control)?.column().strip_ref();
        let row = strip.row();
        let switch = |w: StripSwitch| throw(self.settings.strip_switch(strip, w));
        Some(match control {
            StripControl::Gain => recorder::gain_to_fader(match strip {
                StripRef::Row(r) => self.row(r)?.gain,
                StripRef::Drums => self.settings.drums_gain,
                StripRef::Click => self.settings.metronome_gain,
                StripRef::Fx => self.settings.fx_return_gain,
                StripRef::Master => self.settings.master_gain,
            } as f32),
            StripControl::Pan => ((self.channel_pan(row?) + 1.0) * 0.5).clamp(0.0, 1.0),
            StripControl::Send => self.settings.strip_send(strip).clamp(0.0, 1.0) as f32,
            StripControl::Mute => switch(StripSwitch::Mute),
            StripControl::Solo => switch(StripSwitch::Solo),
            StripControl::Phase => switch(StripSwitch::Phase),
            StripControl::Arm => throw(self.is_armed(row?)),
            StripControl::Theory => throw(self.to_theory(row?)),
            StripControl::Mono => throw(self.settings.master_mono),
            StripControl::Folder => throw(!self.folder_shut(row?)),
        })
    }

    fn strip_set(&mut self, node: Node, control: StripControl, v: f32) -> bool {
        let Some(hit) = self.strip_hit(node, control) else {
            return false;
        };
        let on = v >= 0.5;
        let there = self.strip_read(node, control) == Some(throw(on));
        let strip = hit.column().strip_ref();
        let row = strip.row();
        match control {
            StripControl::Gain | StripControl::Pan | StripControl::Send => return self.level_set(hit, v),
            // From here on they are switches, and one that stands there
            // already is left alone: no save, no point on a curve.
            StripControl::Mute
            | StripControl::Solo
            | StripControl::Phase
            | StripControl::Arm
            | StripControl::Theory
            | StripControl::Mono
            | StripControl::Folder
                if there =>
            {
                return true
            }
            StripControl::Mute => {
                // Before the switch goes over, because it writes the other
                // side of where the mute stands.
                self.record_automation_move(hit, v);
                self.settings.set_strip_switch(strip, StripSwitch::Mute, on);
                self.auto_sync_base(hit);
                self.write_armed_hit(hit, throw(on));
            }
            StripControl::Solo => self.settings.set_strip_switch(strip, StripSwitch::Solo, on),
            StripControl::Phase => self.settings.set_strip_switch(strip, StripSwitch::Phase, on),
            StripControl::Arm => {
                let mut armed = self.armed_rows();
                armed.retain(|r| Some(*r) != row);
                armed.extend(row.filter(|_| on));
                self.set_armed_rows(&armed);
            }
            StripControl::Theory => {
                if let Some(r) = row.and_then(|r| self.row_mut(r)) {
                    r.theory = on;
                }
            }
            StripControl::Mono => self.settings.master_mono = on,
            StripControl::Folder => {
                if let Some(r) = row.and_then(|r| self.row_mut(r)) {
                    r.shut = !on;
                }
                self.desk_index_dirty();
            }
        }
        self.save_settings_soon();
        true
    }

    /// **A level of the desk, alone**: past the door that spreads a move over
    /// the selected tracks.
    fn level_set(&mut self, hit: DeskHit, v: f32) -> bool {
        self.apply_mixer_hit_one(hit, v);
        self.write_armed_hit(hit, v);
        true
    }

    /// The send from one strip to a bus, and its level. The one after the
    /// fader where a strip has two to the same bus. A send that was taken
    /// away is not there: taking it away was somebody's gesture.
    fn named_send(&self, from: Node, to: Node) -> Option<(DeskHit, f32)> {
        let col = self.strip_column(from)?;
        let sends = self.strip_bus_sends(StripRef::Row(col.row()?));
        let k = sends
            .iter()
            .position(|s| s.to == to && !s.pre)
            .or_else(|| sends.iter().position(|s| s.to == to))?;
        Some((DeskHit::SendLevel(col, k), sends[k].level.clamp(0.0, 1.0) as f32))
    }

    /// The route from one strip into another, and its level.
    fn named_route(&self, from: Node, to: Node) -> Option<(DeskHit, f32)> {
        let col = self.strip_column(from)?;
        col.row()?;
        let routes = self.settings.routes.from(from);
        let (k, (_, route)) = routes.iter().enumerate().find(|(_, (_, r))| r.target == Target::Node(to))?;
        Some((DeskHit::RouteGain(col, k), route.gain))
    }

    // ── What is written into an armed automation row ─────────────────────

    fn write_armed_hit(&mut self, hit: DeskHit, v: f32) {
        if let Some((lane, param)) = self.auto_row_of_hit(hit) {
            self.write_armed(lane, param, v);
        }
    }

    /// The point a header's dial would write, without the undo step it takes
    /// for each: that one is the movement's.
    fn write_armed(&mut self, lane: AutoLane, param: AutoParam, v: f32) {
        if self.auto_point_if_armed(lane, param, f64::from(v)) {
            self.clips_dirty = true;
            self.desk_index_dirty();
            self.controls.owed.curves = true;
        }
    }

    // ── What is in the rack ──────────────────────────────────────────────

    /// A plugin stands in the bay, on a track the desk still holds.
    fn bay_filled(&self, bay: SeatBay) -> bool {
        self.plugin(bay).is_some() && self.bay_on_desk(bay)
    }

    /// Whether the bay's track is frozen, so what its rack does is already in
    /// the file it plays.
    pub(super) fn bay_frozen(&self, bay: SeatBay) -> bool {
        bay.seat.node.track().is_some_and(|id| self.track_frozen(id))
    }

    pub(super) fn track_frozen(&self, id: TrackId) -> bool {
        self.row_of(id).is_some_and(|row| self.lane_frozen(row).is_some())
    }

    /// **One of this app's own units' knobs**, window open or not: the face
    /// the host pushes for every loaded unit. Only while the face is the one
    /// of the unit in the bay, for they arrive a frame apart.
    ///
    /// A plugin from somebody else has no face here: its parameters are the
    /// host's to read and to move (`app_hosted.rs`).
    fn unit_param(&self, bay: SeatBay, id: u32) -> Option<&BuiltinFaceParam> {
        let unit = self.plugin(bay).filter(|_| self.bay_on_desk(bay))?;
        let face = self.bay_face(bay).filter(|f| f.path == unit)?;
        face.params.iter().find(|p| p.id == id)
    }

    fn param_read(&self, bay: SeatBay, id: u32) -> Option<f32> {
        if self.is_hosted_bay(bay) {
            self.hosted_param_read(bay, id)
        } else {
            self.unit_param(bay, id).map(|p| p.value)
        }
    }

    /// How many positions the knob has, whoever made the plugin, as the faces
    /// count them: 2 is a switch, and fewer is a knob without steps. A
    /// plugin's own list counts the steps between them.
    pub(super) fn param_positions(&self, bay: SeatBay, id: u32) -> i32 {
        if let Some(p) = self.unit_param(bay, id) {
            return p.steps;
        }
        let listed = self.bay_fx_params(bay).and_then(|fx| fx.params.iter().find(|p| p.id == id));
        listed.map_or(0, |p| if p.step_count > 0 { p.step_count.saturating_add(1) } else { 0 })
    }

    /// Whether a curve plays this knob. An open window's face says so
    /// (`face_param_automated`), and a shut one has no such face, so then the
    /// curves the engine is given are asked.
    pub(super) fn curve_has(&self, bay: SeatBay, id: u32) -> bool {
        self.face_param_automated(bay, id)
            || self.param_row(bay, id).is_some_and(|(lane, param)| {
                let bypassed = self.auto_row(lane, param).is_some_and(|row| self.arr_auto_bypassed.contains(&row));
                let curve = self.arrangement.automation.get(lane, param);
                !bypassed && curve.is_some_and(|c| c.tenant.is_empty() && !c.points().is_empty())
            })
    }

    /// The automation row a knob has, if its bay is one a curve can drive.
    pub(super) fn param_row(&self, bay: SeatBay, id: u32) -> Option<(AutoLane, AutoParam)> {
        let (lane, bay) = self.auto_address(bay)?;
        Some((lane, AutoParam::Plugin { bay, id }))
    }

    /// One of this app's own goes by `set_bay_param`, which also moves the
    /// open window, since a face is drawn from the values this mirrors into.
    /// Somebody else's goes by `hosted_param_set`, which tells the plugin's
    /// window too.
    fn param_set(&mut self, bay: SeatBay, id: u32, v: f32) -> bool {
        if self.bay_frozen(bay) {
            return false;
        }
        let row = self.param_row(bay, id);
        // A row that is being written is not one that overrules the writer:
        // its first point would refuse every one after it.
        let writing = row.is_some_and(|(lane, param)| self.auto_writes_now(lane, param));
        let v = if self.is_hosted_bay(bay) {
            if !self.hosted_param_set(bay, id, v) {
                return false;
            }
            v
        } else {
            let Some((steps, now)) = self.unit_param(bay, id).map(|p| (p.steps, p.value)) else {
                return false;
            };
            if !writing && self.curve_has(bay, id) {
                return false;
            }
            let v = on_a_step(v, steps);
            if v != now {
                self.set_bay_param(bay, id, v);
            }
            v
        };
        if let Some((lane, param)) = row.filter(|_| writing) {
            self.write_armed(lane, param, v);
        }
        true
    }

    /// One step on, and round from the last to the first, as a click on the
    /// face's own stepped row goes. A knob without steps is a level.
    fn param_press(&mut self, bay: SeatBay, id: u32) -> bool {
        let steps = self.param_positions(bay, id);
        let Some(now) = self.param_read(bay, id).filter(|_| steps >= 2) else {
            return false;
        };
        let last = (steps - 1) as f32;
        let at = (now.clamp(0.0, 1.0) * last).round();
        let next = if at >= last { 0.0 } else { at + 1.0 };
        let done = self.param_set(bay, id, next / last);
        if done {
            self.settle_press();
        }
        done
    }

    fn bypass_set(&mut self, bay: SeatBay, on: bool) -> bool {
        if !self.bay_filled(bay) || self.bay_frozen(bay) {
            return false;
        }
        let moved = if on { self.settings.bypass.insert(bay) } else { self.settings.bypass.remove(&bay) };
        if moved {
            self.save_settings_soon();
        }
        true
    }

    // ── Keys and the pads ────────────────────────────────────────────────

    /// The row a Keys knob is on and its place in the row's knobs. Every
    /// sound keeps its own, so the one in the name need not be the one the
    /// track plays now.
    fn keys_knob(&self, track: TrackId, sound: u8, knob: u8) -> Option<(usize, usize)> {
        let (sound, knob) = (usize::from(sound), usize::from(knob));
        let row = self.row_of(track)?;
        let there = sound < KEYS_PATCHES && knob < KEYS_PARAMS && self.row_holds(row, dialogs::KEYS_PATH);
        there.then(|| (row, dialogs::keys_param_index(0, sound, knob)))
    }

    /// An open Keys window follows: it is filled from the row every frame.
    fn keys_set(&mut self, track: TrackId, sound: u8, knob: u8, v: f32) -> bool {
        if self.track_frozen(track) {
            return false;
        }
        let Some((row, at)) = self.keys_knob(track, sound, knob) else {
            return false;
        };
        let Some(kept) = self.row_mut(row).and_then(|r| r.keys.params.get_mut(at)) else {
            return false;
        };
        *kept = f64::from(v);
        self.save_settings_soon();
        true
    }

    /// A pad with a sound on it. The panel shows no knobs for an empty one.
    fn filled_pad(&self, track: TrackId, pad: u8) -> Option<&crate::drumpad::PadSlot> {
        self.row_of(track).filter(|row| self.row_holds(*row, dialogs::DRUMPAD_PATH))?;
        self.drumpad_kit_of_track(track).pads.get(usize::from(pad)).filter(|p| !p.path.is_empty())
    }

    /// By track and pad, and not by what the panel happens to show and have
    /// selected (`drumpad_set`).
    fn pad_set(&mut self, track: TrackId, pad: u8, knob: PadKnob, v: f32) -> bool {
        if self.track_frozen(track) || self.filled_pad(track, pad).is_none() {
            return false;
        }
        let Some(pad) = self.drumpad_kits.get_mut(&track).and_then(|kit| kit.pads.get_mut(usize::from(pad))) else {
            return false;
        };
        let (lo, hi) = knob.range();
        let to = lo + v * (hi - lo);
        match knob {
            PadKnob::Gain => pad.params.gain = to,
            PadKnob::Pan => pad.params.pan = to,
            PadKnob::Tune => pad.params.tune = to,
        }
        self.desk_index_dirty();
        self.controls.owed.kits = true;
        true
    }

    // ── The words ────────────────────────────────────────────────────────

    /// [`TangentApp::control_words`] with `unit` as the plugin of a bay.
    fn words_with(&self, c: &ControlName, unit: Option<&str>) -> String {
        match *c {
            ControlName::Do(action) => action_words(action).to_owned(),
            ControlName::Tempo => "Tempo".to_owned(),
            ControlName::Master => "Master, volume".to_owned(),
            ControlName::Pitch => "Pitch control (varispeed)".to_owned(),
            ControlName::Fx(fx) => fx_words(fx).to_owned(),
            ControlName::MetLevel => "Metronome, volume".to_owned(),
            ControlName::Strip(node, control) => format!("{}, {}", self.node_words(node), strip_words(control)),
            ControlName::Send { from, to } => {
                format!("{}, send to {}", self.node_words(from), self.node_words(to))
            }
            ControlName::Route { from, to } => {
                format!("{}, level into {}", self.node_words(from), self.node_words(to))
            }
            ControlName::Param { bay, id } => {
                format!("{}, {}", self.bay_words(bay, unit), self.param_words(bay, id, unit))
            }
            ControlName::Bypass(bay) => format!("{}, bypass", self.bay_words(bay, unit)),
            ControlName::PresetNext(bay) => format!("{}, next preset", self.bay_words(bay, unit)),
            ControlName::PresetPrev(bay) => format!("{}, previous preset", self.bay_words(bay, unit)),
            ControlName::Keys { track, sound, knob } => {
                let (sound, knob) = (usize::from(sound), usize::from(knob));
                let played = dialogs::KEYS_PATCH_NAMES.get(sound).map_or("a sound", |s| s.0);
                let turned = dialogs::KEYS_PARAM_SPECS.get(sound).and_then(|s| s.get(knob));
                format!(
                    "{} on {}, {played}, {}",
                    unit_words(dialogs::KEYS_PATH),
                    self.node_words(Node::Track(track)),
                    turned.map_or_else(|| format!("knob {}", knob + 1), |k| inside(k.0)),
                )
            }
            ControlName::Pad { track, pad, knob } => format!(
                "{}, pad {}, {}",
                self.node_words(Node::Track(track)),
                crate::drumpad_panel::key_name(usize::from(pad)),
                pad_words(knob),
            ),
        }
    }

    /// A strip by the name somebody gave it, and a track without one by the
    /// number of its row.
    fn node_words(&self, node: Node) -> String {
        let Node::Track(id) = node else {
            return self.node_label(node);
        };
        match self.row_of(id) {
            Some(row) => match self.row(row).map_or("", |r| r.name.trim()) {
                "" => format!("Track {}", row + 1),
                name => name.to_owned(),
            },
            None => self.node_label(node),
        }
    }

    /// "Tangent Amp on Guitar", and for a rack that is not the strip's own,
    /// which one.
    fn bay_words(&self, bay: SeatBay, unit: Option<&str>) -> String {
        let unit = unit.map_or_else(|| "A plugin".to_owned(), unit_words);
        let on = self.node_words(bay.seat.node);
        match bay.seat.rack {
            Rack::Chain(_) => format!("{unit} on {on}"),
            Rack::Pedal(_) => format!("{unit} on the pedalboard of {on}"),
            Rack::Pad(pad) => format!("{unit} on {on}, pad {}", crate::drumpad_panel::key_name(usize::from(pad))),
        }
    }

    /// A parameter by the name its plugin gives it, and by its number while
    /// that plugin is not in the bay to say.
    fn param_words(&self, bay: SeatBay, id: u32, unit: Option<&str>) -> String {
        self.param_title(bay, id, unit).map_or_else(|| format!("parameter {id}"), inside)
    }

    /// What `unit` calls it, while it is in the bay and says so.
    fn param_title(&self, bay: SeatBay, id: u32, unit: Option<&str>) -> Option<&str> {
        let named = if self.plugin(bay) != unit {
            None
        } else if let Some(p) = self.unit_param(bay, id) {
            Some(p.name.as_str())
        } else {
            let listed = self.bay_fx_params(bay).and_then(|fx| fx.params.iter().find(|p| p.id == id));
            listed.map(|p| p.title.as_str())
        };
        named.map(str::trim).filter(|n| !n.is_empty())
    }
}

#[cfg(test)]
#[path = "control_doors_tests.rs"]
mod tests;
