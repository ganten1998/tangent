//! **Between the app and the plugins in its bays**, once a frame: where the
//! parameters stand that a controller moves, and the knob a hand has just
//! taken in a plugin's own window (`docs/design/midi-assign.md`).
//!
//! The app names a bay by the track it belongs to and the engine by the rack
//! it plays in; the bridge knows both.

use tangent_ui::app::TangentApp;
use tangent_ui::automation::{AutoLane, AutoParam, Automation};
use tangent_ui::desk_id::{auto_key, Node, SeatBay, TrackId};
use tangent_ui::ports::{HostedHold, HostedReading};

use crate::engine_bridge::Bridge;
use crate::instrument::Engine;

/// **Bring the app what it asks of its hosted plugins.** Answers whether the
/// next frame should come by itself.
///
/// After `poll_editor`, which is where a plugin's window is heard, and BEFORE
/// the frame's controller messages: a knob moved in a plugin's window while
/// Tangent drew nothing is known then, and the controller waits to reach it
/// instead of pulling it back.
///
/// `auto` is what the engine is playing, so a row that is bypassed holds
/// nothing.
pub(crate) fn hosted_params(
    app: &mut TangentApp,
    bridge: &Bridge,
    engine: &mut Engine,
    auto: Option<&Automation>,
) -> bool {
    if let Some((rack, bay, id)) = engine.take_touched_param() {
        if let Some(sb) = bridge.bay_at_engine((rack, bay)) {
            app.param_touched(sb, id);
        }
    }
    let watched = app.hosted_params_watched();
    let ids = if watched.is_empty() { Vec::new() } else { app.track_ids() };
    let readings = watched
        .into_iter()
        .filter_map(|(sb, id)| {
            let (rack, bay) = bridge.engine_bay(sb)?;
            let now = engine.hosted_param_at(rack, bay, id)?;
            // A curve on an instrument's parameter is drawn and does not
            // play (`Backend::process_voice`), so it holds nothing.
            let voice = engine.insert_at(rack, bay).is_some_and(|l| l.voice);
            let hold = if !voice && auto.is_some_and(|a| plays(a, sb, id, &ids)) {
                HostedHold::Curve
            } else if now.full {
                HostedHold::Full
            } else {
                HostedHold::Free
            };
            Some((sb, id, HostedReading { value: now.value, hold }))
        })
        .collect();
    app.set_hosted_readings(readings);
    // A hand in a plugin's window moves nothing in ours, so nothing would
    // draw what it picked.
    app.assigning() && engine.open_insert_editors() > 0
}

/// Whether a curve of `auto` plays parameter `id` of the plugin in `sb`.
/// `ids` are the desk's tracks by row, which is how a curve names its own.
fn plays(auto: &Automation, sb: SeatBay, id: u32, ids: &[TrackId]) -> bool {
    auto.curves().iter().any(|c| {
        let AutoParam::Plugin { bay, id: of } = c.param else {
            return false;
        };
        let node = match c.lane {
            AutoLane::Row(row) => ids.get(row).map(|t| Node::Track(*t)),
            AutoLane::Master => Some(Node::Master),
        };
        of == id && node.and_then(|n| auto_key(n, usize::from(bay))) == Some(sb)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tangent_host::fake::Knob;
    use tangent_record::audio::Timebase;
    use tangent_ui::automation::{Curve, Point, Shape};
    use tangent_ui::desk_id::Rack;
    use tangent_ui::host::Caps;
    use tangent_ui::recorder::RecorderRequest;
    use tangent_ui::settings::Settings;

    /// An app whose first track holds somebody's plugin, the engine playing a
    /// double of it, and the bridge between them.
    fn desk(voice: bool) -> (TangentApp, Bridge, Engine, SeatBay, tangent_host::fake::Fake) {
        let mut s = Settings::default();
        s.plugins.clear();
        s.rows[0].kind = Some(tangent_ui::desk_model::RowKind::Audio);
        let sb = SeatBay::new(Node::Track(s.desk_ids()[0]), Rack::Chain(0), 0);
        s.plugins.insert(sb, "/double.vst3".into());
        // The real settings file is no test's to write.
        let caps = Caps { persist_global_settings: false, ..Caps::DESKTOP };
        let app = TangentApp::with_license(&egui::Context::default(), s, caps, crate::composite::tiers::free("hosted"));
        let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
        let mut bridge = Bridge::new();
        bridge.sync(&app, &mut e);
        let at = bridge.engine_bay(sb).expect("a bay with a lane");
        let own = e.seat_double_at(at, voice, &[Knob::new(7, "Level"), Knob::new(8, "Other")]);
        e.settle_offline();
        (app, bridge, e, sb, own)
    }

    /// The frame's requests, as the host serves them.
    fn serve(app: &mut TangentApp, bridge: &Bridge, e: &mut Engine) {
        while let Some(r) = app.take_recorder_request() {
            if let RecorderRequest::SetInsertParam { bay, id, value } = r {
                let (rack, bay) = bridge.engine_bay(bay).expect("a bay");
                e.set_insert_param_at(rack, bay, id, value);
            }
        }
    }

    /// **Assigning, from a knob in the plugin's window to a controller that
    /// turns it**: the touch names the parameter, the app reads where it
    /// stands, and what it sets is in the plugin's window and read back. A
    /// hand in the window afterwards is read before the next message.
    ///
    /// Bites: with the readings not pushed the parameter was not there; with
    /// the bay not asked of the bridge the touch was lost.
    #[test]
    fn a_touched_knob_is_read_and_turned_by_the_app() {
        let (mut app, bridge, mut e, sb, own) = desk(false);
        app.control_table().set_learning(true);
        own.grab(7);
        own.drag(7, 0.4);
        hosted_params(&mut app, &bridge, &mut e, None);
        assert_eq!(app.hosted_param_read(sb, 7), Some(0.4), "the touched knob is not there to be read");
        assert!(app.hosted_param_set(sb, 7, 0.75));
        serve(&mut app, &bridge, &mut e);
        assert_eq!(own.shown(7), Some(0.75));
        own.drag(7, 0.1);
        hosted_params(&mut app, &bridge, &mut e, None);
        assert_eq!(app.hosted_param_read(sb, 7), Some(0.1));
        assert_eq!(app.take_touched_param().map(|c| c.to_string()), Some(format!("{sb}:p:7")));
    }

    /// **A curve that plays holds the knob, and one that only stands there
    /// does not**: another parameter's, and any curve on an instrument, which
    /// plays none.
    ///
    /// Bites: without the voice asked, the instrument's knob was held.
    #[test]
    fn a_curve_holds_only_the_knob_it_plays() {
        let curve = |id: u32| {
            let mut a = Automation::default();
            let point = Point { at_s: 0.0, value: 0.3, shape: Shape::Linear };
            a.set(Curve::sanitised(AutoLane::Row(0), AutoParam::Plugin { bay: 0, id }, vec![point]));
            a
        };
        for (voice, id, held) in [(false, 7, true), (false, 8, false), (true, 7, false)] {
            let (mut app, bridge, mut e, sb, own) = desk(voice);
            app.control_table().set_learning(true);
            own.grab(7);
            hosted_params(&mut app, &bridge, &mut e, Some(&curve(id)));
            let want = if held { HostedHold::Curve } else { HostedHold::Free };
            assert_eq!(app.hosted_param_hold(sb, 7), Some(want), "voice {voice}, a curve on {id}");
            assert_eq!(app.hosted_param_set(sb, 7, 0.9), !held);
        }
    }
}
