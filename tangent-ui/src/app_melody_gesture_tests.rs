//! **A tuned clip under the arrangement's gestures**: whatever is done to a
//! clip that Tangent Melody has edited, the clip or clips that come out of it
//! hold the same notes, and each gesture is one step of undo. A child of
//! `app`, in a file of its own as `arrange_tests` is.

use std::sync::Arc;

use tangent_melody::analysis::{Analysis, Detected};
use tangent_melody::model::{ClipEdits, TrackMacros};
use tangent_melody::plan::{Drifts, Plan, TimeMap};

use super::*;
use crate::arrangement::{ArrClip, ClipKind};
use crate::desk_id::TrackId;
use crate::desk_model::{RowKind, TrackRow};

const RATE: u32 = 48_000;

/// Four notes of eight tenths in a take of four seconds.
fn heard() -> Analysis {
    let mut a = Analysis::empty(RATE, 4 * u64::from(RATE), 1);
    let hops = 800;
    let note = |h: usize| (h % 200 < 160).then(|| 6_000.0 + 100.0 * (h / 200) as f32 + 30.0);
    a.f0_cents = (0..hops).map(|h| note(h).unwrap_or(f32::NAN)).collect();
    a.voiced = (0..hops).map(|h| if note(h).is_some() { 255 } else { 0 }).collect();
    a.energy_db = (0..hops).map(|h| if note(h).is_some() { -20 } else { i8::MIN }).collect();
    a.notes = (0..4u64)
        .map(|n| {
            let start = n * u64::from(RATE);
            let end = start + 38_400;
            Detected { start, vowel: start + 480, end, centre_c: 6_030.0 + 100.0 * n as f32, confidence: 1.0 }
        })
        .collect::<Arc<[Detected]>>();
    a.analysed_to_s = 4.0;
    a.done = true;
    a
}

/// A desk of two audio tracks, the first with a tuned clip of the take on it:
/// one note up a tone and one moved late.
fn desk() -> (TangentApp, u64) {
    let mut s = Settings { show_welcome: false, ..Settings::default() };
    s.plugins.clear();
    s.rows = (0..2)
        .map(|k| {
            let mut r = TrackRow::vacant(TrackId(700 + k));
            r.kind = Some(RowKind::Audio);
            r.added = true;
            r
        })
        .collect();
    s.next_track_id = 702;
    s.arm_unsaid = false;
    let quiet = Caps { persist_global_settings: false, ..Caps::DESKTOP };
    let mut app = TangentApp::with_license(&egui::Context::default(), s, quiet, tiers::free("melody-gestures"));
    app.settings.arr_snap = false;
    let mut clip = ArrClip {
        kind: ClipKind::Audio,
        path: "media/take.wav".to_owned(),
        start_s: 2.0,
        len_s: 4.0,
        ..ArrClip::default()
    };
    let mut edits = ClipEdits::snapshot_from(&heard());
    assert!(edits.shift(&[1], 200) && edits.move_notes(&[2], 960));
    crate::melody::set_edits(&mut clip, Some(&edits));
    let id = app.arrangement.add_clip(clip);
    app.arr_save_edits();
    app.undo_reset();
    (app, id)
}

fn plan(app: &TangentApp, clip: &ArrClip) -> Plan {
    app.melody_plan(&mut Drifts::default(), clip, app.track_id_at(clip.lane), &heard())
}

/// Where the take's frame zero would be heard: what a trim and a split may
/// not move, and a move moves by as much as it moves the clip.
fn origin(clip: &ArrClip) -> f64 {
    crate::melody::ClipMap::new(clip, RATE, heard().frames).heard_s(0.0)
}

/// Run `gesture` on the tuned clip and hold every clip that comes of it to
/// the notes the clip had, each `moved` seconds from where it was; then one
/// undo has to bring back the document the gesture found.
fn keeps_its_notes(name: &str, clips: usize, moved: &[f64], gesture: impl FnOnce(&mut TangentApp, u64)) {
    let (mut app, id) = desk();
    let before = app.arrangement.clips.clone();
    let (want, from) = (plan(&app, &before[0]), origin(&before[0]));
    assert!(!want.pitch_is_identity() && !want.anchors.is_empty(), "the fixture has no edit");
    let at = app.hist_at;
    gesture(&mut app, id);
    let after = app.arrangement.clips.clone();
    assert_eq!(after.len(), clips, "{name}");
    let mut stands: Vec<f64> = Vec::new();
    for clip in &after {
        assert_eq!(plan(&app, clip), want, "{name}: clip {} plays other notes", clip.id);
        stands.push(origin(clip) - from);
    }
    stands.sort_by(f64::total_cmp);
    for (is, want) in stands.iter().zip(moved) {
        assert!((is - want).abs() < 1.0e-6, "{name}: the notes stand at {stands:?}, not {moved:?}");
    }
    assert_eq!(app.hist_at, at + 1, "{name} is not one moment");
    assert!(app.take_clips_dirty(), "{name} tells the host nothing");
    app.undo();
    assert_eq!(app.arrangement.clips, before, "{name} is not undone in one step");
    assert_eq!(app.hist_at, at);
}

/// **Every gesture on a tuned clip keeps its notes.**
/// Undone (`arr_split_at_playhead` giving its tail a fresh `extra`), the split
/// leaves a tail that plays the take as it was sung.
#[test]
fn a_tuned_clip_keeps_its_notes_under_every_gesture() {
    let select = |app: &mut TangentApp, id: u64| {
        app.arr_multi.clear();
        app.arr_selected = Some(id);
    };
    keeps_its_notes("split", 2, &[0.0, 0.0], |app, id| {
        select(app, id);
        app.recorder.position_s = 3.7;
        app.arr_split_at_playhead();
    });
    keeps_its_notes("duplicate", 2, &[0.0, 5.0], |app, id| {
        select(app, id);
        app.arr_copy();
        app.recorder.position_s = 7.0;
        app.arr_paste();
    });
    keeps_its_notes("trim from the left", 1, &[0.0], |app, id| {
        app.arr_trim_left(id, 2.9);
        app.arr_save_edits();
    });
    keeps_its_notes("trim from the right", 1, &[0.0], |app, id| {
        app.arr_trim_right(id, 4.4);
        app.arr_save_edits();
    });
    keeps_its_notes("move", 1, &[1.5], |app, id| {
        app.arr_move_orig = vec![(id, 2.0, 0)];
        app.arr_move(id, 3.5, 0.0, Some(0));
        app.arr_save_edits();
    });
    keeps_its_notes("loop", 1, &[0.0], |app, id| {
        let clip = app.arr_clip_mut(id).expect("the clip");
        clip.loop_s = clip.len_s;
        app.arr_trim_right(id, 14.0);
        app.arr_save_edits();
    });
    keeps_its_notes("record over the middle", 2, &[0.0, 0.0], |app, _| {
        app.arr_carve(0, 3.0, 3.5);
        app.arr_save_edits();
    });
}

/// **A copied track plays the notes of the one it was copied from**: its clips
/// carry their own edits, and what its Melody does to all of them is kept by
/// track, so the copy takes that with it.
/// Undone (`paste_melody_macros` not called), the copy's notes are left where
/// they were sung around the edited two.
#[test]
fn a_pasted_track_keeps_its_melodys_macros() {
    let (mut app, _) = desk();
    let mut doc = crate::melody::doc(&app.arrangement);
    let macros = TrackMacros { center: 1.0, correct: 0.6, ..TrackMacros::default() };
    doc.tracks.insert(app.track_id_at(0).to_string(), macros);
    crate::melody::set_doc(&mut app.arrangement, &doc);
    app.arr_save_edits();
    app.undo_reset();
    let (before, at) = (app.arrangement.clone(), app.hist_at);
    let want = plan(&app, &before.clips[0]);

    app.copy_track(0);
    assert!(app.paste_track_below(0), "the paste was refused");
    let copied = app.arrangement.clips.iter().find(|c| c.lane == 1).expect("the copy").clone();
    assert_eq!(plan(&app, &copied), want, "the copy plays other notes");
    assert_eq!(plan(&app, &app.arrangement.clips[0]), want, "the original does now");
    assert_eq!(app.hist_at, at + 1, "a paste is not one moment");
    app.undo();
    assert_eq!(app.arrangement.extra, before.extra);
    assert_eq!(app.arrangement.clips, before.clips);
}
