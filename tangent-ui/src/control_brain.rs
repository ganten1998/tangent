//! **What a frame's messages from a controller mean**: which controls to set
//! and to what, and which to press (`docs/design/midi-assign.md`).
//!
//! Pure. It takes the assignments, the messages and a way to read a control,
//! and answers with [`Deed`]s. It knows no desk, no port and no clock but the
//! messages' own stamps, so every rule here can be tested with a list.
//!
//! **What it remembers between frames is all here** and nowhere in the app:
//! which knobs have taken hold and where the others stand, which half of a
//! pair has come, which buttons are down, and what a knob has done since a
//! person began to assign it. It is remembered by the knob and its control,
//! so an assignment that is taken away and made again starts afresh.

use crate::control_name::{Assignment, ControlName, Source, Way};

/// **One message as it came from the port**, a controller's, a note's or the
/// pitch wheel's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// The device's slot, good for this session.
    pub device: u8,
    /// The channel on the wire, 0 to 15.
    pub channel: u8,
    /// The message whole, its status byte with the channel in it.
    pub bytes: [u8; 3],
    /// When it was played, in nanoseconds on the host's clock.
    pub at_ns: i64,
}

impl Heard {
    /// The message, or `None` for one nothing can be assigned to: any but a
    /// note, a controller and the pitch wheel, and any that is cut short.
    pub fn of(device: u8, at_ns: i64, bytes: &[u8]) -> Option<Self> {
        let [status, a, b] = *bytes else {
            return None;
        };
        let kind = matches!(status & 0xF0, 0x80 | 0x90 | 0xB0 | 0xE0);
        (kind && a < 128 && b < 128).then_some(Heard {
            device,
            channel: status & 0x0F,
            bytes: [status, a, b],
            at_ns,
        })
    }
}

/// **One thing to do to one control.**
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Deed {
    /// Put it at this value, 0 to 1. A switch that follows its button is set
    /// too, to 0 or 1: never pressed, so that saying it twice changes nothing.
    Set(ControlName, f32),
    /// Toggle it, or do it.
    Press(ControlName),
}

/// What a person turned or pressed while assigning, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learnt {
    /// The device by its port name.
    pub device: String,
    pub channel: u8,
    pub source: Source,
    /// How it seems to behave. A first guess, and a better one as it is
    /// turned.
    pub way: Way,
}

/// The state behind the rules. See the module.
#[derive(Debug, Default)]
pub struct ControlBrain {}

impl ControlBrain {
    /// **What this frame's messages come to.**
    ///
    /// `assigned` are the assignments that can work now: those whose plugin
    /// stands in its bay. `slots` names the device in each slot. `heard` is in
    /// the order it was played. `read` says where a control stands, 0 to 1,
    /// and `None` for one that is not there or cannot be moved now.
    ///
    /// The promises:
    ///
    /// * **A knob's last value** and nothing in between: at most one
    ///   [`Deed::Set`] a control a frame. **Every press of a button**, the one
    ///   that was let go inside the frame too.
    /// * A press is from under 64 to 64 or over, or a note's start. A button
    ///   that says 127 again while it is down is not pressed again.
    /// * [`Way::Pickup`] does nothing until the knob reaches or passes the
    ///   control's value, and then follows. If the control has been moved by
    ///   something else since (a hand, a curve, another song), it lets go and
    ///   waits again.
    /// * An encoder's steps add up from where the control stands, and stop at
    ///   the ends of the range.
    /// * Both halves of a 14-bit pair make one value, whichever comes first,
    ///   and a device that sends only the upper half still moves the control.
    /// * The range is the assignment's: `from` at the bottom of the knob's
    ///   travel, `to` at the top, turned round when `from` is above `to`.
    ///
    /// Not built yet: nothing ever comes of anything.
    pub fn frame(
        &mut self,
        _assigned: &[&Assignment],
        _slots: &[String],
        _heard: &[Heard],
        _read: &dyn Fn(&ControlName) -> Option<f32>,
    ) -> Vec<Deed> {
        Vec::new()
    }

    /// **Where the knob is while its control waits for it**, 0 to 1 on the
    /// control's own travel, for the mark beside the control. `None` when it
    /// has taken hold, has not been touched, or needs no pickup.
    ///
    /// Not built yet: no knob is ever waited for.
    pub fn waiting(&self, _target: &ControlName) -> Option<f32> {
        None
    }

    /// **What the person is turning or pressing**, while they are assigning.
    /// To be asked every frame with that frame's messages.
    ///
    /// Answers the last knob or button touched, one that cannot be assigned
    /// never, and says it again with a better [`Way`] when more turning has
    /// told an endless encoder from a knob, or a pair from a single
    /// controller. A button's release is not a second touch. `None` in a
    /// frame that adds nothing.
    ///
    /// Not built yet: learns nothing.
    pub fn learn(&mut self, _slots: &[String], _heard: &[Heard]) -> Option<Learnt> {
        None
    }

    /// **Another song, or the end of assigning**: every knob lets go, and
    /// what was half learnt is dropped. Where the knobs stand is kept, since
    /// nobody has moved them.
    ///
    /// Not built yet: there is nothing to forget.
    pub fn forget(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bites: with the data bytes not looked at, `[0xB0, 21, 128]` was heard.
    #[test]
    fn only_what_can_be_assigned_is_heard() {
        let heard = Heard::of(3, 5, &[0xB2, 21, 127]);
        assert_eq!(heard, Some(Heard { device: 3, channel: 2, bytes: [0xB2, 21, 127], at_ns: 5 }));
        for status in [0x80, 0x9F, 0xE0] {
            assert!(Heard::of(0, 0, &[status, 0, 64]).is_some(), "{status:x}");
        }
        for bytes in [
            &[][..],
            &[0xB0],
            &[0xB0, 21],
            &[0xB0, 21, 128],
            &[0xB0, 200, 1],
            &[0xA0, 60, 1],
            &[0xC0, 5],
            &[0xD0, 5],
            &[0xF0, 1, 2],
            &[0xF0, 1, 2, 3, 0xF7],
            &[21, 100, 3],
        ] {
            assert_eq!(Heard::of(0, 0, bytes), None, "{bytes:?}");
        }
    }
}
