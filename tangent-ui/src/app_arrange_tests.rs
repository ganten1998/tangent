//! **Two arrangement interactions, through the app's own roads**
//! (`docs/design/arrangement-route-drag-and-any-clip.md`): a track routed
//! into another by ONE road that every gesture takes, and an audio clip
//! allowed on any track that is not a bus. A child of `app`, in a file of
//! its own as `bus_tests` is, so it reads the app's private roads the way
//! its `tests` module does.
//!
//! **This file is the contract for that lane and is not the builder's to
//! edit.** It names an API the lane has to make
//! (`TangentApp::route_track_to`, `routing::RouteRefusal`), so it does not
//! compile until that exists, which is where the lane starts. The gesture
//! tests (a pointer dragged from a routing control) are the builder's to
//! write beside the header-drag tests in `app.rs`, by the names the design
//! note lists.
//!
//! **Nothing here reaches a real home**: every app is built with
//! `persist_global_settings` off and a per-test licence store under the temp
//! dir (`tiers`), and the project is made in a scratch folder of its own.

use super::tests::project_scratch;
use super::*;
use crate::arrangement::ClipKind;
use crate::desk_id::TrackId;
use crate::desk_model::{RowKind, TrackRow};
use crate::recorder::{BusRole, ChannelKind};
use crate::routing::{LaneTarget, RouteRefusal};
use tangent_core::license::LicenseStore;

/// The desktop's capabilities without the settings file.
const QUIET: Caps = Caps {
    persist_global_settings: false,
    ..Caps::DESKTOP
};

/// A desk of `n` MIDI tracks, ids from 700, named `T0` and on.
fn desk(n: usize) -> Settings {
    let mut s = Settings {
        show_welcome: false,
        ..Settings::default()
    };
    s.plugins.clear();
    s.routes = crate::routing::Routes::default();
    s.insert_keys = crate::routing::KeyEdges::default();
    s.rows = (0..n)
        .map(|k| {
            let mut r = TrackRow::vacant(TrackId(700 + k as u32));
            r.kind = Some(RowKind::Midi);
            r.added = true;
            r.name = format!("T{k}");
            r
        })
        .collect();
    s.next_track_id = 700 + n as u64;
    s.arm_unsaid = false;
    s
}

/// An app on `settings`, its history starting there.
fn app_on(settings: Settings, store: LicenseStore) -> (egui::Context, TangentApp) {
    let ctx = egui::Context::default();
    let mut app = TangentApp::with_license(&ctx, settings, QUIET, store);
    app.undo_reset();
    (ctx, app)
}

// ── a track routed into another ────────────────────────────────────────────

/// **A route is made by one road, and it is one moment.** `route_track_to`
/// is what the routing window's Add and every drag call: the route is in
/// the desk, the history moved by exactly one step, undo takes the route
/// away and redo brings it back.
#[test]
fn a_route_is_made_by_one_road_and_is_one_moment() {
    let (_ctx, mut app) = app_on(desk(4), tiers::free("arr-route-one"));
    let at = app.hist_at;
    assert_eq!(app.route_track_to(0, 2), Ok(()));
    assert_eq!(app.settings.routes.0.len(), 1, "the route is not on the desk");
    let (from, target) = (app.settings.routes.0[0].from, app.settings.routes.0[0].target);
    assert_eq!(from, app.row_node(0));
    assert_eq!(target, crate::routing::Target::Node(app.row_node(2)));
    assert_eq!(app.hist_at, at + 1, "a route made was not one moment");
    app.undo();
    assert!(app.settings.routes.0.is_empty(), "undo left the route");
    app.redo();
    assert_eq!(app.settings.routes.0.len(), 1, "redo did not bring the route back");
    // A bus takes one the same way, and a track may hold two routes, as it
    // may from the window.
    let bus = app.new_bus(BusRole::Bus).expect("a bus");
    assert_eq!(app.route_track_to(0, bus), Ok(()));
    assert_eq!(app.settings.routes.0.len(), 2);
}

/// **What cannot take a route says why, and changes nothing.** Itself, a
/// folder, a row nobody uses, a row past the desk, a route that is already
/// there, and one that would feed the track back into itself: each is
/// refused by name, leaves the routes as they were, and leaves no moment
/// in the history.
#[test]
fn a_route_that_cannot_be_is_refused_by_name_and_leaves_nothing() {
    let (_ctx, mut app) = app_on(desk(5), tiers::free("arr-route-refused"));
    app.toggle_folder(3);
    assert_eq!(app.route_track_to(0, 1), Ok(()), "fixture: 0 into 1");
    let (routes, at) = (app.settings.routes.clone(), app.hist_at);
    let cases = [
        (0usize, 0usize, RouteRefusal::Itself),
        (0, 3, RouteRefusal::Folder),
        (0, 1, RouteRefusal::Already),
        (1, 0, RouteRefusal::Loop),
        (0, 400, RouteRefusal::NotARow),
        (400, 0, RouteRefusal::NotARow),
    ];
    for (from, to, why) in cases {
        assert_eq!(app.route_track_to(from, to), Err(why), "{from} into {to}");
        assert_eq!(app.settings.routes, routes, "{from} into {to}: a refused route changed the desk");
        assert_eq!(app.hist_at, at, "{from} into {to}: a refusal left a moment");
        assert!(!why.said().is_empty() && !why.said().contains('\u{2014}'), "{why:?} has nothing to say, or says it with a dash");
    }
    // A longer way round is still a loop: 1 into 2, then 2 into 0.
    assert_eq!(app.route_track_to(1, 2), Ok(()));
    assert_eq!(app.route_track_to(2, 0), Err(RouteRefusal::Loop));
}

/// **The routing window's Add takes the same road**, so what a drag refuses
/// the window refuses: it used to check for a loop and nothing else, and a
/// folder asked for by its row became a route into a folder. Refused there
/// too now, said, and no moment.
#[test]
fn the_routing_windows_add_takes_the_same_road() {
    let (_ctx, mut app) = app_on(desk(4), tiers::free("arr-route-window"));
    app.toggle_folder(2);
    let (at, notes) = (app.hist_at, app.said().notes().len());
    app.apply_dialog_action(DialogAction::AddRoute { from: 0, target: LaneTarget::Channel(2) });
    assert!(app.settings.routes.0.is_empty(), "the window routed a track into a folder");
    assert_eq!(app.hist_at, at, "a refusal left a moment");
    assert!(app.said().notes().len() > notes, "the refusal said nothing");
    app.apply_dialog_action(DialogAction::AddRoute { from: 0, target: LaneTarget::Channel(1) });
    assert_eq!(app.settings.routes.0.len(), 1, "the window's Add made no route");
    assert_eq!(app.hist_at, at + 1, "the window's Add was not one moment");
    // A hardware output is the window's alone and still goes through.
    app.apply_dialog_action(DialogAction::AddRoute { from: 1, target: LaneTarget::Hardware { first: 2, stereo: true } });
    assert_eq!(app.settings.routes.0.len(), 2, "a route to a hardware output was lost");
}

// ── any clip on any track ──────────────────────────────────────────────────

/// **An audio clip goes onto a MIDI track by every road, and the track
/// stays what it was.** A track's kind is what it takes IN (`the input IS
/// the kind`); what it holds on the timeline is the clip's own business.
/// The import (a drop from the Finder and Insert Media both come this way)
/// and the drag from lane to lane each refused a MIDI track, while paste
/// never did. All three agree now. A bus still holds no clip.
#[test]
fn an_audio_clip_goes_onto_a_midi_track_by_every_road() {
    let root = project_scratch("arr-any-clip");
    let (_ctx, mut app) = app_on(desk(4), tiers::free("arr-any-clip"));
    app.bootstrap_project(&root.join("Projects"));
    let file = root.join("solo.wav");
    std::fs::write(&file, b"pcm, allegedly").expect("write");

    // The import, aimed at a MIDI track.
    app.import_audio_at(&file, 1, 2.0).expect("a MIDI track refused an audio file");
    let clip = app.arrangement().clips[0].clone();
    assert_eq!((clip.kind, clip.lane), (ClipKind::Audio, 1), "the file did not land where it was aimed");
    assert_eq!(app.channel_kind(1), Some(ChannelKind::Midi), "holding an audio clip changed what the track takes in");
    assert_eq!(app.arrangement().clips.len(), 1);

    // The drag: MIDI track to MIDI track, onto an audio track, and back.
    app.arr_move(clip.id, 2.0, 0.0, Some(2));
    assert_eq!(app.arrangement().clips[0].lane, 2, "a MIDI track refused an audio clip dragged onto it");
    app.set_channel_input_spec(3, "in:0");
    assert_eq!(app.channel_kind(3), Some(ChannelKind::Audio), "fixture: an audio track");
    app.arr_move(clip.id, 2.0, 0.0, Some(3));
    assert_eq!(app.arrangement().clips[0].lane, 3);
    app.arr_move(clip.id, 2.0, 0.0, Some(0));
    assert_eq!(app.arrangement().clips[0].lane, 0, "an audio clip could not come back onto a MIDI track");

    // A bus holds no clips: the drag leaves the clip on its lane, and an
    // import aimed at one makes a track for the file, as it always did.
    let bus = app.new_bus(BusRole::Bus).expect("a bus");
    app.arr_move(clip.id, 2.0, 0.0, Some(bus));
    assert_eq!(app.arrangement().clips[0].lane, 0, "a clip was dragged onto a bus");
    app.import_audio_at(&file, bus, 6.0).expect("an import aimed at a bus makes a track");
    assert!(
        app.arrangement().clips.iter().all(|c| !app.is_bus(c.lane)),
        "an import left a clip on a bus"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// **A MIDI clip still goes anywhere a clip can**, as it has since 4.62:
/// the change is the other half of that asymmetry, not a new rule for this
/// one.
#[test]
fn a_midi_clip_still_goes_onto_any_track() {
    let root = project_scratch("arr-any-midi");
    let (_ctx, mut app) = app_on(desk(3), tiers::free("arr-any-midi"));
    app.bootstrap_project(&root.join("Projects"));
    let mid = root.join("riff.mid");
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"MThd");
    b.extend_from_slice(&6u32.to_be_bytes());
    b.extend_from_slice(&[0, 1, 0, 1]);
    b.extend_from_slice(&480u16.to_be_bytes());
    let track = [0x00, 0x90, 60, 100, 0x83, 0x60, 60, 0, 0x00, 0xFF, 0x2F, 0x00];
    b.extend_from_slice(b"MTrk");
    b.extend_from_slice(&(track.len() as u32).to_be_bytes());
    b.extend_from_slice(&track);
    std::fs::write(&mid, &b).expect("write mid");
    app.set_channel_input_spec(2, "in:0");
    app.import_midi_at(&mid, 2, 1.0).expect("an audio track refused a MIDI file");
    let id = app.arrangement().clips[0].id;
    assert_eq!(app.arrangement().clips[0].kind, ClipKind::Midi);
    app.arr_move(id, 1.0, 0.0, Some(0));
    assert_eq!(app.arrangement().clips[0].lane, 0);
    app.arr_move(id, 1.0, 0.0, Some(2));
    assert_eq!(app.arrangement().clips[0].lane, 2);
    let _ = std::fs::remove_dir_all(&root);
}
