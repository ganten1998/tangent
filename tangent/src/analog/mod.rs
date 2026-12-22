//! Tangent Analog: a subtractive synthesiser with three oscillators, two
//! filter characters and a voice-mode switch that takes it from one
//! gliding line to sixteen drifting voices. No samples. See
//! `docs/ANALOG-BRIEF.md` for the contract this implements; this header
//! says where things live and what the frame promises.
//!
//! **The layout.** This file is the FRAME: the parameter table, the voice
//! pool and its allocator, the smoothing, the LFO, the output stage, and
//! the block loop. It contains no oscillator, filter or contour
//! arithmetic; those live one module down and are proven by their own
//! tests before anything here reaches them.
//!
//! - [`osc`] — the oscillators, the noise, the LFO.
//! - [`filter`] — Ladder 24, SEM 12, and the 4× pair they run in.
//! - [`env`] — the two contours.
//! - [`voice`] — one voice: the signal path from oscillators to pan.
//! - [`ensemble`] — the three-line bucket brigade.
//! - [`arp`] — the arpeggiator and the transport it reads.
//! - [`presets`] — the factory sounds, by symbol.
//! - [`measure`] — the ruler the tests and the bench share.
//!
//! **Real-time contract.** Everything the audio thread touches is
//! allocated in [`Analog::new`]; [`Analog::render`] allocates nothing,
//! locks nothing and calls no system service. The BLEP table is built by
//! `new` too (a `OnceLock`, so once per process).
//!
//! **Parameters** are normalised `0.0..=1.0` end to end, addressed by the
//! ids in [`PARAMS`], and the mapping into hertz, cents and seconds lives
//! as consts beside the DSP that reads them. **Ids and symbols are
//! append-only forever**: a curve in somebody's project says `fx:<bay>:<id>`
//! and a preset says the symbol.
//!
//! **Restrike is superposition, never a reset** — the contours attack from
//! their current level, the oscillators keep running — and a steal moves
//! the dying voice to a corpse slot that fades over [`CORPSE_FADE_MS`].
//! Both are held by tests at the bottom of this file, by the same measure
//! the keys use: the shape of what the event ADDED against a fresh
//! strike's own.

pub mod arp;
pub mod ensemble;
pub mod env;
pub mod filter;
pub mod measure;
pub mod osc;
pub mod presets;
pub mod voice;

use arp::{rate_index, Arp, ArpMode, ArpOut, ArpParams, Transport};
use ensemble::{Ensemble, EnsembleMode};
use filter::{CutoffLanes, FilterModel, LadderLanes, PairLanes, SemLanes, Taps, CUTOFF_HZ, OVERSAMPLER_LATENCY};
use osc::{blep_table, Lfo, LfoWave, Osc, Wave, RANGE_OCTAVES};
use voice::{TickCtx, Voice, VoiceParams, CHUNK};

use crate::units::wheel::PitchWheel;

/// One parameter, as the automation lane, the state blob and the panel
/// all address it. The same shape as `builtin_fx::ParamSpec`, kept here
/// so the module (and the bench that includes it) stands alone; the
/// registration in Wave 2 maps this table onto that one row for row, and
/// a test there pins the two equal.
pub struct ParamSpec {
    pub id: u32,
    pub symbol: &'static str,
    pub name: &'static str,
    pub units: &'static str,
    pub default: f32,
    /// 0 continuous, 2 a toggle, otherwise the number of positions.
    pub steps: i32,
}

/// Ids run below this; the store is a fixed array indexed by id.
pub const PARAM_SLOTS: usize = 96;

macro_rules! p {
    ($id:expr, $sym:expr, $name:expr, $units:expr, $steps:expr, $default:expr) => {
        ParamSpec {
            id: $id,
            symbol: $sym,
            name: $name,
            units: $units,
            default: $default,
            steps: $steps,
        }
    };
}

/// **The contract** (brief §3). Every default is the voicing bench's own
/// number and `defaults_are_the_table` holds the instrument to it. Ids are
/// laid out in blocks with room to append inside each.
pub const PARAMS: &[ParamSpec] = &[
    p!(0, "tune", "Tune", "cents", 0, 0.5),
    p!(1, "glide", "Glide", "ms", 0, 0.0),
    p!(2, "mod_mix", "Mod Mix", "", 0, 0.0),
    p!(3, "mod_depth", "Mod Depth", "%", 0, 0.30),
    p!(4, "bend_range", "Bend Range", "semi", 13, 2.0 / 12.0),
    p!(5, "pressure", "Pressure", "%", 0, 0.0),
    p!(10, "o1_range", "Osc 1 Range", "", 6, 0.6),
    p!(11, "o1_wave", "Osc 1 Wave", "", 6, 0.4),
    p!(12, "o2_range", "Osc 2 Range", "", 6, 0.6),
    p!(13, "o2_tune", "Osc 2 Tune", "semi", 0, 0.5),
    p!(14, "o2_wave", "Osc 2 Wave", "", 6, 0.4),
    p!(15, "o3_range", "Osc 3 Range", "", 6, 0.6),
    p!(16, "o3_tune", "Osc 3 Tune", "semi", 0, 0.5),
    p!(17, "o3_wave", "Osc 3 Wave", "", 6, 0.0),
    p!(18, "o3_track", "Osc 3 Keyboard", "", 2, 1.0),
    p!(19, "sync", "Sync", "", 2, 0.0),
    p!(20, "pwm", "PWM", "%", 0, 0.0),
    p!(21, "osc_drift", "Osc Drift", "%", 0, 0.20),
    p!(22, "mix_o1", "Osc 1", "", 0, 0.75),
    p!(23, "mix_o2", "Osc 2", "", 0, 0.0),
    p!(24, "mix_o3", "Osc 3", "", 0, 0.0),
    p!(25, "mix_noise", "Noise", "", 0, 0.0),
    p!(26, "noise_colour", "Noise Colour", "", 2, 0.0),
    p!(27, "drive", "Drive", "", 0, 0.0),
    p!(30, "filter_model", "Filter", "", 2, 0.0),
    p!(31, "cutoff", "Cutoff", "Hz", 0, 0.80),
    p!(32, "emphasis", "Emphasis", "", 0, 0.10),
    p!(33, "sem_mode", "Mode", "", 0, 0.0),
    p!(34, "contour", "Contour", "%", 0, 0.35),
    p!(35, "keytrack", "Keyboard", "%", 0, 0.33),
    p!(36, "f_attack", "Filter Attack", "ms", 0, 0.0),
    p!(37, "f_decay", "Filter Decay", "ms", 0, 0.35),
    p!(38, "f_sustain", "Filter Sustain", "", 0, 0.40),
    p!(39, "f_release", "Filter Release", "ms", 0, 0.25),
    p!(40, "a_attack", "Attack", "ms", 0, 0.0),
    p!(41, "a_decay", "Decay", "ms", 0, 0.40),
    p!(42, "a_sustain", "Sustain", "", 0, 0.80),
    p!(43, "a_release", "Release", "ms", 0, 0.20),
    p!(44, "vel_amp", "Velocity", "%", 0, 0.60),
    p!(45, "vel_filter", "Vel → Filter", "%", 0, 0.30),
    p!(50, "voice_mode", "Voice", "", 3, 1.0),
    p!(51, "voices", "Voices", "", 16, 7.0 / 15.0),
    p!(52, "detune", "Detune", "cents", 0, 0.20),
    p!(53, "unison_spread", "Spread", "%", 0, 0.50),
    p!(54, "drift", "Drift", "%", 0, 0.25),
    p!(55, "priority", "Priority", "", 3, 0.5),
    p!(56, "trigger", "Trigger", "", 2, 0.0),
    p!(60, "lfo_rate", "LFO Rate", "Hz", 0, 0.45),
    p!(61, "lfo_wave", "LFO Wave", "", 5, 0.0),
    p!(62, "lfo_delay", "LFO Delay", "s", 0, 0.0),
    p!(63, "osc_mod", "Osc Mod", "", 2, 0.0),
    p!(64, "filter_mod", "Filter Mod", "", 2, 0.0),
    p!(70, "ensemble", "Ensemble", "", 4, 0.0),
    p!(71, "ens_width", "Width", "%", 0, 0.60),
    p!(72, "spread", "Spread", "%", 0, 0.30),
    p!(73, "volume", "Volume", "", 0, 0.70),
    p!(80, "arp_mode", "Arp", "", 6, 0.0),
    p!(81, "arp_rate", "Rate", "", 7, 2.0 / 6.0),
    p!(82, "arp_oct", "Octaves", "", 4, 0.0),
    p!(83, "arp_gate", "Gate", "%", 0, 0.50),
    p!(84, "arp_hold", "Hold", "", 2, 0.0),
];

// The ids, named, so the frame reads by name and a renumbering would not
// compile rather than silently move a knob.
pub const P_TUNE: usize = 0;
pub const P_GLIDE: usize = 1;
pub const P_MOD_MIX: usize = 2;
pub const P_MOD_DEPTH: usize = 3;
pub const P_BEND_RANGE: usize = 4;
pub const P_PRESSURE: usize = 5;
pub const P_O1_RANGE: usize = 10;
pub const P_O1_WAVE: usize = 11;
pub const P_O2_RANGE: usize = 12;
pub const P_O2_TUNE: usize = 13;
pub const P_O2_WAVE: usize = 14;
pub const P_O3_RANGE: usize = 15;
pub const P_O3_TUNE: usize = 16;
pub const P_O3_WAVE: usize = 17;
pub const P_O3_TRACK: usize = 18;
pub const P_SYNC: usize = 19;
pub const P_PWM: usize = 20;
pub const P_OSC_DRIFT: usize = 21;
pub const P_MIX_O1: usize = 22;
pub const P_MIX_O2: usize = 23;
pub const P_MIX_O3: usize = 24;
pub const P_MIX_NOISE: usize = 25;
pub const P_NOISE_COLOUR: usize = 26;
pub const P_DRIVE: usize = 27;
pub const P_FILTER_MODEL: usize = 30;
pub const P_CUTOFF: usize = 31;
pub const P_EMPHASIS: usize = 32;
pub const P_SEM_MODE: usize = 33;
pub const P_CONTOUR: usize = 34;
pub const P_KEYTRACK: usize = 35;
pub const P_F_ATTACK: usize = 36;
pub const P_F_DECAY: usize = 37;
pub const P_F_SUSTAIN: usize = 38;
pub const P_F_RELEASE: usize = 39;
pub const P_A_ATTACK: usize = 40;
pub const P_A_DECAY: usize = 41;
pub const P_A_SUSTAIN: usize = 42;
pub const P_A_RELEASE: usize = 43;
pub const P_VEL_AMP: usize = 44;
pub const P_VEL_FILTER: usize = 45;
pub const P_VOICE_MODE: usize = 50;
pub const P_VOICES: usize = 51;
pub const P_DETUNE: usize = 52;
pub const P_UNISON_SPREAD: usize = 53;
pub const P_DRIFT: usize = 54;
pub const P_PRIORITY: usize = 55;
pub const P_TRIGGER: usize = 56;
pub const P_LFO_RATE: usize = 60;
pub const P_LFO_WAVE: usize = 61;
pub const P_LFO_DELAY: usize = 62;
pub const P_OSC_MOD: usize = 63;
pub const P_FILTER_MOD: usize = 64;
pub const P_ENSEMBLE: usize = 70;
pub const P_ENS_WIDTH: usize = 71;
pub const P_SPREAD: usize = 72;
pub const P_VOLUME: usize = 73;
pub const P_ARP_MODE: usize = 80;
pub const P_ARP_RATE: usize = 81;
pub const P_ARP_OCT: usize = 82;
pub const P_ARP_GATE: usize = 83;
pub const P_ARP_HOLD: usize = 84;

/// The most voices the poly side reaches, and the pool's live size.
pub const MAX_VOICES: usize = 16;
/// Corpse slots for stolen voices. Eight: a hand can steal eight in the
/// eight milliseconds a fade takes only by design, and if it does the
/// oldest corpse is ended early, which is the keys' rule too.
pub const CORPSES: usize = 8;
/// How long a stolen voice takes to fade out, milliseconds.
pub const CORPSE_FADE_MS: f32 = 8.0;

/// The glide dial in seconds: a shade under five milliseconds at the
/// first click, two seconds at the top, logarithmic; zero is off.
pub const GLIDE_SECS: (f32, f32) = (0.005, 2.0);
/// The LFO's rate range, hertz, logarithmic.
pub const LFO_HZ: (f32, f32) = (0.05, 30.0);
/// The LFO delay's top, seconds.
pub const LFO_DELAY_SECS: f32 = 3.0;
/// Master tune's reach either side, cents.
pub const TUNE_CENTS: f32 = 100.0;
/// The oscillator tune knobs' reach either side, semitones.
pub const OSC_TUNE_SEMIS: f32 = 7.0;
/// Unison detune at the top of the dial: the spread between the two
/// outermost voices, cents.
pub const DETUNE_CENTS: f32 = 50.0;
/// The Volume dial's top as linear gain, on a QUARTIC taper. The shipped
/// 0.7 lands at a gain of 0.64, calibrated on the bench so an eight-voice
/// forte chord at the defaults peaks near −8 dBFS, two under the brief's
/// ceiling; that number did not move when the law changed from a square
/// to a fourth power — the top did. A mono lead is one voice where the
/// chord is eight, eighteen decibels under it at the same setting, and
/// the square law's top was two decibels over the default, so no single
/// voice could reach the mix. The fourth power keeps the default's gain
/// and puts +12 dB at the end of the travel, the taper a real volume pot
/// has: `VOLUME_MAX · v⁴`.
pub const VOLUME_MAX: f32 = 2.666;
/// The output saturation's ceilings, positive and negative: gentle and
/// asymmetric, for a little even harmonic at the top of a chord.
pub const OUT_CLIP: (f32, f32) = (1.0, 0.85);
/// The DC blocker after it, hertz.
pub const OUT_DC_HZ: f32 = 10.0;
/// How fast a continuous dial settles: the one-pole time constant,
/// seconds. Long enough to hide a stepper's steps, short enough that a
/// filter sweep drawn as automation lands where it was drawn.
pub const SMOOTH_SECS: f32 = 0.008;
/// Where poly voices sit across the field before the Spread dial scales
/// them: the first voice centred, then out alternately by growing steps,
/// so a run of notes walks the field rather than marching across it.
const POSITIONS: [f32; MAX_VOICES] = [
    0.0, 0.5, -0.5, 1.0, -1.0, 0.25, -0.25, 0.75, -0.75, 0.125, -0.125, 0.625, -0.625, 0.375,
    -0.375, 0.875,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum VoiceMode {
    Mono,
    Unison,
    #[default]
    Poly,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Priority {
    Low,
    #[default]
    Last,
    High,
}

/// The index a stepped dial sits on, out of `steps` positions.
#[inline]
pub fn step_index(v: f32, steps: i32) -> usize {
    let last = (steps.max(2) - 1) as f32;
    ((v.clamp(0.0, 1.0) * last).round() as usize).min(steps.max(2) as usize - 1)
}

/// The spec for an id, if the table has it.
pub fn spec(id: u32) -> Option<&'static ParamSpec> {
    PARAMS.iter().find(|p| p.id == id)
}

/// Every parameter at its default, indexed by id.
pub fn defaults() -> [f32; PARAM_SLOTS] {
    let mut out = [0.0; PARAM_SLOTS];
    for p in PARAMS {
        out[p.id as usize] = p.default;
    }
    out
}

/// One thing that happens inside a block, at `at` frames from its start.
/// Delivered to [`Analog::render`] sorted by `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    NoteOn { at: usize, key: u8, vel: f32 },
    NoteOff { at: usize, key: u8 },
    /// Pitch bend, −1..1 of the Bend Range dial.
    Bend { at: usize, amount: f32 },
    /// The modulation wheel, 0..1.
    Wheel { at: usize, value: f32 },
    /// Channel pressure, 0..1.
    Pressure { at: usize, value: f32 },
    Sustain { at: usize, down: bool },
    /// A parameter moved: automation or a knob.
    Param { at: usize, id: u32, value: f32 },
    AllNotesOff { at: usize },
}

impl Event {
    fn at(&self) -> usize {
        match *self {
            Event::NoteOn { at, .. }
            | Event::NoteOff { at, .. }
            | Event::Bend { at, .. }
            | Event::Wheel { at, .. }
            | Event::Pressure { at, .. }
            | Event::Sustain { at, .. }
            | Event::Param { at, .. }
            | Event::AllNotesOff { at } => at,
        }
    }
}

#[derive(Clone, Copy)]
struct Corpse {
    voice: Voice,
    left: u32,
    total: u32,
}

/// Lanes per group of the filter bank, and the groups. Eight lanes is
/// one vector-width multiple that measured the same at four and sixteen;
/// three groups is sixteen voices plus eight corpses, so a lane always
/// exists for whoever is sounding.
const LANE: usize = 8;
const GROUPS: usize = 3;
const LANES: usize = LANE * GROUPS;
const NO_LANE: u8 = u8::MAX;

/// **The filters and the 4× pair of every sounding voice, in lanes.**
/// A voice computes its own cutoff, feedback and damping and hands them
/// to its lane each sample; the bank runs one group's eight filters as
/// one vectorised tick. The state lives here rather than in the voice.
///
/// **Lanes belong to whoever is sounding, not to slots.** A voice takes
/// the lowest free lane when it wakes and gives it back when its contour
/// ends, so the groups fill from the bottom: three notes cost one
/// group's tick, not two, and a group nobody is in is skipped. A steal
/// hands the dying voice's lane to its corpse — the state goes with the
/// sound, nothing is copied — and the woken voice takes a fresh one.
/// The scalar road clears the voice's own filter at the same moment
/// (`Voice::fresh_filter`), which is what keeps the two roads bit for
/// bit. See `filter::LadderLanes`.
struct FilterBank {
    ladder: [LadderLanes<LANE>; GROUPS],
    sem: [SemLanes<LANE>; GROUPS],
    cut: [CutoffLanes<LANE>; GROUPS],
    k: [[f32; LANE]; GROUPS],
    damp: [[f32; LANE]; GROUPS],
    /// The 4× pair, likewise: each group's up and down histories.
    pair: [PairLanes<LANE>; GROUPS],
    /// Which lanes are taken.
    owned: [bool; LANES],
}

impl FilterBank {
    fn new() -> Self {
        Self {
            ladder: [LadderLanes::default(); GROUPS],
            sem: [SemLanes::default(); GROUPS],
            cut: [CutoffLanes::default(); GROUPS],
            k: [[0.0; LANE]; GROUPS],
            damp: [[1.0; LANE]; GROUPS],
            pair: [PairLanes::default(); GROUPS],
            owned: [false; LANES],
        }
    }
    /// The lowest free lane, cleared and marked taken. The pool is sized
    /// for every voice and every corpse at once, so this cannot run out;
    /// if arithmetic ever says otherwise it hands out lane zero rather
    /// than a lane that is not there.
    fn acquire(&mut self) -> u8 {
        let l = self.owned.iter().position(|o| !*o).unwrap_or(0);
        self.owned[l] = true;
        let (g, ln) = split(l as u8);
        self.ladder[g].clear_lane(ln);
        self.sem[g].clear_lane(ln);
        self.pair[g].clear_lane(ln);
        l as u8
    }
    fn release(&mut self, l: u8) {
        if l != NO_LANE {
            self.owned[usize::from(l)] = false;
        }
    }
    fn clear(&mut self) {
        *self = Self::new();
    }
}

/// A key's velocity as the arpeggiator wants it: 1..=127, never 0, since a
/// zero there would read as a note OFF.
#[inline]
fn arp_vel(vel: f32) -> u8 {
    (vel * 127.0).round().clamp(1.0, 127.0) as u8
}

/// A lane number into its group and position.
#[inline]
fn split(l: u8) -> (usize, usize) {
    let l = usize::from(l);
    (l / LANE, l % LANE)
}

/// The instrument.
pub struct Analog {
    rate: f32,
    /// Every dial as last set, by id.
    vals: [f32; PARAM_SLOTS],
    /// The continuous dials, smoothed; the stepped ones, copied.
    smooth: [f32; PARAM_SLOTS],
    smooth_coef: f32,
    /// **Where the absolute chunk grid stands**, as a frame count modulo
    /// [`CHUNK`]. See [`Synth::render`]: without it the grid is measured
    /// from the start of each buffer and the instrument's sound depends on
    /// the buffer size.
    grid: usize,
    voices: Vec<Voice>,
    corpses: Vec<Corpse>,
    taps: Taps,
    lfo: Lfo,
    lfo_buf: [f32; CHUNK],
    ensemble: Ensemble,
    arp: Arp,
    arp_out: Vec<ArpOut>,
    /// Keys down for the mono side, in press order, with velocities.
    held: Vec<(u8, f32)>,
    /// **Every key physically down, whatever the voice mode**, in press
    /// order. `held` is the mono side's own list and stays empty in poly,
    /// where the voices are the only record of what is down — and a voice
    /// is no use to the ARP switch, which has to hand a chord from the
    /// keyboard to the arpeggiator and back. See `hand_over_arp`.
    keys_down: Vec<(u8, f32)>,
    /// The ARP switch as the last chunk found it, to notice it MOVING.
    arp_was: ArpMode,
    sustain: bool,
    /// **The pitch wheel**, over the Bend Range dial, gliding a frame at a
    /// time by the rule the three built-in instruments share.
    bend: PitchWheel,
    /// **Anything sounding after the last frame rendered**: a voice's
    /// contour still moving or a stolen voice still fading. While nothing
    /// was, the wheel is taken at once rather than glided
    /// (`PitchWheel::step`).
    sounded: bool,
    wheel: f32,
    pressure: f32,
    age: u32,
    round_robin: usize,
    transport: Transport,
    scratch: [f32; CHUNK * 2],
    bank: FilterBank,
    /// The lane each voice slot and each corpse holds, or `NO_LANE`.
    voice_lane: [u8; MAX_VOICES],
    corpse_lane: [u8; CORPSES],
    /// Whether the filters run in the bank's lanes or in each voice — the
    /// two roads produce the same samples, and a test holds them to it;
    /// the scalar road is the reference the lanes are measured against.
    laned: bool,
    out_x1: [f32; 2],
    out_dc: [f32; 2],
    dc_coef: f32,
}

impl Analog {
    pub fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        // Off the audio thread, once: the table the oscillators read.
        let _ = blep_table();
        let vals = defaults();
        let mut s = Self {
            rate,
            vals,
            smooth: vals,
            smooth_coef: 1.0 - (-(CHUNK as f32) / (SMOOTH_SECS * rate)).exp(),
            grid: 0,
            voices: (0..MAX_VOICES).map(|i| Voice::new(i, rate)).collect(),
            corpses: Vec::with_capacity(CORPSES),
            taps: Taps::new(),
            lfo: Lfo::new(0x1F0),
            lfo_buf: [0.0; CHUNK],
            ensemble: Ensemble::new(rate),
            arp: Arp::new(rate),
            arp_out: Vec::with_capacity(64),
            held: Vec::with_capacity(64),
            keys_down: Vec::with_capacity(64),
            arp_was: ArpMode::Off,
            sustain: false,
            bend: PitchWheel::new(rate),
            sounded: false,
            wheel: 0.0,
            pressure: 0.0,
            age: 0,
            round_robin: 0,
            transport: Transport::default(),
            scratch: [0.0; CHUNK * 2],
            bank: FilterBank::new(),
            voice_lane: [NO_LANE; MAX_VOICES],
            corpse_lane: [NO_LANE; CORPSES],
            laned: true,
            out_x1: [0.0; 2],
            out_dc: [0.0; 2],
            dc_coef: 1.0 - (-std::f32::consts::TAU * OUT_DC_HZ / rate).exp(),
        };
        for i in 0..CORPSES {
            s.corpses.push(Corpse {
                voice: Voice::new(MAX_VOICES + i, rate),
                left: 0,
                total: 1,
            });
        }
        s
    }

    /// Frames between a note and its sound: the oscillators' correction
    /// window plus the 4× pair. Reported so delay compensation can do its
    /// job.
    pub fn latency(&self) -> u32 {
        (Osc::LATENCY + OVERSAMPLER_LATENCY) as u32
    }

    pub fn sample_rate(&self) -> f32 {
        self.rate
    }

    /// Set a dial by id, normalised. Unknown ids are ignored; a value that
    /// is not finite is the default.
    pub fn set_param(&mut self, id: u32, value: f32) {
        let Some(p) = spec(id) else { return };
        let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { p.default };
        self.vals[id as usize] = v;
        if p.steps != 0 {
            self.smooth[id as usize] = v;
        }
    }

    /// A dial's value as last set.
    pub fn param(&self, id: u32) -> f32 {
        self.vals.get(id as usize).copied().unwrap_or(0.0)
    }

    /// Every dial to its value at once, settled — for a preset or a
    /// restored state, which must not fade in.
    pub fn set_all(&mut self, values: &[(u32, f32)]) {
        for &(id, v) in values {
            self.set_param(id, v);
        }
        self.smooth = self.vals;
    }

    /// Which road the filters take; see the `laned` field.
    pub fn set_laned(&mut self, laned: bool) {
        self.laned = laned;
    }

    /// Everything silent, phases kept, dials kept — and the dials SETTLED
    /// where they were set, not slewing there: the loader calls this after
    /// writing a restored state, and a preset that faded in over a few
    /// milliseconds would be somebody's setting arriving late.
    pub fn clear(&mut self) {
        for v in &mut self.voices {
            v.clear();
        }
        self.smooth = self.vals;
        self.bank.clear();
        self.voice_lane = [NO_LANE; MAX_VOICES];
        self.corpse_lane = [NO_LANE; CORPSES];
        for c in &mut self.corpses {
            c.left = 0;
        }
        self.held.clear();
        self.keys_down.clear();
        self.arp.clear();
        self.ensemble.clear();
        self.sustain = false;
        // Nothing sounds now, so the wheel's glide is where the wheel is,
        // as it would be after any silence.
        self.sounded = false;
        self.bend.land(self.bend_range());
        self.out_x1 = [0.0; 2];
        self.out_dc = [0.0; 2];
    }

    // ── the dials, read ────────────────────────────────────────────────

    fn voice_mode(&self) -> VoiceMode {
        match step_index(self.vals[P_VOICE_MODE], 3) {
            0 => VoiceMode::Mono,
            1 => VoiceMode::Unison,
            _ => VoiceMode::Poly,
        }
    }

    fn priority(&self) -> Priority {
        match step_index(self.vals[P_PRIORITY], 3) {
            0 => Priority::Low,
            1 => Priority::Last,
            _ => Priority::High,
        }
    }

    fn retrigger(&self) -> bool {
        self.vals[P_TRIGGER] >= 0.5
    }

    fn glide_on(&self) -> bool {
        self.vals[P_GLIDE] > 0.0
    }

    /// How many voices the mono side stacks (unison) — 1..=16.
    fn stack(&self) -> usize {
        match self.voice_mode() {
            VoiceMode::Unison => step_index(self.vals[P_VOICES], 16) + 1,
            _ => 1,
        }
    }

    fn arp_mode(&self) -> ArpMode {
        ArpMode::from_norm(self.vals[P_ARP_MODE])
    }

    // ── notes ──────────────────────────────────────────────────────────

    /// **The ARP switch, moved with a chord under your hands.**
    ///
    /// `note_on` routes on the mode as it stands, so the switch used to
    /// decide nothing for a key already down. Two ways that showed:
    ///
    /// * Holding a chord and switching the arp ON did nothing at all - the
    ///   chord went on droning and no step ever played, because the
    ///   arpeggiator's pattern was empty and only a fresh press could fill
    ///   it. That reads exactly like an arp that is not wired up, which is
    ///   what the owner reported.
    /// * Switching it OFF and letting go left the keys in the arpeggiator,
    ///   since `note_off` had already routed away from it. Switching it
    ///   back on then played a chord nobody was holding.
    ///
    /// So the switch hands the keys across. On, the fingered chord stops
    /// and becomes the pattern - `Arp::run` fires its first step on the
    /// next frame rather than the next boundary, so the arpeggio speaks at
    /// once. Off, the arpeggiator's own note stops and what is under your
    /// hands sounds. A move between two ON modes hands nothing over: the
    /// pattern is already right and re-seeding it would restart the walk.
    ///
    /// No allocation: `keys_down` is moved out and put back, so the Vec
    /// this walks is the one it already had.
    fn hand_over_arp(&mut self, mode: ArpMode) {
        let was_off = self.arp_was == ArpMode::Off;
        let now_off = mode == ArpMode::Off;
        self.arp_was = mode;
        if was_off == now_off {
            return;
        }
        let keys = std::mem::take(&mut self.keys_down);
        if now_off {
            // Taken rather than read, so the `run` below does not push an
            // `Off` at frame 0 over the chord we are about to sound.
            if let Some(k) = self.arp.take_sounding() {
                self.release(k);
            }
            for &(k, v) in &keys {
                self.play(k, v);
            }
        } else {
            for &(k, _) in &keys {
                self.release(k);
            }
            // **The pattern becomes exactly what is physically down**, and
            // nothing else: the keys the arpeggiator still holds from before
            // it was switched off are stale, since `note_off` routed away
            // from it while it was off. Clearing here and not on the way off
            // is what makes that one rule rather than two - and it is where
            // a hold LATCH ends too, for the same reason `Arp::key_down`
            // starts a new pattern on a fresh press after one.
            self.arp.all_up();
            for &(k, v) in &keys {
                self.arp.key_down(k, arp_vel(v));
            }
        }
        self.keys_down = keys;
    }

    pub fn note_on(&mut self, key: u8, vel: f32) {
        // Kept whichever road the key takes below, and in press order: this
        // is what the ARP switch hands over when it moves.
        if !self.keys_down.iter().any(|d| d.0 == key) && self.keys_down.len() < 64 {
            self.keys_down.push((key, vel));
        }
        if self.arp_mode() != ArpMode::Off {
            self.arp.key_down(key, arp_vel(vel));
            return;
        }
        self.play(key, vel);
    }

    pub fn note_off(&mut self, key: u8) {
        self.keys_down.retain(|d| d.0 != key);
        if self.arp_mode() != ArpMode::Off {
            self.arp.key_up(key);
            return;
        }
        self.release(key);
    }

    pub fn all_notes_off(&mut self) {
        self.held.clear();
        self.keys_down.clear();
        self.arp.all_up();
        for v in &mut self.voices {
            if v.gate || v.sustained {
                v.note_off(false);
            }
        }
    }

    pub fn set_sustain(&mut self, down: bool) {
        self.sustain = down;
        if !down {
            for v in &mut self.voices {
                v.pedal_up();
            }
            if self.held.is_empty() {
                // The mono side: nothing down, pedal up — release.
                for i in 0..self.stack() {
                    self.voices[i].pedal_up();
                }
            }
        }
    }

    /// The note the mono side should be sounding, by priority.
    fn mono_current(&self) -> Option<(u8, f32)> {
        match self.priority() {
            Priority::Last => self.held.last().copied(),
            Priority::Low => self.held.iter().copied().min_by_key(|h| h.0),
            Priority::High => self.held.iter().copied().max_by_key(|h| h.0),
        }
    }

    /// A voice about to sound that is not sounding: its filter and pair
    /// start from nothing on both roads, and on the laned road it takes
    /// a lane. A voice already sounding is left exactly as it is — that
    /// is the restrike.
    fn wake(&mut self, slot: usize) {
        if self.voices[slot].active() {
            return;
        }
        self.voices[slot].fresh_filter();
        if self.voice_lane[slot] == NO_LANE {
            self.voice_lane[slot] = self.bank.acquire();
        } else {
            let (g, ln) = split(self.voice_lane[slot]);
            self.bank.ladder[g].clear_lane(ln);
            self.bank.sem[g].clear_lane(ln);
            self.bank.pair[g].clear_lane(ln);
        }
    }

    /// The allocator.
    fn play(&mut self, key: u8, vel: f32) {
        self.age = self.age.wrapping_add(1);
        let age = self.age;
        let glide = self.glide_on();
        match self.voice_mode() {
            VoiceMode::Poly => {
                // A restrike on a sounding voice of the same key:
                // superposition on that voice, nothing else.
                if let Some(v) = self.voices.iter_mut().find(|v| v.active() && v.key == key) {
                    v.note_on(key, vel, age, true, glide);
                    return;
                }
                let slot = self.free_slot().unwrap_or_else(|| self.steal());
                self.wake(slot);
                let v = &mut self.voices[slot];
                v.detune_cents = 0.0;
                v.pan = POSITIONS[slot];
                v.note_on(key, vel, age, true, glide);
            }
            VoiceMode::Mono | VoiceMode::Unison => {
                self.held.retain(|h| h.0 != key);
                if self.held.len() < 64 {
                    self.held.push((key, vel));
                }
                let Some((cur, cur_vel)) = self.mono_current() else { return };
                let n = self.stack();
                let sounding = self.voices[..n].iter().any(|v| v.gate);
                let retrig = self.retrigger();
                for i in 0..n {
                    let (det, pos) = unison_place(i, n);
                    self.wake(i);
                    let v = &mut self.voices[i];
                    v.detune_cents = det;
                    v.pan = pos;
                    if sounding {
                        // Legato: the pitch moves; single-trigger leaves
                        // the contours alone, multi-trigger re-attacks
                        // them from where they are.
                        v.legato_to(cur, glide);
                        if retrig {
                            v.note_on(cur, cur_vel, age, true, glide);
                        }
                    } else {
                        v.note_on(cur, cur_vel, age, true, glide);
                    }
                }
                // Voices beyond the stack that were sounding (the stack
                // shrank mid-phrase) are let go.
                for v in &mut self.voices[n..] {
                    if v.gate {
                        v.note_off(false);
                    }
                }
            }
        }
    }

    fn release(&mut self, key: u8) {
        match self.voice_mode() {
            VoiceMode::Poly => {
                let pedal = self.sustain;
                for v in &mut self.voices {
                    if v.gate && v.key == key {
                        v.note_off(pedal);
                    }
                }
            }
            VoiceMode::Mono | VoiceMode::Unison => {
                let before = self.mono_current();
                self.held.retain(|h| h.0 != key);
                let n = self.stack();
                let glide = self.glide_on();
                match self.mono_current() {
                    Some((cur, cur_vel)) => {
                        if before.map(|b| b.0) != Some(cur) {
                            // Back to a key still down: legato onto it.
                            self.age = self.age.wrapping_add(1);
                            let age = self.age;
                            let retrig = self.retrigger();
                            for i in 0..n {
                                // **Woken like any other voice that is about
                                // to sound.** Every other road into
                                // `note_on` goes through `wake`, which is
                                // where a voice takes its lane; this one did
                                // not, and a voice made to sound without a
                                // lane is `NO_LANE` — `u8::MAX` — carried
                                // into `split`, which answers group 31 of
                                // three. That is the owner's crash, from the
                                // audio thread: "index out of bounds: the len
                                // is 3 but the index is 31".
                                //
                                // The stack is what makes it reachable. A
                                // dial turned mid-phrase widens `stack()`,
                                // and the voices past the old width have
                                // never sounded and hold no lane — but this
                                // loop re-attacks all of them. `wake` returns
                                // at once for a voice already sounding, so
                                // the legato case pays nothing.
                                self.wake(i);
                                let v = &mut self.voices[i];
                                v.legato_to(cur, glide);
                                if retrig {
                                    v.note_on(cur, cur_vel, age, true, glide);
                                }
                            }
                        }
                    }
                    None => {
                        let pedal = self.sustain;
                        for v in &mut self.voices[..n] {
                            if v.gate {
                                v.note_off(pedal);
                            }
                        }
                    }
                }
            }
        }
    }

    /// A voice with nothing sounding, round-robin from the last one used.
    fn free_slot(&mut self) -> Option<usize> {
        let n = self.voice_count();
        for k in 0..n {
            let i = (self.round_robin + k) % n;
            if !self.voices[i].active() {
                self.round_robin = (i + 1) % n;
                return Some(i);
            }
        }
        None
    }

    /// The poly side's pool size, 1..=16.
    fn voice_count(&self) -> usize {
        step_index(self.vals[P_VOICES], 16) + 1
    }

    /// Take a voice: the quietest of those in release, else the oldest.
    /// Its state goes to a corpse to fade; the slot is vacated silent.
    fn steal(&mut self) -> usize {
        let n = self.voice_count();
        let pool = &self.voices[..n];
        let slot = pool
            .iter()
            .enumerate()
            .filter(|(_, v)| v.releasing())
            .min_by(|a, b| a.1.level().partial_cmp(&b.1.level()).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or_else(|| {
                pool.iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let c = (0..self.corpses.len())
            .min_by_key(|&i| self.corpses[i].left)
            .unwrap_or(0);
        // The corpse slot may still be fading someone else: that lane
        // goes back first. Then the stolen voice's lane, state and all,
        // becomes the corpse's, and the slot is left silent with no lane;
        // `wake` gives it a fresh one.
        self.bank.release(self.corpse_lane[c]);
        let corpse = &mut self.corpses[c];
        corpse.voice = self.voices[slot];
        corpse.total = ((CORPSE_FADE_MS * 0.001 * self.rate) as u32).max(1);
        corpse.left = corpse.total;
        self.corpse_lane[c] = self.voice_lane[slot];
        self.voice_lane[slot] = NO_LANE;
        self.voices[slot].vacate();
        self.round_robin = (slot + 1) % n;
        slot
    }

    // ── the block ──────────────────────────────────────────────────────

    /// Render `frames` of interleaved audio into `out` (stride
    /// `channels`; the first two channels are written, a lone channel
    /// gets the sum), applying `events` at their offsets. `events` sorted
    /// by offset; an offset past the block lands on its last frame.
    pub fn render(
        &mut self,
        out: &mut [f32],
        frames: usize,
        channels: usize,
        events: &[Event],
        transport: Transport,
    ) {
        self.transport = transport;
        let mut pos = 0usize;
        let mut next = 0usize;
        while pos < frames {
            // Everything due now.
            while next < events.len() && events[next].at().min(frames - 1) <= pos {
                self.apply(events[next]);
                next += 1;
            }
            let until = if next < events.len() {
                events[next].at().min(frames - 1).max(pos + 1)
            } else {
                frames
            };
            // **The chunk grid is the instrument's own, not the call's.**
            // `grid` counts its frames modulo CHUNK, and a chunk never
            // crosses a line of it. Whatever moves once a chunk (the dials
            // settling, the oscillators' wander) moves on a line and nowhere
            // else (`render_chunk`), and everything between two lines moves
            // by the frame, so a chunk cut short by an event or by the end
            // of a call is only a chunk taken in two breaths: the same
            // frames render the same bits however the calls fall
            // (`the_same_phrase_renders_the_same_however_its_calls_fall`).
            //
            // Two halves of that were missing for a long time. The grid was
            // measured from the start of each call, and a note landing in
            // the middle of a buffer put a 512-frame host and a 128-frame
            // one on different grids from there on. Then it was absolute,
            // but every cut still took a step of its own, so a line played
            // at one buffer size and exported in another's chunks was not
            // the same line.
            let len = (until - pos).min(CHUNK - self.grid);
            self.render_chunk(out, channels, pos, len);
            self.grid = (self.grid + len) % CHUNK;
            pos += len;
        }
    }

    fn apply(&mut self, e: Event) {
        match e {
            Event::NoteOn { key, vel, .. } => self.note_on(key, vel),
            Event::NoteOff { key, .. } => self.note_off(key),
            Event::Bend { amount, .. } => self.bend.set(amount),
            Event::Wheel { value, .. } => self.wheel = value.clamp(0.0, 1.0),
            Event::Pressure { value, .. } => self.pressure = value.clamp(0.0, 1.0),
            Event::Sustain { down, .. } => self.set_sustain(down),
            Event::Param { id, value, .. } => self.set_param(id, value),
            Event::AllNotesOff { .. } => self.all_notes_off(),
        }
    }

    /// The Bend Range dial, in semitones: how far the wheel's full travel
    /// bends.
    fn bend_range(&self) -> f32 {
        step_index(self.vals[P_BEND_RANGE], 13) as f32
    }

    /// The per-chunk view of the dials.
    fn voice_params(&self) -> VoiceParams {
        let s = &self.smooth;
        let glide_coef = if self.vals[P_GLIDE] <= 0.0 {
            1.0
        } else {
            let secs = GLIDE_SECS.0 * (GLIDE_SECS.1 / GLIDE_SECS.0).powf(s[P_GLIDE]);
            // Four time constants inside the dial's time: 98 % there.
            1.0 - (-4.0 / (secs * self.rate)).exp()
        };
        let delay = s[P_LFO_DELAY] * LFO_DELAY_SECS;
        let lfo_fade_inc = if delay < 0.001 { 1.0 } else { 1.0 / (delay * self.rate) };
        let spread = match self.voice_mode() {
            VoiceMode::Poly => s[P_SPREAD],
            _ => s[P_UNISON_SPREAD],
        };
        VoiceParams {
            wave: [
                Wave::from_norm(s[P_O1_WAVE]),
                Wave::from_norm(s[P_O2_WAVE]),
                Wave::from_norm(s[P_O3_WAVE]),
            ],
            range_oct: [
                RANGE_OCTAVES[step_index(s[P_O1_RANGE], 6)],
                RANGE_OCTAVES[step_index(s[P_O2_RANGE], 6)],
                RANGE_OCTAVES[step_index(s[P_O3_RANGE], 6)],
            ],
            tune_semis: [
                0.0,
                (s[P_O2_TUNE] - 0.5) * 2.0 * OSC_TUNE_SEMIS,
                (s[P_O3_TUNE] - 0.5) * 2.0 * OSC_TUNE_SEMIS,
            ],
            level: [s[P_MIX_O1], s[P_MIX_O2], s[P_MIX_O3]],
            o3_tracks: s[P_O3_TRACK] >= 0.5,
            sync: s[P_SYNC] >= 0.5,
            pwm: s[P_PWM],
            noise_level: s[P_MIX_NOISE],
            pink: s[P_NOISE_COLOUR] >= 0.5,
            drive: s[P_DRIVE],
            model: FilterModel::from_norm(s[P_FILTER_MODEL]),
            cutoff_oct: s[P_CUTOFF] * (CUTOFF_HZ.1 / CUTOFF_HZ.0).log2(),
            emphasis: s[P_EMPHASIS],
            sem_mode: s[P_SEM_MODE],
            contour: s[P_CONTOUR],
            keytrack: s[P_KEYTRACK],
            vel_filter: s[P_VEL_FILTER],
            vel_amp: s[P_VEL_AMP],
            f_adsr: [s[P_F_ATTACK], s[P_F_DECAY], s[P_F_SUSTAIN], s[P_F_RELEASE]],
            a_adsr: [s[P_A_ATTACK], s[P_A_DECAY], s[P_A_SUSTAIN], s[P_A_RELEASE]],
            drift: s[P_DRIFT],
            osc_drift: s[P_OSC_DRIFT],
            tune: (s[P_TUNE] - 0.5) * 2.0 * TUNE_CENTS / 100.0,
            // Square-law depth: the vibrato range sits in the lower half.
            wheel_amt: self.wheel * s[P_MOD_DEPTH] * s[P_MOD_DEPTH],
            pressure_amt: self.pressure * s[P_PRESSURE],
            mod_mix: s[P_MOD_MIX],
            osc_mod: s[P_OSC_MOD] >= 0.5,
            filter_mod: s[P_FILTER_MOD] >= 0.5,
            glide_coef,
            lfo_fade_inc,
            spread,
        }
    }

    /// The per-chunk view, for the bench's per-stage timing. Not part of
    /// the audio contract.
    pub fn voice_params_for_bench(&self) -> VoiceParams {
        self.voice_params()
    }

    fn render_chunk(&mut self, out: &mut [f32], channels: usize, at: usize, len: usize) {
        // **The grid's line**: the one place anything moves by the chunk.
        // The continuous dials step toward where they were set, and each
        // sounding voice's oscillators take a step of their slow walk
        // (`Voice::wander_step`). A chunk that begins off the line is the
        // rest of one already begun, and takes no step: a step for every
        // cut made the sound depend on how many cuts there were, which is a
        // fact about the calls and not about time.
        if self.grid == 0 {
            for p in PARAMS {
                if p.steps == 0 {
                    let i = p.id as usize;
                    self.smooth[i] += self.smooth_coef * (self.vals[i] - self.smooth[i]);
                }
            }
            for v in &mut self.voices {
                if v.active() {
                    v.wander_step(CHUNK, self.rate);
                }
            }
            for c in &mut self.corpses {
                if c.left > 0 {
                    c.voice.wander_step(CHUNK, self.rate);
                }
            }
        }
        // The arpeggiator, first: its notes land inside this chunk. The
        // switch is read here rather than where it is set, so automation
        // moves it exactly as a hand does.
        let mode = self.arp_mode();
        if mode != self.arp_was {
            self.hand_over_arp(mode);
        }
        let ap = ArpParams {
            mode,
            rate: rate_index(self.vals[P_ARP_RATE]),
            octaves: step_index(self.vals[P_ARP_OCT], 4) as u8 + 1,
            gate: self.vals[P_ARP_GATE],
            hold: self.vals[P_ARP_HOLD] >= 0.5,
        };
        let mut t = self.transport;
        if t.playing {
            t.beat += at as f64 * t.bpm / 60.0 / f64::from(self.rate);
        }
        self.arp_out.clear();
        self.arp.run(&ap, t, len, &mut self.arp_out);

        let vp = self.voice_params();
        for v in &mut self.voices {
            if v.active() {
                v.prepare(&vp, self.rate);
            }
        }
        for c in &mut self.corpses {
            if c.left > 0 {
                c.voice.prepare(&vp, self.rate);
            }
        }
        // The LFO for the chunk.
        let lfo_inc = LFO_HZ.0 * (LFO_HZ.1 / LFO_HZ.0).powf(self.smooth[P_LFO_RATE]) / self.rate;
        let lfo_wave = LfoWave::from_norm(self.vals[P_LFO_WAVE]);
        for v in self.lfo_buf.iter_mut().take(len) {
            *v = self.lfo.tick(lfo_wave, lfo_inc);
        }
        // Render between the arpeggiator's events, applying each where it
        // falls; the arp's own list is in order.
        self.scratch[..len * 2].fill(0.0);
        let mut pos = 0usize;
        let mut k = 0usize;
        while pos < len {
            while k < self.arp_out.len() {
                let (ev_at, ev) = match self.arp_out[k] {
                    ArpOut::On { at, key, vel } => (at, Some((key, vel))),
                    ArpOut::Off { at, key } => (at, Some((key, 0))),
                };
                if ev_at > pos {
                    break;
                }
                match ev {
                    Some((key, vel)) if vel > 0 => {
                        self.play(key, f32::from(vel) / 127.0);
                        let vp2 = self.voice_params();
                        for v in &mut self.voices {
                            if v.active() {
                                v.prepare(&vp2, self.rate);
                            }
                        }
                        for c in &mut self.corpses {
                            if c.left > 0 {
                                c.voice.prepare(&vp2, self.rate);
                            }
                        }
                    }
                    Some((key, _)) => self.release(key),
                    None => {}
                }
                k += 1;
            }
            let until = if k < self.arp_out.len() {
                match self.arp_out[k] {
                    ArpOut::On { at, .. } | ArpOut::Off { at, .. } => at.min(len).max(pos + 1),
                }
            } else {
                len
            };
            self.render_span(&vp, pos, until - pos);
            pos = until;
        }
        // The ensemble, then the output stage: volume, a gentle
        // asymmetric saturation, the DC it makes taken back out.
        let mode = EnsembleMode::from_norm(self.vals[P_ENSEMBLE]);
        self.ensemble
            .process(&mut self.scratch, len, mode, self.smooth[P_ENS_WIDTH]);
        let vol = self.smooth[P_VOLUME];
        let gain = VOLUME_MAX * vol * vol * vol * vol;
        for i in 0..len {
            let mut lr = [self.scratch[2 * i] * gain, self.scratch[2 * i + 1] * gain];
            for (ch, v) in lr.iter_mut().enumerate() {
                let x = *v;
                let y = crate::units::drive::clip_adaa(x, self.out_x1[ch], OUT_CLIP.0, OUT_CLIP.1);
                self.out_x1[ch] = x;
                self.out_dc[ch] += self.dc_coef * (y - self.out_dc[ch]);
                *v = y - self.out_dc[ch];
            }
            let frame = &mut out[(at + i) * channels..(at + i + 1) * channels];
            match channels {
                0 => {}
                1 => frame[0] = 0.5 * (lr[0] + lr[1]),
                _ => {
                    frame[0] = lr[0];
                    frame[1] = lr[1];
                    for f in &mut frame[2..] {
                        *f = 0.0;
                    }
                }
            }
        }
    }

    /// The voices and corpses over `len` frames from `from` in the chunk,
    /// phase by phase across the voices: see [`Voice::pre`] for why.
    fn render_span(&mut self, vp: &VoiceParams, from: usize, len: usize) {
        let ctx = TickCtx::new(vp, self.rate);
        let taps = &self.taps;
        let range = self.bend_range();
        // Who is sounding, gathered once per span, for a voice only wakes
        // where one begins. A voice that falls silent inside it leaves the
        // list on that frame (`still_sounding`): it used to tick on to the
        // span's end over nothing, which is not nothing to its oscillators.
        // They free-run, so where they stood at the next note depended on
        // where the span it died in happened to end.
        //
        // **And only what holds a LANE**, which is a guard and not a rule.
        //
        // `wake` gives every voice a lane before it sounds and a steal hands
        // that lane to the corpse, so a sounding voice or a fading corpse
        // without one is a bug upstream, not a state this is meant to serve.
        // The reason it is checked anyway is what such a bug COSTS here:
        // `NO_LANE` is `u8::MAX`, `split` answers group 31 of three, and the
        // index below panics — on the audio thread, which takes the whole app
        // and whatever was unsaved with it. That happened, from a release
        // that re-attacked a widened stack without waking it; that road is
        // fixed above, and this is what keeps the next one like it from being
        // a crash rather than one silent voice for one block.
        let mut live_ids = [0u8; MAX_VOICES];
        let mut n_live = 0usize;
        for (i, v) in self.voices.iter().enumerate() {
            if v.active() && self.voice_lane[i] != NO_LANE {
                live_ids[n_live] = i as u8;
                n_live += 1;
            }
        }
        let mut dead = [0u8; CORPSES];
        let mut n_dead = 0usize;
        for (i, c) in self.corpses.iter().enumerate() {
            if c.left > 0 && self.corpse_lane[i] != NO_LANE {
                dead[n_dead] = i as u8;
                n_dead += 1;
            }
        }
        let dead = &dead[..n_dead];
        if n_live == 0 && dead.is_empty() {
            // Nothing sounds: the wheel is wherever it was put.
            self.bend.land(range);
            self.sounded = false;
            return;
        }
        let model = vp.model;
        let mode = vp.sem_mode;
        for i in 0..len {
            let lfo = self.lfo_buf[from + i];
            // **The wheel, glided a frame at a time**, so a stream of small
            // messages is one glide rather than a staircase of pitches, and
            // taken at once after a silence (`PitchWheel::step`).
            let bend = self.bend.step(range, self.sounded);
            let live = &live_ids[..n_live];
            if self.laned {
                // Everything before the upsample per voice, then the
                // mixes into their lanes and up through the bank's pair.
                let mut used = [false; GROUPS];
                let mut mix = [[0.0_f32; LANE]; GROUPS];
                for &v in live {
                    let (g, l) = split(self.voice_lane[usize::from(v)]);
                    let voice = &mut self.voices[usize::from(v)];
                    mix[g][l] = voice.pre_mix(vp, &ctx, lfo, bend);
                    let (cut, k, damp) = voice.filter_settings();
                    self.bank.cut[g].set(l, cut);
                    self.bank.k[g][l] = k;
                    self.bank.damp[g][l] = damp;
                    used[g] = true;
                }
                for &c in dead {
                    let (g, l) = split(self.corpse_lane[usize::from(c)]);
                    let voice = &mut self.corpses[usize::from(c)].voice;
                    mix[g][l] = voice.pre_mix(vp, &ctx, lfo, bend);
                    let (cut, k, damp) = voice.filter_settings();
                    self.bank.cut[g].set(l, cut);
                    self.bank.k[g][l] = k;
                    self.bank.damp[g][l] = damp;
                    used[g] = true;
                }
                let mut up = [[[0.0_f32; LANE]; 4]; GROUPS];
                for g in 0..GROUPS {
                    if used[g] {
                        self.bank.pair[g].up(taps, &mix[g], &mut up[g]);
                    }
                }
                for &v in live {
                    let (g, l) = split(self.voice_lane[usize::from(v)]);
                    self.voices[usize::from(v)].set_up4([up[g][0][l], up[g][1][l], up[g][2][l], up[g][3][l]]);
                }
                for &c in dead {
                    let (g, l) = split(self.corpse_lane[usize::from(c)]);
                    self.corpses[usize::from(c)].voice.set_up4([up[g][0][l], up[g][1][l], up[g][2][l], up[g][3][l]]);
                }
                // Each substep: gather the inputs, tick the groups that
                // have anyone in them, scatter the answers.
                for j in 0..4 {
                    let mut x = [[0.0_f32; LANE]; GROUPS];
                    let mut y = [[0.0_f32; LANE]; GROUPS];
                    for &v in live {
                        let (g, l) = split(self.voice_lane[usize::from(v)]);
                        x[g][l] = self.voices[usize::from(v)].substep_in(&ctx, j);
                    }
                    for &c in dead {
                        let (g, l) = split(self.corpse_lane[usize::from(c)]);
                        x[g][l] = self.corpses[usize::from(c)].voice.substep_in(&ctx, j);
                    }
                    for g in 0..GROUPS {
                        if !used[g] {
                            continue;
                        }
                        match model {
                            FilterModel::Ladder => {
                                self.bank.ladder[g].tick(&x[g], &self.bank.cut[g], &self.bank.k[g], &mut y[g]);
                            }
                            FilterModel::Sem => {
                                self.bank.sem[g].tick(&x[g], &self.bank.cut[g], &self.bank.damp[g], mode, &mut y[g]);
                            }
                        }
                    }
                    for &v in live {
                        let (g, l) = split(self.voice_lane[usize::from(v)]);
                        self.voices[usize::from(v)].substep_out(j, y[g][l]);
                    }
                    for &c in dead {
                        let (g, l) = split(self.corpse_lane[usize::from(c)]);
                        self.corpses[usize::from(c)].voice.substep_out(j, y[g][l]);
                    }
                }
                // Down through the pair, then the amplifier and pan.
                let mut y4 = [[[0.0_f32; LANE]; 4]; GROUPS];
                for &v in live {
                    let (g, l) = split(self.voice_lane[usize::from(v)]);
                    let y = self.voices[usize::from(v)].y4();
                    for j in 0..4 {
                        y4[g][j][l] = y[j];
                    }
                }
                for &c in dead {
                    let (g, l) = split(self.corpse_lane[usize::from(c)]);
                    let y = self.corpses[usize::from(c)].voice.y4();
                    for j in 0..4 {
                        y4[g][j][l] = y[j];
                    }
                }
                let mut down = [[0.0_f32; LANE]; GROUPS];
                for g in 0..GROUPS {
                    if used[g] {
                        self.bank.pair[g].down(taps, &y4[g], &mut down[g]);
                    }
                }
                let (mut l, mut r) = (0.0_f32, 0.0_f32);
                for &v in live {
                    let (g, ln) = split(self.voice_lane[usize::from(v)]);
                    let (a, b) = self.voices[usize::from(v)].post_with(down[g][ln]);
                    l += a;
                    r += b;
                }
                for &c in dead {
                    let ci = usize::from(c);
                    let (g, ln) = split(self.corpse_lane[ci]);
                    let c = &mut self.corpses[ci];
                    if c.left > 0 {
                        let fade = c.left as f32 / c.total as f32;
                        let (a, b) = c.voice.post_with(down[g][ln]);
                        l += a * fade;
                        r += b * fade;
                        c.left -= 1;
                        if c.left == 0 {
                            // **The LANE stays until the span ends** — see the
                            // sweep at the bottom of this function.
                            c.voice.vacate();
                        }
                    }
                }
                self.scratch[(from + i) * 2] += l;
                self.scratch[(from + i) * 2 + 1] += r;
                n_live = still_sounding(&self.voices, &mut live_ids, n_live);
                self.sounded = n_live > 0 || dead.iter().any(|&c| self.corpses[usize::from(c)].left > 0);
                continue;
            }
            // The scalar road: each voice through its own pair and filter.
            for &v in live {
                self.voices[usize::from(v)].pre(vp, taps, &ctx, lfo, bend);
            }
            for &c in dead {
                self.corpses[usize::from(c)].voice.pre(vp, taps, &ctx, lfo, bend);
            }
            for j in 0..4 {
                for &v in live {
                    self.voices[usize::from(v)].substep(vp, &ctx, j);
                }
                for &c in dead {
                    self.corpses[usize::from(c)].voice.substep(vp, &ctx, j);
                }
            }
            let (mut l, mut r) = (0.0_f32, 0.0_f32);
            for &v in live {
                let (a, b) = self.voices[usize::from(v)].post(taps);
                l += a;
                r += b;
            }
            for &c in dead {
                let ci = usize::from(c);
                let c = &mut self.corpses[ci];
                if c.left > 0 {
                    let g = c.left as f32 / c.total as f32;
                    let (a, b) = c.voice.post(taps);
                    l += a * g;
                    r += b * g;
                    c.left -= 1;
                    if c.left == 0 {
                        // The laned road's rule, kept here too so the two
                        // roads do not disagree about when a lane is free.
                        c.voice.vacate();
                    }
                } else {
                    let _ = c.voice.post(taps);
                }
            }
            self.scratch[(from + i) * 2] += l;
            self.scratch[(from + i) * 2 + 1] += r;
            n_live = still_sounding(&self.voices, &mut live_ids, n_live);
            self.sounded = n_live > 0 || dead.iter().any(|&c| self.corpses[usize::from(c)].left > 0);
        }
        // Whoever stopped sounding inside the span gives its lane back,
        // before the next event can wake anyone. Asked of every voice, for
        // the list no longer holds the ones that stopped.
        for v in 0..self.voices.len() {
            if self.voice_lane[v] != NO_LANE && !self.voices[v].active() {
                self.bank.release(self.voice_lane[v]);
                self.voice_lane[v] = NO_LANE;
            }
        }
        // **And a CORPSE that ran out inside the span, on the same terms.**
        //
        // It used to give its lane back the sample its fade reached zero,
        // in the middle of the loop above, and `dead` is decided ONCE, at the
        // top of this function: every remaining sample of the span still
        // walked it (which reaches nothing, for a corpse is written over
        // whole by the next steal), `split(NO_LANE)` answers group 31 of three,
        // and the index panicked on the audio thread — "index out of bounds:
        // the len is 3 but the index is 31", the owner's crash, at his line.
        //
        // The reason it took this long to show is arithmetic. The fade is
        // eight milliseconds, which at 48 kHz is 384 samples — a whole number
        // of every block this app renders, so the fade always ended ON a
        // boundary and there were never any samples left to walk. At 44.1 kHz
        // it is 352, which is not; and any MIDI event splits a block into
        // spans of whatever length the event landed at, on any rate.
        //
        // So the lane goes back HERE, where the voices' already did, and the
        // rule is one rule again: nothing loses its lane before the span it
        // was sounding in is over.
        for ci in 0..CORPSES {
            if self.corpses[ci].left == 0 && self.corpse_lane[ci] != NO_LANE {
                self.bank.release(self.corpse_lane[ci]);
                self.corpse_lane[ci] = NO_LANE;
            }
        }
    }
}

/// The first `n` of `live` with the voices that have fallen silent taken
/// out, in their order, and how many are left.
#[inline]
fn still_sounding(voices: &[Voice], live: &mut [u8; MAX_VOICES], n: usize) -> usize {
    let mut kept = 0;
    for i in 0..n {
        if voices[usize::from(live[i])].active() {
            live[kept] = live[i];
            kept += 1;
        }
    }
    kept
}

/// Where voice `i` of a stack of `n` sits: detune in cents at the
/// Detune dial's top (scaled by the dial in `prepare`), and its place in
/// the field before the Spread dial. Symmetric about the centre, the
/// centre itself occupied only by an odd stack.
fn unison_place(i: usize, n: usize) -> (f32, f32) {
    if n <= 1 {
        return (0.0, 0.0);
    }
    let pos = 2.0 * i as f32 / (n - 1) as f32 - 1.0;
    (pos * DETUNE_CENTS * 0.5, pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use measure::{d1, d2, db, measure_hz, peak};

    const SR: f32 = 48_000.0;
    const BLOCK: usize = 128;

    #[derive(Clone, Copy)]
    enum Ev {
        On(u8, u8),
        Off(u8),
        Pedal(bool),
        Param(u32, f32),
        /// The pitch wheel, -1..1, as `Event::Bend` carries it.
        Bend(f32),
    }

    /// Render a script through a fresh instrument: `(frame, event)`,
    /// events applied at their frame, the block size the callback uses.
    fn script(setup: &[(u32, f32)], events: &[(usize, Ev)], frames: usize) -> Vec<f32> {
        let mut synth = Analog::new(SR);
        synth.set_all(setup);
        let mut out = vec![0.0_f32; frames * 2];
        let mut evs: Vec<(usize, Ev)> = events.to_vec();
        evs.sort_by_key(|e| e.0);
        let mut block = vec![0.0_f32; BLOCK * 2];
        let mut at = 0usize;
        let mut next = 0usize;
        while at < frames {
            let n = BLOCK.min(frames - at);
            let mut block_events = Vec::new();
            while next < evs.len() && evs[next].0 < at + n {
                let off = evs[next].0 - at;
                block_events.push(match evs[next].1 {
                    Ev::On(k, v) => Event::NoteOn { at: off, key: k, vel: f32::from(v) / 127.0 },
                    Ev::Off(k) => Event::NoteOff { at: off, key: k },
                    Ev::Pedal(d) => Event::Sustain { at: off, down: d },
                    Ev::Param(id, v) => Event::Param { at: off, id, value: v },
                    Ev::Bend(x) => Event::Bend { at: off, amount: x },
                });
                next += 1;
            }
            synth.render(&mut block, n, 2, &block_events, Transport::default());
            out[at * 2..(at + n) * 2].copy_from_slice(&block[..n * 2]);
            at += n;
        }
        out
    }

    fn left(x: &[f32]) -> Vec<f32> {
        x.chunks_exact(2).map(|f| f[0]).collect()
    }

    fn mono(x: &[f32]) -> Vec<f32> {
        x.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])).collect()
    }

    fn secs(s: f32) -> usize {
        (s * SR) as usize
    }

    fn ms(m: f32) -> usize {
        (m * 0.001 * SR) as usize
    }

    /// A clean voicing for measurements: drift off, one saw, filter open,
    /// no contour, instant attack, spread off.
    const CLEAN: &[(u32, f32)] = &[
        (P_DRIFT as u32, 0.0),
        (P_OSC_DRIFT as u32, 0.0),
        (P_CUTOFF as u32, 1.0),
        (P_CONTOUR as u32, 0.0),
        (P_KEYTRACK as u32, 0.0),
        (P_VEL_FILTER as u32, 0.0),
        (P_SPREAD as u32, 0.0),
        (P_A_RELEASE as u32, 0.3),
    ];

    /// **Defaults are the table**, and the table is well-formed: ids
    /// unique and ascending, symbols unique, every default inside the
    /// dial, every stepped default on a step.
    #[test]
    fn defaults_are_the_table() {
        let synth = Analog::new(SR);
        let d = defaults();
        for p in PARAMS {
            assert_eq!(synth.param(p.id), p.default, "{} does not open at its default", p.symbol);
            assert_eq!(d[p.id as usize], p.default);
            assert!((0.0..=1.0).contains(&p.default), "{} default off the dial", p.symbol);
            assert!((p.id as usize) < PARAM_SLOTS);
            if p.steps > 0 {
                let i = step_index(p.default, p.steps);
                let back = i as f32 / (p.steps - 1) as f32;
                assert!((back - p.default).abs() < 1e-6, "{} default is between steps", p.symbol);
            }
        }
        for w in PARAMS.windows(2) {
            assert!(w[0].id < w[1].id, "ids out of order at {}", w[1].symbol);
            assert_ne!(w[0].symbol, w[1].symbol);
        }
        let mut syms: Vec<&str> = PARAMS.iter().map(|p| p.symbol).collect();
        syms.sort_unstable();
        syms.dedup();
        assert_eq!(syms.len(), PARAMS.len(), "a symbol repeats");
        assert_eq!(PARAMS.len(), 61, "the brief's table has sixty-one rows");
    }

    /// The shipped voicing plays: a fresh instrument, one key, makes a
    /// sound with the eight-voice poly it promises.
    #[test]
    fn a_fresh_instrument_speaks() {
        let x = script(&[], &[(0, Ev::On(60, 100)), (secs(0.5), Ev::Off(60))], secs(1.0));
        let pk = peak(&x);
        assert!(pk > 0.01 && pk < 1.0, "peak {pk}");
        assert!(x.iter().all(|v| v.is_finite()));
        let synth = Analog::new(SR);
        assert_eq!(synth.voice_count(), 8);
        assert_eq!(synth.voice_mode(), VoiceMode::Poly);
        assert_eq!(synth.latency(), 68);
    }

    /// **The laned frame is the scalar frame, bit for bit**: a score with
    /// steals, a pedal, both filters, drift and the ensemble, rendered
    /// through the bank's lanes and through each voice's own filter, is
    /// one set of samples. The two roads are different code — a lane
    /// tick over arrays against a voice's own tick — so this is the
    /// guard the lanes answer to, and the scalar road is kept as its
    /// reference.
    #[test]
    fn the_laned_frame_renders_the_scalar_frame_bit_for_bit() {
        for model in [0.0_f32, 1.0] {
            let setup = [
                (P_DRIFT as u32, 0.8),
                (P_OSC_DRIFT as u32, 0.5),
                (P_ENSEMBLE as u32, 0.33),
                (P_FILTER_MODEL as u32, model),
                (P_EMPHASIS as u32, 0.7),
                (P_SEM_MODE as u32, 0.4),
                (P_DRIVE as u32, 0.4),
                (P_MIX_O2 as u32, 0.5),
            ];
            let mut ev = vec![(0, Ev::Pedal(true))];
            for (i, k) in [48u8, 52, 55, 59, 60, 64, 67, 71, 72, 76].iter().enumerate() {
                ev.push((ms(10.0 + 30.0 * i as f32), Ev::On(*k, 90 + i as u8)));
            }
            ev.push((secs(0.5), Ev::Off(60)));
            ev.push((secs(0.55), Ev::On(60, 110)));
            let render = |laned: bool| {
                let mut synth = Analog::new(SR);
                synth.set_laned(laned);
                synth.set_all(&setup);
                let frames = secs(0.8);
                let mut out = vec![0.0_f32; frames * 2];
                let mut evs = ev.clone();
                evs.sort_by_key(|e| e.0);
                let mut next = 0usize;
                let mut at = 0usize;
                let mut block = vec![0.0_f32; BLOCK * 2];
                while at < frames {
                    let n = BLOCK.min(frames - at);
                    let mut bev = Vec::new();
                    while next < evs.len() && evs[next].0 < at + n {
                        let off = evs[next].0 - at;
                        bev.push(match evs[next].1 {
                            Ev::On(k, v) => Event::NoteOn { at: off, key: k, vel: f32::from(v) / 127.0 },
                            Ev::Off(k) => Event::NoteOff { at: off, key: k },
                            Ev::Pedal(d) => Event::Sustain { at: off, down: d },
                            Ev::Param(id, v) => Event::Param { at: off, id, value: v },
                            Ev::Bend(x) => Event::Bend { at: off, amount: x },
                        });
                        next += 1;
                    }
                    synth.render(&mut block, n, 2, &bev, Transport::default());
                    out[at * 2..(at + n) * 2].copy_from_slice(&block[..n * 2]);
                    at += n;
                }
                out
            };
            let a = render(true);
            let b = render(false);
            assert!(peak(&a) > 0.01, "silence");
            let first = a.iter().zip(&b).position(|(x, y)| x.to_bits() != y.to_bits());
            assert!(first.is_none(), "model {model}: laned and scalar differ first at frame {}", first.unwrap() / 2);
        }
    }
    /// **A laneless voice costs one silent block, not the app.**
    ///
    /// The guard beside `live`/`dead`, on its own terms. Nothing upstream is
    /// supposed to produce this state — `wake` gives every voice a lane before
    /// it sounds — so what is being pinned is the CONSEQUENCE of a bug rather
    /// than a behaviour: a voice that reaches the render without a lane must
    /// not index group 31 of three and panic the audio thread.
    ///
    /// The state is forced by hand because the one road that reached it
    /// honestly is fixed in the test above, and a guard whose only proof is
    /// the bug it was written for stops proving anything the moment that bug
    /// is gone.
    ///
    /// Revert check performed: drop `!= NO_LANE` from either list and this
    /// panics with the owner's message.
    #[test]
    fn a_voice_that_lost_its_lane_does_not_take_the_audio_thread_with_it() {
        let mut synth = Analog::new(SR);
        synth.set_laned(true);
        let mut out = vec![0.0_f32; BLOCK * 2];
        synth.note_on(60, 0.8);
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        assert!(synth.voices[0].active(), "the note never sounded");

        // The state a missing `wake` leaves behind: sounding, and holding no
        // lane. Also given to a corpse, which is the line the owner's crash
        // report names.
        synth.voice_lane[0] = NO_LANE;
        synth.corpses[0].left = 8;
        synth.corpse_lane[0] = NO_LANE;
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());

        // And the rest of the desk is unharmed: a second note still sounds.
        synth.note_on(67, 0.8);
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        assert!(
            out.iter().any(|s| s.abs() > 1.0e-6),
            "the guard silenced the whole synth rather than the one bad voice"
        );
    }

    /// **A corpse whose fade runs out MID-SPAN does not take the audio
    /// thread with it.**
    ///
    /// The owner's crash, from the CoreAudio render thread: `index out of
    /// bounds: the len is 3 but the index is 31`, at the laned pre-mix.
    /// `NO_LANE` is `u8::MAX` and `split(255)` is `(31, 7)`, so 31 is not a
    /// wild number — it is the arithmetic of a lane that is not there, and 3
    /// is `GROUPS`.
    ///
    /// `render_span` decides which corpses are fading ONCE, at the top. One
    /// used to hand its lane back the instant its fade reached zero, in the
    /// middle of the sample loop: every
    /// remaining sample of the span still walked it, and the pre-mix indexed
    /// group 31 of three.
    ///
    /// **Why it took this long to show is arithmetic.** The fade is eight
    /// milliseconds, which at 48 kHz is 384 samples — a whole number of every
    /// block this app renders — so it always ended ON a boundary and there
    /// were never any samples left over. At 44.1 kHz it is 352, which is not;
    /// and a MIDI event splits a block into spans of whatever length the
    /// event landed at, at any rate. So the fixture forces the remainder
    /// rather than hoping for it: five samples of fade and a whole block to
    /// run.
    ///
    /// Revert check performed: put the release back inside the loop and this
    /// panics with the owner's message, at his line.
    #[test]
    fn a_corpse_that_fades_out_mid_span_does_not_take_the_audio_thread_with_it() {
        let mut synth = Analog::new(SR);
        synth.set_laned(true);
        let mut out = vec![0.0_f32; BLOCK * 2];
        synth.note_on(60, 0.8);
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        // Nine keys into eight voices: the ninth steals, and the stolen
        // voice becomes a corpse holding its lane.
        for k in [48u8, 50, 52, 53, 55, 57, 59, 60] {
            synth.note_on(k, 0.8);
        }
        synth.note_on(72, 0.8);
        let c = (0..CORPSES)
            .find(|&i| synth.corpses[i].left > 0)
            .expect("the steal made no corpse, so this proves nothing");
        assert_ne!(synth.corpse_lane[c], NO_LANE, "the corpse did not inherit a lane");
        // Five samples of fade against a whole block: the fade ends at sample
        // five and a hundred and twenty three follow it.
        synth.corpses[c].left = 5;
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        // And the lane really did come back — deferring it must not leak one,
        // or the bank fills up and `acquire` starts stealing lane zero.
        assert_eq!(
            synth.corpse_lane[c], NO_LANE,
            "the corpse kept its lane past the span it died in"
        );
        assert_eq!(synth.corpses[c].left, 0, "the corpse did not finish fading");
        // The desk still works: another note sounds.
        synth.note_on(79, 0.8);
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        assert!(
            out.iter().any(|s| s.abs() > 1.0e-6),
            "the fix silenced the synth rather than the one dead corpse"
        );
    }

    /// **A voice re-triggered by a note-OFF takes a lane like any other.**
    ///
    /// The owner's crash, from the audio thread:
    /// `index out of bounds: the len is 3 but the index is 31`, at the laned
    /// render. `NO_LANE` is `u8::MAX`, and `split(255)` is `(31, 7)` — so 31
    /// is not a wild number, it is the arithmetic of a lane that was never
    /// taken, and 3 is `GROUPS`.
    ///
    /// Every road that makes a voice sound went through `wake`, which takes a
    /// lane, except one: `release`'s legato retrigger. Letting a key go in
    /// unison mode falls back onto a key still held and re-attacks
    /// `voices[..stack()]` — and if the stack has GROWN since those voices
    /// last sounded, the ones past the old width have no lane, are made
    /// active anyway, and the next block indexes a group that is not there.
    /// A synth dial turned mid-phrase, which is the ordinary way anybody uses
    /// one.
    ///
    /// It also poisons a corpse: a laneless voice stolen later hands its
    /// `NO_LANE` to `corpse_lane`, which is the exact line the owner's report
    /// names.
    ///
    /// Revert check performed: remove the `wake` this adds and the test
    /// panics with the owner's message, at his line.
    #[test]
    fn a_voice_woken_by_a_release_takes_a_lane() {
        let mut synth = Analog::new(SR);
        synth.set_laned(true);
        // Unison, one voice wide to begin with.
        synth.set_all(&[
            (P_VOICE_MODE as u32, 1.0 / 3.0),
            (P_VOICES as u32, 0.0),
            // Multi-trigger: the release's legato re-attacks rather than
            // only bending the pitch, which is the road with no `wake`.
            (P_TRIGGER as u32, 1.0),
        ]);
        let mut out = vec![0.0_f32; BLOCK * 2];
        synth.note_on(60, 0.8);
        synth.note_on(64, 0.8);
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());

        // The stack widens under the hand — a dial turned while two keys are
        // down. Voices 1.. have never sounded and hold no lane.
        synth.set_all(&[(P_VOICES as u32, 4.0 / 15.0)]);
        assert!(synth.stack() > 1, "the stack did not widen, so this proves nothing");

        // Letting one key go falls back onto the other and re-attacks the
        // whole stack. This is the road that skipped `wake`.
        synth.note_off(64);

        for (i, v) in synth.voices.iter().enumerate().take(synth.stack()) {
            if v.active() {
                assert_ne!(
                    synth.voice_lane[i], NO_LANE,
                    "voice {i} was made to sound by a release and has no lane, so the \
                     next laned block indexes group 31 of 3 — the owner's crash"
                );
            }
        }
        // And the block itself runs, which is the thing that was panicking on
        // the audio thread and taking the app with it.
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
    }


    /// **Lanes follow the sound.** Three notes take lanes 0, 1, 2 and no
    /// lane of the second group, so three notes cost one group's tick;
    /// when their releases end every lane is free again; and a steal
    /// hands the stolen voice's lane to its corpse, state and all, while
    /// the woken voice takes the lowest free one.
    #[test]
    fn lanes_fill_from_the_bottom_and_go_back_when_the_sound_ends() {
        let mut synth = Analog::new(SR);
        synth.set_all(&[(P_A_RELEASE as u32, 0.0), (P_F_RELEASE as u32, 0.0)]);
        let mut out = vec![0.0_f32; BLOCK * 2];
        for k in [60u8, 64, 67] {
            synth.note_on(k, 0.8);
        }
        synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        let owned: Vec<usize> = (0..LANES).filter(|&l| synth.bank.owned[l]).collect();
        assert_eq!(owned, vec![0, 1, 2], "three notes hold lanes {owned:?}");
        for k in [60u8, 64, 67] {
            synth.note_off(k);
        }
        for _ in 0..40 {
            synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        }
        assert!(synth.bank.owned.iter().all(|o| !*o), "lanes still held after the sound ended");
        assert!(synth.voice_lane.iter().all(|&l| l == NO_LANE));
        // The steal: nine keys into eight voices.
        for k in [48u8, 50, 52, 53, 55, 57, 59, 60] {
            synth.note_on(k, 0.8);
        }
        let victim = synth.voices.iter().position(|v| v.key == 48 && v.gate).unwrap();
        let victims_lane = synth.voice_lane[victim];
        synth.note_on(72, 0.8);
        let corpse = synth.corpses.iter().position(|c| c.left > 0).unwrap();
        assert_eq!(synth.corpse_lane[corpse], victims_lane, "the corpse did not inherit the lane");
        assert_ne!(synth.voice_lane[victim], victims_lane, "the woken voice kept the corpse's lane");
        assert_eq!(synth.voice_lane[victim], 8, "the woken voice did not take the lowest free lane");
    }

    /// **Drift determinism**: the same score twice is the same audio, bit
    /// for bit, drift and wander and ensemble all on.
    #[test]
    fn the_same_score_renders_bit_for_bit_twice() {
        let setup = [
            (P_DRIFT as u32, 1.0),
            (P_OSC_DRIFT as u32, 1.0),
            (P_ENSEMBLE as u32, 0.67),
            (P_MIX_NOISE as u32, 0.3),
            (P_MIX_O2 as u32, 0.5),
        ];
        let ev = [
            (0, Ev::On(60, 100)),
            (ms(9.0), Ev::On(64, 90)),
            (ms(18.0), Ev::On(67, 110)),
            (secs(0.6), Ev::Off(60)),
            (secs(0.6), Ev::Off(64)),
            (secs(0.6), Ev::Off(67)),
        ];
        let a = script(&setup, &ev, secs(1.0));
        let b = script(&setup, &ev, secs(1.0));
        assert!(a == b, "two renders of one score differ");
        assert!(peak(&a) > 0.01);
    }

    /// **Tuning through the whole instrument**: a saw at C4, drift off,
    /// filter open, reads within a cent of equal temperament — and the
    /// master tune moves it by what it says.
    #[test]
    fn the_instrument_is_in_tune_to_a_cent() {
        for (tune, want_cents) in [(0.5_f32, 0.0_f32), (0.75, 50.0), (0.0, -100.0)] {
            let mut setup = CLEAN.to_vec();
            setup.push((P_TUNE as u32, tune));
            let x = mono(&script(&setup, &[(0, Ev::On(60, 100))], secs(1.0)));
            let hz = 261.6256 * (want_cents / 1200.0).exp2();
            let got = measure_hz(&x[secs(0.2)..], hz, SR);
            let cents = 1200.0 * (got / hz).log2();
            assert!(cents.abs() <= 1.0, "tune {tune}: {got:.3} Hz ({cents:+.2} cents from {hz:.3})");
        }
    }

    /// **The level gate**: an eight-voice forte chord at the shipped
    /// voicing peaks under −6 dBFS and clips nowhere — and is not quiet
    /// enough to be a mistake.
    #[test]
    fn an_eight_voice_forte_chord_stays_under_minus_six_dbfs() {
        let keys = [48u8, 55, 60, 64, 67, 71, 74, 79];
        let mut ev = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            ev.push((ms(9.0 * i as f32), Ev::On(*k, 127)));
        }
        let x = script(&[], &ev, secs(1.5));
        let pk = peak(&x);
        assert!(db(pk) <= -6.0, "peak {:+.1} dBFS", db(pk));
        assert!(db(pk) >= -18.0, "peak {:+.1} dBFS: too quiet to be right", db(pk));
        assert!(x.iter().all(|v| v.abs() < 1.0));
    }

    /// One fresh strike's edges: the ceilings restrikes are held to.
    struct Fresh {
        d1: f32,
        d2: f32,
    }

    fn fresh(setup: &[(u32, f32)], key: u8, vel: u8, frames: usize) -> Fresh {
        let x = mono(&script(setup, &[(ms(10.0), Ev::On(key, vel))], frames));
        Fresh { d1: d1(&x, 0, x.len()), d2: d2(&x, 0, x.len()) }
    }

    /// What an event ADDED: the score with and without it, differenced,
    /// and the edges of the difference in the 22 ms around the event.
    fn added(setup: &[(u32, f32)], base: &[(usize, Ev)], event: (usize, Ev), frames: usize) -> (f32, f32) {
        let bed = mono(&script(setup, base, frames));
        let mut with = base.to_vec();
        with.push(event);
        let got = mono(&script(setup, &with, frames));
        let diff: Vec<f32> = got.iter().zip(&bed).map(|(a, b)| a - b).collect();
        let (a, b) = (event.0.saturating_sub(ms(2.0)), event.0 + ms(20.0));
        (d1(&diff, a, b), d2(&diff, a, b))
    }

    /// **A hammer is not a step, and the difference is the SHAPE**: what
    /// the event added, as a multiple of a fresh strike's first and
    /// second differences, must keep the ratio between the two near one.
    /// A cut-and-reseeded state is broadband and lands in the second
    /// difference many times harder. 2.5 is the keys' bench tolerance.
    fn assert_same_shape(what: &str, added: (f32, f32), fresh: &Fresh) {
        let r1 = added.0 / fresh.d1.max(1e-12);
        let r2 = added.1 / fresh.d2.max(1e-12);
        assert!(
            r1 > 0.01,
            "{what}: the event added nothing readable ({r1:.4}x a fresh edge)"
        );
        assert!(
            r2 <= r1 * 2.5,
            "{what}: added {r1:.2}x a fresh strike's first difference but {r2:.2}x its second — a step, not a hammer"
        );
    }

    /// The quietest 4 ms in the 12 ms after the event against the 4 ms
    /// before, dB: a voice cut to silence and re-attacked leaves a hole.
    fn dip_db(x: &[f32], onset: usize) -> f32 {
        let rms = |a: usize, b: usize| measure::rms(&x[a.min(x.len())..b.min(x.len())]);
        let before = rms(onset.saturating_sub(ms(4.0)), onset);
        let mut worst = f32::MAX;
        let mut a = onset;
        while a + ms(4.0) <= onset + ms(12.0) {
            worst = worst.min(rms(a, a + ms(4.0)));
            a += ms(1.0);
        }
        db(worst / before.max(1e-9))
    }

    /// A 25 ms attack for the edge tests. **At the shipped instant attack
    /// a fresh strike is itself a one-sample step**, so a voice cut and
    /// re-attacked has the same shape as a strike and the ratio cannot
    /// fire — the keys' tine has the same blind spot, documented there.
    /// With a slow attack a fresh strike is smooth, a cut is a step, and
    /// the hole a zeroed contour leaves is long enough for the dip to
    /// see. The revert check found this: with `Env::gate_on` zeroing
    /// the level and with the corpse copy removed, both tests stayed
    /// green until the attack was slowed.
    const EDGE_ATTACK: f32 = 0.35;

    /// **Restrike is superposition**: a key struck again while its own
    /// note rings under the pedal adds a hammer, not a step — in poly,
    /// and in mono with retrigger on.
    #[test]
    fn a_restrike_under_the_pedal_adds_what_a_fresh_strike_adds() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_A_RELEASE as u32, 0.6));
        setup.push((P_A_ATTACK as u32, EDGE_ATTACK));
        for (mode, label) in [(1.0_f32, "poly"), (0.0, "mono retrigger")] {
            let mut s = setup.clone();
            s.push((P_VOICE_MODE as u32, mode));
            s.push((P_TRIGGER as u32, 1.0));
            let frames = secs(0.6);
            let f = fresh(&s, 60, 100, secs(0.1));
            let base = [
                (0, Ev::Pedal(true)),
                (ms(10.0), Ev::On(60, 100)),
                (ms(120.0), Ev::Off(60)),
            ];
            let event = (ms(300.0), Ev::On(60, 100));
            assert_same_shape(label, added(&s, &base, event, frames), &f);
            let mut with = base.to_vec();
            with.push(event);
            let x = mono(&script(&s, &with, frames));
            let dip = dip_db(&x, event.0);
            assert!(dip >= -6.0, "{label}: the note dipped {dip:.1} dB at the restrike");
        }
    }

    /// **A steal is a corpse, not a cut.** The ninth note into a full
    /// eight-voice pool takes the oldest voice, and the note it took must
    /// leave over the fade, not at once.
    ///
    /// **Why this is not the shape test.** What the steal adds is the new
    /// note MINUS the old note's continuation, and the old note is a saw:
    /// a band-limited step at every period. So a fresh strike, the shape
    /// test's reference, is already a step, and a cut — also a step — has
    /// the same shape; with the corpse copy removed the ratio read 0.9
    /// and stayed green. The keys' waveguide is smooth, which is why the
    /// ratio works there. What a cut and a fade DO differ in is how fast
    /// the old note shows up in the difference: at once for a cut, and
    /// growing over eight milliseconds for the fade. So the difference's
    /// first millisecond is held under its eighth to twelfth: a fade
    /// leaves it about twenty decibels down, a cut leaves it level.
    #[test]
    fn a_steal_out_of_a_full_pool_adds_no_step() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_A_ATTACK as u32, EDGE_ATTACK));
        let frames = secs(0.5);
        let mut base = vec![(0, Ev::Pedal(true))];
        for (i, k) in [48u8, 50, 52, 53, 55, 57, 59, 60].iter().enumerate() {
            base.push((ms(10.0 + 9.0 * i as f32), Ev::On(*k, 100)));
        }
        let event = (ms(200.0), Ev::On(72, 100));
        let bed = mono(&script(&setup, &base, frames));
        let mut with = base.to_vec();
        with.push(event);
        let got = mono(&script(&setup, &with, frames));
        let diff: Vec<f32> = got.iter().zip(&bed).map(|(a, b)| a - b).collect();
        let at = event.0;
        let early = measure::rms(&diff[at..at + ms(1.0)]);
        let late = measure::rms(&diff[at + ms(8.0)..at + ms(12.0)]);
        let ratio = db(early / late.max(1e-9));
        assert!(late > 1e-4, "the steal changed nothing readable");
        assert!(
            ratio < -8.0,
            "the stolen note left at once: first ms {ratio:+.1} dB against 8-12 ms (a fade is ~-20)"
        );
        // And it did steal: nine keys, eight voices, the first is gone.
        let mut synth = Analog::new(SR);
        synth.set_all(&setup);
        for k in [48u8, 50, 52, 53, 55, 57, 59, 60] {
            synth.note_on(k, 0.8);
        }
        synth.note_on(72, 0.8);
        assert!(!synth.voices[..8].iter().any(|v| v.key == 48 && v.gate));
        assert!(synth.corpses.iter().any(|c| c.left > 0));
    }

    /// Mono priority is a real switch: with C, E and G down, low plays C,
    /// high plays G, last plays G; releasing G under last returns to E.
    #[test]
    fn mono_priority_and_legato_behave() {
        for (prio, want, after) in [(0.0_f32, 60u8, 60u8), (0.5, 67, 64), (1.0, 67, 64)] {
            let mut synth = Analog::new(SR);
            synth.set_param(P_VOICE_MODE as u32, 0.0);
            synth.set_param(P_PRIORITY as u32, prio);
            synth.note_on(60, 0.8);
            synth.note_on(64, 0.8);
            synth.note_on(67, 0.8);
            assert_eq!(synth.voices[0].key, want, "priority {prio}");
            assert!(synth.voices[0].gate);
            assert!(!synth.voices[1].active(), "mono woke a second voice");
            synth.note_off(67);
            assert_eq!(synth.voices[0].key, after, "priority {prio} after release");
            assert!(synth.voices[0].gate);
            synth.note_off(60);
            synth.note_off(64);
            assert!(!synth.voices[0].gate);
        }
    }

    /// Glide arrives: a mono line from C4 to C5 with the glide dial up
    /// reads C5 after the glide time and something between the two
    /// halfway through it.
    #[test]
    fn glide_slides_and_arrives() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_VOICE_MODE as u32, 0.0));
        setup.push((P_GLIDE as u32, 0.5)); // 100 ms
        let x = mono(&script(
            &setup,
            &[(0, Ev::On(60, 100)), (secs(0.5), Ev::On(72, 100)), (secs(0.5), Ev::Off(60))],
            secs(1.5),
        ));
        let late = measure_hz(&x[secs(1.0)..], 523.25, SR);
        assert!((1200.0 * (late / 523.25).log2()).abs() < 2.0, "arrived at {late:.2} Hz");
        // Halfway through the glide the pitch is between the two.
        let win = &x[secs(0.5) + ms(40.0)..secs(0.5) + ms(70.0)];
        let mid_guess = 370.0;
        let mid = measure_hz(win, mid_guess, SR);
        assert!(mid > 280.0 && mid < 500.0, "mid-glide pitch {mid:.1} Hz");
    }

    /// Unison stacks: eight voices on one key, detuned, are louder than
    /// one and beat against each other; the mono side's stack count is
    /// the Voices dial.
    #[test]
    fn unison_stacks_and_detunes() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_VOICE_MODE as u32, 0.5));
        setup.push((P_DETUNE as u32, 0.5));
        let stack = mono(&script(&setup, &[(0, Ev::On(60, 100))], secs(1.0)));
        setup.push((P_VOICES as u32, 0.0));
        let one = mono(&script(&setup, &[(0, Ev::On(60, 100))], secs(1.0)));
        assert!(peak(&stack) > peak(&one) * 1.5, "{} vs {}", peak(&stack), peak(&one));
        // Beating: the stack's envelope moves over half a second, the
        // single voice's does not.
        let swing = |x: &[f32]| {
            let e = measure::envelope(&x[secs(0.3)..], 2400);
            let (lo, hi) = e.iter().fold((f32::MAX, 0.0_f32), |(l, h), &v| (l.min(v), h.max(v)));
            db(hi / lo)
        };
        assert!(swing(&stack) > 1.0, "no beating: {:.2} dB", swing(&stack));
        assert!(swing(&one) < 0.5, "a lone voice beats: {:.2} dB", swing(&one));
    }

    /// A filter sweep drawn as automation is heard: the cutoff parameter
    /// ramped over a held note moves the brightness monotonically.
    #[test]
    fn automation_of_the_cutoff_is_heard() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_CUTOFF as u32, 0.3));
        let mut ev = vec![(0, Ev::On(48, 100))];
        for i in 0..=10 {
            ev.push((secs(0.3 + 0.1 * i as f32), Ev::Param(P_CUTOFF as u32, 0.3 + 0.06 * i as f32)));
        }
        let x = mono(&script(&setup, &ev, secs(1.6)));
        let hf = |a: f32| {
            let w = &x[secs(a)..secs(a + 0.08)];
            let mut total = 0.0_f64;
            let mut high = 0.0_f64;
            for p in w.windows(2) {
                let d = f64::from(p[1] - p[0]);
                high += d * d;
                total += f64::from(p[1]) * f64::from(p[1]);
            }
            (high / total.max(1e-18)) as f32
        };
        let (a, b, c) = (hf(0.25), hf(0.8), hf(1.4));
        assert!(a < b && b < c, "brightness did not climb: {a:.4} {b:.4} {c:.4}");
    }

    /// The Volume dial at zero is silence, and clear() silences a held
    /// chord at once.
    #[test]
    fn volume_at_zero_and_clear_are_silent() {
        let x = script(&[(P_VOLUME as u32, 0.0)], &[(0, Ev::On(60, 127))], secs(0.2));
        assert!(x.iter().all(|v| v.abs() < 1e-6));
        let mut synth = Analog::new(SR);
        synth.note_on(60, 1.0);
        synth.note_on(64, 1.0);
        let mut out = vec![0.0_f32; 256];
        synth.render(&mut out, 128, 2, &[], Transport::default());
        synth.clear();
        let mut out = vec![0.0_f32; 256 * 40];
        synth.render(&mut out, 128 * 40, 2, &[], Transport::default());
        assert!(peak(&out[2000..]) < 1e-5, "sound after clear: {}", peak(&out[2000..]));
    }

    /// Sixteen voices, ensemble on, a second of 48 kHz audio against the
    /// wall clock: how many times faster than real time.
    fn realtime_factor() -> f32 {
        let mut synth = Analog::new(SR);
        synth.set_all(&[(P_VOICES as u32, 1.0), (P_ENSEMBLE as u32, 0.67), (P_MIX_O2 as u32, 0.6)]);
        for k in [36u8, 40, 43, 47, 48, 52, 55, 59, 60, 64, 67, 71, 72, 76, 79, 83] {
            synth.note_on(k, 0.9);
        }
        let mut out = vec![0.0_f32; BLOCK * 2];
        // Warm up: the first blocks pay for page faults.
        for _ in 0..20 {
            synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        }
        assert_eq!(synth.voices.iter().filter(|v| v.active()).count(), 16);
        let blocks = (SR as usize) / BLOCK;
        let t0 = std::time::Instant::now();
        for _ in 0..blocks {
            synth.render(&mut out, BLOCK, 2, &[], Transport::default());
        }
        let secs = (blocks * BLOCK) as f32 / SR;
        let factor = secs / t0.elapsed().as_secs_f32().max(1e-9);
        println!("CPU: 16 voices + ensemble at 48 kHz: {factor:.1}x realtime (the brief's gate is {CPU_GATE}x)");
        factor
    }

    /// The brief's CPU gate: sixteen voices with the ensemble at forty
    /// times real time.
    const CPU_GATE: f32 = 40.0;
    /// The floor this wave holds: an optimised build under this has
    /// broken something. Measured 23.7x with the filters and the pair in
    /// lanes (three runs, to a decimal, quiet machine, M5 Pro); the
    /// floor sits at half that because a busy machine parks the test
    /// thread on an efficiency core and halves the figure. Half still
    /// catches every shape this instrument has been through: 4.4x at the
    /// start, 6.3x voice-major, 13.8x on the scalar road.
    const CPU_FLOOR: f32 = 11.0;

    /// **The CPU number, printed either way**, and held to a floor that
    /// catches a regression in an optimised build. The brief's gate is
    /// the next test, which is ignored because it is NOT MET: with the
    /// filters and the 4× pair in lanes the synth costs about 55 ns per
    /// voice-sample against a 32 ns budget, and what remains is the
    /// oscillators (a branch per discontinuity, which will not lane), the
    /// contours and the per-voice glue. See `docs/ANALOG-BRIEF.md` §9
    /// and the bench's `perf`, which prints both roads and the phases.
    #[test]
    fn sixteen_voices_with_ensemble_render_above_the_regression_floor() {
        let factor = realtime_factor();
        if !cfg!(debug_assertions) {
            assert!(factor >= CPU_FLOOR, "16 voices render at only {factor:.1}x realtime");
        }
    }

    /// The brief's own gate, kept as written so nobody forgets it exists.
    /// Run it with `--ignored`.
    #[test]
    #[ignore = "the brief's 40x CPU gate is NOT MET (23.7x at HEAD on an M5 Pro, filters and pair in lanes); see the test above"]
    fn sixteen_voices_with_ensemble_meet_the_briefs_forty_times_gate() {
        let factor = realtime_factor();
        assert!(factor >= CPU_GATE, "16 voices render at {factor:.1}x realtime against the brief's {CPU_GATE}x");
    }

    /// Onsets inside a window: the envelope in 10 ms hops, rises from
    /// under a quarter of THAT window's peak to over half of it. Each
    /// window is measured against itself, because a three-note chord and a
    /// one-note arp step are nowhere near the same height.
    fn onsets_in(x: &[f32]) -> usize {
        let e = measure::envelope(x, ms(10.0));
        let pk = e.iter().cloned().fold(0.0_f32, f32::max);
        if pk <= 1.0e-4 {
            return 0;
        }
        let mut n = 0;
        let mut low = true;
        for &v in &e {
            if low && v > 0.5 * pk {
                n += 1;
                low = false;
            } else if !low && v < 0.25 * pk {
                low = true;
            }
        }
        n
    }

    /// **The ARP switch acts on a chord already under your hands.**
    ///
    /// `note_on` routes on the mode as it stands, so turning the arp on
    /// while holding a chord used to do nothing whatever: the chord went on
    /// droning and not one step played, because only a fresh press could
    /// fill the pattern. The owner read that as the arp not being wired to
    /// anything.
    #[test]
    fn turning_the_arp_on_takes_over_a_chord_already_held() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_ARP_MODE as u32, 0.0)); // off, to start
        setup.push((P_ARP_RATE as u32, 4.0 / 6.0)); // 1/16 at 120: 8 a second
        setup.push((P_A_DECAY as u32, 0.2));
        setup.push((P_A_SUSTAIN as u32, 0.0));
        let x = mono(&script(
            &setup,
            &[
                (0, Ev::On(60, 100)),
                (0, Ev::On(64, 100)),
                (0, Ev::On(67, 100)),
                // The switch, with all three keys still down.
                (secs(0.5), Ev::Param(P_ARP_MODE as u32, 0.2)), // up
            ],
            secs(1.5),
        ));
        // Before the switch: one strike, the chord.
        let before = onsets_in(&x[..secs(0.45)]);
        assert_eq!(before, 1, "{before} onsets before the switch, from one chord");
        // After it: the arpeggio, without anybody pressing a key again.
        let after = onsets_in(&x[secs(0.55)..]);
        assert!(
            (6..=9).contains(&after),
            "{after} onsets in the 0.95 s after the arp was switched on over a held chord"
        );
    }

    /// **And switching it OFF hands the chord back, leaving nothing for a
    /// later switch-on to replay.**
    ///
    /// `note_off` routed on the mode too, so keys let go after the arp went
    /// off stayed in the arpeggiator: switching it back on played a chord
    /// nobody was holding.
    #[test]
    fn turning_the_arp_off_hands_the_chord_back_and_keeps_no_ghost() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_ARP_MODE as u32, 0.2)); // up
        setup.push((P_ARP_RATE as u32, 4.0 / 6.0));
        setup.push((P_A_DECAY as u32, 0.2));
        setup.push((P_A_SUSTAIN as u32, 0.0));
        let x = mono(&script(
            &setup,
            &[
                (0, Ev::On(60, 100)),
                (0, Ev::On(64, 100)),
                (0, Ev::On(67, 100)),
                (secs(0.4), Ev::Param(P_ARP_MODE as u32, 0.0)), // off, still held
                (secs(0.7), Ev::Off(60)),
                (secs(0.7), Ev::Off(64)),
                (secs(0.7), Ev::Off(67)),
                (secs(1.0), Ev::Param(P_ARP_MODE as u32, 0.2)), // up again
            ],
            secs(1.8),
        ));
        // The switch going off strikes what is under your hands.
        let handed_back = peak(&x[secs(0.4)..secs(0.6)]);
        let arping = peak(&x[secs(0.1)..secs(0.4)]);
        assert!(
            handed_back > 0.5 * arping,
            "the chord handed back peaks at {handed_back:.4} against the arpeggio's {arping:.4}"
        );
        // And from 1.0 s the arp is on again with nothing held: silence,
        // past the 0.3 s release of the chord let go at 0.7.
        let ghost = peak(&x[secs(1.2)..]);
        assert!(
            ghost < 0.002,
            "the arp replayed a chord nobody was holding: {ghost:.4} peak after it came back on"
        );
    }

    /// **Moving between two ON modes hands nothing over.**
    ///
    /// The handover above re-seeds the pattern, which resets the walk to its
    /// first note. That is right when the arp is coming on and wrong when it
    /// is merely changing direction under a chord already arpeggiating: the
    /// switch passes through its middle positions as it is dragged, and each
    /// one would jump the walk back to the bottom of the chord.
    ///
    /// C-E-G at 1/4, the arp UP, so the steps are 60, 64, 67, 60 - and then
    /// DOWN from where the walk stands, which is 64. A walk reset to zero
    /// would answer 67 instead, and the strongest bin says which.
    #[test]
    fn changing_the_arps_direction_keeps_its_place_in_the_walk() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_ARP_MODE as u32, 0.2)); // up
        setup.push((P_ARP_RATE as u32, 0.0)); // 1/4: 500 ms a step at 120
        setup.push((P_ARP_OCT as u32, 0.0)); // one octave, so three steps
        setup.push((P_ARP_GATE as u32, 0.9));
        setup.push((P_A_SUSTAIN as u32, 1.0));
        setup.push((P_A_DECAY as u32, 0.0));
        setup.push((P_A_RELEASE as u32, 0.0));
        let x = mono(&script(
            &setup,
            &[
                (0, Ev::On(60, 100)),
                (0, Ev::On(64, 100)),
                (0, Ev::On(67, 100)),
                // Between the fourth step and the fifth, chord still down.
                (secs(1.9), Ev::Param(P_ARP_MODE as u32, 0.4)), // down
            ],
            secs(2.6),
        ));
        let w = &x[secs(2.1)..secs(2.4)];
        let c = measure::goertzel_hann(w, 261.626, SR);
        let e = measure::goertzel_hann(w, 329.628, SR);
        let g = measure::goertzel_hann(w, 391.995, SR);
        assert!(
            e > c && e > g,
            "the first DOWN step is not E: C {c:.4}, E {e:.4}, G {g:.4}"
        );
    }

    /// An arpeggio plays through the instrument: three keys held with
    /// the arp up produce more onsets than three, at the rate set.
    #[test]
    fn the_arpeggiator_plays_the_held_keys() {
        let mut setup = CLEAN.to_vec();
        setup.push((P_ARP_MODE as u32, 0.2)); // up
        setup.push((P_ARP_RATE as u32, 4.0 / 6.0)); // 1/16 at 120: 8 a second
        setup.push((P_A_DECAY as u32, 0.2));
        setup.push((P_A_SUSTAIN as u32, 0.0));
        let x = mono(&script(
            &setup,
            &[(0, Ev::On(60, 100)), (0, Ev::On(64, 100)), (0, Ev::On(67, 100))],
            secs(1.0),
        ));
        // Onsets: the envelope in 10 ms hops, counting rises from under a
        // quarter of the peak to over half of it.
        let e = measure::envelope(&x, ms(10.0));
        let pk = e.iter().cloned().fold(0.0_f32, f32::max);
        let mut onsets = 0;
        let mut low = true;
        for &v in &e {
            if low && v > 0.5 * pk {
                onsets += 1;
                low = false;
            } else if !low && v < 0.25 * pk {
                low = true;
            }
        }
        assert!((6..=9).contains(&onsets), "{onsets} onsets in a second at 1/16, 120 bpm");
    }

    // ── the pitch wheel ─────────────────────────────────────────────────

    /// One event of a script as the instrument is handed it, `at` frames
    /// into its call.
    fn told(e: Ev, at: usize) -> Event {
        match e {
            Ev::On(k, v) => Event::NoteOn { at, key: k, vel: f32::from(v) / 127.0 },
            Ev::Off(k) => Event::NoteOff { at, key: k },
            Ev::Pedal(d) => Event::Sustain { at, down: d },
            Ev::Param(id, v) => Event::Param { at, id, value: v },
            Ev::Bend(x) => Event::Bend { at, amount: x },
        }
    }

    /// A wheel's 14-bit message as `Event::Bend` carries it: the arithmetic
    /// `AnalogUnit::process_voice` reads a `Control::PITCH_BEND` by.
    fn wheel(value: u16) -> f32 {
        (f32::from(value.min(16383)) - 8192.0) / 8192.0
    }

    /// The Bend Range dial at `semis` semitones.
    fn bend_range(semis: usize) -> (u32, f32) {
        (P_BEND_RANGE as u32, semis as f32 / 12.0)
    }

    /// A render's fingerprint: FNV-1a over the samples' bits.
    fn fnv(x: &[f32]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        for s in x {
            for b in s.to_bits().to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    /// Anything sounding: a voice's contour still moving, or a stolen
    /// voice still fading.
    fn sounding(synth: &Analog) -> bool {
        synth.voices.iter().any(Voice::active) || synth.corpses.iter().any(|c| c.left > 0)
    }

    /// **Stereo render of a script, the calls cut at every frame of
    /// `cuts`**, each event handed to the call its frame falls in at its
    /// offset there; no cuts is the whole performance in one call. With
    /// `empty`, a call of no frames goes at every cut as well. `laned`
    /// picks the filters' road. Answers too whether the instrument was
    /// quiet at every frame of `asleep`, each of which is a cut, so a
    /// script whose silences end nothing cannot pass for one that tries a
    /// silence.
    fn cut_render(
        laned: bool,
        setup: &[(u32, f32)],
        events: &[(usize, Ev)],
        frames: usize,
        cuts: &[usize],
        empty: bool,
        asleep: &[usize],
    ) -> (Vec<f32>, bool) {
        let mut synth = Analog::new(SR);
        synth.set_laned(laned);
        synth.set_all(setup);
        let mut evs = events.to_vec();
        evs.sort_by_key(|e| e.0);
        let mut edges: Vec<usize> =
            cuts.iter().chain(asleep).copied().filter(|&f| f > 0 && f < frames).collect();
        edges.push(frames);
        edges.sort_unstable();
        edges.dedup();
        let mut out = vec![0.0_f32; frames * 2];
        let (mut from, mut next, mut slept) = (0usize, 0usize, true);
        for to in edges {
            if asleep.contains(&from) {
                slept &= !sounding(&synth);
            }
            if empty {
                synth.render(&mut out[from * 2..from * 2], 0, 2, &[], Transport::default());
            }
            let mut call = Vec::new();
            while next < evs.len() && evs[next].0 < to {
                call.push(told(evs[next].1, evs[next].0 - from));
                next += 1;
            }
            synth.render(&mut out[from * 2..to * 2], to - from, 2, &call, Transport::default());
            from = to;
        }
        (out, slept)
    }

    /// **The calls a host might make**: fixed lengths from frame 0, as a
    /// device buffer, the look-ahead's grain or an export's chunk falls,
    /// and two runs of random lengths from 1 to 700 frames, the second with
    /// a call of no frames at every cut.
    fn host_cuts(frames: usize, seed: u32) -> Vec<(String, Vec<usize>, bool)> {
        let mut out: Vec<(String, Vec<usize>, bool)> = [1usize, 7, 32, 64, 128, 333, 512]
            .into_iter()
            .map(|k| (format!("{k}-frame calls"), (k..frames).step_by(k).collect(), false))
            .collect();
        let mut x = seed | 1;
        for empty in [false, true] {
            let (mut at, mut cuts) = (0, Vec::new());
            loop {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                at += 1 + (x % 700) as usize;
                if at >= frames {
                    break;
                }
                cuts.push(at);
            }
            let how = if empty { "random cuts and empty calls" } else { "random cuts" };
            out.push((how.to_owned(), cuts, empty));
        }
        out
    }

    /// **The pitch a frame at a time**: the instrument rendered one frame
    /// a call, each event told on its frame, and how far oscillator one of
    /// the voice sounding `key` advanced on each frame, in cycles; `None`
    /// on a frame no voice sounds it. The oscillators work out their
    /// frequency every sample, so a frame is the finest step the pitch can
    /// take. Answers too whether anything was sounding after each frame.
    fn advances(setup: &[(u32, f32)], events: &[(usize, Ev)], frames: usize, key: u8) -> (Vec<Option<f64>>, Vec<bool>) {
        let mut synth = Analog::new(SR);
        synth.set_all(setup);
        let mut evs = events.to_vec();
        evs.sort_by_key(|e| e.0);
        let mut next = 0;
        let mut frame = [0.0_f32; 2];
        let (mut adv, mut heard) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
        for f in 0..frames {
            let mut call = Vec::new();
            while next < evs.len() && evs[next].0 <= f {
                call.push(told(evs[next].1, 0));
                next += 1;
            }
            let before: Vec<f32> = synth.voices.iter().map(|v| v.osc_phase(0)).collect();
            synth.render(&mut frame, 1, 2, &call, Transport::default());
            let slot = synth.voices.iter().position(|v| v.active() && v.key == key);
            adv.push(slot.map(|i| {
                let a = f64::from(synth.voices[i].osc_phase(0)) - f64::from(before[i]);
                if a < 0.0 { a + 1.0 } else { a }
            }));
            heard.push(sounding(&synth));
        }
        (adv, heard)
    }

    /// The mean of a run of advances, every one of which has to be there.
    fn mean_advance(adv: &[Option<f64>]) -> f64 {
        adv.iter().map(|a| a.expect("the key sounds")).sum::<f64>() / adv.len() as f64
    }

    /// **The wheel at rest is the Analog it was, to the bit.** A chord,
    /// the pedal under its release, a silence and one more key, rendered
    /// in the callback's 128-frame blocks on the clean voicing, the shipped
    /// defaults and every factory sound (mono, unison and poly, glide, the
    /// arpeggiator and the ensemble among them), with no wheel ever told
    /// and with the wheel told centre before the first key, on a strike,
    /// under the pedal, off the 32-frame grid under the chord, on a
    /// release, in the silence and on the last key. The hash of the clean
    /// voicing is the one the instrument rendered for that script before its
    /// wheel glided, taken from the code at ae288785 with this same test.
    /// Bits, because the rest state is a promise to every export and every
    /// render golden made before the glide arrived.
    ///
    /// **Centre told is silent everywhere now**, so the two scripts of each
    /// set are held to each other bit for bit and share one hash. An event
    /// cuts the chunk it lands in, and while the wander stepped once for
    /// every chunk the centre told at 12,345 moved the defaults and the
    /// factory sounds from frame 12,406.
    ///
    /// **The other two sets were pinned again on 2026-12-21**, when the
    /// wander stepped on the instrument's grid and a voice ended on its own
    /// frame (`the_same_phrase_renders_the_same_however_its_calls_fall`).
    /// They were 14250307722208609389 and 11912837716491361385 with no wheel,
    /// 18030756686642344875 and 11993354864516132364 with centre told.
    /// Measured on a phrase of two chords over 16 first-chord lengths, old
    /// against new at 128-frame calls: every factory sound but three within
    /// 0.01 dB in level and 0.95 dB in its worst third-octave. Fat Unison,
    /// averaged over 128 lengths, is 0.21 dB down and 0.68 dB in its worst
    /// band; the old instrument moved itself by 0.12 and 0.36 between
    /// 23-frame and 128-frame calls. The two arpeggios, over 128 tempos on a
    /// rolling transport, are within 0.01 dB and 0.12 dB. What is left is the
    /// free-running phases a strike finds, redrawn, and not another sound.
    ///
    /// Revert check performed: the pitch's division by twelve in
    /// `Voice::pre_mix` written as a multiplication by its reciprocal, a
    /// one-ulp change on the line the wheel joins, failed on the factory
    /// sounds, both scripts ("with no wheel, 17198788227662144903 where it
    /// was 11912837716491361385"; the clean voicing and the defaults play
    /// keys where the two spellings round alike, and came out the same);
    /// put back, it passes.
    #[test]
    fn a_wheel_at_rest_is_the_analog_it_was() {
        let phrase = vec![
            (100usize, Ev::On(48, 100)),
            (100, Ev::On(60, 90)),
            (160, Ev::On(64, 110)),
            (220, Ev::On(67, 80)),
            (5_000, Ev::Pedal(true)),
            (9_000, Ev::Off(48)),
            (12_000, Ev::Off(60)),
            (14_000, Ev::Pedal(false)),
            (20_000, Ev::Off(64)),
            (24_000, Ev::Off(67)),
            (48_000, Ev::On(72, 100)),
            (60_000, Ev::Off(72)),
        ];
        let mut centred = phrase.clone();
        for f in [0, 160, 5_000, 12_345, 24_000, 36_000, 48_000] {
            centred.push((f, Ev::Bend(wheel(8192))));
        }
        const FRAMES: usize = 84_000;
        // Each set: its voicings, and the hash of the script, centre told or
        // not.
        let sets: Vec<(&str, Vec<Vec<(u32, f32)>>, u64)> = vec![
            ("the clean voicing", vec![CLEAN.to_vec()], 787_369_572_408_644_277),
            ("the shipped defaults", vec![Vec::new()], 4_419_371_666_342_188_570),
            (
                "the twenty-four factory sounds",
                // The first set, which is what the hashes were taken of: a
                // sound added since was never rendered before the wheel.
                presets::FACTORY
                    .iter()
                    .filter(|f| presets::BEFORE_THE_STAMP.contains(&f.name))
                    .map(presets::Factory::by_id)
                    .collect(),
                9_901_988_512_391_757_342,
            ),
        ];
        let mut moved = Vec::new();
        for (set, setups, was) in sets {
            let (mut never, mut centre) = (Vec::new(), Vec::new());
            for s in &setups {
                never.extend(script(s, &phrase, FRAMES));
                centre.extend(script(s, &centred, FRAMES));
            }
            assert!(peak(&never) > 0.01, "{set}: silence proves nothing");
            let first = never.iter().zip(&centre).position(|(a, b)| a.to_bits() != b.to_bits());
            if let Some(first) = first {
                moved.push(format!("{set}: a wheel told centre moved the render from frame {}", first / 2));
            }
            // The hashes are aarch64 macOS floats, as every hash pin here
            // is; the bit-for-bit comparison above holds everywhere.
            if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
                let n = fnv(&never);
                if n != was {
                    moved.push(format!("{set}: with no wheel, {n} where it was {was}"));
                }
            }
        }
        assert!(moved.is_empty(), "the glide's arrival moved the instrument at rest:\n{}", moved.join("\n"));
    }

    /// **A wheel that is not a number is a wheel at rest.** The glide
    /// carries the wheel from one chunk to the next, so a NaN taken as it
    /// came would stand in every voice's pitch for good: the instrument
    /// would put out nothing but NaN until it was built again, and an
    /// infinity clamped to the wheel's end would be a full bend nobody
    /// played. Told NaN or an infinity either way, on a silent frame and
    /// twice under a held chord, the render is the render with centre told
    /// on those frames, bit for bit, and every sample of it is a number.
    ///
    /// On the clean voicing, where centre told changes nothing
    /// (`a_wheel_at_rest_is_the_analog_it_was`), so a difference here is
    /// the wheel's and not a chunk cut where the wander steps.
    ///
    /// Revert check performed: with `Event::Bend` clamped and never asked
    /// whether it is finite, this failed on NaN ("told NaN, 59736 samples
    /// are not numbers, the first at frame 132").
    #[test]
    fn a_wheel_that_is_not_a_number_is_a_wheel_at_rest() {
        let phrase = vec![
            (100usize, Ev::On(48, 100)),
            (100, Ev::On(60, 90)),
            (9_000, Ev::Off(48)),
            (20_000, Ev::Off(60)),
        ];
        const FRAMES: usize = 30_000;
        let told = |x: f32| {
            let mut s = phrase.clone();
            for f in [0usize, 4_000, 12_345] {
                s.push((f, Ev::Bend(x)));
            }
            script(CLEAN, &s, FRAMES)
        };
        let centre = told(0.0);
        assert!(peak(&centre) > 0.01, "silence proves nothing");
        for (name, x) in [("NaN", f32::NAN), ("an infinity up", f32::INFINITY), ("an infinity down", f32::NEG_INFINITY)] {
            let got = told(x);
            let lost = got.iter().filter(|s| !s.is_finite()).count();
            let first = got.iter().position(|s| !s.is_finite()).map_or(0, |i| i / 2);
            assert_eq!(lost, 0, "told {name}, {lost} samples are not numbers, the first at frame {first}");
            let moved = got.iter().zip(&centre).position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(moved.map(|i| i / 2), None, "told {name}, the render left the one with centre told at this frame");
        }
    }

    /// **A wheel swept across its travel is a glide that lands, not a
    /// staircase.** The wheel at the bottom before the key goes down, then
    /// to the top over 200 ms as a keyboard that sends seven bits sends it:
    /// 128 positions spread over the whole 14-bit travel, 75 frames apart.
    /// The pitch is read off oscillator one's advance frame by frame, the
    /// finest step it can take (`advances`), at the shipped range of two
    /// semitones and at twelve:
    ///
    /// * in no one frame does it move by more than twice what the sweep
    ///   moves it per frame on average. Taken as they come, each message is
    ///   a whole step in one frame, a hundred and twenty-seventh of the
    ///   travel (3.1 cents at two semitones);
    /// * 50 ms after the last message it is the range's interval, within a
    ///   cent, and before the first it was the interval below.
    ///
    /// Revert checks performed: the wheel taken at once, no glide (what
    /// the code at ae288785 measured too), failed at 75.65 times the
    /// sweep's mean at two semitones and 75.60 at twelve, a whole message
    /// (3.15 and 18.9 cents) in one frame; the glide ten times slower
    /// failed on landing, 35.8 and 215 cents short; both put back, it
    /// passes at 1.24 and 1.18 times, landing 0.02 and 0.15 cents under
    /// the interval, which is the wheel's own arithmetic: the top of a
    /// 14-bit wheel is 8191/8192 of its travel.
    #[test]
    fn the_analogs_wheel_glides_and_lands() {
        // C7 on the 8' range, so a frame's advance is long against the
        // phase's own float step and the pitch reads clean to a few
        // thousandths of a cent per frame.
        const KEY: u8 = 96;
        let start = secs(0.1);
        let len = ms(200.0);
        let end = start + len + ms(50.0);
        let mut report = Vec::new();
        let mut failed = Vec::new();
        for semis in [2usize, 12] {
            let mut setup = CLEAN.to_vec();
            setup.push(bend_range(semis));
            let (plain, _) = advances(&setup, &[(0, Ev::On(KEY, 100))], end, KEY);
            let rest = mean_advance(&plain[start..end]);
            let mut sweep = vec![(0usize, Ev::Bend(wheel(0))), (0, Ev::On(KEY, 100))];
            for k in 0..128usize {
                sweep.push((start + k * len / 128, Ev::Bend(wheel((k * 16383 / 127) as u16))));
            }
            let (adv, _) = advances(&setup, &sweep, end, KEY);
            let cents: Vec<f64> =
                adv.iter().map(|a| 1200.0 * (a.expect("the key sounds") / rest).log2()).collect();
            let travel = (cents[end - 1] - cents[start - 1]) / len as f64;
            let jump = (start..end).fold(0.0_f64, |m, f| m.max((cents[f] - cents[f - 1]).abs()));
            let top = 100.0 * semis as f64;
            let landed = cents[end - 1] - top;
            let below = cents[start - 1] + top;
            report.push(format!(
                "{semis} semitones: largest one-frame pitch move {:.2}x the sweep's mean ({jump:.4} cents against \
                 {travel:.4}), {below:+.4} cents from the bottom before it, {landed:+.4} cents from the top after it",
                jump / travel
            ));
            if jump > travel * 2.0 || landed.abs() > 1.0 || below.abs() > 1.0 {
                failed.push(report.last().cloned().unwrap_or_default());
            }
        }
        eprintln!("{}", report.join("\n"));
        assert!(failed.is_empty(), "the sweep is a staircase, or did not land:\n{}", failed.join("\n"));
    }

    /// **A key struck with the wheel up starts bent**, not scooping up to
    /// it: a wheel moved while nothing sounds is taken at once, since there
    /// is nothing to hear a step. Four ways in: the wheel up half a
    /// millisecond before the key; on the key's own frame told after the
    /// key, the order the seat tells a note and a control on one frame
    /// (`AnalogUnit`); on the key's own frame told before it; and half a
    /// millisecond before a key in the silence after an earlier note has
    /// rung out. Each key's first five milliseconds, frame by frame, are
    /// within half a cent of the range's two semitones up.
    ///
    /// Revert checks performed: the wheel always glided, never taken at
    /// once, failed all four, 180.2 to 199.2 cents under +200; silence
    /// judged by what sounds once the frame's events are told, rather than
    /// at the end of the chunk before, failed the two on the key's own
    /// frame by 199.2 cents and passed the other two; both put back, it
    /// passes within 0.03 cents (the 14-bit wheel's top again).
    #[test]
    fn a_key_struck_with_the_wheel_up_starts_bent() {
        const KEY: u8 = 96;
        let up = Ev::Bend(wheel(16383));
        let strike = secs(0.1);
        let again = secs(1.5);
        // Half a millisecond ahead of the key: too close for a glide to
        // have landed, so only taking the wheel at once passes.
        let ahead = 24;
        let cases: Vec<(&str, Vec<(usize, Ev)>, usize, usize)> = vec![
            ("the wheel up just before the key", vec![(strike - ahead, up), (strike, Ev::On(KEY, 100))], strike - ahead, strike),
            (
                "the wheel up on the key's frame, told after it",
                vec![(strike, Ev::On(KEY, 100)), (strike, up)],
                strike,
                strike,
            ),
            (
                "the wheel up on the key's frame, told before it",
                vec![(strike, up), (strike, Ev::On(KEY, 100))],
                strike,
                strike,
            ),
            (
                "the wheel up after a note has rung out",
                vec![(0, Ev::On(60, 100)), (ms(50.0), Ev::Off(60)), (again - ahead, up), (again, Ev::On(KEY, 100))],
                again - ahead,
                again,
            ),
        ];
        let (plain, _) = advances(CLEAN, &[(0, Ev::On(KEY, 100))], ms(50.0), KEY);
        let rest = mean_advance(&plain);
        let mut failed = Vec::new();
        for (name, events, moved, struck) in cases {
            let (adv, heard) = advances(CLEAN, &events, struck + ms(5.0), KEY);
            assert!(!heard[moved - 1], "{name}: something was still sounding when the wheel moved");
            let worst = adv[struck..]
                .iter()
                .map(|a| (1200.0 * (a.expect("the key sounds") / rest).log2() - 200.0).abs())
                .fold(0.0_f64, f64::max);
            eprintln!("{name}: the first 5 ms within {worst:.4} cents of +200");
            if worst > 0.5 {
                failed.push(format!("{name}: {worst:.3} cents off +200 in the first 5 ms"));
            }
        }
        assert!(failed.is_empty(), "a key struck with the wheel up scooped:\n{}", failed.join("\n"));
    }

    /// **The same phrase renders the same however its calls fall**, to the
    /// bit: every factory sound and the shipped defaults, over a chord under
    /// the pedal, a dial swept while it rings, a silence, and a line whose
    /// voices are used again after it, with the call's ends at every 7
    /// frames and at random (one to seven hundred frames, some calls empty)
    /// against one call for the whole of it. So what is played at one buffer
    /// size is what an export writes in its own chunks.
    ///
    /// Before the wander stepped on the instrument's grid and a voice ended
    /// on its own frame, 7-frame calls moved every one of them on a phrase
    /// like this one, from its first chord: the shipped defaults by -25 dB
    /// re peak, four of the leads by +3 to +5 dB.
    ///
    /// Revert checks, run: a step of the wander for every chunk, as there
    /// was, failed every sound at both cuts (the shipped defaults from frame
    /// 226, +1.4 dB re peak at 7-frame calls); a voice left ticking to its
    /// span's end failed the nine that play one voice again after the silence,
    /// from frame 40,009, by up to +3.7 dB re peak; and the arpeggiator's
    /// steps cut without the hair (`arp::step_at`) failed both arpeggios,
    /// "Arp Bass Line, 7-frame calls: from frame 24005".
    #[test]
    fn the_same_phrase_renders_the_same_however_its_calls_fall() {
        const FRAMES: usize = 60_000;
        let mut phrase = vec![
            (101usize, Ev::On(48, 100)),
            (101, Ev::On(60, 90)),
            (163, Ev::On(67, 80)),
            (5_003, Ev::Pedal(true)),
            (9_001, Ev::Off(48)),
            (12_007, Ev::Off(60)),
            (14_011, Ev::Pedal(false)),
            (15_021, Ev::Off(67)),
            (40_009, Ev::On(60, 100)),
            (44_017, Ev::On(64, 100)),
            (46_013, Ev::Off(60)),
            (50_003, Ev::Off(64)),
        ];
        // The cutoff swept a message every 53 frames under the chord.
        phrase.extend((0..60usize).map(|k| (6_001 + k * 53, Ev::Param(P_CUTOFF as u32, 0.4 + k as f32 * 0.005))));
        let cuts: Vec<(String, Vec<usize>, bool)> =
            host_cuts(FRAMES, 0x2545_f491).into_iter().filter(|(how, ..)| how.starts_with("7-") || how.ends_with("empty calls")).collect();
        assert_eq!(cuts.len(), 2, "the cuts this is tried at are gone");
        let mut sets: Vec<(&str, Vec<(u32, f32)>)> = presets::FACTORY.iter().map(|f| (f.name, f.by_id())).collect();
        sets.push(("the shipped defaults", Vec::new()));
        let mut moved = Vec::new();
        for (name, setup) in sets {
            let (whole, _) = cut_render(true, &setup, &phrase, FRAMES, &[], false, &[]);
            let peak = peak(&whole);
            assert!(peak > 0.01, "{name}: silence proves nothing");
            for (how, cuts, empty) in &cuts {
                let (got, _) = cut_render(true, &setup, &phrase, FRAMES, cuts, *empty, &[]);
                if let Some(first) = whole.iter().zip(&got).position(|(a, b)| a.to_bits() != b.to_bits()) {
                    let worst = whole.iter().zip(&got).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                    moved.push(format!("{name}, {how}: from frame {}, {:.1} dB re peak", first / 2, db(worst / peak)));
                }
            }
        }
        assert!(moved.is_empty(), "the same phrase renders differently by where its calls fall:\n{}", moved.join("\n"));
    }

    /// **A bend renders the same called whole or cut anywhere.** The glide
    /// moves frame by frame inside the render, so where the calls fall must
    /// not reach it: not inside a sweep, not when the wheel is told on a
    /// key's frame either side of the key, not when it is told in a silence
    /// (where it is taken at once), and not when the last voice dies
    /// mid-glide and the next key comes after a silence with nothing told
    /// between.
    ///
    /// Two scripts. Three phrases after silences with the wheel swept,
    /// parked, told in the silences and on three strikes (before the key,
    /// and after it as the seat tells a note and a control on one frame);
    /// and a fast release let go as an octave's glide begins, dead long
    /// before it lands, then a second key after a silence. Whole, at 1, 7,
    /// 32, 64, 128, 333 and 512-frame calls and two runs of random cuts,
    /// one with empty calls: the same to the bit. The filters' scalar road
    /// renders each the same as the laned one, and the wheel is heard:
    /// every render differs from the script without it.
    ///
    /// The shipped defaults, and a mono line gliding, are held to every cut
    /// as the rest are since the wander steps on the instrument's own grid
    /// and a voice ends on its own frame
    /// (`the_same_phrase_renders_the_same_however_its_calls_fall`).
    ///
    /// Revert check performed: whether anything sounds worked out once at
    /// the end of each call instead of each chunk failed every script at
    /// every cut, from its first message (frames 2037 to 3108, up to +4.8
    /// dB re peak), the whole render having taken every message at once;
    /// put back, it passes.
    #[test]
    fn a_bend_renders_the_same_called_whole_or_cut_anywhere() {
        let phrases = vec![
            (101usize, Ev::On(60, 100)),
            (307, Ev::Pedal(true)),
            (1_733, Ev::On(67, 90)),
            (2_903, Ev::On(72, 110)),
            (9_001, Ev::Off(60)),
            (14_011, Ev::Pedal(false)),
            (15_503, Ev::Off(67)),
            (16_127, Ev::Off(72)),
            (61_007, Ev::On(64, 100)),
            (61_559, Ev::On(71, 100)),
            (69_443, Ev::Off(64)),
            (71_001, Ev::Off(71)),
            (117_013, Ev::On(76, 100)),
            (124_999, Ev::Off(76)),
        ];
        let wakes = [61_007, 117_013];
        let frames = 160_000;
        let mut bent = Vec::new();
        // Up from centre across the first chord, then down past it.
        for k in 0..100 {
            bent.push((3_000 + k * 50, Ev::Bend(wheel(8192 + (k as u16) * 81))));
        }
        for k in 0..40 {
            bent.push((10_000 + k * 50, Ev::Bend(wheel(16_291 - (k as u16) * 300))));
        }
        // As the first phrase's last key comes up, a glide into its
        // release; then once in the silence, taken at once.
        bent.push((16_127, Ev::Bend(wheel(0))));
        bent.push((40_000, Ev::Bend(wheel(12_000))));
        // On the second phrase's first strike, told before the key; on its
        // second, told after it; and under it.
        bent.push((61_007, Ev::Bend(wheel(4_000))));
        bent.extend(phrases.iter().copied());
        bent.push((61_559, Ev::Bend(wheel(9_999))));
        bent.push((65_432, Ev::Bend(wheel(2_222))));
        // As its last key comes up, and nothing in the silence after.
        bent.push((71_001, Ev::Bend(wheel(16_383))));
        // On the third phrase's strike, told after the key, as the seat
        // tells a note and a control on one frame; then home under it.
        bent.push((117_013, Ev::Bend(wheel(6_000))));
        bent.push((120_000, Ev::Bend(wheel(8192))));
        bent.sort_by_key(|e| e.0);

        let no_wander = vec![(P_OSC_DRIFT as u32, 0.0)];
        let line = vec![(P_VOICE_MODE as u32, 0.0), (P_GLIDE as u32, 0.3)];
        let mut fast = CLEAN.to_vec();
        fast.push((P_A_RELEASE as u32, 0.0));
        fast.push(bend_range(12));
        let again = 30_000;
        let let_go = vec![
            (0usize, Ev::On(69, 100)),
            (2_000, Ev::Bend(wheel(16_383))),
            (10_000, Ev::Off(69)),
            (10_000, Ev::Bend(wheel(0))),
            (again, Ev::On(72, 100)),
            (again + 8_000, Ev::Off(72)),
        ];
        let unbend = |s: &[(usize, Ev)]| -> Vec<(usize, Ev)> {
            s.iter().copied().filter(|e| !matches!(e.1, Ev::Bend(_))).collect()
        };
        let all = host_cuts(frames, 0x5bd1_e995);
        let cases: Vec<(&str, Vec<(u32, f32)>, &[(usize, Ev)], usize, Vec<usize>, Vec<(String, Vec<usize>, bool)>)> = vec![
            ("three phrases, Osc Drift off", no_wander, &bent, frames, wakes.to_vec(), all.clone()),
            ("a fast release let go mid-glide", fast, &let_go, 50_000, vec![again], host_cuts(50_000, 0x1b87_3593)),
            ("three phrases, the shipped defaults", Vec::new(), &bent, frames, wakes.to_vec(), all.clone()),
            ("a mono line gliding", line, &bent, frames, wakes.to_vec(), all),
        ];
        let mut moved = Vec::new();
        for (name, setup, script, frames, wakes, cuts) in cases {
            let (whole, slept) = cut_render(true, &setup, script, frames, &[], false, &wakes);
            assert!(slept, "{name}: still sounding when a phrase began, so no silence was tried");
            let (plain, _) = cut_render(true, &setup, &unbend(script), frames, &[], false, &[]);
            assert!(
                whole.iter().zip(&plain).any(|(a, b)| a.to_bits() != b.to_bits()),
                "{name}: the wheel changed nothing, so nothing was tried"
            );
            let peak = whole.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            let (scalar, _) = cut_render(false, &setup, script, frames, &[], false, &[]);
            let roads = whole.iter().zip(&scalar).position(|(a, b)| a.to_bits() != b.to_bits());
            if let Some(first) = roads {
                moved.push(format!("{name}: the scalar road differs from the laned from frame {}", first / 2));
            }
            for (how, cuts, empty) in cuts {
                let (got, _) = cut_render(true, &setup, script, frames, &cuts, empty, &[]);
                let first = whole.iter().zip(&got).position(|(a, b)| a.to_bits() != b.to_bits());
                if let Some(first) = first {
                    let worst = whole.iter().zip(&got).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                    let db = 20.0 * (worst / peak).log10();
                    moved.push(format!("{name}, {how}: from frame {}, {db:.1} dB re peak", first / 2));
                }
            }
        }
        let moved = moved.join("\n");
        assert!(moved.is_empty(), "a bend renders differently by where its calls fall:\n{moved}");
    }
}
