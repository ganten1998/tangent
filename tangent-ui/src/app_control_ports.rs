//! **The devices the controllers need**: which ports are open for them beside
//! the desk's own (`docs/design/midi-assign.md`).
//!
//! The desk's own are what they always were: with a MIDI track, the devices
//! the tracks name; with none, the one keyboard the chord display listens
//! to, which is whatever is open. That second rule is why the controllers'
//! ports are remembered here. A knob box opened for an assignment is open
//! too, and without this it would pass for the desk's and never close.

use super::TangentApp;

/// What the desk and the controllers have of the open ports, by name.
#[derive(Debug, Default)]
pub(super) struct Lent {
    /// Open for the controllers and nobody else, as last asked for.
    theirs: Vec<String>,
    /// **The chord display's own, unplugged while something is assigned to
    /// it.** The desk without a MIDI track never lets go of a port, so one
    /// that was unplugged stayed open and deaf. For a device with knobs on it
    /// that would be a dead controller until the next launch: it is closed
    /// while it is away, and is the desk's again when it returns.
    away: Vec<String>,
}

impl TangentApp {
    /// **Every MIDI device that is wanted open right now**, the desk's own
    /// first (`ports_the_desk_wants`), then the ones that hold an assignment,
    /// or all of them while a person is assigning.
    ///
    /// `-p NAME` overrides the lot, the assignments' devices too: see
    /// `connect_midi_named`.
    pub fn wanted_midi_ports(&self) -> Vec<String> {
        if let Some(one) = self.midi_port_override.as_ref() {
            return vec![one.clone()];
        }
        let mut want = self.ports_the_desk_wants();
        let theirs = self.ports_for_controllers(&want);
        want.extend(theirs);
        want
    }

    /// The devices wanted for the controllers and not by `desk`. Only what is
    /// plugged in: an assignment keeps the name of a device that is away, and
    /// there is nothing to open for it.
    fn ports_for_controllers(&self, desk: &[String]) -> Vec<String> {
        let map = &self.controls.map;
        let (all, assigned) = (map.table().is_learning(), map.devices());
        self.midi_ports_seen
            .iter()
            .filter(|p| (all || assigned.contains(p)) && !desk.contains(p))
            .cloned()
            .collect()
    }

    /// **The keyboard of a desk with no MIDI track**: whatever is open and is
    /// not open for the controllers only, and the one that was away and is
    /// back.
    pub(super) fn ports_kept_open(&self) -> Vec<String> {
        let open = self.ports.as_ref().map(|p| p.open_ports()).unwrap_or_default();
        let lent = &self.controls.ports;
        let mut kept: Vec<String> = open
            .into_iter()
            .filter(|p| !lent.theirs.contains(p) && !self.is_assigned_and_away(p))
            .collect();
        for p in &lent.away {
            if self.midi_ports_seen.contains(p) && !kept.contains(p) {
                kept.push(p.clone());
            }
        }
        kept
    }

    fn is_assigned_and_away(&self, port: &str) -> bool {
        !self.midi_ports_seen.iter().any(|p| p == port) && self.controls.map.iter().any(|a| a.device == port)
    }

    /// **Remember whose each port is**, before `want` is opened. `midi_desk`
    /// is a desk with a MIDI track, whose tracks say what is theirs every
    /// time, so nothing has to be kept for it.
    pub(super) fn note_lent_ports(&mut self, midi_desk: bool) {
        if self.midi_port_override.is_some() {
            return;
        }
        let desk = self.ports_the_desk_wants();
        let theirs = self.ports_for_controllers(&desk);
        let mut away = Vec::new();
        if !midi_desk {
            let lent = &self.controls.ports;
            let open = self.ports.as_ref().map(|p| p.open_ports()).unwrap_or_default();
            for p in open.iter().filter(|p| !lent.theirs.contains(p)).chain(&lent.away) {
                let gone = !self.midi_ports_seen.contains(p);
                if gone && (lent.away.contains(p) || self.is_assigned_and_away(p)) && !away.contains(p) {
                    away.push(p.clone());
                }
            }
        }
        self.controls.ports = Lent { theirs, away };
    }

    /// What to say of a device that will not open, or `None` when nobody
    /// needs it: one of the many that are opened only because a person is
    /// assigning, and is not the one they are turning, or they would say so.
    pub(super) fn midi_open_failure_text(&self, name: &str, why: &str) -> Option<String> {
        let what = if !self.controls.ports.theirs.iter().any(|p| p == name) {
            "Its track hears nothing until it comes back."
        } else if self.controls.map.iter().any(|a| a.device == name) {
            "What is assigned to it does nothing until it comes back."
        } else {
            return None;
        };
        Some(format!("Could not open the MIDI device \u{201c}{name}\u{201d}: {why}. {what}"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::headless;
    use super::*;
    use crate::control_name::{Assignment, ControlName, Source, Way};
    use crate::host::Caps;
    use crate::midi_event::MidiEvent;
    use crate::ports::MidiPorts;
    use crate::recorder::MidiInputSel;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Instant;

    /// Ports as the real ones behave: a device that stays wanted keeps its
    /// connection, and a slot is never handed on.
    #[derive(Default)]
    struct Rig {
        open: Vec<String>,
        slots: Vec<String>,
        /// Each time a device was opened, by name.
        opened: Vec<String>,
        refuses: Vec<String>,
    }

    #[derive(Clone, Default)]
    struct Ports(Arc<Mutex<Rig>>);

    impl MidiPorts for Ports {
        fn list(&self) -> Vec<String> {
            Vec::new()
        }
        fn open_set(&mut self, names: &[String], _tx: mpsc::Sender<MidiEvent>) -> Vec<(String, String)> {
            let mut rig = self.0.lock().unwrap();
            rig.open.retain(|p| names.contains(p));
            let mut failed = Vec::new();
            for n in names {
                if rig.open.contains(n) {
                    continue;
                }
                if !rig.slots.contains(n) {
                    rig.slots.push(n.clone());
                }
                if rig.refuses.contains(n) {
                    failed.push((n.clone(), "another program has it".to_owned()));
                    continue;
                }
                rig.open.push(n.clone());
                rig.opened.push(n.clone());
            }
            failed
        }
        fn open_ports(&self) -> Vec<String> {
            self.0.lock().unwrap().open.clone()
        }
        fn source_slots(&self) -> Vec<String> {
            self.0.lock().unwrap().slots.clone()
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    /// A desk with no MIDI track, the chord display on `Keys`, and two boxes
    /// of knobs plugged in beside it.
    fn audio_desk() -> (egui::Context, TangentApp, Ports) {
        let (ctx, mut app) = headless(Caps::DESKTOP);
        for ch in 0..app.desk_extent() {
            app.set_channel_input_spec(ch, "");
        }
        let ports = Ports::default();
        {
            let mut rig = ports.0.lock().unwrap();
            rig.open = names(&["Keys"]);
            rig.slots = names(&["Keys"]);
        }
        app.set_ports(Some(Box::new(ports.clone())));
        app.midi_ports_seen = names(&["Faders", "Keys", "Knobs"]);
        app.midi_ports_at = Some(Instant::now());
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys"]), "the fixture is not one keyboard");
        (ctx, app, ports)
    }

    fn on(device: &str) -> Assignment {
        Assignment::new(device, 0, Source::Cc(21), "band:master".parse().unwrap(), Way::Pickup)
    }

    /// **A device no track names is opened, and removing its last assignment
    /// closes it again without closing the keyboard.** The keyboard keeps
    /// the connection it has all the way through, or a held chord would end.
    ///
    /// Bites: with the lent devices not remembered, `Knobs` stayed open.
    #[test]
    fn an_assigned_device_opens_and_closes_beside_the_keyboard() {
        let (_ctx, mut app, ports) = audio_desk();
        app.assign_control(on("Knobs"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys", "Knobs"]));
        assert!(app.control_table().holds(1, &[0xB0, 21, 5]), "the table does not know the device it opened");
        assert!(!app.control_table().holds(0, &[0xB0, 21, 5]));
        for _ in 0..3 {
            app.reconcile_midi_ports();
        }

        app.unassign_control(&on("Knobs"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys"]), "the last assignment went and its device stayed open");
        assert!(!app.control_table().holds(1, &[0xB0, 21, 5]));
        assert_eq!(ports.0.lock().unwrap().opened, names(&["Knobs"]), "something was opened twice");
    }

    /// An assignment on the chord display's own keyboard comes and goes and
    /// the keyboard stays.
    ///
    /// Bites: with the desk's own counted as lent, the keyboard was closed.
    #[test]
    fn removing_an_assignment_on_the_keyboard_leaves_the_keyboard_open() {
        let (_ctx, mut app, ports) = audio_desk();
        app.assign_control(on("Keys"));
        app.reconcile_midi_ports();
        app.unassign_control(&on("Keys"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys"]));
        assert!(ports.0.lock().unwrap().opened.is_empty(), "the keyboard was closed and opened again");
    }

    /// While a person is assigning any device may be the one they turn, and
    /// afterwards only the ones that got something stay.
    ///
    /// Bites: without asking whether a person is assigning, only `Keys` was.
    #[test]
    fn every_device_is_open_while_a_person_is_assigning() {
        let (_ctx, mut app, ports) = audio_desk();
        app.start_assigning();
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys", "Faders", "Knobs"]));
        app.assign_control(on("Faders"));
        app.stop_assigning();
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys", "Faders"]));
    }

    /// With a MIDI track, its devices are the desk's own and an assigned one
    /// is open beside them.
    ///
    /// Bites: with the devices left out beside a MIDI track, `Knobs` was closed.
    #[test]
    fn a_track_that_names_one_device_does_not_close_the_controller() {
        let (_ctx, mut app, ports) = audio_desk();
        app.set_channel_input_spec(1, "midi:all");
        app.set_channel_midi_sel(1, MidiInputSel { devices: names(&["Keys"]), channel: None });
        app.assign_control(on("Knobs"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys", "Knobs"]));
        // The track gone, the desk keeps its keyboard and only that.
        app.set_channel_input_spec(1, "");
        app.unassign_control(&on("Knobs"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys"]));
    }

    /// **Unplugged and plugged in again, an assigned device works again**, in
    /// the slot it had, the chord display's own keyboard too.
    ///
    /// Bites: without asking what is unplugged, both were still held.
    #[test]
    fn an_assigned_device_that_was_unplugged_is_opened_again() {
        let (_ctx, mut app, ports) = audio_desk();
        app.assign_control(on("Knobs"));
        app.assign_control(on("Keys"));
        app.reconcile_midi_ports();

        app.midi_ports_seen = names(&["Faders"]);
        app.reconcile_midi_ports();
        assert!(ports.open_ports().is_empty(), "a device that is gone is still held");
        assert_eq!(app.controls.map.devices(), names(&["Knobs", "Keys"]), "it was forgotten");
        app.reconcile_midi_ports();

        app.midi_ports_seen = names(&["Faders", "Keys", "Knobs"]);
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys", "Knobs"]));
        assert_eq!(ports.source_slots(), names(&["Keys", "Knobs"]), "a slot moved");
        // And the keyboard is still the desk's own.
        app.unassign_control(&on("Knobs"));
        app.unassign_control(&on("Keys"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys"]));
    }

    /// **What was turned while its device was away throws nothing when it is
    /// back.** A knob that had hold of its control and one that waited below
    /// it both wait for the control where the knob is found now.
    ///
    /// Bites: without `lose` in `note_the_slots`, one message threw the master
    /// from 0.20 to 0.80 where the knob had had hold of it, and from 0.50 to 0.99
    /// where the knob had waited.
    #[test]
    fn a_knob_turned_while_its_device_was_away_waits_for_its_control() {
        let master: ControlName = "band:master".parse().unwrap();
        let mut thrown = Vec::new();
        for (last, stands, back) in [(25, 25.0 / 127.0, 102), (0, 0.5, 126)] {
            let (ctx, mut app, _) = audio_desk();
            app.assign_control(on("Knobs"));
            app.reconcile_midi_ports();
            assert!(app.control_set(&master, stands));
            let turn = |app: &mut TangentApp, v: u8| {
                app.hear_control(1, 1, &[0xB0, 21, v], false);
                app.move_controls(&ctx);
                app.control_read(&master).expect("the master")
            };
            turn(&mut app, last);
            assert_eq!(app.control_waiting(&master).is_none(), last > 0, "fixture: it has hold, or it waits");
            app.midi_ports_seen = names(&["Faders", "Keys"]);
            app.reconcile_midi_ports();
            app.midi_ports_seen = names(&["Faders", "Keys", "Knobs"]);
            app.reconcile_midi_ports();
            let now = turn(&mut app, back);
            if (now - stands).abs() >= 0.01 {
                thrown.push(format!("from {stands:.2} to {now:.2}"));
                continue;
            }
            assert!(app.control_waiting(&master).is_some_and(|v| v > 0.79), "nothing says where the knob is");
            // And takes hold when it gets there.
            for v in (10..back).rev() {
                turn(&mut app, v);
            }
            assert!(app.control_read(&master).is_some_and(|v| v < 0.1), "it is dead after that");
        }
        assert!(thrown.is_empty(), "the master was thrown {thrown:?}");
    }

    /// A device that another program holds is a fault for the person whose
    /// knobs are on it, and nothing to say while they are assigning another.
    ///
    /// Bites: with only the tracks asked, nothing was said.
    #[test]
    fn a_device_that_refuses_is_said_to_whoever_needs_it() {
        let (_ctx, mut app, ports) = audio_desk();
        ports.0.lock().unwrap().refuses = names(&["Faders"]);
        let said = |app: &TangentApp| {
            app.said().notes().iter().filter(|n| !n.leaving()).map(|n| n.text.clone()).collect::<Vec<_>>().join("\n")
        };
        app.start_assigning();
        app.reconcile_midi_ports();
        assert!(!said(&app).contains("Faders"), "nobody asked for that one: {}", said(&app));
        app.stop_assigning();
        app.assign_control(on("Faders"));
        app.reconcile_midi_ports();
        assert!(said(&app).contains("What is assigned to it does nothing"), "{}", said(&app));
    }
}
