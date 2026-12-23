//! **What a knob turned by its 128 steps sounds like**, before `knob_walk`
//! and after it, on every pass that has a pan, a send or a master in it.
//!
//! A steady signal and one knob, moved a step every 800 frames, which is a
//! MIDI knob swept from end to end as the window hands it on. Whatever the
//! output does from one frame to the next is the knob. `Shared::knobs_jump`
//! renders the same desk as it was before the knobs walked.

use super::*;
use crate::desk_plan::{InLane, InRoute, InSend, LaneFlags as F, RouteEnd, SendFrom, SendTo};
use crate::lane_bank::{MonitorPick, MonitorPlan};
use crate::render_golden::offline;

/// Frames between two steps of the knob: the window's sixty a second.
const TICK: usize = 800;
/// Ticks before the turn starts, for the faders and the gates to arrive.
const SETTLE: usize = 16;
/// Ticks after the turn's last step, at rest.
const REST: usize = 6;

/// A desk that sounds without stopping, a knob of it, and the input to keep
/// fed when that is what sounds.
struct Turn {
    what: &'static str,
    desk: fn() -> (Engine, PlanInputs),
    /// The knob at a position from 0 to 1.
    set: fn(&mut Engine, &PlanInputs, f32),
    /// **What comes out with the knob there and at rest**, worked out here
    /// from the signal and the knob and nothing of the engine's but its pan
    /// law. `None` where something else is in it too: a pad's velocity, a
    /// monitor's fade.
    rest: Option<fn(f32) -> (f32, f32)>,
}

/// The signal, a steady one.
const SIGNAL: f32 = 0.5;

/// `x` at a pan knob's position `v`.
fn panned(x: f32, v: f32) -> (f32, f32) {
    let (l, r) = pan_gains(v * 2.0 - 1.0);
    (x * l, x * r)
}

fn steady() -> Arc<tangent_record::decode::Clip> {
    Arc::new(tangent_record::decode::Clip { samples: vec![SIGNAL; 48_000 * 2 * 3], rate: 48_000, source: PathBuf::new() })
}

/// The legacy desk's lanes, one of them sounding, and what `shape` makes of
/// it.
fn desk(sounding: usize, shape: fn(&mut PlanInputs)) -> (Engine, PlanInputs) {
    let mut e = offline();
    e.settle_offline();
    let mut inputs = PlanInputs {
        lanes: (0..LEGACY_LANES as u32)
            .map(|s| InLane {
                slot: Slot(s),
                gen: e.lane_gen(Slot(s)).expect("a legacy lane"),
                flags: F::MIDI_OFF,
                parent: None,
                punch: None,
                midi: tangent_ui::recorder::MidiRoute::EVERYTHING,
                pick: None,
            })
            .collect(),
        ..PlanInputs::default()
    };
    shape(&mut inputs);
    e.publish_plan(&inputs).expect("the plan goes");
    for s in 0..LEGACY_LANES as u32 {
        e.set_lane_levels(Slot(s), 1.0, 0.0, 0.0);
    }
    let gen = e.lane_gen(Slot(sounding as u32)).expect("a lane");
    let clip = steady();
    let len = clip.frames() as u64;
    let placed = Placed { clip, strip: 0, start: 0, offset: 0, len, fade_in: 0, fade_out: 0, gain: 1.0 };
    e.set_clips_slotted(vec![SlotPlaced { slot: Slot(sounding as u32), gen, placed }]);
    (e, inputs)
}

/// The kit on lane 4, one pad of it held down for the whole render.
fn kit() -> (Engine, PlanInputs) {
    let (mut e, inputs) = desk(1, |p| p.lanes[4].flags = F::DRUM);
    e.set_clips_slotted(Vec::new());
    let gen = e.lane_gen(Slot(4)).expect("a lane");
    let mut kit = PadKit::default();
    kit.pads[0] = Some(steady());
    e.attach(Slot(4), gen, LanePart::Kit(Box::new(kit))).expect("the kit goes");
    let len = 48_000 * 3;
    let notes = Arc::new(vec![ClipNote { at: 0, dur: len, key: PAD_BASE, vel: 100 }]);
    let placed = PlacedMidi { strip: 4, start: 0, len, notes, pedal: Arc::new(Vec::new()), bend: Default::default() };
    e.set_midi_slotted(vec![SlotPlacedMidi { slot: Slot(4), gen, placed }]);
    (e, inputs)
}

/// An armed input on lane 6, heard; `render` feeds it.
fn live() -> (Engine, PlanInputs) {
    let (mut e, inputs) = desk(1, |p| p.lanes[6].flags = F::ARMED | F::MIDI_OFF);
    e.set_clips_slotted(Vec::new());
    e.set_monitor_on(true);
    (e, inputs)
}

fn plug(e: &mut Engine) -> Producer<f32> {
    let (tx, rx) = RingBuffer::<f32>::new(1 << 16);
    let picks = tangent_record::audio::Picks::EVERYTHING;
    e.set_monitor(Some((rx, 1, vec![1].into_boxed_slice(), TICK as u32, picks.clone())));
    let pick = MonitorPick { pick: PickId(0), slot: Slot(6), gen: e.lane_gen(Slot(6)).expect("a lane"), width: 1, cols: [0, 0] };
    e.set_monitor_plan(MonitorPlan { layout_only: true, ..MonitorPlan::with_picks(vec![pick], picks) }).expect("it goes");
    tx
}

fn pan(e: &Engine, slot: u32, at: f32) {
    e.set_lane_levels(Slot(slot), 1.0, at * 2.0 - 1.0, 0.0);
}

fn send(level: f32) -> InSend {
    InSend { from: SendFrom::Lane(Slot(1)), to: SendTo::Lane(Slot(20)), level, pre: false }
}

/// Lane 1 sent to a bus.
fn sent() -> (Engine, PlanInputs) {
    desk(1, |p| {
        p.lanes[20].flags = F::BUS | F::MIDI_OFF;
        p.sends = vec![send(0.5)];
    })
}

/// Lane 1 routed into lane 3.
fn routed() -> (Engine, PlanInputs) {
    desk(1, |p| p.routes = vec![InRoute { from: Slot(1), to: RouteEnd::Lane(Slot(3)), gain: 0.5 }])
}

/// Every pass that multiplies by one of these knobs, by the knob.
const TURNS: &[Turn] = &[
    Turn {
        what: "the master",
        desk: || desk(1, |_| ()),
        set: |e, _, v| e.set_master_gain(v),
        rest: Some(|v| (SIGNAL * v, SIGNAL * v)),
    },
    Turn {
        what: "a lane's pan",
        desk: || desk(1, |_| ()),
        set: |e, _, v| pan(e, 1, v),
        rest: Some(|v| panned(SIGNAL, v)),
    },
    Turn {
        what: "a folder's pan",
        desk: || desk(3, |p| p.lanes[3].parent = Some(Slot(2))),
        set: |e, _, v| pan(e, 2, v),
        rest: Some(|v| panned(SIGNAL, v)),
    },
    Turn {
        what: "a bus's pan",
        desk: sent,
        set: |e, _, v| pan(e, 20, v),
        // The lane itself, and half of it through the bus.
        rest: Some(|v| {
            let (l, r) = panned(SIGNAL * 0.5, v);
            (SIGNAL + l, SIGNAL + r)
        }),
    },
    Turn {
        what: "the pan of a track another is routed into",
        desk: routed,
        set: |e, _, v| pan(e, 3, v),
        rest: Some(|v| panned(SIGNAL * 0.5, v)),
    },
    Turn { what: "a kit's pan", desk: kit, set: |e, _, v| pan(e, 4, v), rest: None },
    Turn { what: "a live input's pan", desk: live, set: |e, _, v| pan(e, 6, v), rest: None },
    Turn {
        what: "a send to a bus",
        desk: sent,
        set: |e, _, v| {
            e.set_send_level(SendFrom::Lane(Slot(1)), SendTo::Lane(Slot(20)), v);
        },
        rest: Some(|v| (SIGNAL + SIGNAL * v, SIGNAL + SIGNAL * v)),
    },
    Turn {
        what: "a send to a bus, the plan replaced at each step",
        desk: sent,
        set: |e, plan, v| {
            let inputs = PlanInputs { sends: vec![send(v)], ..plan.clone() };
            e.publish_plan(&inputs).expect("the plan goes");
        },
        rest: Some(|v| (SIGNAL + SIGNAL * v, SIGNAL + SIGNAL * v)),
    },
    Turn {
        what: "a route's level",
        desk: routed,
        set: |e, _, v| {
            e.set_route_gain(Slot(1), RouteEnd::Lane(Slot(3)), v);
        },
        rest: Some(|v| (SIGNAL * v, SIGNAL * v)),
    },
];

/// The desk with its knob at 0 and then turned to the top, a step a tick, from
/// the first step on; or left at `at` the whole time.
fn render(turn: &Turn, jump: bool, at: Option<f32>) -> Vec<f32> {
    let (mut e, inputs) = (turn.desk)();
    e.shared.knobs_jump.store(jump, Ordering::Relaxed);
    let mut tx = e.shared.monitor_on.load(Ordering::Relaxed).then(|| plug(&mut e));
    e.set_transport(1, 0);
    e.set_rolling(true);
    let (mut out, mut got) = (vec![0.0f32; TICK * 2], Vec::new());
    for tick in 0..SETTLE + 128 + REST {
        let v = at.unwrap_or(tick.saturating_sub(SETTLE).min(127) as f32 / 127.0);
        (turn.set)(&mut e, &inputs, v);
        for _ in 0..TICK {
            if let Some(tx) = tx.as_mut() {
                let _ = tx.push(SIGNAL);
            }
        }
        e.render_offline(&mut out);
        if tick >= SETTLE {
            got.extend_from_slice(&out);
        }
    }
    assert_eq!(e.shared.plan_refused.load(Ordering::Relaxed), 0, "fixture: {}", turn.what);
    got
}

/// The largest move from one frame to the next, on either side.
fn worst(x: &[f32]) -> f32 {
    x.windows(TAP_CHANNELS + 1).map(|w| (w[TAP_CHANNELS] - w[0]).abs()).fold(0.0, f32::max)
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// **A knob turned end to end by its 128 steps does not step the sound**, on
/// any pass, and is exactly where it was put when it stops.
///
/// Bites: with no walk the master stepped 3.9e-3 a frame and not 8.2e-6.
#[test]
fn a_stepped_turn_is_not_heard_as_steps() {
    for turn in TURNS {
        let [before, after] = [true, false].map(|jump| render(turn, jump, None));
        let (was, is) = (worst(&before), worst(&after));
        println!("{}: {was:.2e} a frame, and {is:.2e} walked", turn.what);
        assert!(was > 5.0e-4, "fixture: {} moves nothing ({was})", turn.what);
        assert!(is * 100.0 < was, "{}: a step of {is} from one frame to the next, where it was {was}", turn.what);
        let rest = after.len() - (REST - 1) * TICK * 2;
        assert_eq!(bits(&after[rest..]), bits(&before[rest..]), "{}: it did not arrive", turn.what);
    }
}

/// **A strip's send into the band's effects**, whose way out has a delay on
/// it: what comes back is the steps through a tape echo, so the figure is
/// smaller than on the passes above.
///
/// Bites: with no walk it stepped 3.9e-3 and not 3.3e-5.
#[test]
fn a_stepped_send_into_the_effects_is_not_heard_as_steps() {
    let turn = Turn {
        what: "a send into the effects",
        desk: || {
            let (e, inputs) = desk(1, |_| ());
            e.set_effects(crate::effects::Sends { delay: 1.0, ..Default::default() });
            (e, inputs)
        },
        set: |e, _, v| e.set_lane_levels(Slot(1), 1.0, 0.0, v),
        rest: None,
    };
    let [was, is] = [true, false].map(|jump| worst(&render(&turn, jump, None)));
    println!("{}: {was:.2e} a frame, and {is:.2e} walked", turn.what);
    assert!(is * 4.0 < was, "a step of {is} from one frame to the next, where it was {was}");
}

/// **A knob nobody touches changes nothing**: every desk above, its knob at
/// an odd place from the start, is bit for bit the one whose knobs jump, and
/// what it plays is the signal times the knob. That product is not asked for
/// to the bit: a track's own fader has always come to rest a hair below one.
///
/// Bites: with a millionth too much at rest, the master gave 0.18500033 and not 0.185.
#[test]
fn a_knob_at_rest_is_bit_for_bit_what_it_was() {
    for turn in TURNS {
        let [before, after] = [true, false].map(|jump| render(turn, jump, Some(0.37)));
        assert!(before.iter().any(|v| *v != 0.0), "fixture: {} is silent", turn.what);
        assert_eq!(bits(&after), bits(&before), "{}", turn.what);
        if let Some(rest) = turn.rest {
            let (l, r) = rest(0.37);
            for (got, want) in after[after.len() - 2..].iter().zip([l, r]) {
                assert!((got / want - 1.0).abs() < 3.0e-7, "{}: {got}, and not {want}", turn.what);
            }
        }
    }
}

/// **An export's first frame has its knobs where they are**, though the desk
/// was parked with them elsewhere a block before.
///
/// Bites: with the landed chunk walked too, the first frame was 0.1 of the way.
#[test]
fn an_exports_first_frame_is_not_on_its_way_somewhere() {
    let head = |jump: bool| {
        let (mut e, _) = desk(1, |_| ());
        e.shared.knobs_jump.store(jump, Ordering::Relaxed);
        let mut out = vec![0.0f32; TICK * 2];
        e.set_rolling(false);
        e.set_master_gain(0.1);
        e.render_offline(&mut out);
        e.set_master_gain(0.9);
        e.land_gains_at(1);
        e.set_transport(1, 0);
        e.set_rolling(true);
        e.render_offline(&mut out);
        out
    };
    let (before, after) = (head(true), head(false));
    assert!(after.iter().any(|v| *v != 0.0), "fixture: it is silent");
    assert_eq!(bits(&after), bits(&before));
}

/// **No pass multiplies by one of these knobs as it stands**: they are read
/// in `aim_walk`, which walks to them, and nowhere else. A pass that read one
/// itself would step where the others do not, on one kind of track, and no
/// test above would know of it.
///
/// Bites: with a second read of `lane_pan` in the renderer, it counted two.
#[test]
fn only_the_walk_reads_a_pan_or_a_send() {
    let src = include_str!("instrument.rs");
    let from = src.find("impl Renderer {").expect("the renderer's impl moved");
    let to = src.find("impl Engine {").expect("the engine's impl moved");
    let body = &src[from..to];
    for read in ["self.lane_pan(", "lane_pan_of(", "self.fx_send(", "self.fx_pre_send(", "self.lane_send(", ".drums_pan)"] {
        assert_eq!(body.matches(read).count(), 1, "{read} is read by a pass that does not walk to it");
    }
}
