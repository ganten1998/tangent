//! **The devices the controllers need**: which ports are open for them beside
//! the desk's own (`docs/design/midi-assign.md`).
//!
//! The desk's own are what they always were: with a MIDI track, the devices
//! the tracks name; with none, the one keyboard the chord display listens
//! to, which is whatever is open. That second rule is why the controllers'
//! ports are remembered here. A knob box opened for an assignment is open
//! too, and without this it would pass for the desk's and never close.

use super::TangentApp;
use crate::midi_port_name::same_port;

/// What the desk and the controllers have of the open ports, by name.
#[derive(Debug, Default)]
pub(super) struct Lent {
    /// Open for the controllers and nobody else, as last asked for.
    theirs: Vec<String>,
    /// **The chord display's own, unplugged while something is assigned to
    /// it**, or found to be dead (`close_replaced_ports`). The desk without a
    /// MIDI track never lets go of a port, so one that was unplugged stayed
    /// open and deaf. For a device with knobs on it that would be a dead
    /// controller until the next launch: it is closed while it is away, and
    /// is the desk's again from when it returns, until it is open.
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
            .filter(|p| (all || assigned.iter().any(|a| same_port(a, p))) && !desk.contains(p))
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
            // By the name it has now, which is another one while a second
            // device like it is there, and never one that is open already.
            let seen = &self.midi_ports_seen;
            let back = seen.iter().find(|s| *s == p).or_else(|| seen.iter().find(|s| same_port(p, s)));
            if let Some(back) = back.filter(|b| !kept.iter().any(|k| same_port(k, b))) {
                kept.push(back.clone());
            }
        }
        kept
    }

    fn is_assigned_and_away(&self, port: &str) -> bool {
        !self.midi_ports_seen.iter().any(|p| p == port) && self.controls.map.iter().any(|a| same_port(&a.device, port))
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
                let waits = lent.away.contains(p) && (gone || !open.contains(p));
                if (waits || self.is_assigned_and_away(p)) && !away.contains(p) {
                    away.push(p.clone());
                }
            }
        }
        self.controls.ports = Lent { theirs, away };
    }

    /// **A device that went and came back between two readings of the list**
    /// looks the same in both and is deaf (`MidiPorts::replaced_ports`). It
    /// is closed here and nothing else is, and `reconcile_midi_ports` opens it
    /// again in this same frame, since it is wanted and not open.
    ///
    /// The slots are looked at in between, as for a device that was seen to go:
    /// its knobs may have been turned meanwhile, so none of them has hold of
    /// its control any more and nothing jumps.
    pub(super) fn close_replaced_ports(&mut self) {
        let Some(ports) = self.ports.as_mut() else {
            return;
        };
        let dead = ports.replaced_ports();
        if dead.is_empty() {
            return;
        }
        self.midi_open_asked.retain(|p| !dead.contains(p));
        self.midi_open_failed = ports.open_set(&self.midi_open_asked, self.midi_tx.clone());
        let Lent { theirs, away } = &mut self.controls.ports;
        away.extend(dead.into_iter().filter(|p| !theirs.contains(p)));
        self.note_the_slots();
    }

    /// What to say of a device that will not open, or `None` when nobody
    /// needs it: one of the many that are opened only because a person is
    /// assigning, and is not the one they are turning, or they would say so.
    pub(super) fn midi_open_failure_text(&self, name: &str, why: &str) -> Option<String> {
        let what = if !self.controls.ports.theirs.iter().any(|p| p == name) {
            "Its track hears nothing until it comes back."
        } else if self.controls.map.iter().any(|a| same_port(&a.device, name)) {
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
    use crate::dialogs::{Dialog, DialogAction};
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
        /// What is plugged in, when the test reads the list.
        plugged: Vec<String>,
        /// Open, there, and deaf: pulled out and put back unseen.
        dead: Vec<String>,
    }

    #[derive(Clone, Default)]
    struct Ports(Arc<Mutex<Rig>>);

    impl MidiPorts for Ports {
        fn list(&self) -> Vec<String> {
            self.0.lock().unwrap().plugged.clone()
        }
        fn open_set(&mut self, names: &[String], _tx: mpsc::Sender<MidiEvent>) -> Vec<(String, String)> {
            let mut rig = self.0.lock().unwrap();
            rig.open.retain(|p| names.contains(p));
            rig.dead.retain(|p| names.contains(p));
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
        fn replaced_ports(&self) -> Vec<String> {
            self.0.lock().unwrap().dead.clone()
        }
    }

    /// The five seconds are over: the list is read again, and the ports are
    /// looked at in the same frame, in the order of `frame`.
    fn a_beat(app: &mut TangentApp) {
        app.midi_ports_at = Instant::now().checked_sub(std::time::Duration::from_secs(6));
        assert!(app.midi_ports_at.is_some(), "this machine has just started");
        app.tend_menu_cache();
        app.reconcile_midi_ports();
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

    /// **A device that was put back before anybody saw it gone is opened
    /// again**, the chord display's own keyboard too, and nothing else is
    /// touched: with a MIDI track on the desk, and without. The list reads the
    /// same at every beat of this.
    ///
    /// Bites: without `close_replaced_ports` nothing was opened. Without
    /// `waits` in `note_lent_ports` the keyboard that refused once was the
    /// desk's no more and stayed closed.
    #[test]
    fn a_device_put_back_between_two_readings_is_opened_again() {
        for midi_desk in [false, true] {
            let (_ctx, mut app, ports) = audio_desk();
            ports.0.lock().unwrap().plugged = names(&["Faders", "Keys", "Knobs"]);
            if midi_desk {
                app.set_channel_input_spec(1, "midi:all");
                app.set_channel_midi_sel(1, MidiInputSel { devices: names(&["Keys"]), channel: None });
            }
            app.assign_control(on("Knobs"));
            app.reconcile_midi_ports();
            a_beat(&mut app);
            let opened = || std::mem::take(&mut ports.0.lock().unwrap().opened);
            assert_eq!(opened(), names(&["Knobs"]), "a beat with nothing new opened something");

            for back in ["Knobs", "Keys"] {
                ports.0.lock().unwrap().dead = names(&[back]);
                a_beat(&mut app);
                assert_eq!(opened(), names(&[back]), "MIDI track: {midi_desk}");
                let mut open = ports.open_ports();
                open.sort();
                assert_eq!(open, names(&["Keys", "Knobs"]));
                assert_eq!(ports.source_slots(), names(&["Keys", "Knobs"]), "a slot moved");
            }

            // Not ready yet when it is back: asked again at the pace of any
            // device that refuses.
            ports.0.lock().unwrap().dead = names(&["Keys"]);
            ports.0.lock().unwrap().refuses = names(&["Keys"]);
            a_beat(&mut app);
            app.reconcile_midi_ports();
            assert_eq!(ports.open_ports(), names(&["Knobs"]));
            ports.0.lock().unwrap().refuses.clear();
            app.midi_open_at = Instant::now().checked_sub(std::time::Duration::from_secs(6));
            app.reconcile_midi_ports();
            assert_eq!(opened(), names(&["Keys"]), "it was given up, MIDI track: {midi_desk}");

            // And the keyboard is the desk's own still.
            app.unassign_control(&on("Knobs"));
            app.reconcile_midi_ports();
            assert_eq!(ports.open_ports(), names(&["Keys"]));
        }
    }

    /// **And its knobs throw nothing**, as with a device that was seen to go:
    /// they may have been turned while it was out.
    ///
    /// Bites: with the device opened again and the slots not looked at in
    /// between, the first message threw the master from 0.20 to 0.80.
    #[test]
    fn a_knob_of_a_device_put_back_unseen_waits_for_its_control() {
        let master: ControlName = "band:master".parse().unwrap();
        let (ctx, mut app, ports) = audio_desk();
        ports.0.lock().unwrap().plugged = names(&["Faders", "Keys", "Knobs"]);
        app.assign_control(on("Knobs"));
        app.reconcile_midi_ports();
        assert!(app.control_set(&master, 25.0 / 127.0));
        let turn = |app: &mut TangentApp, v: u8| {
            app.hear_control(1, 1, &[0xB0, 21, v], false);
            app.move_controls(&ctx);
            app.control_read(&master).expect("the master")
        };
        turn(&mut app, 25);
        assert!(app.control_waiting(&master).is_none(), "fixture: the knob has hold");
        ports.0.lock().unwrap().dead = names(&["Knobs"]);
        a_beat(&mut app);
        let now = turn(&mut app, 102);
        assert!((now - 25.0 / 127.0).abs() < 0.01, "the master was thrown to {now:.2}");
        assert!(app.control_waiting(&master).is_some_and(|v| v > 0.79), "nothing says where the knob is");
        for v in (10..102).rev() {
            turn(&mut app, v);
        }
        assert!(app.control_read(&master).is_some_and(|v| v < 0.1), "it is dead after that");
    }

    /// **A track saved with a port's old address hears its device**, on
    /// Linux: it is opened, the track's lane is given its slot, the chip does
    /// not say it is missing, and the window shows it ticked and can untick it.
    ///
    /// Bites: with the names compared to the letter nothing was opened.
    #[test]
    fn a_track_saved_with_an_address_finds_its_device() {
        let _linux = crate::midi_port_name::AsOnLinux::new();
        let (_ctx, mut app, ports) = audio_desk();
        app.midi_ports_seen = names(&["Box:Box MIDI 1", "Keys:Keys MIDI 1"]);
        app.set_channel_input_spec(1, "midi:Keys:Keys MIDI 1 24:0");
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys:Keys MIDI 1"]));
        let slot = ports.source_slots().iter().position(|s| s == "Keys:Keys MIDI 1").unwrap();
        let route = app.midi_routes()[1];
        assert!(route.admits(slot as u8, 0), "open, and its track does not hear it");
        assert!(!route.admits(0, 0), "the track hears everything");
        assert!(!app.input_chip_text(1).contains('!'), "{}", app.input_chip_text(1));

        let ticked = |app: &mut TangentApp| -> Vec<String> {
            app.open_midi_inputs_dialog(1);
            match app.dialog.as_ref() {
                Some(Dialog::MidiInputs { devices, .. }) => {
                    devices.iter().filter(|d| d.on).map(|d| d.name.clone()).collect()
                }
                _ => panic!("the window did not open"),
            }
        };
        assert_eq!(ticked(&mut app), names(&["Keys:Keys MIDI 1"]));
        let untick = |app: &mut TangentApp, device: &str| {
            app.apply_dialog_action(DialogAction::MidiInputDevice { lane: 1, device: device.to_owned(), on: false });
        };
        untick(&mut app, "Keys:Keys MIDI 1");
        assert!(app.channel_midi_sel(1).is_everything(), "it cannot be taken away");

        // A second one like it: a track that has the name without an address
        // hears both, and one of the two can be taken away.
        app.set_channel_input_spec(1, "midi:Keys:Keys MIDI 1");
        app.midi_ports_seen = names(&["Box:Box MIDI 1", "Keys:Keys MIDI 1 24:0", "Keys:Keys MIDI 1 28:0"]);
        assert_eq!(ticked(&mut app), names(&["Keys:Keys MIDI 1 24:0", "Keys:Keys MIDI 1 28:0"]));
        untick(&mut app, "Keys:Keys MIDI 1 28:0");
        assert_eq!(app.channel_midi_sel(1).devices, names(&["Keys:Keys MIDI 1 24:0"]));
    }

    /// **Assignments outlive a second controller like the first**, on Linux,
    /// where both are called by their addresses while both are there: the knob
    /// goes on moving its control, the list does not say it is unplugged, and
    /// the same knob is on the same control once.
    ///
    /// Bites: with the names compared to the letter the device was closed and
    /// its knob did nothing.
    #[test]
    fn a_second_controller_like_it_leaves_the_assignments() {
        let _linux = crate::midi_port_name::AsOnLinux::new();
        let master: ControlName = "band:master".parse().unwrap();
        let (ctx, mut app, ports) = audio_desk();
        let jump = |device: &str| Assignment { way: Way::Jump, ..on(device) };
        let turn = |app: &mut TangentApp, device: &str, v: u8| {
            app.reconcile_midi_ports();
            assert!(ports.open_ports().iter().any(|p| p == device), "{device} is not open: {:?}", ports.open_ports());
            let slot = ports.source_slots().iter().position(|s| s == device).unwrap() as u8;
            assert!(app.control_table().holds(slot, &[0xB0, 21, v]), "the table does not know {device}");
            app.hear_control(slot, 1, &[0xB0, 21, v], false);
            app.move_controls(&ctx);
            (app.control_read(&master).expect("the master") * 127.0).round() as u8
        };
        app.midi_ports_seen = names(&["Keys", "Box:Box"]);
        app.assign_control(jump("Box:Box"));
        assert_eq!(turn(&mut app, "Box:Box", 30), 30);
        app.midi_ports_seen = names(&["Keys", "Box:Box 24:0", "Box:Box 28:0"]);
        assert_eq!(turn(&mut app, "Box:Box 24:0", 60), 60);
        app.assign_control(jump("Box:Box 24:0"));
        assert_eq!(app.controls.map.iter().count(), 1, "the same knob is on the master twice");
        // The other one is taken away again.
        app.midi_ports_seen = names(&["Keys", "Box:Box"]);
        assert_eq!(turn(&mut app, "Box:Box", 90), 90);
    }

    /// **The chord display keeps its keyboard when a second one like it comes
    /// and goes**, on Linux, on a desk with no MIDI track: when what was on its
    /// knobs is taken away while both are there, and when it is the one that
    /// was taken out. It is never open twice under its two names.
    ///
    /// Bites: with the keyboard that is away looked for to the letter, nothing
    /// was open after the assignment was taken away, nor after the keyboard
    /// was taken out. With what is open already compared to the letter, it was
    /// open twice.
    #[test]
    fn the_chord_displays_keyboard_outlives_a_second_like_it() {
        let _linux = crate::midi_port_name::AsOnLinux::new();
        let desk = |plugged: &[&str], open: &str| {
            let (_ctx, app, ports) = audio_desk();
            ports.0.lock().unwrap().open = names(&[open]);
            ports.0.lock().unwrap().plugged = names(plugged);
            (app, ports)
        };
        let plug = |app: &mut TangentApp, ports: &Ports, plugged: &[&str]| {
            ports.0.lock().unwrap().plugged = names(plugged);
            // And a frame after it, for what the first one left behind.
            a_beat(app);
            app.reconcile_midi_ports();
            ports.open_ports()
        };
        let (mut app, ports) = desk(&["Keys"], "Keys");
        app.assign_control(on("Keys"));
        assert_eq!(plug(&mut app, &ports, &["Keys"]), names(&["Keys"]));
        assert_eq!(plug(&mut app, &ports, &["Keys 24:0", "Keys 28:0"]), names(&["Keys 24:0", "Keys 28:0"]));
        app.unassign_control(&on("Keys"));
        app.reconcile_midi_ports();
        assert_eq!(ports.open_ports(), names(&["Keys 24:0"]), "nobody listens to the keyboard");
        assert_eq!(plug(&mut app, &ports, &["Keys"]), names(&["Keys 24:0"]), "it is open twice, or not at all");

        let (mut app, ports) = desk(&["Keys 24:0", "Keys 28:0"], "Keys 24:0");
        assert_eq!(plug(&mut app, &ports, &["Keys 24:0", "Keys 28:0"]), names(&["Keys 24:0"]));
        ports.0.lock().unwrap().dead = names(&["Keys 24:0"]);
        assert_eq!(plug(&mut app, &ports, &["Keys"]), names(&["Keys"]), "the one that is left is not heard");
        assert_eq!(plug(&mut app, &ports, &["Keys 24:0", "Keys 28:0"]), names(&["Keys"]));
    }

    /// **Two controllers alike that one assignment stands for**, on Linux:
    /// the hold is the one's that has it, so the other one's knob waits for
    /// the control like any knob, and so does the first one's after that.
    ///
    /// Bites: with one hold for the two, the second one's first message threw
    /// the master from 30 to 100.
    #[test]
    fn the_same_knob_of_a_second_controller_waits_for_the_control() {
        let _linux = crate::midi_port_name::AsOnLinux::new();
        let master: ControlName = "band:master".parse().unwrap();
        let (ctx, mut app, ports) = audio_desk();
        app.midi_ports_seen = names(&["Keys", "Box:Box 24:0", "Box:Box 28:0"]);
        app.assign_control(on("Box:Box"));
        app.reconcile_midi_ports();
        assert!(app.control_set(&master, 25.0 / 127.0));
        let mut turn = |device: &str, v: u8| {
            let slot = ports.source_slots().iter().position(|s| s == device).unwrap() as u8;
            app.hear_control(slot, 1, &[0xB0, 21, v], false);
            app.move_controls(&ctx);
            (app.control_read(&master).expect("the master") * 127.0).round() as u8
        };
        assert_eq!(turn("Box:Box 24:0", 25), 25);
        assert_eq!(turn("Box:Box 24:0", 30), 30, "fixture: the first one has hold");
        assert_eq!(turn("Box:Box 28:0", 100), 30, "the second one threw it");
        assert_eq!(turn("Box:Box 28:0", 20), 20, "it does not take hold on the way");
        assert_eq!(turn("Box:Box 28:0", 90), 90);
        assert_eq!(turn("Box:Box 24:0", 31), 90, "the first one threw it");
    }

    /// **The open MIDI Inputs window has a row for each device and no more**
    /// when a second keyboard like the first comes and goes, on Linux, where
    /// both change their names for it. A row for a name nobody has any more
    /// says "not connected", and to untick it took the track's keyboard away.
    ///
    /// Bites: with the rows compared to the letter, there were three rows for
    /// the two, and three again for the one.
    #[test]
    fn the_open_midi_inputs_window_follows_a_second_keyboard_like_the_first() {
        let _linux = crate::midi_port_name::AsOnLinux::new();
        let (_ctx, mut app, _ports) = audio_desk();
        app.midi_ports_seen = names(&["Keys:Keys"]);
        app.set_channel_input_spec(1, "midi:Keys:Keys");
        app.open_midi_inputs_dialog(1);
        for there in [&["Keys:Keys 24:0", "Keys:Keys 28:0"][..], &["Keys:Keys"]] {
            app.midi_ports_seen = names(there);
            app.refresh_midi_inputs_dialog();
            let Some(Dialog::MidiInputs { devices, .. }) = app.dialog.as_ref() else {
                panic!("the window is not open");
            };
            assert!(devices.iter().all(|d| d.on && d.present), "{devices:?}");
            assert_eq!(devices.iter().map(|d| d.name.clone()).collect::<Vec<_>>(), names(there));
        }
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
