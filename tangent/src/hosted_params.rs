//! **The knobs of a hosted plugin, by the bay it stands in**: turned from
//! outside its window, read as they stand, and the one a hand took last.
//!
//! How a plugin is told is `tangent_host::Knobs`' business (VST3) and
//! [`Lv2Bay`]'s below. This is only the road from a bay to it, on the main
//! thread, beside `Engine::set_insert_param_at`, whose request serves both.
//!
//! One of Tangent's own units is not here: its knobs are its face's.

use super::{Engine, RackAddr};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use super::{normalise, Lv2Bay};

/// Where a hosted plugin's parameter stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostedParam {
    /// 0 to 1: the setting, which a curve that plays it does not move.
    pub value: f32,
    /// The plugin has no place left for a parameter it has not been moved by
    /// yet, so this one cannot be turned from outside its window. See
    /// `tangent_host::Knobs`.
    pub full: bool,
}

impl Engine {
    /// **One knob of a hosted plugin**, for `set_seat_param`: the sound, the
    /// plugin's own window and what it saves. `false` when nothing moved: no
    /// hosted plugin there, no such parameter, or no place left for it.
    ///
    /// **And a parked lane is woken for it**, by an edit without a value on
    /// the ring a built-in's knobs use. The value waits in the plugin's own
    /// table until its rack runs, so nothing is lost while the lane sleeps,
    /// but what a plugin saves is what its processor has: a knob turned over a
    /// stopped song would be missing from the project saved after it.
    pub(super) fn set_hosted_param(&mut self, seat: usize, bay: usize, id: u32, value: f32) -> bool {
        let turned = self.host_bay_mut(seat, bay).is_some_and(|record| record.turn(id, value));
        if turned && super::lane_of_seat(seat).is_some() {
            if let (Some(wake), Ok(mut tx)) = (self.ui_param_at(seat, bay, id, f64::NAN), self.ui_params.try_borrow_mut()) {
                // A full ring is hundreds of edits for lanes that are awake.
                let _ = tx.push(wake);
            }
        }
        turned
    }

    /// **Where one parameter of a hosted plugin stands**, or `None` when the
    /// bay holds none or the plugin has no such parameter to move.
    ///
    /// One call into the plugin, so for the parameters somebody is watching
    /// and not for a whole list every frame.
    pub fn hosted_param_at(&self, addr: RackAddr, bay: usize, id: u32) -> Option<HostedParam> {
        let record = self.host_bay(addr.seat()?, bay)?;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(lv2) = record.lv2.as_ref() {
            return lv2.stands(id).map(|value| HostedParam { value, full: false });
        }
        let knobs = record.state_handle.as_ref()?.knobs();
        let value = knobs.value(id)? as f32;
        Some(HostedParam { value, full: !knobs.has_room(id) })
    }

    /// **The knob a person took last in a plugin's own window**, once. After
    /// `poll_editor`, once a frame: one atomic read a plugin, and a call into
    /// one only when its window has been touched.
    ///
    /// Every plugin is asked, or a touch would be answered long after it was
    /// made, but only one whose window is open can have been touched by a
    /// hand: a plugin that is loading says things too.
    pub fn take_touched_param(&mut self) -> Option<(RackAddr, usize, u32)> {
        let mut last = None;
        for (seat, rack) in self.host_racks.iter_mut() {
            for (bay, record) in rack.bays.iter_mut().enumerate() {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                let of_lv2 = record.lv2.as_mut().and_then(|b| b.knobs.touched.take());
                #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                let of_lv2 = None;
                let touched = of_lv2.or_else(|| record.state_handle.as_ref()?.knobs().take_touched());
                if let (Some(id), true) = (touched, record.window_open()) {
                    last = super::seat_addr(seat).map(|addr| (addr, bay, id));
                }
            }
        }
        last
    }
}

impl super::HostBay {
    /// Turn one knob of the hosted plugin in here, by its format's road.
    fn turn(&mut self, id: u32, value: f32) -> bool {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(lv2) = self.lv2.as_mut() {
            return lv2.turn(id, value, self.editor.as_mut());
        }
        self.state_handle
            .as_ref()
            .is_some_and(|h| h.knobs().set(id, f64::from(value)) == tangent_host::Turned::Both)
    }

    /// Whether the tenant's own window is up.
    fn window_open(&self) -> bool {
        #[cfg(test)]
        if self.window_stand_in {
            return true;
        }
        self.editor.is_some()
    }
}

/// What an LV2 bay needs beside its record of the values, to move them.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(super) struct Lv2Knobs {
    /// The way to the instance, which is on the audio thread.
    edits: std::sync::Arc<tangent_host::Edits>,
    held: tangent_host::Held,
    /// The control a hand took last in the plugin's window.
    touched: Option<u32>,
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
impl Lv2Knobs {
    pub(super) fn new(edits: std::sync::Arc<tangent_host::Edits>) -> Self {
        Lv2Knobs { edits, held: tangent_host::Held::default(), touched: None }
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
impl Lv2Bay {
    /// Put control `id`, by its position, at `value` of its travel: in the
    /// record, which is what is saved, in the sound and in the window.
    fn turn(&mut self, id: u32, value: f32, editor: Option<&mut tangent_host::Editor>) -> bool {
        let Some(p) = self.params.get_mut(id as usize) else {
            return false;
        };
        let asked = f64::from(value);
        let native = p.native(asked);
        if self.knobs.held.again(id, asked, f64::from(native), f64::from(p.value)) {
            return true;
        }
        if !self.knobs.edits.put(id, f64::from(native), tangent_host::By::Host) {
            return false;
        }
        p.value = native;
        self.knobs.held.keep(id, asked, f64::from(native), f64::from(native));
        if let (Some(e), Ok(port)) = (editor, u32::try_from(p.port_index)) {
            // The window speaks the absolute port number and the port's own
            // units. See `lv2::ParamInfo::port_index`.
            e.port_changed(port, native);
        }
        true
    }

    /// Where control `id` stands, 0 to 1. The held value is compared in the
    /// port's own units, which is what the record keeps.
    fn stands(&self, id: u32) -> Option<f32> {
        let p = self.params.get(id as usize)?;
        let now = f64::from(p.value);
        Some(match self.knobs.held.asked(id, now) {
            Some(asked) => asked as f32,
            None => normalise(p.value, p.min, p.max) as f32,
        })
    }

    /// **The plugin's own window moved a control**: into the record, so that
    /// the automation lanes, the next window and the saved session have what
    /// is heard, and on to the sound by the road [`Self::turn`] uses, so that
    /// the later of the two is the one that plays.
    ///
    /// `port` is the ABSOLUTE port number, the window's numbering. One the
    /// record has no control for (an output the window echoed) is dropped
    /// rather than guessed at.
    pub(super) fn window_moved(&mut self, port: u32, value: f32) {
        let Some(p) = self.params.iter_mut().find(|p| p.port_index == port as usize) else {
            return;
        };
        let Ok(id) = u32::try_from(p.index) else {
            return;
        };
        // Many windows say every value back that they are told, which is no
        // hand on a knob.
        if p.value != value {
            self.knobs.touched = Some(id);
        }
        p.value = value;
        self.knobs.edits.put(id, f64::from(value), tangent_host::By::Window);
    }
}

#[cfg(test)]
#[path = "hosted_params_tests.rs"]
mod tests;
