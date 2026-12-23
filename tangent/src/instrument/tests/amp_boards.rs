//! **The amp with its seven pedals, in the engine**: what a preset puts on
//! the board, under sound, as the desk sends it.

use super::*;
use crate::builtin_fx::{self as fx, spec_for, state_text, UnitSpec, AMP_PATH, PLATE_PATH, VERB_PATH};
use crate::factory::{amp_sounds, Sound};
use tangent_ui::recorder::AMP_DEFAULT_BOARD;

/// A frame of the desk's, in frames of sound: five of these tests' blocks.
const DESK_FRAME: usize = 800;

/// The amp on the first track with a new amp's pedals in their places, and
/// `sound` (stereo, interleaved) playing through them from the first frame:
/// the engine, and the eight seats from the amp on.
pub(super) fn amp_and_pedals_playing(sound: Vec<f32>) -> (Engine, Vec<usize>) {
    amp_and_pedals_at(48_000, sound)
}

/// The same in an engine at another rate, which is the sound's.
pub(super) fn amp_and_pedals_at(rate: u32, sound: Vec<f32>) -> (Engine, Vec<usize>) {
    let mut e = Engine::offline(rate, Timebase::new()).expect("offline");
    let seats: Vec<usize> =
        std::iter::once(0).chain((0..7).map(|p| tangent_ui::desk_legacy::amp_pedal_seat(0, p))).collect();
    for (seat, path) in seats.iter().zip([AMP_PATH].into_iter().chain(AMP_DEFAULT_BOARD)) {
        e.load_insert(*seat, 0, Some(Path::new(path)), None).expect("it loads").expect("the bay reports it");
    }
    let mut clip = flat_clip(0, 0.0);
    clip.len = sound.len() as u64 / 2;
    clip.clip = Arc::new(tangent_record::decode::Clip { samples: sound, rate, source: PathBuf::from("chord.wav") });
    e.set_clips(vec![clip]);
    e.set_transport(1, 0);
    e.set_rolling(true);
    (e, seats)
}

pub(super) fn heard(e: &mut Engine, frames: usize) -> Vec<f32> {
    let mut got = Vec::with_capacity(frames * 2);
    for _ in 0..frames / 160 {
        let mut out = vec![0.0f32; 160 * 2];
        e.render_offline(&mut out);
        got.extend(out);
    }
    got
}

fn in_order(spec: &UnitSpec, values: &[(String, f64)]) -> Vec<f32> {
    let named = |s: &str| values.iter().find(|(k, _)| k == s).expect("every knob is in the file").1 as f32;
    spec.params.iter().map(|p| named(p.symbol)).collect()
}

/// One of the amp's presets onto [`amp_and_pedals_playing`]'s seats, as the
/// desk sends it, and what was heard on the way. Every switch at once, but
/// that a bay coming in for another pedal stays out until it has it
/// (`Bridge::keep_out_until_seated`); every knob of the units that stay; and
/// then the pedals that are others, one a frame of the desk's.
pub(super) fn load_amp_preset(e: &mut Engine, seats: &[usize], s: &Sound) -> Vec<f32> {
    let board = crate::board::preset_board(&s.state, |_| false).expect("a board").0;
    let wants: Vec<(&str, &Vec<(String, f64)>, bool)> = std::iter::once((AMP_PATH, &s.values, true))
        .chain(board.iter().map(|p| (p.path.as_str(), &p.values, p.on)))
        .collect();
    let stands = |e: &Engine, seat: usize| e.builtin_insert(seat, 0).map(|(spec, _)| spec.path);
    let mut got = Vec::new();
    loop {
        let out: Vec<(usize, usize)> = seats
            .iter()
            .zip(&wants)
            .filter(|(seat, (path, _, on))| !on || (stands(e, **seat) != Some(*path) && e.insert_bypassed(**seat, 0)))
            .map(|(seat, _)| (*seat, 0))
            .collect();
        e.set_insert_bypass(&out);
        if got.is_empty() {
            for (seat, (path, values, _)) in seats.iter().zip(&wants) {
                if stands(e, *seat) != Some(*path) {
                    continue;
                }
                let spec = spec_for(path).expect("a unit");
                for (p, v) in spec.params.iter().zip(in_order(spec, values)) {
                    assert!(e.set_insert_param(*seat, 0, p.id, v));
                }
            }
        }
        let other = seats.iter().zip(&wants).find(|(seat, (path, ..))| stands(e, **seat) != Some(*path));
        if let Some((seat, (path, values, _))) = other {
            let spec = spec_for(path).expect("a unit");
            let state = state_text(spec, &in_order(spec, values), &[]);
            e.load_insert(*seat, 0, Some(Path::new(path)), Some(state.as_bytes())).expect("it loads").expect("a bay");
        } else if out.len() == wants.iter().filter(|(.., on)| !on).count() {
            return got;
        }
        got.extend(heard(e, DESK_FRAME));
    }
}

/// Three strings held, `secs` long.
fn chord(secs: f32) -> Vec<f32> {
    let tone = |i: usize| {
        let t = (i / 2) as f64 / 48_000.0;
        [110.0, 165.0, 277.0].iter().map(|hz| 0.07 * (std::f64::consts::TAU * hz * t).sin() as f32).sum::<f32>()
    };
    (0..2 * (secs * 48_000.0) as usize).map(tone).collect()
}

/// The sharpest corner of a wave, one side of it.
fn corner(x: &[f32]) -> f32 {
    let left: Vec<f32> = x.iter().step_by(2).copied().collect();
    left.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max)
}

/// **The Verb where a Plate stood switched off changes no bit.** The fourteen
/// of the first eighteen that have no reverb pedal on, loaded as they are and
/// as they were, on the same part, from the first frame: each pair of renders
/// is one render.
///
/// Undone (the Verb in Room Twelve's file left on), the two are apart in the
/// first block.
#[test]
fn a_verb_where_a_plate_stood_switched_off_changes_no_bit() {
    let part = crate::audition::guitar(crate::audition::Phrase::Verse, crate::audition::Pickup::Neck);
    let part = part[..2 * 60_000].to_vec();
    let play = |state: &[(String, String)], s: &Sound| -> Vec<f32> {
        let board = crate::board::preset_board(state, |_| false).expect("a board").0;
        let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
        let mut out = Vec::new();
        let bays = std::iter::once((AMP_PATH, &s.values, true)).chain(board.iter().map(|p| (p.path.as_str(), &p.values, p.on)));
        for (n, (path, values, on)) in bays.enumerate() {
            let seat = if n == 0 { 0 } else { tangent_ui::desk_legacy::amp_pedal_seat(0, n - 1) };
            let spec = spec_for(path).expect("a unit");
            let text = state_text(spec, &in_order(spec, values), &[]);
            e.load_insert(seat, 0, Some(Path::new(path)), Some(text.as_bytes())).expect("it loads").expect("a bay");
            if !on {
                out.push((seat, 0));
            }
        }
        e.set_insert_bypass(&out);
        let mut clip = flat_clip(0, 0.0);
        clip.len = part.len() as u64 / 2;
        clip.clip = Arc::new(tangent_record::decode::Clip { samples: part.clone(), rate: 48_000, source: PathBuf::from("part.wav") });
        e.set_clips(vec![clip]);
        e.set_transport(1, 0);
        e.set_rolling(true);
        heard(&mut e, 60_000)
    };
    let mut held = 0;
    for s in amp_sounds().iter().take(18) {
        let Some(was) = crate::factory::as_it_was(s).pop() else { continue };
        let was = tangent_ui::preset::Preset::from_json(&was).expect("a preset").state;
        assert!(was[6].1.starts_with(PLATE_PATH) && s.state[6].1.starts_with(VERB_PATH), "{}", s.name);
        let (now, was) = (play(&s.state, s), play(&was, s));
        assert!(now.iter().any(|v| v.abs() > 0.01), "{} was not heard", s.name);
        assert!(now.iter().zip(&was).all(|(a, b)| a.to_bits() == b.to_bits()), "{} is another sound", s.name);
        held += 1;
    }
    assert_eq!(held, 14);
}

/// **One pedal in another's place does not click**, whichever of the two is
/// on: a tremolo at the bottom of its turn, a drive, a phaser and a tape,
/// which answers 26 ms late, each traded for each other of them under a held
/// chord, at four moments of it; and those that cross when their switch is
/// thrown for one that is off, and from it. The sharpest corner of the wave
/// while they trade is of the size of those that the two make by themselves.
///
/// Measured: 1.7 times those at the most. Undone, one at a time: 759 times with
/// a unit taken away while it is heard, 1110 with one put there at full, and
/// 215 with what the bay delays by told when the tape is sent and not when it
/// is there.
#[test]
fn one_pedal_in_anothers_place_does_not_click() {
    let seat = 0;
    let pedals: [(&str, &[(&str, f32)]); 4] = [
        (fx::TREM_PATH, &[("speed", 0.6), ("depth", 1.0)]),
        (fx::DRIVE_PATH, &[("drive", 0.6), ("level", 0.8)]),
        (fx::PHASER_PATH, &[("rate", 0.5), ("feedback", 0.6)]),
        (fx::TAPE_PATH, &[("drive", 0.5), ("wow_range", 1.0)]),
    ];
    let text = |path: &str, set: &[(&str, f32)]| {
        let spec = spec_for(path).expect("a unit");
        let at = |p: &fx::ParamSpec| set.iter().find(|(s, _)| *s == p.symbol).map_or(p.default, |(_, v)| *v);
        state_text(spec, &spec.params.iter().map(at).collect::<Vec<_>>(), &[])
    };
    let mut worst = (0.0f32, String::new());
    for (a, set_a) in pedals {
        for (b, set_b) in pedals.into_iter().filter(|(b, _)| *b != a) {
            for (on_a, on_b) in [(true, true), (true, false), (false, true)] {
                if !(on_a && on_b) && [a, b].contains(&fx::TAPE_PATH) {
                    continue;
                }
                for late in 0..4 {
                    let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
                    let mut clip = flat_clip(0, 0.0);
                    let sound = chord(2.0);
                    clip.len = sound.len() as u64 / 2;
                    clip.clip = Arc::new(tangent_record::decode::Clip { samples: sound, rate: 48_000, source: PathBuf::from("c.wav") });
                    e.set_clips(vec![clip]);
                    e.set_transport(1, 0);
                    e.set_rolling(true);
                    let out = |on: bool| if on { vec![] } else { vec![(seat, 0)] };
                    e.load_insert(seat, 0, Some(Path::new(a)), Some(text(a, set_a).as_bytes())).expect("it").expect("a bay");
                    e.set_insert_bypass(&out(on_a));
                    let before = heard(&mut e, 24_000 + 2_880 * late);
                    // One that comes in for another waits for it, and one
                    // that goes out does so before the other comes.
                    e.set_insert_bypass(&out(on_a && on_b));
                    e.load_insert(seat, 0, Some(Path::new(b)), Some(text(b, set_b).as_bytes())).expect("it").expect("a bay");
                    let mut trade = before[before.len() - 16..].to_vec();
                    trade.extend(heard(&mut e, DESK_FRAME));
                    e.set_insert_bypass(&out(on_b));
                    trade.extend(heard(&mut e, 9_600));
                    let after = heard(&mut e, 24_000);
                    let own = corner(&before[before.len() / 2..]).max(corner(&after));
                    let there = corner(&trade) / own;
                    if there > worst.0 {
                        worst = (there, format!("{a} {on_a} to {b} {on_b}, late {late}"));
                    }
                }
            }
        }
    }
    println!("the worst: {:.2} times, {}", worst.0, worst.1);
    assert!(worst.0 < 3.0, "it clicked: {:.1} times the sharpest there is, {}", worst.0, worst.1);
}

/// Every pedal of ours that the rack crosses over when its switch is thrown.
const PEDALS: [&str; 11] = [
    fx::COMP_PATH, fx::DRIVE_PATH, fx::CHORUS_PATH, fx::TREM_PATH, fx::ECHO_PATH, PLATE_PATH, fx::WAH_PATH, VERB_PATH,
    fx::PHASER_PATH, fx::EQ_PATH, fx::BITCRUSH_PATH,
];

/// An engine that plays three seconds of a chord on the track `seat` is of.
fn a_chord_under(seat: usize) -> Engine {
    let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
    let mut clip = flat_clip(seat, 0.0);
    let sound = chord(3.0);
    clip.len = sound.len() as u64 / 2;
    clip.clip = Arc::new(tangent_record::decode::Clip { samples: sound, rate: 48_000, source: PathBuf::from("c.wav") });
    e.set_clips(vec![clip]);
    e.set_transport(1, 0);
    e.set_rolling(true);
    e
}

/// The furthest two sounds are from each other.
fn apart(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max)
}

/// **A pedal goes out of the sound as it stood**, whatever the preset that
/// took it out leaves its knobs at: with every knob turned to the other end in
/// the same breath as the switch, what is heard is the same to the bit as with
/// the switch alone. And no turn is lost by waiting: switched in again, before
/// it was out or after, the pedal plays where its knobs were left.
///
/// Undone (the turns given to it while it goes), each of the eleven goes out as
/// another sound. Undone the other way (the turns dropped), each comes back as
/// it left.
#[test]
fn a_pedal_goes_out_as_it_stood_and_comes_back_as_it_was_set() {
    let seat = 0;
    let mut wrong = Vec::new();
    for path in PEDALS {
        let spec = spec_for(path).expect("a unit");
        // Every knob a third of the way up, and then every knob at two.
        let state = state_text(spec, &vec![0.34; spec.params.len()], &[]);
        let run = |turn: bool, back_after: usize| {
            let mut e = a_chord_under(seat);
            e.load_insert(seat, 0, Some(Path::new(path)), Some(state.as_bytes())).expect("it").expect("a bay");
            heard(&mut e, 48_000);
            e.set_insert_bypass(&[(seat, 0)]);
            if turn {
                for p in spec.params {
                    assert!(e.set_insert_param(seat, 0, p.id, 0.67));
                }
            }
            let going = heard(&mut e, back_after);
            e.set_insert_bypass(&[]);
            (going, heard(&mut e, 48_000))
        };
        for back_after in [480, 4_800] {
            let ((still, as_it_was), (turned, set)) = (run(false, back_after), run(true, back_after));
            if still != turned {
                wrong.push(format!("{} went out as another sound", spec.path));
            }
            if apart(&as_it_was[48_000..], &set[48_000..]) < 1.0e-3 {
                wrong.push(format!("{} came back as it had left, after {back_after} frames", spec.path));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// **A pedal comes in as it was set**: switched in and turned in one breath,
/// as a preset does both, it is to the bit the pedal whose knobs were turned
/// while it was still off. And an echo whose knobs come a moment after its
/// switch, from a desk that was busy, gives back the same repeats.
///
/// Undone (the turns travelling from where the knobs stood), six of the
/// eleven are another sound, and the echo's tape runs to its new time for a
/// quarter of a second with the first repeats on it, an octave up.
#[test]
fn a_pedal_comes_in_as_it_was_set() {
    let seat = 0;
    let mut wrong = Vec::new();
    for path in PEDALS {
        let spec = spec_for(path).expect("a unit");
        let state = state_text(spec, &vec![0.67; spec.params.len()], &[]);
        // The knobs `early` frames before the switch, or after it.
        let run = |early: i32| {
            let mut e = a_chord_under(seat);
            e.set_insert_bypass(&[(seat, 0)]);
            e.load_insert(seat, 0, Some(Path::new(path)), Some(state.as_bytes())).expect("it").expect("a bay");
            let turn = |e: &mut Engine| spec.params.iter().for_each(|p| assert!(e.set_insert_param(seat, 0, p.id, 0.34)));
            heard(&mut e, 9_600 - early.max(0) as usize);
            if early > 0 {
                turn(&mut e);
                heard(&mut e, early as usize);
            }
            e.set_insert_bypass(&[]);
            let mut got = heard(&mut e, (-early).max(0) as usize);
            if early <= 0 {
                turn(&mut e);
            }
            got.extend(heard(&mut e, 48_000 - (-early).max(0) as usize));
            got
        };
        let (before, together) = (run(1_600), run(0));
        if before != together {
            wrong.push(format!("{path} came in as another sound: off by {}", apart(&before, &together)));
        }
        if path == fx::ECHO_PATH {
            let off = apart(&before, &run(-320));
            println!("the echo's knobs 320 frames after its switch: off by {off:.6}");
            if off > 1.0e-3 {
                wrong.push(format!("the echo ran to its time while it was heard: off by {off}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// **A new unit does not wait on a rack that nothing runs**: the bay of a
/// stopped desk whose racks are parked takes it all the same, within a few
/// blocks, and the old one comes home.
///
/// Undone (`LET_GO_FRAMES` without an end), the trim that went in is the one
/// still there.
#[test]
fn a_parked_rack_takes_a_new_unit_all_the_same() {
    let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
    // An armed lane never parks, and a new engine's first one is armed.
    e.set_armed(0);
    e.load_insert(0, 0, Some(Path::new(fx::DRIVE_PATH)), None).expect("it").expect("a bay");
    e.set_clips(vec![flat_clip(0, 0.2)]);
    e.set_transport(1, 0);
    e.set_rolling(true);
    heard(&mut e, 9_600);
    e.set_rolling(false);
    // Past the time an effect's rack goes on after the desk has stopped.
    heard(&mut e, 48_000 * (RACK_PARK_S as usize + 2));
    e.load_insert(0, 0, Some(Path::new(fx::TREM_PATH)), None).expect("it").expect("a bay");
    assert_eq!(e.shared.pending_swaps.load(Ordering::Relaxed), 1);
    heard(&mut e, LET_GO_FRAMES as usize + 480);
    assert_eq!(e.shared.pending_swaps.load(Ordering::Relaxed), 0, "it is still waiting in the ring");
}

/// **A Verb that is switched off is light, and whole when it comes in.** In a
/// bay out of circuit it is made without the memory of its delay lines, and
/// the first switch that lets it in exchanges it for one that has it; one that
/// is loaded into a bay in circuit is whole from the start, and a unit with no
/// such memory never waits for any. What is heard is the same as of one that
/// was whole all along, with a knob turned while it waited: 9 parts in a
/// million apart at the most, which is the curve each comes in by worked out by
/// another road.
///
/// Undone (`wake_resting` not asked before the switch), it goes in as it is.
#[test]
fn a_verb_out_of_circuit_is_made_whole_when_it_comes_in() {
    let seat = 0;
    let rests = |e: &Engine| e.host_bay(seat, 0).and_then(|b| b.builtin.as_ref()).map(|b| b.rests);
    let run = |light: bool| {
        let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
        let load = |e: &mut Engine| e.load_insert(seat, 0, Some(Path::new(VERB_PATH)), None).expect("it").expect("a bay");
        if light {
            e.set_insert_bypass(&[(seat, 0)]);
            load(&mut e);
        } else {
            load(&mut e);
            e.set_insert_bypass(&[(seat, 0)]);
        }
        assert_eq!(rests(&e), Some(light));
        let mut clip = flat_clip(0, 0.0);
        let sound = chord(3.0);
        clip.len = sound.len() as u64 / 2;
        clip.clip = Arc::new(tangent_record::decode::Clip { samples: sound, rate: 48_000, source: PathBuf::from("c.wav") });
        e.set_clips(vec![clip]);
        e.set_transport(1, 0);
        e.set_rolling(true);
        let mut got = heard(&mut e, 9_600);
        let mix = spec_for(VERB_PATH).expect("it").params.iter().find(|p| p.symbol == "mix").expect("its mix").id;
        assert!(e.set_insert_param(seat, 0, mix, 0.5));
        got.extend(heard(&mut e, 4_800));
        e.set_insert_bypass(&[]);
        assert_eq!(rests(&e), Some(false), "it is in circuit without its memory");
        got.extend(heard(&mut e, 96_000));
        got
    };
    let (light, whole) = (run(true), run(false));
    let wet = light[2 * 14_400..].iter().zip(chord(3.0)[2 * 14_400..].iter()).any(|(a, b)| (a - b).abs() > 1.0e-3);
    assert!(wet, "the Verb was not heard");
    // The two come in by the same curve, worked out by two roads.
    let off = light.iter().zip(&whole).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    println!("off by {off:.7}");
    assert!(off < 3.0e-5, "they are two sounds: off by {off}");
    let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
    e.set_insert_bypass(&[(seat, 0)]);
    e.load_insert(seat, 0, Some(Path::new(PLATE_PATH)), None).expect("it").expect("a bay");
    assert_eq!(rests(&e), Some(false));
}

/// **A long preset rings out on a stopped desk**, though the reverb it rings
/// in is a pedal of the amp's and not a bay of the track's: Empty Planetarium
/// is heard until it is under the desk's own idea of silence, and its lane
/// rests after that.
///
/// Measured: 11.2 s after the stop, at -81 dB. Undone (the board left out of the
/// racks whose reverbs are waited for), it stops dead at 8.0 s, at -68 dB.
#[test]
fn a_long_preset_rings_out_on_a_stopped_desk() {
    // Three strings struck hard, so that eight seconds are not enough.
    let (mut e, seats) = amp_and_pedals_playing(chord(6.0).iter().map(|v| 3.0 * v).collect());
    // An armed lane never parks, and a new engine's first one is armed.
    e.set_armed(0);
    let sounds = amp_sounds();
    load_amp_preset(&mut e, &seats, sounds.iter().find(|s| s.name == "Empty Planetarium").expect("it"));
    heard(&mut e, 4 * 48_000);
    e.set_rolling(false);
    let rang = heard(&mut e, 30 * 48_000);
    let until = rang.iter().rposition(|v| *v != 0.0).expect("it does not ring at all") / 2;
    let last = &rang[2 * (until - 14_400)..2 * (until - 4_800)];
    let last = 10.0 * (last.iter().map(|v| v * v).sum::<f32>() / last.len() as f32).max(1.0e-18).log10();
    println!("it is over {:.1} s after the stop, at {last:.1} dB", until as f32 / 48_000.0);
    assert!(until > 9 * 48_000 && last < -76.0, "cut off at {last:.1} dB, {:.1} s after the stop", until as f32 / 48_000.0);
}

/// **What an amp costs with no pedal on**, for a person to read: the
/// instructions of a block of 128 frames through the amp's lane with seven
/// pedals switched off, the last a Plate and the last a Verb, against the amp
/// with no pedals at all; and what forty of either reverb hold, made for a bay
/// out of circuit and in it. It reads the whole process, so nothing else may
/// run in it.
///
/// Measured: 1,082 thousand instructions with no pedals, 1,108 with seven off,
/// and the same whichever reverb is the last of them. A Verb out of circuit
/// holds 530 KB and one in it 1.8 MB; a Plate, before it has played, 78 KB.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[ignore = "counts the process's instructions: run it alone"]
fn what_an_amp_with_every_pedal_off_costs() {
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    /// The words of the fourth layout: 31 is instructions, 9 the memory the
    /// system counts as this process's.
    fn word(n: usize) -> u64 {
        let mut b = [0u64; 64];
        // SAFETY: flavor 4 writes 37 words.
        assert_eq!(unsafe { proc_pid_rusage(std::process::id() as i32, 4, b.as_mut_ptr()) }, 0);
        b[n]
    }
    for last in [None, Some(PLATE_PATH), Some(VERB_PATH)] {
        let mut e = Engine::offline(48_000, Timebase::new()).expect("offline");
        let seats: Vec<usize> = (0..7).map(|p| tangent_ui::desk_legacy::amp_pedal_seat(0, p)).collect();
        e.set_insert_bypass(&seats.iter().map(|s| (*s, 0)).collect::<Vec<_>>());
        e.load_insert(0, 0, Some(Path::new(AMP_PATH)), None).expect("it").expect("a bay");
        for (seat, path) in seats.iter().zip(AMP_DEFAULT_BOARD) {
            let Some(last) = last else { continue };
            let path = if path == VERB_PATH { last } else { path };
            e.load_insert(*seat, 0, Some(Path::new(path)), None).expect("it").expect("a bay");
        }
        let mut clip = flat_clip(0, 0.0);
        let sound = chord(20.0);
        clip.len = sound.len() as u64 / 2;
        clip.clip = Arc::new(tangent_record::decode::Clip { samples: sound, rate: 48_000, source: PathBuf::from("c.wav") });
        e.set_clips(vec![clip]);
        e.set_transport(1, 0);
        e.set_rolling(true);
        let mut out = vec![0.0f32; 128 * 2];
        (0..200).for_each(|_| e.render_offline(&mut out));
        let mut each: Vec<u64> = (0..2_000)
            .map(|_| {
                let a = word(31);
                e.render_offline(&mut out);
                word(31) - a
            })
            .collect();
        each.sort_unstable();
        println!("{:<16} {} instructions a block, the middle one of 2000", last.unwrap_or("no pedals"), each[1_000]);
    }
    for path in [PLATE_PATH, VERB_PATH] {
        let spec = spec_for(path).expect("a unit");
        for (what, make) in [("out of circuit", UnitSpec::create_resting as fn(&UnitSpec, f32, &[f32]) -> _), ("in circuit", UnitSpec::create)] {
            let before = word(9);
            let held: Vec<fx::BuiltinUnit> = (0..40).map(|_| make(spec, 48_000.0, &spec.defaults())).collect();
            println!("{path} {what}: {:.0} KB each", (word(9) - before) as f64 / held.len() as f64 / 1024.0);
        }
    }
}
