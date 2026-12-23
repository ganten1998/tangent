//! **What a plugin's arrival does to the track it lands on**
//! (`app_seat_rule.rs`), by every road a hand has. The host's half, that it
//! says what it loaded and that a copy and a paste come this way, is
//! `tangent`'s `first_guitar_tests.rs`.

use super::tests::headless;
use super::*;
use crate::desk_id::{Rack, SeatBay};
use crate::faces_amp::AMP_PATH;

const DRIVE: &str = "@tangent-drive";
const HOSTED: &str = "/x/Somebody.vst3";
const BARE: usize = 3;

/// A desk with a bare track on row [`BARE`] and the row past it, empty.
fn a_bare_track() -> TangentApp {
    let (_ctx, mut app) = headless(Caps::DESKTOP);
    assert!(app.add_bare_track(BARE), "fixture: no track was added");
    assert_eq!((app.channel_kind(BARE), app.row_counted(BARE + 1)), (None, false), "fixture");
    app
}

fn bay(app: &TangentApp, row: usize, bay: usize) -> SeatBay {
    app.row_bay(row, bay).expect("a bay")
}

/// The picker opened on `sb` and `path` chosen in it.
fn pick(app: &mut TangentApp, sb: SeatBay, path: &str) {
    app.open_insert_picker(sb);
    app.apply_dialog_action(DialogAction::LoadPlugin { path: Some(path.to_owned()) });
}

/// What a row is fed by, and whether it reads as a track that takes MIDI.
fn fed(app: &TangentApp, row: usize) -> (String, Option<recorder::ChannelKind>) {
    (app.channel_input_spec(row).to_owned(), app.channel_kind(row))
}

fn nothing() -> (String, Option<recorder::ChannelKind>) {
    (String::new(), None)
}

fn notes() -> (String, Option<recorder::ChannelKind>) {
    ("midi:all".to_owned(), Some(recorder::ChannelKind::Midi))
}

/// **An effect leaves a new track as it was, its input still to be chosen;
/// an instrument is wired to the keyboard.** A guitarist's first track on a
/// PC was given its amp before its input, became a MIDI track, and never
/// heard the guitar. Fails with the picker's old bind of any plugin back:
/// the track of each effect reads "midi:all".
#[test]
fn an_effect_leaves_a_new_track_to_choose_its_input() {
    for effect in [AMP_PATH, DRIVE] {
        let mut app = a_bare_track();
        let at = bay(&app, BARE, 0);
        pick(&mut app, at, effect);
        assert_eq!(app.plugin(at), Some(effect));
        assert_eq!(fed(&app, BARE), nothing(), "{effect} chose the track's input");
        assert!(app.row_counted(BARE), "{effect}: the track went");
        // And its input binds afterwards as on any new track.
        assert!(app.set_channel_input_spec(BARE, "0"));
        assert_eq!(app.channel_kind(BARE), Some(recorder::ChannelKind::Audio));
    }
    for instrument in
        [dialogs::BUILTIN_PATH, dialogs::KEYS_PATH, dialogs::DRUMPAD_PATH, dialogs::ANALOG_PATH, dialogs::SAMPLER_PATH]
    {
        let mut app = a_bare_track();
        let at = bay(&app, BARE, 0);
        pick(&mut app, at, instrument);
        assert_eq!(fed(&app, BARE), notes(), "nobody can play {instrument}");
    }
}

/// **What was dialled before the input was chosen is still dialled after.**
/// An effect no longer binds the track, so the amp, then its reverb send,
/// then IN 1 is an ordinary order, and the binding laid the send back to
/// nothing. A track nobody has touched starts dry all the same, a bound one
/// and one made by its binding. Fails with `bare` left out of the binding.
#[test]
fn a_send_turned_up_before_the_input_is_chosen_stays_up() {
    let mut app = a_bare_track();
    let at = bay(&app, BARE, 0);
    pick(&mut app, at, AMP_PATH);
    let strip = recorder::StripRef::Row(BARE);
    assert_eq!(app.strip_send(strip), 0.0, "a new track starts dry");
    app.settings.set_strip_send(strip, 0.4);
    assert!(app.set_channel_input_spec(BARE, "0"));
    assert!((app.strip_send(strip) - 0.4).abs() < 1.0e-6, "choosing the input took the reverb off the amp");
    assert!(app.set_channel_input_spec(BARE + 1, "0"));
    assert_eq!(app.strip_send(recorder::StripRef::Row(BARE + 1)), 0.0, "a track made by its input starts dry");
}

/// **An instrument never takes the input a track has**, and nor does an
/// effect.
#[test]
fn a_track_that_has_its_input_keeps_it() {
    for path in [AMP_PATH, dialogs::KEYS_PATH] {
        let mut app = a_bare_track();
        assert!(app.set_channel_input_spec(BARE, "0"));
        let at = bay(&app, BARE, 0);
        pick(&mut app, at, path);
        assert_eq!(app.channel_input_spec(BARE), "0", "{path} rebound the track");
    }
}

/// **A plugin picked onto a row that is no track yet makes one**, an effect
/// too, as one step to undo: a plugin on a row that is no track is heard by
/// nobody. Fails with the bare track left out of `pick_plugin`.
#[test]
fn a_plugin_on_an_empty_row_makes_a_track_of_it_in_one_step() {
    for (path, is) in [(AMP_PATH, nothing()), (dialogs::KEYS_PATH, notes())] {
        let mut app = a_bare_track();
        let empty = BARE + 1;
        let before = app.hist_at;
        let at = bay(&app, empty, 0);
        pick(&mut app, at, path);
        assert!(app.row_counted(empty), "{path} is on a row that is no track");
        assert_eq!(app.plugin(bay(&app, empty, 0)), Some(path), "{path} stayed behind on the row's old id");
        assert_eq!(fed(&app, empty), is, "{path}");
        assert_eq!(app.hist_at, before + 1, "{path}: one pick is one moment");
        app.undo();
        assert!(!app.row_counted(empty) && app.plugin(bay(&app, empty, 0)).is_none(), "{path}: the pick is not undone whole");
    }
}

/// **Somebody else's plugin says what it is by loading**: until then the
/// track waits, an instrument's is wired as it lands and an effect's never
/// is. The wiring joins the pick, so one undo takes back both; and what a
/// plugin said is remembered for its next arrival. Fails with the arrival
/// never asked for (`ask_when_loaded`), and the one moment with
/// `reopen_moment` emptied.
#[test]
fn a_hosted_plugin_says_what_it_is_when_it_has_loaded() {
    // An instrument.
    let mut app = a_bare_track();
    let at = bay(&app, BARE, 0);
    let before = app.hist_at;
    pick(&mut app, at, HOSTED);
    assert_eq!(fed(&app, BARE), nothing(), "nobody knows what it is yet");
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!(fed(&app, BARE), notes(), "an instrument nobody can play");
    assert_eq!(app.hist_at, before + 1, "the pick and its wiring are two moments");
    app.undo();
    assert_eq!((fed(&app, BARE), app.plugin(at)), (nothing(), None), "the pick is not undone whole");
    app.redo();
    assert_eq!((fed(&app, BARE), app.plugin(at)), (notes(), Some(HOSTED)), "the pick is not redone whole");
    // Known from here on, so the next one is wired where it lands.
    let next = bay(&app, BARE + 1, 0);
    pick(&mut app, next, HOSTED);
    assert_eq!(fed(&app, BARE + 1), notes());

    // An effect.
    let mut app = a_bare_track();
    let at = bay(&app, BARE, 0);
    pick(&mut app, at, HOSTED);
    app.plugin_loaded(at, HOSTED, false);
    assert_eq!(fed(&app, BARE), nothing(), "an effect chose the track's input");
    let next = bay(&app, BARE + 1, 0);
    pick(&mut app, next, HOSTED);
    app.plugin_loaded(next, HOSTED, false);
    assert_eq!(fed(&app, BARE + 1), nothing());
}

/// **A load binds only for the hand that asked for it.** A launch, an undo
/// and a redo load plugins too, and their tracks are as the project has
/// them; and a pick that was undone, replaced or could not load leaves
/// nothing waiting.
#[test]
fn a_load_nobody_asked_for_changes_no_track() {
    // As a launch and a redo load: nobody waiting.
    let mut app = a_bare_track();
    let at = bay(&app, BARE, 0);
    app.set_plugin(at, Some(HOSTED));
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!(fed(&app, BARE), nothing(), "a load bound a track by itself");

    // Undone while it was loading, and redone.
    let mut app = a_bare_track();
    pick(&mut app, at, HOSTED);
    app.undo();
    app.redo();
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!(fed(&app, BARE), nothing());

    // Replaced by an effect while it was loading, then heard from.
    let mut app = a_bare_track();
    pick(&mut app, at, HOSTED);
    pick(&mut app, at, DRIVE);
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!(fed(&app, BARE), nothing(), "a plugin that is gone wired the track");

    // It did not load, and something else came there by itself.
    let mut app = a_bare_track();
    pick(&mut app, at, HOSTED);
    app.plugin_did_not_load(at);
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!(fed(&app, BARE), nothing());
}

/// **Work done while a plugin was loading stays its own step.** The wiring
/// takes the pick's moment up again only while that is the newest there is.
#[test]
fn work_done_during_a_load_is_undone_by_itself() {
    let mut app = a_bare_track();
    let at = bay(&app, BARE, 0);
    pick(&mut app, at, HOSTED);
    assert!(app.add_bare_track(BARE + 1));
    let before = app.hist_at;
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!((fed(&app, BARE), app.hist_at), (notes(), before + 1));
    app.undo();
    assert_eq!((fed(&app, BARE), app.row_counted(BARE + 1)), (nothing(), true), "the other track went with the wiring");
}

/// **A copy and a paste by the host come under the same rule**
/// (`land_plugin`), and each is one step. Fails with the host's old bare
/// `set_plugin` there: an instrument dropped on a new track was wired to
/// nothing.
#[test]
fn a_copied_and_a_pasted_plugin_follow_the_same_rule() {
    for (path, is) in [(DRIVE, nothing()), (dialogs::ANALOG_PATH, notes())] {
        let mut app = a_bare_track();
        let at = bay(&app, BARE, 1);
        let before = app.hist_at;
        app.land_plugin(at, path);
        assert_eq!((app.plugin(at), fed(&app, BARE)), (Some(path), is), "{path}");
        assert_eq!(app.hist_at, before + 1, "{path}: one landing is one moment");
    }
    let mut app = a_bare_track();
    let at = bay(&app, BARE, 0);
    app.land_plugin(at, HOSTED);
    app.plugin_loaded(at, HOSTED, true);
    assert_eq!(fed(&app, BARE), notes(), "a hosted instrument was copied to a track nobody can play");
}

/// **A plugin moved to another strip has arrived there**, and one moved
/// within its own strip has not. The strip it left keeps its input. Fails
/// with the rule left out of `trade_bays`.
#[test]
fn a_plugin_moved_between_tracks_follows_the_same_rule() {
    for (path, is) in [(DRIVE, nothing()), (dialogs::ANALOG_PATH, notes())] {
        let mut app = a_bare_track();
        let from = BARE + 1;
        assert!(app.add_bare_track(from) && app.set_channel_input_spec(from, "0"));
        let (a, b) = (bay(&app, from, 0), bay(&app, BARE, 0));
        app.set_plugin(a, Some(path));
        let before = app.hist_at;
        app.trade_bays(a, b);
        assert_eq!((app.plugin(b), fed(&app, BARE)), (Some(path), is), "{path}");
        assert_eq!(app.channel_input_spec(from), "0", "{path}: the track it left lost its input");
        assert_eq!(app.hist_at, before + 1, "{path}: one move is one moment");
    }
    // Along its own rack: its track had it already.
    let mut app = a_bare_track();
    let (a, b) = (bay(&app, BARE, 0), bay(&app, BARE, 1));
    app.set_plugin(a, Some(dialogs::ANALOG_PATH));
    app.trade_bays(a, b);
    assert_eq!(fed(&app, BARE), nothing(), "a move along one rack chose the track's input");
}

/// **A drum pad's effect, an amp's pedal, a folder's and a bus's are not a
/// track waiting for an input**, whatever is picked there. Fails with
/// `chain_row` answering for every rack.
#[test]
fn a_pad_a_pedal_a_bus_and_a_folder_keep_out_of_it() {
    for path in [DRIVE, dialogs::ANALOG_PATH, HOSTED] {
        let mut app = a_bare_track();
        let node = bay(&app, BARE, 0).seat.node;
        for rack in [Rack::Pad(36), Rack::Pedal(0)] {
            let at = SeatBay::new(node, rack, 0);
            pick(&mut app, at, path);
            app.plugin_loaded(at, path, true);
            assert_eq!(fed(&app, BARE), nothing(), "{path} on {rack:?} chose the track's input");
        }
        let mut app = a_bare_track();
        app.set_channel_kind(BARE, Some(recorder::ChannelKind::Bus));
        let at = bay(&app, BARE, 0);
        pick(&mut app, at, path);
        app.plugin_loaded(at, path, true);
        assert_eq!(app.channel_kind(BARE), Some(recorder::ChannelKind::Bus), "{path} turned a bus into a track");
    }
    // An effect on a folder, which is where a group's effects go.
    let mut app = a_bare_track();
    let folder = BARE + 1;
    app.select_alone(folder);
    assert!(app.make_folder() && app.is_folder(folder), "fixture: no folder");
    let at = bay(&app, folder, 0);
    pick(&mut app, at, DRIVE);
    assert_eq!((app.plugin(at), fed(&app, folder)), (Some(DRIVE), nothing()), "an effect made a folder take MIDI");
}
