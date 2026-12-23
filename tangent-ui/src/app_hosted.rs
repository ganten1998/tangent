//! **A hosted plugin's own parameters, as a controller sees them**
//! (`docs/design/midi-assign.md`): read, set, and picked by touching a knob in
//! the plugin's own window.
//!
//! The plugin is the host's. It says each frame where the parameters stand
//! that somebody watches ([`TangentApp::hosted_params_watched`],
//! [`TangentApp::set_hosted_readings`]), before the controllers' messages are
//! heard, so a knob a hand has just moved in the plugin's window is read where
//! it is now and not where the controller left it. A set goes back by the
//! request a built-in's knob goes by.
//!
//! One of Tangent's own units is not here: its knobs are its face's
//! (`set_bay_param`).

use super::TangentApp;
use crate::control_name::ControlName;
use crate::desk_id::{Node, SeatBay};
use crate::ports::{HostedHold, HostedReading};
use crate::recorder::RecorderRequest;
use std::collections::HashMap;

/// What the app knows of hosted plugins' parameters.
#[derive(Default)]
pub(super) struct HostedParams {
    /// Where each watched one stands, as the host said last.
    readings: HashMap<(SeatBay, u32), HostedReading>,
    /// The one a hand took last in its plugin's window, while a person is
    /// assigning.
    touched: Option<(SeatBay, u32)>,
}

impl TangentApp {
    /// Whether somebody else's plugin stands in this bay, whose parameters
    /// are read and set here.
    pub fn is_hosted_bay(&self, sb: SeatBay) -> bool {
        self.plugin(sb).is_some_and(|path| !crate::dialogs::is_builtin(path))
    }

    /// **The parameters whose place somebody needs**, for the host: the
    /// assigned ones whose plugin is in its bay, and the one just touched.
    pub fn hosted_params_watched(&self) -> Vec<(SeatBay, u32)> {
        let assigned = self.controls.map.iter().filter(|a| self.tenant_is_in(a)).filter_map(|a| match a.target {
            ControlName::Param { bay, id } => Some((bay, id)),
            _ => None,
        });
        let mut all: Vec<(SeatBay, u32)> =
            assigned.chain(self.hosted.touched).filter(|(bay, _)| self.is_hosted_bay(*bay)).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// **Where the watched ones stand**, once a frame, all of them. One that
    /// is missing is not there to be moved.
    pub fn set_hosted_readings(&mut self, readings: Vec<(SeatBay, u32, HostedReading)>) {
        self.hosted.readings.clear();
        self.hosted.readings.extend(readings.into_iter().map(|(bay, id, r)| ((bay, id), r)));
    }

    /// **Where the parameter stands**, 0 to 1. `None` when it is not there, or
    /// when the plugin has no place left for it, which no turn can change.
    /// One a curve plays is there: it reads as the setting and not the curve.
    pub fn hosted_param_read(&self, sb: SeatBay, id: u32) -> Option<f32> {
        let r = self.hosted.readings.get(&(sb, id))?;
        (r.hold != HostedHold::Full).then_some(r.value)
    }

    /// **Why a turn of it does nothing**, for the list and for whoever asks;
    /// `None` when the parameter is not there.
    pub fn hosted_param_hold(&self, sb: SeatBay, id: u32) -> Option<HostedHold> {
        self.hosted.readings.get(&(sb, id)).map(|r| r.hold)
    }

    /// **Put the parameter at `v`**, 0 to 1 and clamped to that. `false`,
    /// without a word, when it was not allowed: it is not there, a curve plays
    /// it, its track is frozen, or the plugin is full.
    ///
    /// No undo step, as for a built-in's knob: the plugin keeps its own value
    /// and saves it.
    pub fn hosted_param_set(&mut self, sb: SeatBay, id: u32, v: f32) -> bool {
        let frozen = match sb.seat.node {
            Node::Track(track) => self.row_of(track).is_some_and(|n| self.lane_frozen(n).is_some()),
            _ => false,
        };
        if !v.is_finite() || frozen || !self.is_hosted_bay(sb) {
            return false;
        }
        let v = v.clamp(0.0, 1.0);
        match self.hosted.readings.get_mut(&(sb, id)) {
            // Kept here as well, so that the next message of this same frame
            // reads what this one did.
            Some(r) if r.hold == HostedHold::Free => r.value = v,
            _ => return false,
        }
        self.request_recorder(RecorderRequest::SetInsertParam { bay: sb, id, value: v });
        true
    }

    /// **A hand took this knob in its plugin's own window**, from the host.
    /// Kept only while a person is assigning, so that one turned an hour ago
    /// is not picked when they begin. Answers whether it was kept, and then
    /// there is something to draw.
    pub fn param_touched(&mut self, sb: SeatBay, id: u32) -> bool {
        let keep = self.assigning() && self.is_hosted_bay(sb);
        if keep {
            self.hosted.touched = Some((sb, id));
        }
        keep
    }

    /// **The parameter to pick while assigning**, once: the one whose knob a
    /// hand took last in its plugin's window.
    pub fn take_touched_param(&mut self) -> Option<ControlName> {
        let (bay, id) = self.hosted.touched.take()?;
        self.is_hosted_bay(bay).then_some(ControlName::Param { bay, id })
    }

    /// **Whether a person is assigning.** Channel pressure is never assigned
    /// to anything, so the shared table lets it wake the window then and at no
    /// other time.
    pub fn assigning(&self) -> bool {
        self.controls.map.table().wakes(0, &[0xD0, 0])
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::headless;
    use super::*;
    use crate::control_name::{Assignment, Home, Source, Way};
    use crate::desk_id::Rack;
    use crate::host::Caps;

    const THEIRS: &str = "/Library/Audio/Plug-Ins/VST3/Room.vst3";

    /// An app with somebody's plugin in the master's first bay and one of its
    /// parameters assigned.
    fn app() -> (egui::Context, TangentApp, SeatBay) {
        let (ctx, mut app) = headless(Caps::DESKTOP);
        let bay = SeatBay::new(Node::Master, Rack::Chain(0), 0);
        app.settings.plugins.clear();
        app.settings.plugins.insert(bay, THEIRS.into());
        assign(&mut app, bay, 7);
        sets(&mut app);
        (ctx, app, bay)
    }

    fn assign(app: &mut TangentApp, bay: SeatBay, id: u32) {
        let mut a = Assignment::new("Knobs", 0, Source::Cc(21), ControlName::Param { bay, id }, Way::Pickup);
        a.tenant = app.plugin(bay).unwrap_or_default().to_owned();
        app.controls.map.list_mut(Home::Project).add(a);
    }

    fn at(value: f32, hold: HostedHold) -> HostedReading {
        HostedReading { value, hold }
    }

    fn sets(app: &mut TangentApp) -> Vec<(SeatBay, u32, f32)> {
        std::iter::from_fn(|| app.take_recorder_request())
            .filter_map(|r| match r {
                RecorderRequest::SetInsertParam { bay, id, value } => Some((bay, id, value)),
                _ => None,
            })
            .collect()
    }

    /// **The host is asked for what is assigned and there, and for nothing
    /// else**, or a plugin would be asked for its whole list every frame.
    ///
    /// Bites: without `tenant_is_in` the parameter of the plugin that had left
    /// was watched; without `is_hosted_bay` the built-in's was.
    #[test]
    fn only_an_assigned_parameter_of_a_hosted_plugin_is_watched() {
        let (_ctx, mut app, bay) = app();
        assert_eq!(app.hosted_params_watched(), [(bay, 7)]);
        app.settings.plugins.insert(bay, "/another.vst3".into());
        assert_eq!(app.hosted_params_watched(), [], "its plugin has left the bay");
        app.settings.plugins.insert(bay, "@tangent-amp".into());
        assign(&mut app, bay, 2);
        assert_eq!(app.hosted_params_watched(), [], "a built-in's knobs are its face's");
    }

    /// **A set is one request, read back in the same frame**, and refused
    /// where nothing would come of it.
    ///
    /// Bites: with `hold` not asked, the one under a curve and the one with no
    /// place were requested; without the mirror the read stayed 0.5.
    #[test]
    fn a_hosted_parameter_is_set_when_it_can_be_and_refused_when_not() {
        let (_ctx, mut app, bay) = app();
        assert_eq!(app.hosted_param_read(bay, 7), None, "the host has not said yet");
        assert!(!app.hosted_param_set(bay, 7, 0.2));
        app.set_hosted_readings(vec![
            (bay, 7, at(0.5, HostedHold::Free)),
            (bay, 8, at(0.5, HostedHold::Curve)),
            (bay, 9, at(0.5, HostedHold::Full)),
        ]);
        assert!(app.hosted_param_set(bay, 7, 0.75));
        assert_eq!(app.hosted_param_read(bay, 7), Some(0.75));
        assert!(app.hosted_param_set(bay, 7, 4.0));
        for (id, v) in [(8, 0.2), (9, 0.2), (10, 0.2), (7, f32::NAN)] {
            assert!(!app.hosted_param_set(bay, id, v), "parameter {id} at {v}");
        }
        assert_eq!(sets(&mut app), [(bay, 7, 0.75), (bay, 7, 1.0)]);
        assert_eq!(app.hosted_param_read(bay, 8), Some(0.5), "a curve plays it and it is there");
        assert_eq!(app.hosted_param_read(bay, 9), None, "no turn can move it");
        assert_eq!(app.hosted_param_hold(bay, 9), Some(HostedHold::Full));
        // What the host no longer says is gone.
        app.set_hosted_readings(Vec::new());
        assert_eq!(app.hosted_param_read(bay, 7), None);
    }

    /// **A frozen track holds its plugins' knobs too**, without a word: a
    /// sweep would say it a hundred times.
    ///
    /// Bites: without the check the request went out.
    #[test]
    fn a_frozen_tracks_plugin_is_not_turned() {
        let (_ctx, mut app, _) = app();
        let bay = SeatBay::new(Node::Track(app.settings.rows[0].id), Rack::Chain(0), 0);
        app.settings.plugins.insert(bay, THEIRS.into());
        app.set_hosted_readings(vec![(bay, 7, at(0.5, HostedHold::Free))]);
        assert!(app.hosted_param_set(bay, 7, 0.2), "fixture: the track is not frozen yet");
        app.note_frozen(0, "/frozen.wav".into(), 1.0);
        assert!(app.lane_frozen(0).is_some(), "fixture: the track did not freeze");
        sets(&mut app);
        assert!(!app.hosted_param_set(bay, 7, 0.4));
        assert_eq!(sets(&mut app), []);
    }

    /// **A knob touched in the plugin's window is picked once, and only while
    /// a person is assigning.**
    ///
    /// Bites: without `assigning` the touch from before was picked.
    #[test]
    fn a_touched_knob_is_picked_only_while_assigning() {
        let (_ctx, mut app, bay) = app();
        assert!(!app.param_touched(bay, 3), "nobody is assigning");
        assert_eq!(app.take_touched_param(), None);
        app.control_table().set_learning(true);
        assert!(app.param_touched(bay, 3));
        assert_eq!(app.hosted_params_watched(), [(bay, 3), (bay, 7)], "the picked one shows where it stands");
        assert_eq!(app.take_touched_param(), Some(ControlName::Param { bay, id: 3 }));
        assert_eq!(app.take_touched_param(), None, "one touch was picked twice");
        app.control_table().set_learning(false);
        assert!(!app.assigning());
    }
}
