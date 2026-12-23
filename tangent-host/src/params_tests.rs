//! What a host does to a plugin's parameters, against a plugin of plain Rust
//! ([`crate::fake`]) that keeps its two halves apart.

use super::*;
use crate::fake::{Answer, Fake, Flags, Knob};
use crate::instance::{Instance, Setup};

const FRAMES: usize = 64;

fn setup() -> Setup {
    Setup { sample_rate: 48_000.0, max_block: FRAMES as i32 }
}

fn plugin(voice: bool, knobs: &[Knob]) -> (Instance, Fake) {
    Fake::plugin(voice, knobs, setup()).expect("the double assembles")
}

/// One block of an instrument, or of an effect over an input of ones. Answers
/// the level it came out at.
fn block(inst: &mut Instance, voice: bool) -> f32 {
    let mut out = vec![vec![9.0f32; FRAMES]; 2];
    if voice {
        inst.process(&[], FRAMES, &mut out).expect("a block");
    } else {
        inst.process_effect(&vec![vec![1.0f32; FRAMES]; 2], FRAMES, &mut out).expect("a block");
    }
    out[0][FRAMES - 1]
}

fn many(n: u32) -> Vec<Knob> {
    (0..n).map(|id| Knob::new(id, &format!("knob {id:03}"))).collect()
}

/// **One turn reaches both halves**, of an effect and of an instrument: the
/// sound as a point in the next block, and the window at once.
///
/// Bites: with the edit left out of `Knobs::set` the level stayed 0.5, and
/// with `setParamNormalized` left out the window stayed there.
#[test]
fn a_turn_from_outside_reaches_the_sound_and_the_window() {
    for voice in [false, true] {
        let (mut inst, own) = plugin(voice, &[Knob::new(7, "Level"), Knob::new(8, "Other")]);
        let handle = inst.state_handle();
        assert_eq!(block(&mut inst, voice), 0.5, "fixture: the plugin starts in the middle");
        assert_eq!(handle.knobs().set(7, 0.25), Turned::Both);
        assert_eq!(own.shown(7), Some(0.25), "voice {voice}: the window did not follow");
        assert_eq!(block(&mut inst, voice), 0.25, "voice {voice}: the sound did not follow");
        assert_eq!(own.points(), [(7, 0, 0.25)], "voice {voice}: one point, at the start of the block");
        assert_eq!(own.told(), [(7, 0.25)]);
        assert_eq!(own.shown(8), Some(0.5), "another knob moved");
        // Said once: the next block is handed nothing.
        assert_eq!(block(&mut inst, voice), 0.25);
        assert_eq!(own.points(), []);
        assert_eq!(handle.knobs().value(7), Some(0.25));
    }
}

/// **The value is in what the plugin saves**, and another copy of the plugin
/// comes up with it in both halves.
///
/// Bites: without the edit the copy came up at 0.5.
#[test]
fn a_turn_from_outside_is_in_the_saved_state() {
    let knobs = [Knob::new(7, "Level")];
    let (mut inst, _own) = plugin(false, &knobs);
    let handle = inst.state_handle();
    assert_eq!(handle.knobs().set(7, 0.125), Turned::Both);
    block(&mut inst, false);
    let saved = handle.save().expect("a state");
    let (mut copy, its) = plugin(false, &knobs);
    copy.load_state(&saved).expect("it loads");
    assert_eq!(its.shown(7), Some(0.125));
    assert_eq!(block(&mut copy, false), 0.125);
}

/// **A sweep is one point a block and ends where the hand ended**, however
/// long the plugin was not running.
///
/// Bites: with the value stored only when its place was new, 0.0 played.
#[test]
fn the_last_value_of_a_sweep_is_the_one_that_plays() {
    let (mut inst, own) = plugin(false, &[Knob::new(7, "Level")]);
    let handle = inst.state_handle();
    for i in 0..=127 {
        assert_eq!(handle.knobs().set(7, f64::from(i) / 127.0), Turned::Both);
    }
    assert_eq!(block(&mut inst, false), 1.0);
    assert_eq!(own.points(), [(7, 0, 1.0)]);
}

/// **A value the block had no room for waits for the next one.** More
/// parameters move at once than one block's list can carry.
///
/// Bites: with `*had = seq` outside the `if give(…)` the ninth of forty and
/// every later one that did not fit was never delivered.
#[test]
fn more_values_than_a_block_carries_arrive_over_the_next_ones() {
    let (mut inst, own) = plugin(false, &many(40));
    let handle = inst.state_handle();
    for id in 0..40 {
        assert_eq!(handle.knobs().set(id, 0.75), Turned::Both);
    }
    block(&mut inst, false);
    let first = own.points().len();
    assert!(first < 40, "fixture: one block carried all of them, so nothing here is tested");
    block(&mut inst, false);
    for id in 0..40 {
        assert_eq!(own.played(id), Some(0.75), "parameter {id} was lost");
    }
}

/// **Nothing moves for a parameter that is not there to be moved**, or for a
/// value that is no number, and a value past the end is the end.
///
/// Bites: without the look into `known` the hidden and the unknown one were
/// both told and played; without `is_finite` the NaN reached the plugin.
#[test]
fn what_cannot_be_moved_is_refused_in_both_halves() {
    let hidden = Knob { flags: Flags::kIsHidden as u32, ..Knob::new(8, "Hidden") };
    let meter = Knob { flags: Flags::kIsReadOnly as u32, ..Knob::new(9, "Meter") };
    let (mut inst, own) = plugin(false, &[Knob::new(7, "Level"), hidden, meter]);
    let handle = inst.state_handle();
    let k = handle.knobs();
    for id in [8, 9, 10, u32::MAX] {
        assert_eq!(k.set(id, 0.9), Turned::Refused, "parameter {id}");
        assert_eq!(k.value(id), None, "parameter {id}");
    }
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(k.set(7, v), Turned::Refused);
    }
    block(&mut inst, false);
    assert_eq!((own.points(), own.told()), (Vec::new(), Vec::new()), "a refused turn moved something");
    assert_eq!(k.set(7, 1.5), Turned::Both);
    assert_eq!(block(&mut inst, false), 1.0);
    assert_eq!(k.set(7, -3.0), Turned::Both);
    assert_eq!(block(&mut inst, false), 0.0);
}

/// **A plugin that refuses leaves the sound where it was.**
///
/// Bites: with the edit given before the controller was asked, the sound went
/// to 0.9 under a window at 0.5.
#[test]
fn a_plugin_that_refuses_moves_in_neither_half() {
    let (mut inst, own) = plugin(false, &[Knob::new(7, "Level")]);
    let handle = inst.state_handle();
    own.answers(Answer::Refuses);
    assert_eq!(handle.knobs().set(7, 0.9), Turned::Refused);
    assert_eq!((block(&mut inst, false), own.shown(7)), (0.5, Some(0.5)));
    assert_eq!(handle.knobs().value(7), Some(0.5));
}

/// **At the limit neither half moves, and it is said.** Every place taken,
/// the next parameter is refused, `has_room` says so beforehand, and the ones
/// that have a place still move.
///
/// Bites: with `setParamNormalized` before the place is asked for, the window
/// of the refused parameter went to 0.9.
#[test]
fn a_full_table_refuses_in_both_halves_and_says_so() {
    let places = (MAX_EDIT_SLOTS + HOST_SLOTS) as u32;
    let (mut inst, own) = plugin(false, &many(places + 1));
    let handle = inst.state_handle();
    let k = handle.knobs();
    for id in 0..places {
        assert!(k.has_room(id));
        assert_eq!(k.set(id, 0.6), Turned::Both, "parameter {id}");
    }
    assert!(!k.has_room(places), "a full table said it had room");
    assert_eq!(k.set(places, 0.9), Turned::Full);
    assert_eq!(own.shown(places), Some(0.5), "the window moved and the sound could not");
    // The ones that have a place keep it.
    assert!(k.has_room(0));
    assert_eq!(k.set(0, 0.2), Turned::Both);
    for _ in 0..4 {
        block(&mut inst, false);
    }
    assert_eq!((own.played(0), own.played(places)), (Some(0.2), Some(0.5)));
}

/// **A preset chosen in the plugin's window does not take the places an
/// assigned knob needs.** The window announces every parameter there is, its
/// own places run out as they always did, and a knob it could not announce is
/// moved from outside all the same.
///
/// Bites: with no places kept for the host, `set` answered `Full`.
#[test]
fn a_window_that_announces_everything_leaves_room_for_a_controller() {
    let (mut inst, own) = plugin(false, &many(200));
    let handle = inst.state_handle();
    let taken = (0..200).filter(|id| own.drag(*id, 0.3)).count();
    assert_eq!(taken, MAX_EDIT_SLOTS, "the window's own limit moved");
    assert_eq!(inst.editor_overflow(), 200 - MAX_EDIT_SLOTS as u64);
    assert_eq!(handle.knobs().set(150, 0.9), Turned::Both);
    for _ in 0..4 {
        block(&mut inst, false);
    }
    assert_eq!(own.played(150), Some(0.9));
}

/// **A switch goes to its nearest position by the format's rule**, in both
/// halves alike, and a sweep over it says each position once.
///
/// Bites: without `on_a_step` the plugin was told 0.4; without `Held::again`
/// it was told 128 times.
#[test]
fn a_stepped_parameter_moves_by_whole_steps() {
    let (mut inst, own) = plugin(false, &[Knob::stepped(7, "Shape", 2)]);
    let handle = inst.state_handle();
    let k = handle.knobs();
    assert_eq!(k.set(7, 0.4), Turned::Both);
    assert_eq!((own.shown(7), block(&mut inst, false)), (Some(0.5), 0.5));
    own.told();
    for i in 0..=127 {
        assert_eq!(k.set(7, f64::from(i) / 127.0), Turned::Both);
    }
    assert_eq!(own.told(), [(7, 0.0), (7, 0.5), (7, 1.0)]);
    assert_eq!(block(&mut inst, false), 1.0);
    let at = |v, steps| (on_a_step(v, steps) * f64::from(steps)).round() as i32;
    assert_eq!([0.0, 0.49, 0.5, 1.0].map(|v| at(v, 1)), [0, 0, 1, 1], "a switch turns in the middle");
    assert_eq!([0.0, 0.24, 0.25, 0.74, 0.75, 1.0].map(|v| at(v, 3)), [0, 0, 1, 2, 3, 3]);
}

/// **Whoever turned a knob reads back where they put it** while the plugin
/// rounds, and reads the plugin again as soon as something else moves it.
///
/// Bites: with `value` answering the controller the read was 0.3 after 0.33
/// was set, which a controller takes for another hand on the knob.
#[test]
fn a_rounding_plugin_is_not_another_hand_on_the_knob() {
    let (_inst, own) = plugin(false, &[Knob::new(7, "Level")]);
    let handle = _inst.state_handle();
    let k = handle.knobs();
    own.answers(Answer::Rounds(10.0));
    assert_eq!(k.set(7, 0.33), Turned::Both);
    assert_eq!(own.shown(7), Some(0.3), "fixture: it does not round");
    assert_eq!(k.value(7), Some(0.33));
    own.drag(7, 0.8);
    assert_eq!(k.value(7), Some(0.8), "the plugin's own window moved it and nobody was told");
}

/// **The plugin has the last word**: one that keeps a knob below another
/// answers with what it took, and that is what plays.
///
/// Bites: with the value given whatever the plugin had answered, the sound
/// went to 0.9 under a window at 0.6.
#[test]
fn a_plugin_that_corrects_a_value_plays_its_own() {
    let (mut inst, own) = plugin(false, &[Knob::new(7, "Level")]);
    let handle = inst.state_handle();
    own.answers(Answer::KeepsBelow(0.6));
    assert_eq!(handle.knobs().set(7, 0.9), Turned::Both);
    assert_eq!((own.shown(7), block(&mut inst, false)), (Some(0.6), 0.6));
}

/// **The knob a hand took last**, answered once.
///
/// Bites: without the touch in `beginEdit` nothing was answered; without
/// `replace` the same touch was answered for ever.
#[test]
fn the_knob_a_hand_took_last_is_answered_once() {
    let (inst, own) = plugin(false, &many(4));
    let handle = inst.state_handle();
    let k = handle.knobs();
    assert_eq!(k.take_touched(), None, "nobody has touched anything");
    for id in [2, 1] {
        own.grab(id);
        own.drag(id, 0.7);
        own.let_go(id);
    }
    assert_eq!(k.take_touched(), Some(1));
    assert_eq!(k.take_touched(), None, "one touch was answered twice");
    // The same knob again is a new touch, and a knob that follows another
    // (this plugin does say when a hand takes one) is not.
    own.grab(1);
    own.drag(1, 0.4);
    own.drag(3, 0.4);
    own.let_go(1);
    assert_eq!(k.take_touched(), Some(1));
}

/// **A plugin that never says a hand has taken a knob is believed on the
/// value alone.**
///
/// Bites: with the touch in `perform` taken out nothing was answered.
#[test]
fn a_plugin_that_only_sends_values_can_be_picked_from_too() {
    let (inst, own) = plugin(false, &many(4));
    let handle = inst.state_handle();
    own.drag(3, 0.7);
    own.drag(3, 0.8);
    assert_eq!(handle.knobs().take_touched(), Some(3));
}

/// **What the plugin says back to a controller is no hand on its window**, or
/// turning an assigned knob would pick it for the next assignment.
///
/// Bites: without `host_speaks` the turn was answered as a touch.
#[test]
fn a_turn_from_outside_is_not_a_touch() {
    let (mut inst, own) = plugin(false, &many(4));
    let handle = inst.state_handle();
    own.answers(Answer::Announces);
    assert_eq!(handle.knobs().set(2, 0.7), Turned::Both);
    assert_eq!(handle.knobs().take_touched(), None);
    block(&mut inst, false);
    assert_eq!(own.points(), [(2, 0, 0.7)], "the answer it announced was dropped");
}

/// **A preset is no hand on a knob**, and neither is one nobody may move.
///
/// Bites: without the count of different knobs the last of the forty was
/// answered.
#[test]
fn a_preset_and_a_hidden_knob_are_not_touches() {
    let mut knobs = many(40);
    knobs.push(Knob { flags: Flags::kIsHidden as u32, ..Knob::new(99, "Hidden") });
    let (inst, own) = plugin(false, &knobs);
    let handle = inst.state_handle();
    let k = handle.knobs();
    for id in 0..40 {
        own.drag(id, 0.1);
    }
    assert_eq!(k.take_touched(), None, "a preset was taken for a hand");
    own.grab(5);
    assert_eq!(k.take_touched(), Some(5), "the touch after a preset was lost");
    own.grab(99);
    assert_eq!(k.take_touched(), None, "a parameter nobody may move was picked");
}

/// **A plugin that publishes other parameters is asked again.**
///
/// Bites: without `renamed` the new parameter was refused.
#[test]
fn a_plugin_that_changes_its_parameters_is_asked_again() {
    let (inst, own) = plugin(false, &[Knob::new(7, "Level")]);
    let handle = inst.state_handle();
    let k = handle.knobs();
    assert_eq!(k.set(7, 0.2), Turned::Both);
    own.publish(&[Knob::new(30, "New")]);
    assert_eq!(k.set(30, 0.2), Turned::Both);
    assert_eq!(k.set(7, 0.2), Turned::Refused, "a parameter that is gone was moved");
}

/// **Two writers never share a place.** The host's thread and the plugin's
/// window each take new parameters at the same time, and every parameter ends
/// with its own value.
///
/// Bites: with the exchange made a plain load and store, parameters came back
/// with the other thread's value.
#[test]
fn two_writers_do_not_take_the_same_place() {
    for _ in 0..50 {
        let table = Edits::new(MAX_EDIT_SLOTS, 0);
        let gate = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            for (first, by) in [(0u32, By::Window), (1, By::Host)] {
                let (table, gate) = (&table, &gate);
                s.spawn(move || {
                    gate.wait();
                    for id in (first..MAX_EDIT_SLOTS as u32).step_by(2) {
                        assert!(table.put(id, f64::from(id), by));
                    }
                });
            }
        });
        let mut got: Vec<(u32, f64)> = Vec::new();
        let mut taken = table.taken();
        table.take(&mut taken, |id, v| {
            got.push((id, v));
            true
        });
        got.sort_by_key(|g| g.0);
        let want: Vec<(u32, f64)> = (0..MAX_EDIT_SLOTS as u32).map(|id| (id, f64::from(id))).collect();
        assert_eq!(got, want);
    }
}
