//! **Where a controller comes into the app**: the frame's messages arrive
//! here, go through the brain to the doors, and a movement ends here
//! (`docs/design/midi-assign.md`).
//!
//! The host calls twice a frame, after the app's own frame and before it
//! pushes the settings to the engine: [`TangentApp::hear_control`] for each
//! message the ports gave it, then [`TangentApp::move_controls`]. So a knob is
//! heard in the frame it arrives in, and drawn in the next one.

use super::TangentApp;
use crate::control_brain::{ControlBrain, Deed, Heard};
use crate::control_map::{ControlMap, ControlTable};
use crate::control_name::Assignment;
use std::sync::Arc;

/// What the app holds of its controllers.
#[derive(Default)]
pub(super) struct Controls {
    /// What is assigned: the app's list, the project's, and the table the
    /// other threads read.
    pub(super) map: ControlMap,
    pub(super) brain: ControlBrain,
    /// Which open ports are the controllers' and not the desk's
    /// (`app_control_ports.rs`).
    pub(super) ports: super::app_control_ports::Lent,
    /// The frame's messages, from [`TangentApp::hear_control`] until
    /// [`TangentApp::move_controls`] takes them.
    heard: Vec<Heard>,
    /// What the movement in hand has put off, which `settle_controls` pays.
    pub(super) owed: super::control_doors::Owed,
}

impl Controls {
    /// **Whether a controller has something in hand**: from the first value it
    /// sets until it has rested for 600 ms.
    ///
    /// While it has, `commit_view_change` holds the frame's own commit back,
    /// as for any drag, or a key pressed meanwhile would keep the half-way
    /// state as a step of its own.
    ///
    /// Not built yet: never.
    pub(super) fn moving(&self) -> bool {
        false
    }

    /// **Whether what it has in hand is the tempo**, for which
    /// `retime_arrangement` puts off the save it makes at once otherwise: a
    /// sweep would be a save and an undo step a value. The door raises it
    /// before the first value, and `settle_controls` takes it down.
    pub(super) fn moves_tempo(&self) -> bool {
        self.owed.tempo
    }
}

impl TangentApp {
    /// **The table of what is assigned**, for the port's callback, which wakes
    /// the window by it, and for whoever withholds a message from the
    /// instruments and the take. The same one for the life of the app.
    pub fn control_table(&self) -> Arc<ControlTable> {
        self.controls.map.table()
    }

    /// **A message arrived**, from the device in slot `src`, played at `at_ns`
    /// on the host's clock. For every message, assigned or not: what nobody
    /// has assigned is not kept, unless a person is assigning.
    pub fn hear_control(&mut self, src: u8, at_ns: i64, bytes: &[u8]) {
        if self.controls.map.table().wakes(src, bytes) {
            self.controls.heard.extend(Heard::of(src, at_ns, bytes));
        }
    }

    /// **Do what the frame's messages come to**, once a frame, after the last
    /// of them.
    ///
    /// Still to come here, and nowhere else: while a person is assigning, the
    /// messages go to `ControlBrain::learn` instead; while a question is on
    /// screen, a [`Deed::Press`] is dropped; while a hand holds a control, a
    /// [`Deed::Set`] on it is; and what is set marks the movement
    /// ([`Controls::moving`]) and asks for the frame that draws it.
    pub fn move_controls(&mut self, _ctx: &egui::Context) {
        if self.controls.heard.is_empty() {
            return;
        }
        let heard = std::mem::take(&mut self.controls.heard);
        let slots = self.ports.as_ref().map(|p| p.source_slots()).unwrap_or_default();
        // Out of the app while it works: it reads the app through the doors.
        let mut brain = std::mem::take(&mut self.controls.brain);
        let assigned: Vec<&Assignment> = self.controls.map.iter().filter(|a| self.tenant_is_in(a)).collect();
        let deeds = brain.frame(&assigned, &slots, &heard, &|c| self.control_read(c));
        self.controls.brain = brain;
        for deed in deeds {
            match deed {
                Deed::Set(c, v) => self.control_set(&c, v),
                Deed::Press(c) => self.control_press(&c),
            };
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
    ///
    /// Not built yet: nothing has moved.
    pub(super) fn rest_controls(&mut self, _ctx: &egui::Context) {}
}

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
        app.hear_control(0, 1, &[0xB0, 21, 5]);
        assert!(app.controls.heard.is_empty(), "nothing is assigned, and a message was kept");
        app.control_table().fill([(0, 0, Source::Cc(21))]);
        app.hear_control(0, 2, &[0xB0, 21, 6]);
        app.hear_control(0, 3, &[0xB0, 22, 6]);
        app.hear_control(1, 4, &[0xB0, 21, 6]);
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
