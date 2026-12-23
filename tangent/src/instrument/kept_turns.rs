//! **Knobs turned on a unit that is on its way out of circuit**, or in.
//!
//! A preset throws a pedal's switch and turns its knobs in one breath, and the
//! switch takes twenty milliseconds (`SWITCH_FRAMES`). Turned at once, the
//! knobs moved what was still being heard: an echo going out ran its tape to
//! the length the next preset leaves it at, twenty decibels up above 6 kHz
//! under the note, for the eight milliseconds before it was gone. So the turns
//! wait here until nobody hears the unit, and it leaves as it stood.
//!
//! In the other direction nothing has to wait. For the first half of its way in
//! the unit is only fed, and a knob turned then is there at once (`run_rack`):
//! an echo let in while its tape still ran to the preset's time gave the first
//! repeats back an octave up.

use crate::builtin_fx::BuiltinUnit;
use tangent_host::ParamPoint;

/// The turns that wait for one unit, the last one of each knob. Made with the
/// unit, on the host, with room for every knob it has, and never grown: this is
/// filled and emptied by the audio callback.
#[derive(Default)]
pub(super) struct KeptTurns(Vec<ParamPoint>);

impl KeptTurns {
    pub(super) fn with_room(knobs: usize) -> Self {
        Self(Vec::with_capacity(knobs))
    }

    /// `points` for the unit, which is going out: kept. Answers those there was
    /// no room for, which it is given now: heard early is better than lost.
    pub(super) fn keep<'a>(&mut self, points: &'a [ParamPoint]) -> &'a [ParamPoint] {
        for (n, p) in points.iter().enumerate() {
            if let Some(kept) = self.0.iter_mut().find(|k| k.id == p.id) {
                *kept = *p;
            } else if self.0.len() < self.0.capacity() {
                self.0.push(*p);
            } else {
                return &points[n..];
            }
        }
        &[]
    }

    /// What waited for the unit, which is out, or was switched in again before
    /// it was. Answers whether anything had.
    pub(super) fn give(&mut self, unit: &mut BuiltinUnit) -> bool {
        unit.apply(&self.0);
        let waited = !self.0.is_empty();
        self.0.clear();
        waited
    }
}
