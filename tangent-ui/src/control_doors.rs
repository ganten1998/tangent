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
//!   the caller knows when it is over (`app_controls.rs`). The trailing save,
//!   `save_settings_soon`, is the only one to use on the way.
//! * **A control that is not there answers so**: a track that is gone, an
//!   empty bay, a pan on a strip without one. Nothing is made for it.
//!
//! Every match over [`ControlName`] here is written out, with no catch-all
//! arm, so a new kind of name does not compile until it has its doors.

use super::TangentApp;
use crate::control_name::ControlName;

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
    /// Not built yet: nothing is there.
    pub fn control_read(&self, _c: &ControlName) -> Option<f32> {
        None
    }

    /// **Put the control at `v`**, 0 to 1 and clamped to that. A switch is on
    /// from 0.5 up. Answers whether it was allowed to, so a value it already
    /// had is `true`.
    ///
    /// `false`, without a word: it is not there, a frozen track holds it, its
    /// tempo is held (`band_refuses`), a curve has it (`face_param_automated`)
    /// or it is an action, which is only ever pressed. A sweep would say a
    /// refusal a hundred times. An armed automation row is written, as a
    /// header's dial writes it. A window that shows the control follows.
    ///
    /// Not built yet: refuses everything.
    pub fn control_set(&mut self, _c: &ControlName, _v: f32) -> bool {
        false
    }

    /// **Press it**: a switch goes over, an action is done. Answers whether
    /// anything happened, so a level is always `false`.
    ///
    /// Not built yet: refuses everything.
    pub fn control_press(&mut self, _c: &ControlName) -> bool {
        false
    }

    /// **What a person calls it**: "Bass, volume", "Tangent Amp on Guitar,
    /// treble", "Play". For the list and for a screen reader. A control that
    /// is not there is named as well as it can be, since the list holds the
    /// ones that wait.
    ///
    /// Not built yet: an empty string.
    pub fn control_words(&self, _c: &ControlName) -> String {
        String::new()
    }
}
