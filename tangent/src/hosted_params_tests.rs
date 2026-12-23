//! A hosted plugin's knobs from the bay to the plugin and back, over the
//! offline engine and a plugin of plain Rust (`tangent_host::fake`).

use std::path::PathBuf;

use tangent_host::fake::{Fake, Knob};
use tangent_host::Setup;
use tangent_record::audio::Timebase;

use super::super::{
    Align, Backend, Engine, Hosted, KeptTurns, Loaded, PluginBox, RackAddr, MASTER_SEAT, MAX_BLOCK, RACK_PARK_S, TAP_CHANNELS,
};
use super::HostedParam;

const RATE: u32 = 48_000;

impl Engine {
    /// **Seat a plugin of plain Rust where a hosted one would be**, by the
    /// road the loader's own tail takes, with its window counted as open.
    /// Render a block or two before asking its sound anything: the callback
    /// has to take it first.
    pub(crate) fn seat_double(&mut self, seat: usize, bay: usize, voice: bool, knobs: &[Knob]) -> Fake {
        let setup = Setup { sample_rate: f64::from(self.output.sample_rate), max_block: MAX_BLOCK };
        let (inst, own) = Fake::plugin(voice, knobs, setup).expect("the double assembles");
        let state_handle = inst.state_handle();
        let refused = self.hand_off_insert(
            seat,
            bay,
            PluginBox(Some(Box::new(Hosted {
                backend: Backend::Vst3 { inst, module: None },
                bufs: vec![vec![0.0; MAX_BLOCK as usize]; TAP_CHANNELS],
                channels: 2,
                voice,
                align: voice.then(|| Box::new(Align::new())),
                // None wait for a hosted plugin: those are our own units' alone.
                kept: KeptTurns::default(),
            }))),
        );
        assert!(refused.is_none(), "the seat did not take the double");
        let sample_rate = self.output.sample_rate;
        let record = self.host_bay_mut(seat, bay).expect("a bay");
        record.state_handle = Some(state_handle);
        record.window_stand_in = true;
        record.loaded = Some(Loaded {
            bundle: PathBuf::from("/double.vst3"),
            class: "Double".into(),
            vendor: "Nobody".into(),
            channels: 2,
            sample_rate,
            voice,
        });
        own
    }

    /// The same by rack identity, for whoever has the bridge's answer.
    pub(crate) fn seat_double_at(&mut self, at: (RackAddr, usize), voice: bool, knobs: &[Knob]) -> Fake {
        self.seat_double(at.0.seat().expect("a rack with a seat"), at.1, voice, knobs)
    }
}

fn blocks(e: &mut Engine, n: usize) {
    let mut out = vec![0.0f32; 512 * 2];
    for _ in 0..n {
        e.render_offline(&mut out);
    }
}

fn knobs() -> [Knob; 2] {
    [Knob::new(7, "Level"), Knob::new(8, "Other")]
}

/// **One request turns a hosted effect's knob and a hosted instrument's**, in
/// the sound and in the plugin's own window, and what it saves has it.
///
/// Bites: with the bay's old answer for anything but a built-in, `false`,
/// nothing moved.
#[test]
fn the_inserts_own_setter_turns_a_hosted_knob() {
    for voice in [false, true] {
        let mut e = Engine::offline(RATE, Timebase::new()).expect("offline");
        let seat = if voice { 3 } else { MASTER_SEAT };
        let own = e.seat_double(seat, 0, voice, &knobs());
        blocks(&mut e, 2);
        assert!(e.set_insert_param(seat, 0, 7, 0.25), "voice {voice}");
        assert_eq!(own.shown(7), Some(0.25), "voice {voice}: the window");
        blocks(&mut e, 2);
        assert_eq!(own.played(7), Some(0.25), "voice {voice}: the sound");
        assert_eq!(own.played(8), Some(0.5), "voice {voice}: another knob moved");
        let addr = super::super::seat_addr(seat).expect("a rack");
        assert_eq!(e.hosted_param_at(addr, 0, 7), Some(HostedParam { value: 0.25, full: false }));
        // Nothing where there is nothing.
        assert!(!e.set_insert_param(seat, 0, 99, 0.25), "an unknown parameter");
        assert!(!e.set_insert_param(seat, 1, 7, 0.25), "an empty bay");
        assert_eq!((e.hosted_param_at(addr, 0, 99), e.hosted_param_at(addr, 1, 7)), (None, None));
        let saved = e.save_insert_state(seat, 0).expect("it saves");
        let has = |v: f64| saved.windows(8).any(|w| w == v.to_le_bytes());
        assert!(has(0.25), "voice {voice}: the saved state is without the turn");
    }
}

/// **A knob turned over a parked lane is in what the plugin saves next.**
///
/// Bites: without the wake the lane slept on and the processor kept 0.5;
/// with the wake taken for a value the plugin was handed two points.
#[test]
fn a_parked_lane_is_woken_for_a_hosted_knob() {
    const CH: usize = 4;
    let mut e = Engine::offline(RATE, Timebase::new()).expect("offline");
    e.set_armed(0);
    let own = e.seat_double(CH, 0, false, &knobs());
    e.set_rolling(false);
    blocks(&mut e, (RACK_PARK_S * f64::from(RATE) / 512.0) as usize + 8);
    let awake = |e: &Engine| e.offline.as_ref().expect("a renderer").lane_body(CH).wants;
    assert!(!awake(&e), "fixture: the lane never parked");
    assert!(e.set_insert_param(CH, 0, 7, 0.8));
    blocks(&mut e, 1);
    assert_eq!(own.played(7).map(|v| v as f32), Some(0.8), "the turn is waiting for a lane that sleeps");
    assert_eq!(own.points().len(), 1, "the wake brought a value of its own");
}

/// **The knob a hand took is answered with its bay, once, and only from a
/// plugin whose window is open.**
///
/// Bites: without `window_open` a plugin nobody was looking at was answered.
#[test]
fn a_touch_is_answered_with_the_bay_it_was_made_in() {
    let mut e = Engine::offline(RATE, Timebase::new()).expect("offline");
    let first = e.seat_double(3, 0, true, &knobs());
    let second = e.seat_double(MASTER_SEAT, 2, false, &knobs());
    assert_eq!(e.take_touched_param(), None);
    second.grab(8);
    let master = super::super::seat_addr(MASTER_SEAT).expect("a rack");
    assert_eq!(e.take_touched_param(), Some((master, 2, 8)));
    assert_eq!(e.take_touched_param(), None, "one touch was answered twice");
    e.host_bay_mut(3, 0).expect("a bay").window_stand_in = false;
    first.grab(7);
    assert_eq!(e.take_touched_param(), None, "no hand can have reached it");
    e.host_bay_mut(3, 0).expect("a bay").window_stand_in = true;
    assert_eq!(e.take_touched_param(), None, "it was answered long after it was made");
}
