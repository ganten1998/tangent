//! **Tangent Phaser where it is played**: in the engine, in a bay of a track
//! and on the amp's board. The unit's own tests hold its sound; these hold
//! that a song with it in opens to that sound again, and that its switch and
//! the place its sweep is at come through the desk.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tangent_record::audio::Timebase;

use crate::builtin_fx::{AMP_PATH, PHASER_PATH};
use crate::instrument::{Engine, Placed};

const RATE: usize = 48_000;
/// Not a whole number of the unit's own sixteens, so that its chunks lie
/// across the engine's blocks.
const BLOCK: usize = 160;

/// A chord held for `held` seconds and nothing after it, on the first track,
/// through whatever `seats` hold: each a rack, a bay of it, its unit and the
/// state it was saved with.
fn song(held: usize, seats: &[(usize, usize, &str)], saved: &[Vec<u8>]) -> Engine {
    let mut e = Engine::offline(RATE as u32, Timebase::new()).expect("offline");
    for (i, (seat, bay, path)) in seats.iter().enumerate() {
        e.load_insert(*seat, *bay, Some(Path::new(path)), saved.get(i).map(Vec::as_slice))
            .expect("it loads")
            .expect("the bay reports it");
    }
    let samples: Vec<f32> = (0..2 * held * RATE)
        .map(|i| {
            let t = (i / 2) as f64 / RATE as f64;
            [110.0, 165.0, 277.0].iter().map(|hz| 0.1 * (std::f64::consts::TAU * hz * t).sin() as f32).sum()
        })
        .collect();
    e.set_clips(vec![Placed {
        clip: Arc::new(tangent_record::decode::Clip { samples, rate: RATE as u32, source: PathBuf::from("chord.wav") }),
        strip: 0,
        start: 0,
        offset: 0,
        len: (held * RATE) as u64,
        fade_in: 0,
        fade_out: 0,
        gain: 1.0,
    }]);
    e.set_transport(1, 0);
    e.set_rolling(true);
    e
}

/// The next `blocks` of it, the left side.
fn play(e: &mut Engine, blocks: usize) -> Vec<f32> {
    let mut got = Vec::new();
    for _ in 0..blocks {
        let mut out = vec![0.0f32; BLOCK * 2];
        e.render_offline(&mut out);
        got.extend(out.chunks_exact(2).map(|f| f[0]));
    }
    got
}

/// **A song with phasers in it opens to the same sound, to the bit**: one on
/// the amp's board, where the chorus stands on a fresh one, and one in the bay
/// after the amp, with other dials each.
///
/// Undone (a saved state that is not read), they open on the dials of a fresh
/// one.
#[test]
fn a_song_with_phasers_in_it_opens_to_the_same_sound() {
    let pedal = tangent_ui::desk_legacy::amp_pedal_seat(0, 3);
    let seats = [(0, 0, AMP_PATH), (pedal, 0, PHASER_PATH), (0, 1, PHASER_PATH)];
    let dials = [(1, [0.62, 0.8, 0.7, 1.0, 0.0, 0.9]), (2, [0.21, 0.32, 0.1, 0.0, 0.6, 1.0])];
    let mut first = song(2, &seats, &[]);
    for (at, dials) in dials {
        for (id, v) in (0..).zip(dials) {
            assert!(first.set_insert_param(seats[at].0, seats[at].1, id, v));
        }
    }
    let heard = play(&mut first, 400);
    let saved: Vec<Vec<u8>> = seats.iter().map(|(seat, bay, _)| first.save_insert_state(*seat, *bay).expect("a state")).collect();

    let mut again = song(2, &seats, &saved);
    for (at, dials) in dials {
        assert_eq!(again.builtin_insert(seats[at].0, seats[at].1).expect("the phaser").1, dials);
    }
    assert!(play(&mut again, 400) == heard, "the song opened to another sound");
    // Either of them at rest is another sound, so both were in it.
    for at in [1, 2] {
        let mut other = saved.clone();
        other[at] = song(1, &seats, &[]).save_insert_state(seats[at].0, seats[at].1).expect("a state");
        assert!(play(&mut song(2, &seats, &other), 400) != heard, "{:?} is not heard", seats[at]);
    }
}

/// **Its switch does not tick, out of circuit it is a wire to the bit, a dial
/// turned while it is out is there when it is back, and its face is told where
/// the sweep is while there is a sound in it and at no other time.**
///
/// Undone (a switch with no crossing), it ticks at 599 times the chord's own
/// corner; undone (not emptied on its way out, or a dial dropped while it is
/// out), it comes back as another phaser; undone (its sweep not told, or told
/// asleep), the hand is at no turn, or goes on after the chord.
#[test]
fn a_phaser_goes_out_of_circuit_and_comes_back() {
    let seat = [(0, 0, PHASER_PATH)];
    let mut e = song(2, &seat, &[]);
    let mut wire = song(2, &[], &[]);
    // A quarter of a second at a time; the switch is a fiftieth.
    let part = 75;
    let sweep = |e: &Engine| e.insert_gr_db(0, 0);

    let mut got = play(&mut e, part);
    let turn = sweep(&e) - 1.0;
    let went = crate::units::phaser::rate_hz(0.34) * 0.25;
    assert!((turn - went).abs() < 0.002, "{turn} of a turn, where {went} went by");

    e.set_insert_bypass(&[(0, 0)]);
    got.extend(play(&mut e, part));
    let _ = sweep(&e);
    assert!(e.set_insert_param(0, 0, 3, 1.0));
    got.extend(play(&mut e, part));
    assert_eq!(sweep(&e), 0.0, "out of circuit it says it is sweeping");
    let dry = play(&mut wire, 3 * part);
    let out = (part * BLOCK + 1_024)..(3 * part * BLOCK);
    assert!(got[out.clone()] == dry[out.clone()], "out of circuit it is not a wire");
    assert!(got[..part * BLOCK] != dry[..part * BLOCK], "in circuit it is one");

    e.set_insert_bypass(&[]);
    got.extend(play(&mut e, part));
    // It comes back as one that was opened with the dial there already and
    // has been out since the song began: nothing of the first sound is left in
    // it, and the dial is where it was turned to. The other one takes the dial
    // from the saved song, not by the road this is about.
    let saved = e.save_insert_state(0, 0).expect("a state");
    let mut eight = song(2, &seat, &[saved]);
    assert_eq!(eight.builtin_insert(0, 0).expect("the phaser").1[3], 1.0);
    eight.set_insert_bypass(&[(0, 0)]);
    play(&mut eight, 3 * part);
    eight.set_insert_bypass(&[]);
    assert!(play(&mut eight, part) == got[3 * part * BLOCK..], "it came back with an old dial or an old sound in it");

    // The sharpest corner in the wave, at the switch and away from it.
    let corner = |r: std::ops::Range<usize>| {
        got[r].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0f32, f32::max)
    };
    let rest = corner(out);
    for at in [part * BLOCK, 3 * part * BLOCK] {
        let there = corner(at - 8..at + 1_024) / rest;
        assert!(there < 2.0, "its switch ticks: {there:.1} times the chord's own corner");
    }

    // The chord ends, and the picture's hand with it.
    play(&mut e, 6 * part);
    let _ = sweep(&e);
    play(&mut e, part);
    assert_eq!(sweep(&e), 0.0, "it sweeps on with nothing in it");
}
