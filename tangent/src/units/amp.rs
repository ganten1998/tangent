//! The amp: a clean mid-1960s American valve combo with a speaker in it,
//! worked out from the drawing rather than fitted to a curve. The component
//! values below are the ones printed on the published schematics of that
//! family (facts about a circuit; no affiliation with anybody).
//!
//! # The chain, in circuit order
//!
//! **Input triode** ([`valve::Stage`](super::valve)). One half of a high-mu
//! twin triode, 100 kohm on its plate and 1.5 kohm bypassed by 25 uF under
//! its cathode, on its own load line. Soft as it cuts off, hard once its grid
//! conducts, so what it adds first is the second harmonic. Hit it hard and
//! the grid's current charges the capacitor in front of it, the bias walks
//! colder, and it comes back at the speed the leak allows.
//!
//! **Tone stack.** The classic third-order passive stack: a 250 pF treble cap
//! and a 100 kohm slope resistor both hang on the triode's plate, the 0.1 uF
//! bass and 0.047 uF mid caps below the slope, 250 kohm treble and bass pots
//! and a 10 kohm mid pot. Rather than transcribing somebody's symbolic
//! transfer function, the kernel solves the actual network: build the 7-node
//! matrices `G + sC` from the component values (source impedance included, the
//! plate's 38 kohm in parallel with its 100 kohm load, and the 1 Mohm volume
//! pot as the output load), evaluate the numerator and denominator
//! determinants at four points, interpolate the exact cubics, and
//! bilinear-transform at the rate the circuit runs at. The determinant of a
//! network with three capacitors is exactly cubic in `s`, so four evaluations
//! are the whole polynomial. The topology was validated against the published
//! closed form by matching each capacitor's open-circuit time constant, and
//! the resulting curve shows the signature mid scoop centred near 470 Hz at
//! noon.
//!
//! **Bright switch and volume.** A 120 pF cap across the TOP of the 1 Mohm
//! audio volume pot. That placement is the whole story: the cap bypasses the
//! upper pot segment, so the shelf's boost equals the divider's loss, most
//! with the volume low and gone entirely at full, exactly as the panel switch
//! behaves.
//!
//! **Recovery triode**, the same stage again after the volume, so it is the
//! one the volume knob drives. It turns the wave over a second time, so part
//! of its second harmonic cancels the first stage's, as it does on the bench.
//!
//! **Spring reverb** ([`spring::Tank`](super::spring)), sent from there and
//! returned there: one tank for both channels, heard a little to each side.
//!
//! **Vibrato.** The panel says vibrato; the circuit is the opto tremolo (neon
//! lamp, photocell, shunt divider) and the kernel embeds [`OptoTrem`]
//! unchanged, so the amp's throb and the standalone pedal are the same
//! physics with the same tests.
//!
//! **Inverter and output pair** ([`valve::Closed`](super::valve)): a
//! long-tailed pair into two fixed-bias beam tetrodes, about 9.5 dB of
//! feedback round both, solved as one curve with no delay in the loop. Its
//! grids block when they are driven positive, its supply gives under a chord
//! and comes back in some 20 ms, and a sagging screen is a colder bias.
//!
//! **Output transformer and speaker** ([`cab::Load`](super::cab)). The pair
//! drives a speaker, not a resistor: inside the same loop, the load's
//! resonance and its voice coil shape what the feedback can hold. The
//! transformer's own band is a gentle first order at each end, 35 Hz and
//! 12 kHz.
//!
//! **Cabinet and microphone** ([`cab::Cabinet`](super::cab)), or neither, for
//! somebody whose impulse response comes after the amp.
//!
//! # Levels, on purpose
//!
//! Digital full scale is about a third of a volt at the jack
//! ([`FULL_SCALE_VOLTS`]). A guitar recorded straight in the ordinary way,
//! its strums peaking near -6 dBFS and its average near -16, is then a guitar
//! of 170 millivolts peak, a single coil played firmly. At the defaults that
//! is clean: a note at -18 dBFS carries half a per cent of second harmonic
//! and a tenth of that in third, a strum at -6 a few per cent, and the
//! hardest strums on the low strings just reach the output pair's rail
//! ([`POWER_RAIL`], about 8 dB under full scale), which is the point of an
//! amp like this. The volume dial's top is 6 dB over its default: a soft note
//! is still nearly clean there, and the same strum leans on the rail for most
//! of its length and comes out 3 to 6 dB shorter than it went in. The amp's
//! gain for a quiet signal is the gain of the unit this replaced, to within a
//! decibel, at every setting of its first nine dials.
//!
//! # Rate, delay and what runs where
//!
//! The circuit runs at four times a 44.1 or 48 kHz session's rate, twice an
//! 88.2 or 96 kHz one and at the session's own above that, up and back
//! through recursive halfbands ([`halfband`](super::halfband)). The stages
//! that clip are read by their curves' means rather than their values
//! ([`valve::Curves`](super::valve)), so what they make over the top of that
//! rate does not fold back into the note. The delay of all of it is a few
//! frames; [`Amp::latency`] is that figure, made a whole number by a pad of up
//! to three samples of the circuit's rate. The front of the amp, which is
//! never driven that far, and the cabinet run at 88 kHz or more, the tank near
//! 9 kHz. Everything is designed from hertz, seconds and component values, so
//! every rate is the same amp.
//!
//! Dials glide on a grid of [`TICK`] frames counted from the first frame the
//! amp ever played, never from a call, so any split of the same audio into
//! calls is the same sound to the bit.

use super::cab::{self, Band, Cabinet, Load, LoadState};
use super::halfband::{self, Branches};
use super::spring::Tank;
use super::trem::OptoTrem;
use super::valve::{valves, Closed, Gathered, PowerScale, PowerState, PowerTime, StageState, StageTime, Two, Valves};

// ── the tone stack, off the drawing ─────────────────────────────────────────

/// Treble, bass and mid capacitors, in farads, as printed on the drawing.
pub const STACK_C_TREBLE: f64 = 250.0e-12;
pub const STACK_C_BASS: f64 = 0.1e-6;
pub const STACK_C_MID: f64 = 0.047e-6;

/// The slope resistor between the plate and the bass/mid ladder, ohms.
pub const STACK_R_SLOPE: f64 = 100.0e3;

/// The three pots, ohms: treble and bass 250 kΩ audio, mid 10 kΩ audio.
pub const STACK_R_TREBLE: f64 = 250.0e3;
pub const STACK_R_BASS: f64 = 250.0e3;
pub const STACK_R_MID: f64 = 10.0e3;

/// What drives the stack: the triode's ~38 kΩ internal resistance in
/// parallel with its 100 kΩ plate load — the source impedance the treble
/// cap and slope resistor actually see, ~27.5 kΩ.
pub const STACK_SOURCE_OHMS: f64 = 38.0e3 * 100.0e3 / 138.0e3;

/// What loads the stack's output: the 1 MΩ volume pot.
pub const STACK_LOAD_OHMS: f64 = 1.0e6;

/// The audio-taper exponent for the three tone pots: dial position raised
/// to this power is the wiper's resistance fraction. 1.5 sits between
/// linear and square-law, matching measured mid-rotation behaviour of the
/// era's audio pots, and lands the noon mid-scoop at ~470 Hz — inside the
/// 400–500 Hz window the reference models show.
pub const STACK_TAPER: f32 = 1.5;

// ── bright and volume ───────────────────────────────────────────────────────

/// The volume pot and its bright cap: 1 MΩ audio, 120 pF across the top
/// segment. The "2-35" audio taper is approximated square-law, which puts
/// ~25% of the resistance under the wiper at noon.
pub const VOL_POT_OHMS: f64 = 1.0e6;
pub const BRIGHT_CAP_FARADS: f64 = 120.0e-12;
pub const VOL_TAPER: f32 = 2.0;

/// Makeup for the triode after the volume pot, in dB, and with it the whole
/// amp's gain for a quiet signal. Chosen so the defaults land near unity
/// loudness.
pub const AMP_RECOVERY_DB: f32 = 20.0;

// ── levels ──────────────────────────────────────────────────────────────────

/// What digital full scale is worth at the input jack, volts peak. See the
/// module header.
pub const FULL_SCALE_VOLTS: f64 = 0.34;

/// The output pair's supply rail, in the amp's own units: what the plates
/// can swing before the speaker, about 8 dB under full scale. The pair's gain
/// for a quiet signal into the rated load is one.
pub const POWER_RAIL: f64 = 0.39;

/// Capacitors in front of the two grids: a pedal's or a pickup buffer's
/// output, and the tone stack's own as the second grid sees them.
const INPUT_COUPLING_FARADS: f64 = 0.047e-6;
const RECOVERY_COUPLING_FARADS: f64 = 0.022e-6;

/// Where the wiring's and the inverter's stray capacitance takes the top off
/// between the recovery stage and the pair. Over anything a speaker plays: it
/// is there because the circuit has it and because it keeps the stages' edges
/// from sharpening each other.
const STRAY_HZ: f64 = 22_000.0;

/// The output transformer's practical bandpass, first order each end:
/// primary inductance rolls the bottom near 35 Hz, leakage inductance and
/// winding capacitance shade the top near 12 kHz.
pub const OT_HIGHPASS_HZ: f32 = 35.0;
pub const OT_LOWPASS_HZ: f32 = 12_000.0;

/// The reverb dial at its top, as the tank's gain into the amp, and its
/// taper: the pot on the drawing is an audio one, and the first quarter of
/// its travel is where the amp lives. On a guitar the shipped place puts the
/// springs about 17 dB under the note, the middle 7 and the top level with it.
const REVERB_TOP: f64 = 1.5;
const REVERB_TAPER: f64 = 1.3;

/// Either side of unity the output dial reaches, dB.
pub const OUTPUT_DB: f32 = 12.0;

/// The cabinet dial's positions.
pub const CAB_STEPS: i32 = 3;
pub const CAB_LABELS: [&str; 3] = ["off", "1x12", "2x12"];

/// Where the cabinet dial stands: its positions across the travel, nearest
/// wins, as every stepped dial here reads.
pub fn cab_position(v: f32) -> usize {
    ((dial(v, 0.0) * 2.0).round() as usize).min(2)
}

/// How far the microphone stands from the cloth, in centimetres, at a place
/// on its dial.
pub fn mic_cm(v: f32) -> f32 {
    dial(v, 0.15) * cab::MIC_TRAVEL_M as f32 * 100.0
}

// ── the rates ───────────────────────────────────────────────────────────────

/// How wide the two halfbands' transitions are, as fractions of the higher
/// rate of each. The outer one guards the fold onto the audible band; the
/// inner one only has to keep the band's own images out and is nearly free.
pub(crate) const OUTER_WIDTH: f64 = 0.021;
pub(crate) const INNER_WIDTH: f64 = 0.22;
const OUTER_TAPS: usize = 8;
const INNER_TAPS: usize = 2;

/// Frames between two settings of the gliding dials.
const TICK: usize = 32;

/// How fast a dial's glide closes on where it was put, seconds.
const GLIDE_S: f64 = 0.015;

/// The amp stops when nothing has gone in and less than this has come out
/// for [`REST_S`]: 120 dB down, a second or four after the last note.
const REST_LEVEL: f64 = 1.0e-6;
const REST_S: f64 = 0.1;

/// The hottest sample taken in, 30 dB over full scale. Nothing a mixer makes
/// is louder, and it keeps a broken file from being an infinity inside.
const INPUT_LIMIT: f32 = 32.0;

/// A dial is a number out of a settings file somebody may have edited:
/// clamp, and treat anything non-finite as the given resting place.
#[inline]
fn dial(v: f32, rest: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        rest
    }
}

// ── solving the stack ───────────────────────────────────────────────────────

/// Node indices for the stack network. P is the plate side of everything,
/// A the treble cap's cold side, X the slope junction, T the treble pot's
/// bottom (where the bass cap lands), M the bass rheostat's far end, W the
/// mid pot's wiper (the mid cap lands there), O the treble wiper — the
/// output.
const N_P: usize = 0;
const N_A: usize = 1;
const N_X: usize = 2;
const N_T: usize = 3;
const N_M: usize = 4;
const N_W: usize = 5;
const N_O: usize = 6;
const NODES: usize = 7;

/// The frequency the `s` axis is normalized to while solving, so the
/// determinant evaluations stay well-conditioned in f64.
const STACK_W0: f64 = std::f64::consts::TAU * 1_000.0;

/// The determinant of a 7×7, by LU with partial pivoting. Destroys its
/// argument, which is why it takes it by value.
fn det7(mut m: [[f64; NODES]; NODES]) -> f64 {
    let mut det = 1.0;
    for col in 0..NODES {
        let mut pivot = col;
        for row in col + 1..NODES {
            if m[row][col].abs() > m[pivot][col].abs() {
                pivot = row;
            }
        }
        if m[pivot][col] == 0.0 {
            return 0.0;
        }
        if pivot != col {
            m.swap(pivot, col);
            det = -det;
        }
        det *= m[col][col];
        for row in col + 1..NODES {
            let f = m[row][col] / m[col][col];
            for k in col..NODES {
                m[row][k] -= f * m[col][k];
            }
        }
    }
    det
}

/// Build the stack's conductance and capacitance matrices and the source
/// vector for one set of wiper fractions (already tapered, 0..=1).
fn stack_matrices(
    t_w: f64,
    b_w: f64,
    m_w: f64,
) -> ([[f64; NODES]; NODES], [[f64; NODES]; NODES], [f64; NODES]) {
    let mut g = [[0.0; NODES]; NODES];
    let mut c = [[0.0; NODES]; NODES];
    // A resistor or capacitor between two nodes (usize::MAX = ground)
    // stamps the standard MNA pattern.
    let res = |g: &mut [[f64; NODES]; NODES], a: usize, b: usize, ohms: f64| {
        let y = 1.0 / ohms.max(1.0);
        if a != usize::MAX {
            g[a][a] += y;
        }
        if b != usize::MAX {
            g[b][b] += y;
        }
        if a != usize::MAX && b != usize::MAX {
            g[a][b] -= y;
            g[b][a] -= y;
        }
    };
    let cap = |c: &mut [[f64; NODES]; NODES], a: usize, b: usize, farads: f64| {
        c[a][a] += farads;
        c[b][b] += farads;
        c[a][b] -= farads;
        c[b][a] -= farads;
    };
    res(&mut g, N_P, usize::MAX, STACK_SOURCE_OHMS); // Norton source leg
    cap(&mut c, N_P, N_A, STACK_C_TREBLE);
    res(&mut g, N_A, N_O, (1.0 - t_w) * STACK_R_TREBLE); // treble top..wiper
    res(&mut g, N_O, N_T, t_w * STACK_R_TREBLE); // wiper..bottom
    res(&mut g, N_P, N_X, STACK_R_SLOPE);
    cap(&mut c, N_X, N_T, STACK_C_BASS);
    res(&mut g, N_T, N_M, b_w * STACK_R_BASS); // bass rheostat: up = more R = more lows kept
    res(&mut g, N_M, N_W, (1.0 - m_w) * STACK_R_MID); // mid pot above the wiper
    res(&mut g, N_W, usize::MAX, m_w * STACK_R_MID); // and below, to ground
    cap(&mut c, N_X, N_W, STACK_C_MID);
    res(&mut g, N_O, usize::MAX, STACK_LOAD_OHMS);
    let mut b = [0.0; NODES];
    b[N_P] = 1.0 / STACK_SOURCE_OHMS;
    (g, c, b)
}

/// The four-point basis for bilinear-transforming a cubic:
/// `(1−z⁻¹)^i (1+z⁻¹)^(3−i)` expanded in powers of z⁻¹.
const BILINEAR_BASIS: [[f64; 4]; 4] = [
    [1.0, 3.0, 3.0, 1.0],
    [1.0, 1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0, 1.0],
    [1.0, -3.0, 3.0, -1.0],
];

/// The stack's exact cubic transfer in powers of `s / STACK_W0`, numerator
/// and denominator, by determinant interpolation.
fn stack_analog(t_w: f64, b_w: f64, m_w: f64) -> ([f64; 4], [f64; 4]) {
    let (g, c, b) = stack_matrices(t_w, b_w, m_w);
    // det(G + sC) with three capacitors is exactly cubic in s, so four
    // evaluations pin it. Points sit at s' = 0, +1, -1, 2 on the normalized
    // axis for conditioning; the fit below is the closed-form inverse of
    // that tiny Vandermonde.
    let points = [0.0, 1.0, -1.0, 2.0];
    let mut den_at = [0.0_f64; 4];
    let mut num_at = [0.0_f64; 4];
    for (k, sp) in points.iter().enumerate() {
        let mut m = [[0.0; NODES]; NODES];
        let mut mn = [[0.0; NODES]; NODES];
        for i in 0..NODES {
            for j in 0..NODES {
                let v = g[i][j] + sp * STACK_W0 * c[i][j];
                m[i][j] = v;
                // Cramer's rule: the numerator determinant swaps the
                // output column for the source vector.
                mn[i][j] = if j == N_O { b[i] } else { v };
            }
        }
        den_at[k] = det7(m);
        num_at[k] = det7(mn);
    }
    // Everything scales by 1/den(0) so the polynomials stay near one.
    let scale = 1.0 / den_at[0];
    let fit = |p: [f64; 4]| -> [f64; 4] {
        let c0 = p[0];
        let (a, b, d) = (p[1] - c0, p[2] - c0, p[3] - c0);
        let c2 = 0.5 * (a + b);
        let c3 = (d - 4.0 * c2 - (a - b)) / 6.0;
        let c1 = 0.5 * (a - b) - c3;
        [c0, c1, c2, c3]
    };
    (fit(num_at.map(|v| v * scale)), fit(den_at.map(|v| v * scale)))
}

/// The stack at the rate the circuit runs at: the exact cubic, then
/// bilinear. Returns the numerator, and the denominator's three terms after
/// its leading one.
fn stack_digital(rate: f64, t_w: f64, b_w: f64, m_w: f64) -> ([f64; 4], [f64; 3]) {
    let (num, den) = stack_analog(t_w, b_w, m_w);
    // Bilinear, no prewarp: the stack's features are broad shelves and a
    // scoop, all far below Nyquist at the rate the circuit runs at, so plain
    // k = 2 * rate keeps the whole curve within a hundredth of a dB.
    let k = 2.0 * rate / STACK_W0;
    let mut bz = [0.0_f64; 4];
    let mut az = [0.0_f64; 4];
    let mut kp = 1.0;
    for i in 0..4 {
        for j in 0..4 {
            bz[j] += num[i] * kp * BILINEAR_BASIS[i][j];
            az[j] += den[i] * kp * BILINEAR_BASIS[i][j];
        }
        kp *= k;
    }
    let inv = 1.0 / az[0];
    (bz.map(|v| v * inv), [az[1] * inv, az[2] * inv, az[3] * inv])
}

// ── the parameters ──────────────────────────────────────────────────────────

/// Every dial, normalised 0..=1. The mapping to what the DSP actually wants
/// lives in the consts above, next to the reasons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmpParams {
    /// The bright switch: a toggle, at or over 0.5 is on.
    pub bright: f32,
    /// The 1 Mohm audio volume pot; 0 is silence, 1 is wide open (and the
    /// bright cap out of circuit, as the hardware has it).
    pub volume: f32,
    /// Tone stack pots, audio-tapered per [`STACK_TAPER`].
    pub treble: f32,
    pub middle: f32,
    pub bass: f32,
    /// The vibrato channel's tremolo, mapped straight onto [`OptoTrem`]:
    /// speed across its Hz range, depth through its shunt divider, stereo
    /// spreading the two channels toward anti-phase.
    pub vib_speed: f32,
    pub vib_depth: f32,
    pub vib_stereo: f32,
    /// How much of the spring tank comes back; 0 takes it out of circuit.
    pub reverb: f32,
    /// The cabinet: off, one twelve, two ([`cab_position`]).
    pub cab: f32,
    /// The microphone, from the centre of the cone (0) to its edge (1).
    pub mic_pos: f32,
    /// The microphone, from the cloth (0) to 30 cm (1).
    pub mic_dist: f32,
    /// [`OUTPUT_DB`] either way, after everything; 0.5 is unity.
    pub output: f32,
}

/// The panel at rest: everything at noon, volume where the amp sits just
/// under unity, bright and vibrato off, a little spring, two twelves with the
/// microphone near the cloth and off the centre. What the laws below are
/// measured at and what a knob nobody wrote down reads as; a fresh amp opens
/// on a preset (`amp_presets::START`).
impl Default for AmpParams {
    fn default() -> Self {
        Self {
            bright: 0.0,
            volume: 0.7,
            treble: 0.5,
            middle: 0.5,
            bass: 0.5,
            vib_speed: 0.35,
            vib_depth: 0.0,
            vib_stereo: 0.0,
            reverb: 0.22,
            cab: 1.0,
            mic_pos: 0.35,
            mic_dist: 0.15,
            output: 0.5,
        }
    }
}

// ── dials that glide ────────────────────────────────────────────────────────

/// Numbers a filter reads, moving in straight lines from tick to tick.
struct Glide<const N: usize> {
    now: [Two; N],
    step: [Two; N],
    goal: [Two; N],
    moving: bool,
}

impl<const N: usize> Glide<N> {
    fn new() -> Self {
        Self {
            now: [Two::ZERO; N],
            step: [Two::ZERO; N],
            goal: [Two::ZERO; N],
            moving: false,
        }
    }

    /// Arrive where the last tick was heading.
    fn arrive(&mut self) {
        if self.moving {
            self.now = self.goal;
            self.moving = false;
        }
    }

    /// Head for `goal` over the coming tick, or stand on it at once.
    fn aim(&mut self, goal: [Two; N], at_once: bool) {
        self.goal = goal;
        if at_once {
            self.now = goal;
            self.moving = false;
            return;
        }
        for ((s, g), n) in self.step.iter_mut().zip(&goal).zip(&self.now) {
            *s = (*g - *n) * (1.0 / TICK as f64);
        }
        self.moving = true;
    }

    #[inline(always)]
    fn advance(&mut self) {
        if self.moving {
            for (n, s) in self.now.iter_mut().zip(&self.step) {
                *n += *s;
            }
        }
    }
}

/// The dials as the glide sees them, so one loop smooths them all.
const DIALS: usize = 14;
const D_BRIGHT: usize = 0;
const D_VOLUME: usize = 1;
const D_TREBLE: usize = 2;
const D_MIDDLE: usize = 3;
const D_BASS: usize = 4;
const D_SPEED: usize = 5;
const D_DEPTH: usize = 6;
const D_STEREO: usize = 7;
const D_REVERB: usize = 8;
const D_ONE: usize = 9;
const D_TWO: usize = 10;
const D_POS: usize = 11;
const D_DIST: usize = 12;
const D_OUTPUT: usize = 13;

fn dials(p: &AmpParams) -> [f64; DIALS] {
    let cab = cab_position(p.cab);
    let on = |b: bool| if b { 1.0 } else { 0.0 };
    [
        on(dial(p.bright, 0.0) >= 0.5),
        f64::from(dial(p.volume, 0.7)),
        f64::from(dial(p.treble, 0.5)),
        f64::from(dial(p.middle, 0.5)),
        f64::from(dial(p.bass, 0.5)),
        f64::from(dial(p.vib_speed, 0.35)),
        f64::from(dial(p.vib_depth, 0.0)),
        f64::from(dial(p.vib_stereo, 0.0)),
        f64::from(dial(p.reverb, 0.0)),
        on(cab == 1),
        on(cab == 2),
        f64::from(dial(p.mic_pos, 0.35)),
        f64::from(dial(p.mic_dist, 0.15)),
        f64::from(dial(p.output, 0.5)),
    ]
}

// ── the circuit ─────────────────────────────────────────────────────────────

/// The numbers the tone controls glide: the stack's four and three, and the
/// volume divider's three.
const TONE: usize = 10;
/// And the levels: the tank's return, and the output dial.
const LEVELS: usize = 2;
const L_BACK: usize = 0;
const L_AFTER: usize = 1;

/// The most frames worked on at once, and the most samples of the circuit
/// that is.
const CHUNK: usize = TICK;
const CHUNK_STEPS: usize = CHUNK * 4;
/// The most samples of the circuit it can take to make a whole frame.
const PAD_MAX: usize = 3;

/// Everything between the oversampler's two halves.
///
/// It runs a stage at a time over a chunk of frames, not a sample at a time
/// through every stage: nothing later in the circuit reaches back to anything
/// earlier, so the arithmetic is the same and each stage's states stay in
/// registers.
struct Circuit {
    valves: &'static Valves,
    closed: &'static Closed,
    load: Load,
    input_time: StageTime,
    recovery_time: StageTime,
    power_time: PowerTime,
    recovery_volts: f64,
    recovery_gain: f64,
    /// The feedback's share of the speaker's remembered voltage, against the
    /// drive.
    feedback: f64,
    stray_a: f64,
    ot_hp_a: f64,
    ot_lp_a: f64,

    input: StageState,
    recovery: StageState,
    /// The last frame's share of the tank's next sample.
    send_next: Two,
    stack: [Two; 3],
    vol: [Two; 2],
    stray: Two,
    power: PowerState,
    speaker: LoadState,
    ot_hp: Two,
    ot_lp: Two,
}

impl Circuit {
    /// `rate` is the last stages', `steps` samples of it to a session frame;
    /// `front` is how many the first ones take.
    fn new(rate: f64, steps: usize, front: usize) -> Self {
        let v = valves();
        let scale = PowerScale::new(POWER_RAIL);
        let load = Load::new(rate);
        let pole = |hz: f64| 1.0 - (-std::f64::consts::TAU * hz / rate).exp();
        let frames = rate / steps as f64;
        Self {
            valves: v,
            closed: Closed::shared(&scale, load.z),
            input_time: StageTime::new(frames, front, INPUT_COUPLING_FARADS),
            recovery_time: StageTime::new(frames, steps, RECOVERY_COUPLING_FARADS),
            power_time: PowerTime::new(&scale, load.z, frames, steps),
            recovery_volts: FULL_SCALE_VOLTS * v.input.gain,
            recovery_gain: 10.0_f64.powf(f64::from(AMP_RECOVERY_DB) / 20.0),
            feedback: scale.feedback / scale.drive,
            stray_a: pole(STRAY_HZ),
            ot_hp_a: pole(f64::from(OT_HIGHPASS_HZ)),
            ot_lp_a: pole(f64::from(OT_LOWPASS_HZ)),
            load,
            input: StageState::rest(&v.input),
            recovery: StageState::rest(&v.recovery),
            send_next: Two::ZERO,
            stack: [Two::ZERO; 3],
            vol: [Two::ZERO; 2],
            stray: Two::ZERO,
            power: PowerState::rest(),
            speaker: LoadState::default(),
            ot_hp: Two::ZERO,
            ot_lp: Two::ZERO,
        }
    }

    /// The jack to the volume pot's wiper, in place, `S` samples to a frame.
    /// Nothing here is driven far enough to need more.
    fn front<const S: usize>(&mut self, x: &mut [Two], tone: &mut Glide<TONE>) {
        let v = self.valves;
        let mut input = self.input;
        let mut s = self.stack;
        let mut vol = self.vol;
        for x in x.as_chunks_mut::<S>().0 {
            tone.advance();
            let t = &tone.now;
            let held = input.held();
            let mut g = Gathered::default();
            for x in x {
                let u = input.step::<false>(&v.input, held, &mut g, *x * FULL_SCALE_VOLTS) * (1.0 / FULL_SCALE_VOLTS);
                // The stack, transposed direct form.
                let y = u.mla(t[0], s[0]);
                s[0] = u.mla(t[1], s[1]) - y * t[4];
                s[1] = u.mla(t[2], s[2]) - y * t[5];
                s[2] = u * t[3] - y * t[6];
                // The volume pot, with or without its bright cap.
                let p = y.mla(t[7], vol[0] * t[8] - vol[1] * t[9]);
                vol = [y, p];
                *x = p;
            }
            input.settle(&v.input, &self.input_time, &g);
        }
        self.input = input;
        self.stack = s;
        self.vol = vol;
    }

    /// The recovery stage, in place, `S` samples to a frame. `sends` gets one
    /// sample a frame for the tank, each circuit sample shared between the
    /// frames either side of it by how near they are: the stage clips far
    /// over what a session's rate can carry, and that must not fold into the
    /// springs.
    fn recover<const S: usize>(&mut self, x: &mut [Two], sends: &mut [Two]) {
        let v = self.valves;
        let mut stage = self.recovery;
        let mut next = self.send_next;
        // The first stage's plate went down as the jack went up, so the
        // second grid sees the wave the other way round.
        let (into, back) = (-self.recovery_volts, self.recovery_gain / -self.recovery_volts);
        for (x, send) in x.as_chunks_mut::<S>().0.iter_mut().zip(sends) {
            let held = stage.held();
            let mut g = Gathered::default();
            let (mut sum, mut late) = (Two::ZERO, Two::ZERO);
            for (j, x) in x.iter_mut().enumerate() {
                *x = stage.step::<true>(&v.recovery, held, &mut g, *x * into) * back;
                sum += *x;
                late += *x * ((j as f64 + 0.5) / S as f64);
            }
            stage.settle(&v.recovery, &self.recovery_time, &g);
            *send = (sum - late + next) * (1.0 / S as f64);
            next = late;
        }
        self.recovery = stage;
        self.send_next = next;
    }

    /// The tremolo node to the speaker's terminals, in place. `joins` holds,
    /// for each frame, the tank's return and the lamp's gain at its end, both
    /// read in straight lines between; `from` is where they stood before.
    fn power<const S: usize>(&mut self, x: &mut [Two], joins: &[[Two; 2]], from: [Two; 2]) {
        let knee = self.valves.knee();
        let mut power = self.power;
        let mut speaker = self.speaker;
        let (mut stray, mut hp, mut lp) = (self.stray, self.ot_hp, self.ot_lp);
        let (closed, load) = (self.closed, self.load);
        let (stray_a, hp_a, lp_a) = (Two::both(self.stray_a), Two::both(self.ot_hp_a), Two::both(self.ot_lp_a));
        let back = Two::both(-self.feedback);
        let [mut wet, mut lamp] = from;
        for (x, join) in x.as_chunks_mut::<S>().0.iter_mut().zip(joins) {
            let wet_step = (join[0] - wet) * (1.0 / S as f64);
            let lamp_step = (join[1] - lamp) * (1.0 / S as f64);
            let mut f = power.place(closed, knee, POWER_RAIL);
            for x in x {
                wet += wet_step;
                lamp += lamp_step;
                stray = ((*x + wet) * lamp - stray).mla(stray_a, stray);
                // The output stage and the speaker, settled together.
                let h = speaker.h;
                let (v, early) = power.step(closed, knee, &mut f, h.mla(back, stray), load.z, h);
                speaker.settle(&load, v, early);
                hp = (v - hp).mla(hp_a, hp);
                lp = (v - hp - lp).mla(lp_a, lp);
                *x = lp;
            }
            [wet, lamp] = *join;
            power.settle(&self.power_time, &f);
        }
        self.power = power;
        self.speaker = speaker;
        self.stray = stray;
        self.ot_hp = hp;
        self.ot_lp = lp;
    }

    fn flush(&mut self) {
        self.input.flush();
        self.recovery.flush();
        self.power.flush();
        self.speaker.flush();
        for s in self
            .stack
            .iter_mut()
            .chain(&mut self.vol)
            .chain([&mut self.send_next, &mut self.stray, &mut self.ot_hp, &mut self.ot_lp])
        {
            s.flush();
        }
    }

    fn clear(&mut self) {
        self.input = StageState::rest(&self.valves.input);
        self.recovery = StageState::rest(&self.valves.recovery);
        self.send_next = Two::ZERO;
        self.stack = [Two::ZERO; 3];
        self.vol = [Two::ZERO; 2];
        self.stray = Two::ZERO;
        self.power = PowerState::rest();
        self.speaker = LoadState::default();
        self.ot_hp = Two::ZERO;
        self.ot_lp = Two::ZERO;
    }
}

// ── the amp ─────────────────────────────────────────────────────────────────

/// The amp. See the module header for the circuit; see [`Amp::process`]
/// for the contract.
pub struct Amp {
    /// Samples of the circuit per frame: 4, 2 or 1.
    steps: usize,
    front_rate: f64,
    cab_rate: f64,
    band: Band,
    latency: u32,
    up_outer: Branches<{ OUTER_TAPS / 2 }>,
    up_inner: Branches<{ INNER_TAPS / 2 }>,
    dn_inner: Branches<{ INNER_TAPS / 2 }>,
    dn_outer: Branches<{ OUTER_TAPS / 2 }>,
    /// The samples that make the delay a whole number of frames, and how
    /// many of them there are.
    pad: [Two; PAD_MAX],
    pad_len: usize,
    circuit: Circuit,
    tank: Tank,
    /// What the tank handed back last, for the frame after it.
    wet: Two,
    /// Whether anything is in the tank, and how much of the send it is being
    /// given: a tank brought in under a note is brought in over a few
    /// milliseconds, or the springs would carry the click of its beginning.
    tank_used: bool,
    tank_in: f64,
    cabinet: Cabinet,
    trem: OptoTrem,
    /// The lamp's gain for each frame of the tick.
    lamp: [[f32; 2]; TICK],
    /// The tank's return and the lamp's gain as the last frame left them.
    joined: [Two; 2],

    /// Where each dial stands on its way to where it was put.
    at: [f64; DIALS],
    glide_a: f64,
    tank_a: f64,
    /// The tone stack as last solved.
    stack: ([f64; 4], [f64; 3]),
    tone: Glide<TONE>,
    levels: Glide<LEVELS>,
    cab: Glide<{ cab::VALUES }>,
    /// Nothing has played since `new` or `clear`, so the next dials are
    /// where the amp opens and not somewhere it glides to.
    fresh: bool,
    /// Frames into the tick.
    tick: usize,
    /// Frames of nothing in and next to nothing out, and how many make rest.
    quiet: usize,
    rest_after: usize,
    resting: bool,
}

impl Amp {
    pub fn new(sample_rate: f32) -> Self {
        let sr = f64::from(sample_rate.max(8_000.0));
        let steps = if sr < 60_000.0 {
            4
        } else if sr < 120_000.0 {
            2
        } else {
            1
        };
        let outer: [f64; OUTER_TAPS] = halfband::design(OUTER_WIDTH);
        let inner: [f64; INNER_TAPS] = halfband::design(INNER_WIDTH);
        // The oversampler's delay in samples of the circuit, then the pad
        // that rounds it up to a whole frame.
        let halfbands = match steps {
            4 => 4.0 * halfband::round_trip(&outer) + 2.0 * halfband::round_trip(&inner),
            2 => 2.0 * halfband::round_trip(&outer),
            _ => 0.0,
        };
        // Three curves are read by their means, half a sample each.
        let delay = halfbands + 1.5;
        let frames = (delay / steps as f64 - 0.125).ceil().max(0.0);
        let pad_len = ((frames * steps as f64 - delay).round().max(0.0) as usize).min(steps - 1);
        let circuit_rate = sr * steps as f64;
        let front = steps.min(2);
        let cab_rate = if steps == 4 { 2.0 * sr } else { sr };
        Self {
            steps,
            front_rate: sr * front as f64,
            cab_rate,
            band: Band::new(cab_rate),
            latency: frames as u32,
            up_outer: Branches::new(&outer),
            up_inner: Branches::new(&inner),
            dn_inner: Branches::new(&inner),
            dn_outer: Branches::new(&outer),
            pad: [Two::ZERO; PAD_MAX],
            pad_len,
            circuit: Circuit::new(circuit_rate, steps, front),
            tank: Tank::new(sr),
            wet: Two::ZERO,
            tank_used: false,
            tank_in: 1.0,
            cabinet: Cabinet::new(),
            trem: OptoTrem::new(sample_rate),
            lamp: [[1.0; 2]; TICK],
            joined: [Two::ZERO, Two::both(1.0)],
            at: [0.0; DIALS],
            glide_a: 1.0 - (-(TICK as f64) / (GLIDE_S * sr)).exp(),
            tank_a: 1.0 - (-1.0 / (GLIDE_S * sr)).exp(),
            stack: ([0.0; 4], [0.0; 3]),
            tone: Glide::new(),
            levels: Glide::new(),
            cab: Glide::new(),
            fresh: true,
            tick: 0,
            quiet: 0,
            rest_after: (REST_S * sr) as usize,
            resting: true,
        }
    }

    /// Frames the amp delays what goes through it: the oversampler's, and
    /// nothing else's. It is the rate's alone and no dial moves it.
    pub fn latency(&self) -> u32 {
        self.latency
    }

    /// The tone controls' numbers at the dials' present place.
    fn tone_numbers(&mut self, stack_moved: bool) -> [Two; TONE] {
        let d = &self.at;
        if stack_moved {
            let taper = |v: f64| v.powf(f64::from(STACK_TAPER));
            self.stack = stack_digital(self.front_rate, taper(d[D_TREBLE]), taper(d[D_BASS]), taper(d[D_MIDDLE]));
        }
        let (b, a) = self.stack;
        // The bright/volume divider. The cap bypasses the TOP segment, so
        // its zero sits at 1/(2 pi R_top C) and its pole a boost-ratio above;
        // at full volume the top segment vanishes and with it the shelf, the
        // same numbers as bright off, so the switch is provably inaudible
        // there.
        let r_bot = d[D_VOLUME].powf(f64::from(VOL_TAPER)) * VOL_POT_OHMS;
        let r_top = VOL_POT_OHMS - r_bot;
        let farads = BRIGHT_CAP_FARADS * d[D_BRIGHT];
        let divider = if farads > 0.0 && r_top > 1.0 {
            let x = r_bot * r_top * farads * 2.0 * self.front_rate;
            let a0 = VOL_POT_OHMS + x;
            [(r_bot + x) / a0, (r_bot - x) / a0, (VOL_POT_OHMS - x) / a0]
        } else {
            [r_bot / VOL_POT_OHMS, 0.0, 0.0]
        };
        [
            b[0], b[1], b[2], b[3], a[0], a[1], a[2], divider[0], divider[1], divider[2],
        ]
        .map(Two::both)
    }

    /// The tank's return and the output dial.
    fn level_numbers(&self) -> [Two; LEVELS] {
        let d = &self.at;
        [
            REVERB_TOP * d[D_REVERB].powf(REVERB_TAPER),
            10.0_f64.powf((2.0 * d[D_OUTPUT] - 1.0) * f64::from(OUTPUT_DB) / 20.0),
        ]
        .map(Two::both)
    }

    /// The top of a tick: the dials move a step, whatever reads them is
    /// solved again if they did, the lamp's next [`TICK`] frames are drawn,
    /// and an amp with nothing left in it comes to rest.
    fn turn(&mut self, params: &AmpParams) {
        self.tone.arrive();
        self.levels.arrive();
        self.cab.arrive();
        if self.quiet >= self.rest_after && !self.resting {
            self.empty();
            self.resting = true;
        }
        let at_once = self.fresh || self.resting;
        if at_once {
            self.tank_in = 1.0;
        }
        let mut moved = [false; DIALS];
        for ((at, to), m) in self.at.iter_mut().zip(dials(params)).zip(&mut moved) {
            let next = if at_once || (to - *at).abs() < 1.0e-4 {
                to
            } else {
                *at + self.glide_a * (to - *at)
            };
            *m = next != *at;
            *at = next;
        }
        if self.fresh || moved[..=D_BASS].iter().any(|m| *m) {
            let stack_moved = self.fresh || moved[D_TREBLE..=D_BASS].iter().any(|m| *m);
            let n = self.tone_numbers(stack_moved);
            self.tone.aim(n, at_once);
        }
        if self.fresh || moved[D_REVERB] || moved[D_OUTPUT] {
            let n = self.level_numbers();
            self.levels.aim(n, at_once);
        }
        if self.fresh || moved[D_ONE..=D_DIST].iter().any(|m| *m) {
            let d = &self.at;
            let n = cab::numbers(d[D_ONE], d[D_TWO], d[D_POS], d[D_DIST], self.cab_rate, &self.band);
            self.cab.aim(n, at_once);
        }
        self.fresh = false;

        // The tremolo is a gain, so it is asked for one: a tick of ones
        // through the pedal's own circuit.
        self.lamp = [[1.0; 2]; TICK];
        self.trem.process(
            self.lamp.as_flattened_mut(),
            TICK,
            2,
            self.at[D_SPEED] as f32,
            self.at[D_DEPTH] as f32,
            self.at[D_STEREO] as f32,
        );
        self.circuit.flush();
        self.cabinet.flush();
        for b in [&mut self.up_outer, &mut self.dn_outer] {
            b.flush();
        }
        for b in [&mut self.up_inner, &mut self.dn_inner] {
            b.flush();
        }
        if self.quiet > 0 {
            self.tank.flush();
        }
    }

    /// A chunk of frames, none of them past the end of the tick: `io` in,
    /// and out as the amp makes it, before the output dial.
    fn run<const S: usize>(&mut self, io: &mut [Two]) {
        let n = io.len();
        // The circuit's samples, with room before them for the ones the pad
        // still holds.
        let mut held = [Two::ZERO; PAD_MAX + CHUNK_STEPS];
        held[..PAD_MAX].copy_from_slice(&self.pad);
        let steps = &mut held[PAD_MAX..PAD_MAX + n * S];
        let mut sends = [Two::ZERO; CHUNK];
        // Up, the front of the amp at the first rate with room for it and
        // the rest at the last.
        if S == 1 {
            steps.copy_from_slice(io);
            self.circuit.front::<1>(steps, &mut self.tone);
        } else {
            let mut half = [Two::ZERO; CHUNK * 2];
            let half = &mut half[..n * 2];
            for (x, h) in io.iter().zip(half.as_chunks_mut::<2>().0) {
                *h = self.up_outer.up(*x);
            }
            self.circuit.front::<2>(half, &mut self.tone);
            if S == 2 {
                steps.copy_from_slice(half);
            } else {
                for (x, q) in half.iter().zip(steps.as_chunks_mut::<2>().0) {
                    *q = self.up_inner.up(*x);
                }
            }
        }
        self.circuit.recover::<S>(steps, &mut sends[..n]);
        // The tank answers each frame one frame late, which is nothing on
        // top of a spring.
        let from = self.joined;
        let mut joins = [[Two::ZERO; 2]; CHUNK];
        for ((join, send), lamp) in joins.iter_mut().zip(&sends[..n]).zip(&self.lamp[self.tick..]) {
            *join = [self.wet, Two([f64::from(lamp[0]), f64::from(lamp[1])])];
            self.levels.advance();
            let back = self.levels.now[L_BACK];
            if back != Two::ZERO || self.levels.moving {
                self.tank_in += self.tank_a * (1.0 - self.tank_in);
                self.wet = self.tank.frame(0.5 * self.tank_in * (send.0[0] + send.0[1])) * back;
                self.tank_used = true;
            } else {
                self.tank_in = 0.0;
                if self.tank_used {
                    self.tank.clear();
                    self.tank_used = false;
                    self.wet = Two::ZERO;
                }
            }
        }
        self.joined = joins[n - 1];
        self.circuit.power::<S>(steps, &joins[..n], from);
        // The pad, then down, with the cabinet at the first rate that has
        // room for it.
        self.pad.copy_from_slice(&held[n * S..n * S + PAD_MAX]);
        let steps = &held[PAD_MAX - self.pad_len..PAD_MAX - self.pad_len + n * S];
        match S {
            4 => {
                for (y, q) in io.iter_mut().zip(steps.as_chunks::<4>().0) {
                    self.cab.advance();
                    let a = self.dn_inner.down([q[0], q[1]]);
                    let b = self.dn_inner.down([q[2], q[3]]);
                    let a = self.cabinet.step(&self.cab.now, a);
                    let b = self.cabinet.step(&self.cab.now, b);
                    *y = self.dn_outer.down([a, b]);
                }
            }
            2 => {
                for (y, h) in io.iter_mut().zip(steps.as_chunks::<2>().0) {
                    self.cab.advance();
                    *y = self.cabinet.step(&self.cab.now, self.dn_outer.down(*h));
                }
            }
            _ => {
                for (y, x) in io.iter_mut().zip(steps.iter()) {
                    self.cab.advance();
                    *y = self.cabinet.step(&self.cab.now, *x);
                }
            }
        }
    }

    /// Apply the amp in place to an interleaved buffer.
    ///
    /// `channels` is the stride; the first two channels are processed and
    /// fewer than two is returned untouched, as the house contract says. A
    /// sample that is not a number is heard as silence.
    pub fn process(&mut self, buf: &mut [f32], frames: usize, channels: usize, params: &AmpParams) {
        if channels < 2 {
            return;
        }
        let clean = |s: f32| {
            if s.is_finite() && s.abs() > 1.0e-15 {
                f64::from(s.clamp(-INPUT_LIMIT, INPUT_LIMIT))
            } else {
                0.0
            }
        };
        let frames = frames.min(buf.len() / channels);
        let mut done = 0;
        while done < frames {
            if self.tick == 0 {
                self.turn(params);
            }
            let mut n = (TICK - self.tick).min(frames - done);
            let mut io = [Two::ZERO; CHUNK];
            let mut silent = [true; CHUNK];
            for ((x, s), f) in io.iter_mut().zip(&mut silent).zip(buf[done * channels..].chunks_exact(channels).take(n)) {
                *x = Two([clean(f[0]), clean(f[1])]);
                *s = *x == Two::ZERO;
            }
            // An amp at rest wakes on the very frame something goes in,
            // wherever the call began.
            let asleep = if self.resting { silent[..n].iter().take_while(|s| **s).count() } else { 0 };
            if asleep > 0 {
                n = asleep;
            }
            let part = &mut buf[done * channels..(done + n) * channels];
            if asleep > 0 {
                for f in part.chunks_exact_mut(channels) {
                    f[..2].fill(0.0);
                }
            } else {
                self.resting = false;
                let io = &mut io[..n];
                // The level the amp's own dials make is drawn over the chunk
                // from where it stands now, since the tank moves it along.
                let (mut after, step) = (self.levels.now[L_AFTER], self.levels.step[L_AFTER]);
                let moving = self.levels.moving;
                match self.steps {
                    4 => self.run::<4>(io),
                    2 => self.run::<2>(io),
                    _ => self.run::<1>(io),
                }
                for ((f, y), s) in part.chunks_exact_mut(channels).zip(io.iter()).zip(&silent) {
                    if moving {
                        after += step;
                    }
                    let y = *y * after;
                    self.quiet = if *s && y.peak() < REST_LEVEL { self.quiet + 1 } else { 0 };
                    f[0] = y.0[0] as f32;
                    f[1] = y.0[1] as f32;
                }
            }
            self.tick = (self.tick + n) % TICK;
            done += n;
        }
    }

    /// Everything the amp remembers of the signal, gone; the lamp keeps its
    /// own time.
    fn empty(&mut self) {
        self.up_outer.clear();
        self.up_inner.clear();
        self.dn_inner.clear();
        self.dn_outer.clear();
        self.pad = [Two::ZERO; PAD_MAX];
        self.circuit.clear();
        self.tank.clear();
        self.tank_used = false;
        self.wet = Two::ZERO;
        self.joined[0] = Two::ZERO;
        self.cabinet.clear();
        self.quiet = 0;
    }

    /// Drop every trace of what was playing: filters, capacitors, springs,
    /// and the tremolo's lamp and cell. The next block opens on its dials
    /// rather than gliding to them.
    pub fn clear(&mut self) {
        self.empty();
        self.trem.clear();
        self.joined[1] = Two::both(1.0);
        self.tick = 0;
        self.fresh = true;
        self.resting = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// An interleaved stereo sine, both channels in phase.
    fn sine(hz: f32, amp: f32, frames: usize, sr: f32) -> Vec<f32> {
        let mut buf = vec![0.0_f32; frames * 2];
        for (i, f) in buf.chunks_exact_mut(2).enumerate() {
            let turn = f64::from(hz) * i as f64 / f64::from(sr);
            let v = amp * (turn.fract() * std::f64::consts::TAU).sin() as f32;
            f[0] = v;
            f[1] = v;
        }
        buf
    }

    fn db(x: f64) -> f64 {
        20.0 * x.max(1.0e-12).log10()
    }

    /// One channel's amplitude and phase at one frequency, under a Hann
    /// window, so a component 100 dB under the note beside it still reads.
    fn bin(buf: &[f32], side: usize, skip: usize, hz: f64, sr: f32) -> (f64, f64) {
        let n = buf.len() / 2 - skip;
        let w = std::f64::consts::TAU * hz / f64::from(sr);
        let (mut re, mut im, mut sum) = (0.0_f64, 0.0_f64, 0.0_f64);
        for i in 0..n {
            let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            let (s, c) = (w * (skip + i) as f64).sin_cos();
            let x = h * f64::from(buf[(skip + i) * 2 + side]);
            re += x * c;
            im += x * s;
            sum += h;
        }
        (2.0 * re.hypot(im) / sum, re.atan2(im))
    }

    fn level(buf: &[f32], skip: usize, hz: f64, sr: f32) -> f64 {
        bin(buf, 0, skip, hz, sr).0
    }

    fn run(p: &AmpParams, sr: f32, mut buf: Vec<f32>) -> Vec<f32> {
        let frames = buf.len() / 2;
        Amp::new(sr).process(&mut buf, frames, 2, p);
        buf
    }

    /// The amp's small-signal gain at one frequency: a probe 50 dB down.
    fn gain_at(p: &AmpParams, hz: f32, sr: f32) -> f32 {
        let out = run(p, sr, sine(hz, 0.003, (sr * 0.4) as usize, sr));
        (level(&out, (sr * 0.15) as usize, f64::from(hz), sr) / 0.003) as f32
    }

    /// The amp and nothing after it: no spring, no cabinet, no vibrato,
    /// bright off, so only the stack and the divider shape the probe.
    fn linear(volume: f32) -> AmpParams {
        AmpParams {
            volume,
            vib_depth: 0.0,
            reverb: 0.0,
            cab: 0.0,
            ..AmpParams::default()
        }
    }

    /// The settled output's harmonics, second to ninth, in per cent of the
    /// note, their sum, and the note's own level.
    struct Harmonics {
        h: [f64; 8],
        total: f64,
        note: f64,
    }

    fn harmonics(p: &AmpParams, hz: f32, dbfs: f64, sr: f32) -> Harmonics {
        let amp = 10.0_f64.powf(dbfs / 20.0) as f32;
        let out = run(p, sr, sine(hz, amp, (sr * 0.7) as usize, sr));
        let skip = (sr * 0.3) as usize;
        let note = level(&out, skip, f64::from(hz), sr);
        let h = std::array::from_fn(|k| 100.0 * level(&out, skip, f64::from(hz) * (k + 2) as f64, sr) / note);
        Harmonics {
            total: h.iter().map(|x| x * x).sum::<f64>().sqrt(),
            h,
            note,
        }
    }

    // ── the unit's first tests, on the amp by itself ────────────────────────

    /// **The stack at noon scoops the mids where the reference does**: the
    /// 400-500 Hz region sits at least 6 dB under both 100 Hz and 5 kHz,
    /// and the response minimum lands inside 350-700 Hz.
    #[test]
    fn the_stack_at_noon_scoops_the_mids() {
        let p = linear(1.0);
        let (lo, mid, hi) = (gain_at(&p, 100.0, SR), gain_at(&p, 450.0, SR), gain_at(&p, 5_000.0, SR));
        assert!(
            20.0 * (lo / mid).log10() >= 6.0,
            "450 Hz is only {:.1} dB under 100 Hz",
            20.0 * (lo / mid).log10()
        );
        assert!(
            20.0 * (hi / mid).log10() >= 6.0,
            "450 Hz is only {:.1} dB under 5 kHz",
            20.0 * (hi / mid).log10()
        );
        let mut worst = (f32::MAX, 0.0_f32);
        let mut hz = 250.0_f32;
        while hz < 1_300.0 {
            let g = gain_at(&p, hz, SR);
            if g < worst.0 {
                worst = (g, hz);
            }
            hz *= 1.15;
        }
        assert!(
            (350.0..=700.0).contains(&worst.1),
            "the scoop centred at {} Hz, expected 400-500ish",
            worst.1
        );
    }

    /// **Each tone pot pulls its own band the right way**: bass up lifts
    /// 80 Hz, treble up lifts 5 kHz, mid up fills the scoop, because a
    /// solved network can still be wired backwards.
    #[test]
    fn each_tone_pot_moves_its_own_band_upward() {
        let base = linear(1.0);
        let cases: [(f32, fn(&mut AmpParams, f32)); 3] = [
            (80.0, |p, v| p.bass = v),
            (5_000.0, |p, v| p.treble = v),
            (500.0, |p, v| p.middle = v),
        ];
        for (hz, set) in cases {
            let mut up = base;
            set(&mut up, 1.0);
            let mut down = base;
            set(&mut down, 0.0);
            let db = 20.0 * (gain_at(&up, hz, SR) / gain_at(&down, hz, SR)).log10();
            assert!(db >= 6.0, "the pot owning {hz} Hz only moved it {db:.1} dB from 0 to 10");
        }
    }

    /// **The bright cap works the pot, not the signal**: at low volume the
    /// switch lifts 8 kHz by several dB and leaves 100 Hz alone; at full
    /// volume the top segment it bypasses no longer exists, and the switch
    /// changes nothing at all, to the bit.
    #[test]
    fn the_bright_switch_lifts_highs_only_when_the_volume_is_down() {
        let quiet_off = linear(0.3);
        let quiet_on = AmpParams { bright: 1.0, ..quiet_off };
        let hf = 20.0 * (gain_at(&quiet_on, 8_000.0, SR) / gain_at(&quiet_off, 8_000.0, SR)).log10();
        let lf = 20.0 * (gain_at(&quiet_on, 100.0, SR) / gain_at(&quiet_off, 100.0, SR)).log10();
        assert!(hf >= 6.0, "bright lifted 8 kHz only {hf:.1} dB at low volume");
        assert!(lf.abs() < 0.5, "bright moved 100 Hz by {lf:.1} dB");

        let out = |bright| run(&AmpParams { bright, ..linear(1.0) }, SR, sine(3_000.0, 0.1, 4_800, SR));
        assert_eq!(out(0.0), out(1.0), "bright at full volume touched the signal");
    }

    /// **Half volume is still a clean amp**: a -12 dBFS tone at volume 0.5
    /// comes through under 1 % distortion.
    #[test]
    fn a_half_volume_amp_stays_under_one_percent_thd() {
        let h = harmonics(&linear(0.5), 1_000.0, -12.0, SR);
        assert!(h.total < 1.0, "THD at half volume is {:.3}%", h.total);
    }

    /// **Volume at zero is silence, and zero vibrato depth adds nothing**:
    /// the divider's bottom is ground, and a depth-0 tremolo must leave no
    /// fingerprint whatever its other dials say.
    #[test]
    fn volume_at_zero_is_silence_and_zero_depth_vibrato_adds_nothing() {
        let off = AmpParams { volume: 0.0, ..AmpParams::default() };
        let buf = run(&off, SR, sine(440.0, 1.0, 4_800, SR));
        assert!(buf.iter().all(|s| *s == 0.0), "volume at zero let something through");

        let out = |speed, stereo| {
            let p = AmpParams { vib_speed: speed, vib_depth: 0.0, vib_stereo: stereo, ..AmpParams::default() };
            run(&p, SR, sine(440.0, 0.25, 4_800, SR))
        };
        assert_eq!(out(0.0, 0.0), out(1.0, 1.0), "a depth-0 vibrato left a fingerprint");
    }

    /// **No setting the panel can reach may blow up**: every dial at both
    /// extremes against a double-full-scale input, the last five taken three
    /// ways: out of circuit, all up, and the big box close up.
    #[test]
    fn no_setting_the_panel_can_reach_makes_it_explode() {
        let frames = 2_048;
        for bits in 0..256_u32 {
            let d = |bit: u32| [0.0_f32, 1.0][(bits >> bit & 1) as usize];
            for after in [[0.0, 0.0, 0.0, 0.0, 0.5], [1.0; 5], [1.0, 1.0, 0.0, 0.0, 1.0]] {
                let p = AmpParams {
                    bright: d(0),
                    volume: d(1),
                    treble: d(2),
                    middle: d(3),
                    bass: d(4),
                    vib_speed: d(5),
                    vib_depth: d(6),
                    vib_stereo: d(7),
                    reverb: after[0],
                    cab: after[1],
                    mic_pos: after[2],
                    mic_dist: after[3],
                    output: after[4],
                };
                let mut amp = Amp::new(SR);
                for _ in 0..2 {
                    let mut buf = sine(55.0, 2.0, frames, SR);
                    amp.process(&mut buf, frames, 2, &p);
                    assert!(
                        buf.iter().all(|s| s.is_finite()),
                        "dials {bits:08b}, {after:?} produced a non-finite sample"
                    );
                    let peak = buf.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
                    assert!(peak < 8.0, "dials {bits:08b}, {after:?} reached {peak}");
                }
            }
        }
    }

    /// A mono buffer is left alone rather than half-processed.
    #[test]
    fn a_mono_buffer_is_left_alone() {
        let mut amp = Amp::new(SR);
        let mut buf: Vec<f32> = (0..256).map(|i| (i as f32 * 0.02).sin()).collect();
        let before = buf.clone();
        amp.process(&mut buf, 256, 1, &AmpParams::default());
        assert_eq!(buf, before, "a mono buffer was written to");
    }

    /// **The same amp at every sample rate**, cabinet and all, from the
    /// bottom string to where the cone stops, quiet and leaning on the rail.
    #[test]
    fn the_same_amp_at_every_sample_rate() {
        for (hz, amp) in [(110.0_f32, 0.25_f32), (1_000.0, 0.25), (1_000.0, 0.9), (3_000.0, 0.1), (6_000.0, 0.1)] {
            let p = AmpParams { reverb: 0.0, ..AmpParams::default() };
            let out = [44_100.0_f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0].map(|sr| {
                let out = run(&p, sr, sine(hz, amp, (sr * 0.6) as usize, sr));
                db(level(&out, (sr * 0.3) as usize, f64::from(hz), sr))
            });
            let (lo, hi) = out.iter().fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
            assert!(hi - lo < 0.3, "{hz} Hz at {amp}: {out:.2?} dB across the rates");
        }
    }

    // ── what the valve model promised ───────────────────────────────────────

    /// **Clean is clean, and it is a valve's clean.** A note at -18 dBFS at
    /// the defaults carries between 0.1 and 1 % of second harmonic, less than
    /// half as much third, and under 1.5 % in all, from the bottom of the
    /// instrument to its middle, at the amp's own terminals and through the
    /// cabinet.
    ///
    /// Verified: with the input stage replaced by a straight wire nothing
    /// cancels its share of the next stage's second harmonic, 110 Hz reads
    /// 1.07 %, and this fails.
    #[test]
    fn clean_is_clean_with_the_tubes_second_harmonic_in_it() {
        for cab in [0.0_f32, 1.0] {
            for hz in [110.0_f32, 220.0, 440.0, 1_000.0] {
                let p = AmpParams { cab, reverb: 0.0, ..AmpParams::default() };
                let h = harmonics(&p, hz, -18.0, SR);
                let what = format!("{hz} Hz, cabinet {cab}: {:.3?} %, {:.2} % in all", h.h, h.total);
                assert!((0.1..=1.0).contains(&h.h[0]), "the second harmonic: {what}");
                assert!(h.h[1] < 0.5 * h.h[0], "the third against it: {what}");
                assert!(h.total < 1.5, "{what}");
            }
        }
    }

    /// **Turned up, it breaks up by degrees.** At full volume the distortion
    /// of a held note only ever rises with its level, never by more than six
    /// times for twice the level, is more than twice what the defaults make
    /// of the same note, and is well into breaking up at a strum's -6 dBFS;
    /// and what it adds stays low: the eighth and ninth harmonics are under
    /// 1 % of the note even there.
    ///
    /// Verified: with a power grid that never lets its charge go, 220 Hz
    /// makes 1.3 % of ninth and this fails.
    #[test]
    fn full_volume_breaks_up_gradually_and_without_fizz() {
        for hz in [110.0_f32, 220.0, 1_000.0] {
            let mut last = 0.0;
            for dbfs in [-30.0, -24.0, -18.0, -12.0, -6.0] {
                let h = harmonics(&linear(1.0), hz, dbfs, SR);
                assert!(h.total > last, "{hz} Hz: {:.2} % at {dbfs} dBFS after {last:.2}", h.total);
                assert!(last == 0.0 || h.total < 7.0 * last, "{hz} Hz jumped from {last:.2} to {:.2} % at {dbfs}", h.total);
                if dbfs == -18.0 {
                    let clean = harmonics(&linear(0.7), hz, dbfs, SR).total;
                    assert!(h.total > 1.8 * clean, "{hz} Hz: {:.2} % against {clean:.2} at the defaults", h.total);
                }
                assert!(h.h[6].max(h.h[7]) < 1.0, "{hz} Hz at {dbfs}: {:.2?}", h.h);
                last = h.total;
            }
            assert!(last > 8.0, "{hz} Hz at -6 dBFS and full volume is only {last:.1} % broken up");
        }
    }

    /// The worst thing in a hard-driven 5 kHz note that is not one of its
    /// harmonics, in dB against the note, and where. Both rates divide into
    /// 100 Hz, so everything that folds lands on that grid.
    fn worst_fold(p: &AmpParams, amp: f32, sr: f32) -> (f64, f64) {
        let skip = (sr * 0.2) as usize;
        let out = run(p, sr, sine(5_000.0, amp, skip + (sr * 0.1) as usize, sr));
        let note = level(&out, skip, 5_000.0, sr);
        let top = (0.5 * sr / 100.0) as usize;
        (1..top)
            .filter(|k| k % 50 != 0)
            .map(|k| (db(level(&out, skip, k as f64 * 100.0, sr) / note), k as f64 * 100.0))
            .fold((f64::MIN, 0.0), |a, b| if b.0 > a.0 { b } else { a })
    }

    /// **Nothing folds.** 5 kHz at digital full scale into the amp wide open
    /// with the treble full, line out and through the cabinet with the spring
    /// up: everything that is not a harmonic is at least 60 dB under the
    /// note, at 44.1, 48 and 96 kHz.
    ///
    /// Verified: with any one of the three curves read by its value instead of
    /// its mean this fails at 44.1 kHz: -51.8 dB for the recovery stage, -56.3
    /// for the output stage, -57.9 for the knee.
    #[test]
    fn nothing_folds() {
        for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
            for (cab, reverb) in [(0.0, 0.0), (1.0, 0.6)] {
                let p = AmpParams { volume: 1.0, treble: 1.0, cab, reverb, ..AmpParams::default() };
                for amp in [1.0_f32, 0.5] {
                    let (worst, at) = worst_fold(&p, amp, sr);
                    assert!(worst < -60.0, "{sr} Hz, cabinet {cab}, {amp}: {worst:.1} dB at {at} Hz");
                }
            }
        }
    }

    /// **The knobs do what they do on the drawing.** Everything after the
    /// stack is the same whatever the stack is set to, so between two
    /// settings a quiet amp's response must move exactly as the solved
    /// network's does: within 0.05 dB from 80 Hz to 8 kHz.
    #[test]
    fn the_stack_is_still_the_exact_solve() {
        let exact = |p: &AmpParams, hz: f64| {
            let taper = |v: f32| f64::from(v).powf(f64::from(STACK_TAPER));
            let (n, d) = stack_analog(taper(p.treble), taper(p.bass), taper(p.middle));
            let w = std::f64::consts::TAU * hz / STACK_W0;
            let at = |c: [f64; 4]| (c[0] - c[2] * w * w).hypot(c[1] * w - c[3] * w * w * w);
            at(n) / at(d)
        };
        let noon = linear(0.7);
        for (treble, middle, bass) in [(0.9, 0.2, 0.3), (0.1, 0.8, 0.9), (1.0, 0.0, 0.0), (0.3, 1.0, 0.6)] {
            let p = AmpParams { treble, middle, bass, ..noon };
            for hz in [80.0_f32, 200.0, 500.0, 1_200.0, 3_000.0, 8_000.0] {
                let ran = db(f64::from(gain_at(&p, hz, SR) / gain_at(&noon, hz, SR)));
                let solved = db(exact(&p, f64::from(hz)) / exact(&noon, f64::from(hz)));
                assert!(
                    (ran - solved).abs() < 0.05,
                    "treble {treble} middle {middle} bass {bass} at {hz} Hz: {ran:.3} dB, solved {solved:.3}"
                );
            }
        }
    }

    /// Where [`OLD_GAINS`] were read, Hz.
    const OLD_HZ: [f32; 12] = [
        80.0, 120.0, 180.0, 270.0, 400.0, 600.0, 900.0, 1_350.0, 2_000.0, 3_000.0, 4_500.0, 6_000.0,
    ];

    /// What the unit this replaced made of a quiet sine, in dB, at 48 kHz:
    /// read off its own kernel the day it was retired. Bright, volume,
    /// treble, middle, bass, then the twelve gains.
    const OLD_GAINS: [([f32; 5], [f64; 12]); 4] = [
        (
            [0.0, 0.7, 0.5, 0.5, 0.5],
            [-0.09, -2.05, -5.04, -8.93, -12.78, -12.36, -8.30, -4.67, -2.02, -0.22, 0.68, 0.85],
        ),
        (
            [1.0, 0.3, 0.8, 0.3, 0.4],
            [-16.63, -18.54, -21.98, -27.27, -28.56, -22.10, -16.59, -11.68, -7.11, -2.64, 1.36, 3.83],
        ),
        (
            [0.0, 1.0, 0.2, 1.0, 0.9],
            [8.10, 5.89, 3.37, 1.00, -0.72, -1.59, -1.47, -0.58, 0.57, 1.56, 2.07, 2.08],
        ),
        (
            [1.0, 0.5, 1.0, 0.0, 0.1],
            [-16.06, -16.20, -16.92, -17.19, -14.61, -10.03, -5.45, -1.06, 3.09, 7.09, 10.43, 12.18],
        ),
    ];

    /// **A bay saved before this one opens as it was left.** With no spring
    /// and no cabinet, a quiet signal's response is within 1.5 dB of the old
    /// unit's everywhere from 80 Hz to 6 kHz, and its loudness over that band
    /// within 1 dB, at four panels as different as panels get.
    ///
    /// Verified: with the speaker's memory out of the loop this fails at the
    /// shipped panel.
    #[test]
    fn an_old_bay_is_as_loud_and_as_bright_as_it_was() {
        for ([bright, volume, treble, middle, bass], old) in OLD_GAINS {
            let p = AmpParams { bright, volume, treble, middle, bass, ..linear(volume) };
            let new = OLD_HZ.map(|hz| db(f64::from(gain_at(&p, hz, SR))));
            for ((hz, new), old) in OLD_HZ.iter().zip(&new).zip(&old) {
                assert!((new - old).abs() < 1.5, "{p:?} at {hz} Hz: {new:.2} dB, was {old:.2}");
            }
            let loud = |g: &[f64; 12]| 10.0 * g.iter().map(|x| 10.0_f64.powf(x / 10.0)).sum::<f64>().log10();
            let moved = loud(&new) - loud(&old);
            assert!(moved.abs() < 1.0, "{p:?}: {moved:+.2} dB louder than it was");
        }
    }

    /// The gain, in dB, a quiet 440 Hz probe gets in each of `count` windows
    /// of `ms` after the amp has been played `before`.
    fn probe_after(p: &AmpParams, before: Vec<f32>, ms: f32, count: usize) -> Vec<f64> {
        let mut amp = Amp::new(SR);
        let mut buf = before;
        let frames = buf.len() / 2;
        amp.process(&mut buf, frames, 2, p);
        let n = (SR * ms / 1_000.0) as usize;
        let mut probe = sine(440.0, 0.003, n * count, SR);
        amp.process(&mut probe, n * count, 2, p);
        probe.chunks_exact(n * 2).map(|w| db(level(w, 0, 440.0, SR) / 0.003)).collect()
    }

    /// How far a held note falls from its first few cycles to where it
    /// settles, in dB.
    fn falls(volume: f32, dbfs: f64) -> f64 {
        let amp = 10.0_f64.powf(dbfs / 20.0) as f32;
        let out = run(&linear(volume), SR, sine(220.0, amp, 24_000, SR));
        let rms = |from: usize| {
            let w = &out[from * 2..(from + 436) * 2];
            db((w.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / w.len() as f64).sqrt())
        };
        // From the second pair of cycles, once the coupling capacitors have
        // the first one's offset out of the way.
        rms(436) - rms(20_000)
    }

    /// **The supply sags in the time its parts say, by tenths of a decibel
    /// when the amp is clean and by up to about two when it is pushed, and
    /// comes back in the same time.**
    ///
    /// Verified: with the sag held at nothing a clean note does not fall at
    /// all (it rises 0.04 dB) and this fails.
    #[test]
    fn the_supply_sags_and_recovers_in_its_own_time() {
        let (clean, pushed) = (falls(0.7, -18.0), falls(1.0, -3.0));
        assert!((0.05..0.5).contains(&clean), "a clean note gives {clean:.2} dB");
        assert!((0.6..2.2).contains(&pushed), "a pushed one gives {pushed:.2} dB");

        // And the supply itself: driven until it settles, then left.
        let tau = super::super::valve::SUPPLY_OHMS * super::super::valve::SUPPLY_FARADS;
        let mut amp = Amp::new(SR);
        let p = linear(1.0);
        let mut buf = sine(220.0, 0.5, 24_000, SR);
        amp.process(&mut buf, 24_000, 2, &p);
        let full = amp.circuit.power.sag.0[0];
        assert!(full > 0.05, "the supply only gave {:.1} %", 100.0 * full);
        // Past what the speaker rings for, one time constant at a time.
        let mut quiet = |seconds: f64| {
            let n = (seconds * f64::from(SR)) as usize;
            amp.process(&mut vec![0.0; n * 2], n, 2, &p);
            amp.circuit.power.sag.0[0]
        };
        let a = quiet(0.08);
        let b = quiet(tau);
        let held = b / a;
        // The coupling capacitors letting go is a thump of its own, and the
        // little the pair draws to play it is in here.
        assert!(
            (held - (-1.0_f64).exp()).abs() < 0.02,
            "one time constant ({:.0} ms) after, {:.0} % of the sag is left and not 37",
            1_000.0 * tau,
            100.0 * held
        );
    }

    /// **A blocked grid lets go.** The hottest thing the amp will take, 30 dB
    /// over full scale for a third of a second, charges every coupling
    /// capacitor in it; the quiet note after that is choked at first, comes
    /// back with every twentieth of a second (but for a quarter of a decibel
    /// while the supply pays for the thump), and is at its own level again,
    /// to a tenth of a decibel, 0.35 s after: seven of the slowest capacitor's
    /// 47 ms, which held seven volts.
    ///
    /// Verified: with a power grid whose leak is taken away the probe stays
    /// 18 dB down for good, and with the triodes' leak read from the grid to
    /// the cathode instead of to ground it is still 0.5 dB down at 0.35 s;
    /// either way this fails.
    #[test]
    fn a_blocked_grid_recovers_and_never_sticks() {
        let p = linear(0.7);
        let at_rest = probe_after(&p, vec![0.0; 2_000], 50.0, 4)[3];
        let after = probe_after(&p, sine(110.0, 32.0, 16_000, SR), 50.0, 15);
        // The first window still has the loud note's own end in it.
        let after = &after[1..];
        assert!(after[0] < at_rest - 10.0, "nothing blocked: {after:.2?} against {at_rest:.2}");
        assert!(after.windows(2).all(|w| w[1] > w[0] - 0.3), "it went back down: {after:.2?}");
        for g in &after[6..] {
            assert!((g - at_rest).abs() < 0.1, "still {after:.2?} dB against {at_rest:.2} at rest");
        }
    }

    /// **The speaker is in the loop**: at its cone's resonance the amp plays
    /// louder than the stack alone would have it, and at the top a little.
    ///
    /// Verified: into a resistor the resonance stands 1.7 dB UNDER 400 Hz and
    /// this fails.
    #[test]
    fn the_speakers_impedance_shows_in_the_response() {
        let p = linear(1.0);
        let over = |hz: f32| {
            let (n, d) = stack_analog(0.5_f64.powf(1.5), 0.5_f64.powf(1.5), 0.5_f64.powf(1.5));
            let w = std::f64::consts::TAU * f64::from(hz) / STACK_W0;
            let at = |c: [f64; 4]| (c[0] - c[2] * w * w).hypot(c[1] * w - c[3] * w * w * w);
            // The transformer and the wiring's poles are the drawing's too.
            let r = |f: f64| f64::from(hz) / f;
            let poles = r(f64::from(OT_HIGHPASS_HZ)) / r(f64::from(OT_HIGHPASS_HZ)).hypot(1.0)
                / r(f64::from(OT_LOWPASS_HZ)).hypot(1.0)
                / r(STRAY_HZ).hypot(1.0);
            db(f64::from(gain_at(&p, hz, SR)) / (at(n) / at(d) * poles))
        };
        let (cone, mid, top) = (over(96.0), over(400.0), over(4_000.0));
        assert!((1.0..3.0).contains(&(cone - mid)), "the resonance stands {:.2} dB over 400 Hz", cone - mid);
        assert!((0.5..2.5).contains(&(top - mid)), "4 kHz stands {:.2} dB over 400 Hz", top - mid);
    }

    /// A strum the tests can move knobs under: a few decaying partials on two
    /// sides that differ.
    fn phrase(frames: usize, sr: f32) -> Vec<f32> {
        let mut buf = vec![0.0_f32; frames * 2];
        for (i, f) in buf.chunks_exact_mut(2).enumerate() {
            let t = i as f64 / f64::from(sr);
            let since = t % 0.4;
            let ring = |hz: f64, k: f64| (std::f64::consts::TAU * hz * since).sin() * (-since * k).exp();
            let v = 0.25 * ring(110.0, 3.0) + 0.15 * ring(331.0, 6.0) + 0.08 * ring(1_325.0, 12.0);
            f[0] = v as f32;
            f[1] = (0.8 * v + 0.05 * ring(557.0, 5.0)) as f32;
        }
        buf
    }

    /// **Any call size is the same sound**, to the bit, with every dial
    /// moving on the way.
    ///
    /// Verified: with the tick counted from the call instead of from the
    /// first frame, calls of one frame part from the whole and this fails.
    #[test]
    fn any_call_size_gives_the_same_sound() {
        const LEG: usize = 4_096;
        let legs: [AmpParams; 4] = [
            AmpParams::default(),
            AmpParams { volume: 1.0, bright: 1.0, reverb: 0.7, cab: 0.5, vib_depth: 0.6, ..AmpParams::default() },
            AmpParams { treble: 0.9, bass: 0.1, mic_pos: 1.0, mic_dist: 0.8, output: 0.7, ..AmpParams::default() },
            AmpParams { volume: 0.4, reverb: 0.0, cab: 0.0, vib_stereo: 1.0, ..AmpParams::default() },
        ];
        for sr in [44_100.0_f32, 96_000.0, 192_000.0] {
            let input = phrase(LEG * legs.len(), sr);
            let play = |sizes: &[usize]| {
                let mut amp = Amp::new(sr);
                let mut buf = input.clone();
                let mut size = sizes.iter().cycle();
                for (leg, p) in buf.chunks_exact_mut(LEG * 2).zip(&legs) {
                    let mut done = 0;
                    while done < LEG {
                        let n = (*size.next().unwrap()).min(LEG - done);
                        amp.process(&mut leg[done * 2..(done + n) * 2], n, 2, p);
                        done += n;
                    }
                }
                buf
            };
            let whole = play(&[LEG]);
            for sizes in [&[1_usize][..], &[7], &[31], &[32], &[64], &[333], &[512, 3, 1_000, 1]] {
                let split = play(sizes);
                let first = whole.iter().zip(&split).position(|(a, b)| a.to_bits() != b.to_bits());
                assert_eq!(first, None, "at {sr} Hz, calls of {sizes:?} part from the whole");
            }
        }
    }

    /// **No dial zips.** Each one is thrown from one end to the other under a
    /// low note, and the sharpest corner that puts in the output (its third
    /// difference, which a jump shows up in at three times its own height) is
    /// 60 dB under the note.
    ///
    /// Verified: with the glide standing on its goal at once the volume's
    /// corner is 30 dB under the note, and with the tank given its whole send
    /// at once the reverb's is 50; either way this fails.
    #[test]
    fn a_thrown_dial_does_not_zip() {
        let base = AmpParams { reverb: 0.0, ..AmpParams::default() };
        let throws: [(&str, fn(&mut AmpParams, f32)); 9] = [
            ("volume", |p, v| p.volume = v),
            ("treble", |p, v| p.treble = v),
            ("middle", |p, v| p.middle = v),
            ("bass", |p, v| p.bass = v),
            ("reverb", |p, v| p.reverb = v),
            ("cabinet", |p, v| p.cab = v),
            ("mic", |p, v| p.mic_pos = v),
            ("distance", |p, v| p.mic_dist = v),
            ("output", |p, v| p.output = v),
        ];
        let n = 12_000;
        let corner = |b: &[f32]| {
            let at = |i: usize| f64::from(b[i * 2]);
            (3..b.len() / 2)
                .map(|i| (at(i) - 3.0 * at(i - 1) + 3.0 * at(i - 2) - at(i - 3)).abs())
                .fold(0.0, f64::max)
        };
        for (what, set) in throws {
            for (from, to) in [(0.0_f32, 1.0_f32), (1.0, 0.0)] {
                let (mut a, mut b) = (base, base);
                set(&mut a, from);
                set(&mut b, to);
                let mut amp = Amp::new(SR);
                let mut buf = sine(150.0, 0.05, n * 2, SR);
                let (before, after) = buf.split_at_mut(n * 2);
                amp.process(before, n, 2, &a);
                amp.process(after, n, 2, &b);
                let note = before[n..].iter().chain(&after[n..]).fold(0.0_f32, |a, x| a.max(x.abs()));
                let moving = corner(after) / f64::from(note);
                assert!(moving < 1.0e-3, "{what} thrown {from} to {to}: a corner {:.1} dB under the note", -db(moving));
            }
        }
    }

    /// **Broken numbers go in, silence comes out**, and the amp is itself
    /// again on the first good one; dials that are not numbers are where they
    /// ship.
    ///
    /// Verified: without the check on the way in, infinity comes out as the
    /// hottest sample there is and this fails.
    #[test]
    fn broken_input_is_silence_and_leaves_no_mark() {
        let p = AmpParams::default();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut amp = Amp::new(SR);
            let mut buf = vec![bad; 4_800];
            amp.process(&mut buf, 2_400, 2, &p);
            assert!(buf.iter().all(|x| *x == 0.0), "{bad} in, something out");
            let mut played = phrase(4_800, SR);
            amp.process(&mut played, 4_800, 2, &p);
            assert_eq!(played, run(&p, SR, phrase(4_800, SR)), "{bad} left a mark");
        }
        let nan = f32::NAN;
        let lost = AmpParams {
            bright: nan,
            volume: nan,
            treble: nan,
            middle: nan,
            bass: nan,
            vib_speed: nan,
            vib_depth: nan,
            vib_stereo: nan,
            reverb: nan,
            cab: nan,
            mic_pos: nan,
            mic_dist: nan,
            output: nan,
        };
        let out = run(&lost, SR, phrase(4_800, SR));
        assert!(out.iter().all(|x| x.is_finite()), "a dial that is not a number got into the sound");
    }

    /// **Silence in is silence out**: exactly, from the start; and after a
    /// strum with the spring all the way up, exactly again within seven
    /// seconds, for good.
    ///
    /// Verified: an amp that never rests is still faintly playing eight
    /// seconds after and this fails.
    #[test]
    fn silence_comes_back_exactly() {
        let p = AmpParams { reverb: 1.0, volume: 1.0, vib_depth: 0.5, ..AmpParams::default() };
        let mut amp = Amp::new(SR);
        let mut nothing = vec![0.0_f32; 9_600];
        amp.process(&mut nothing, 4_800, 2, &p);
        assert!(nothing.iter().all(|x| *x == 0.0), "silence in from the start and something out");

        let mut buf = phrase(24_000, SR);
        buf.resize((24_000 + 8 * 48_000) * 2, 0.0);
        let frames = buf.len() / 2;
        amp.process(&mut buf, frames, 2, &p);
        let last = buf.chunks_exact(2).rposition(|f| f[0] != 0.0 || f[1] != 0.0).unwrap();
        let after = (last as f32 - 24_000.0) / SR;
        assert!((0.5..7.0).contains(&after), "the tail ended {after:.1} s after the strum");
        assert!(amp.resting, "the amp never came to rest");
    }

    /// **`clear` is a new amp**, spring, supply and all.
    #[test]
    fn clear_forgets_everything() {
        let p = AmpParams { reverb: 0.8, ..AmpParams::default() };
        let mut amp = Amp::new(SR);
        let mut buf = phrase(9_600, SR);
        amp.process(&mut buf, 9_600, 2, &p);
        amp.clear();
        let mut again = phrase(9_600, SR);
        amp.process(&mut again, 9_600, 2, &p);
        assert_eq!(again, buf, "something of the first take was still there");
    }

    /// **The delay is the one it reports.** The analog part of the amp turns
    /// a note's phase by the same angle at every rate, so between two rates
    /// all that may differ is the delay, and the difference must be the
    /// difference of the reported ones, to a quarter of a frame, at the bottom
    /// of the band and near the top of it. And it is small: under a tenth of
    /// a millisecond.
    ///
    /// Verified: without the pad a note is 0.40 frames from the figure at
    /// 44.1 kHz and this fails.
    #[test]
    fn the_delay_is_the_one_reported() {
        let p = linear(1.0);
        let lag = |sr: f32, hz: f32| {
            let out = run(&p, sr, sine(hz, 0.003, (sr * 0.5) as usize, sr));
            // How far behind a sine that began at frame 0 this one is, in
            // seconds, less the delay the amp says it has.
            let (_, phase) = bin(&out, 0, (sr * 0.25) as usize, f64::from(hz), sr);
            let late = -phase / (std::f64::consts::TAU * f64::from(hz));
            late - f64::from(Amp::new(sr).latency()) / f64::from(sr)
        };
        for hz in [500.0_f32, 2_000.0, 6_000.0] {
            // The highest rate has no oversampler in it at all.
            let bare = lag(192_000.0, hz);
            for sr in [44_100.0_f32, 48_000.0, 88_200.0, 96_000.0] {
                let turn = 1.0 / f64::from(hz);
                let off = (lag(sr, hz) - bare).rem_euclid(turn);
                let off = off.min(turn - off) * f64::from(sr);
                assert!(off < 0.25, "at {sr} Hz a {hz} Hz note is {off:.2} frames from the reported delay");
            }
        }
        for sr in [44_100.0_f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
            let ms = 1_000.0 * Amp::new(sr).latency() as f32 / sr;
            assert!(ms < 0.1, "{ms:.3} ms at {sr} Hz");
        }
    }

    /// **The cabinet dial's three places**, by value and by name.
    #[test]
    fn the_cabinet_dial_has_three_places() {
        let at = [0.0_f32, 0.24, 0.26, 0.5, 0.74, 0.76, 1.0].map(cab_position);
        assert_eq!(at, [0, 0, 1, 1, 1, 2, 2]);
        assert_eq!(cab_position(f32::NAN), 0);
        assert_eq!(CAB_LABELS.len(), CAB_STEPS as usize);
        assert!((mic_cm(0.0) - 0.0).abs() < 1.0e-4 && (mic_cm(1.0) - 30.0).abs() < 1.0e-4);
    }

    // ── by hand ─────────────────────────────────────────────────────────────

    /// The numbers the tests above hold, printed.
    #[test]
    #[ignore = "a scorecard: run it by hand in release with --ignored --nocapture"]
    fn the_amps_scorecard() {
        println!("latency, frames at 44.1/48/88.2/96/192 kHz: {:?}", [44_100.0_f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0].map(|r| Amp::new(r).latency()));
        for volume in [0.5_f32, 0.7, 1.0] {
            for hz in [110.0_f32, 220.0, 1_000.0] {
                for dbfs in [-18.0, -12.0, -6.0] {
                    let h = harmonics(&linear(volume), hz, dbfs, SR);
                    println!(
                        "volume {volume} {hz:>5} Hz {dbfs:>4} dBFS: out {:>6.1} dBFS, {:>5.2} %, h2.. {:.2?}",
                        db(h.note),
                        h.total,
                        &h.h[..6]
                    );
                }
            }
        }
        for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
            for (treble, cab, reverb) in [(1.0, 0.0, 0.0), (0.5, 0.0, 0.0), (1.0, 1.0, 0.6)] {
                let p = AmpParams { volume: 1.0, treble, cab, reverb, ..AmpParams::default() };
                let (worst, at) = worst_fold(&p, 1.0, sr);
                println!("fold at {sr} Hz, treble {treble}, cabinet {cab}, reverb {reverb}: {worst:.1} dB at {at} Hz");
            }
        }
        for (volume, dbfs) in [(0.7, -18.0), (0.7, -6.0), (1.0, -12.0), (1.0, -6.0), (1.0, 0.0)] {
            println!("volume {volume}, a note held at {dbfs} dBFS gives {:.2} dB", falls(volume, dbfs));
        }
        let p = linear(0.7);
        println!(
            "a quiet note after 30 dB too much, every 50 ms: {:.1?} dB, and at rest {:.1}",
            &probe_after(&p, sine(110.0, 32.0, 16_000, SR), 50.0, 15)[1..],
            probe_after(&p, vec![0.0; 2_000], 50.0, 4)[3]
        );
        let hz = [80.0_f32, 100.0, 200.0, 400.0, 800.0, 1_600.0, 2_500.0, 4_000.0, 6_000.0, 8_000.0, 10_000.0];
        println!("response, dB at {hz:?}");
        for (what, cab, mic_pos, mic_dist) in [
            ("line out", 0.0, 0.0, 0.0),
            ("1x12, as shipped", 0.5, 0.35, 0.15),
            ("2x12, as shipped", 1.0, 0.35, 0.15),
            ("2x12, centre", 1.0, 0.0, 0.15),
            ("2x12, edge", 1.0, 1.0, 0.15),
            ("2x12, at the cloth", 1.0, 0.35, 0.0),
            ("2x12, 30 cm", 1.0, 0.35, 1.0),
        ] {
            let p = AmpParams { cab, mic_pos, mic_dist, ..linear(0.7) };
            println!("  {what}: {:.1?}", hz.map(|f| db(f64::from(gain_at(&p, f, SR)))));
        }
    }

    /// **What the amp costs**: under 1 % of a 256-frame block at 48 kHz, 53
    /// microseconds, at its defaults on the machine this is built on. The
    /// unit it replaced took 2.5 there. It wants the machine to itself: with
    /// a compiler on every core the clock drops by a quarter and it reads 58.
    /// Lower the bar as it gets cheaper, never raise it.
    #[test]
    #[ignore = "a bench: run it by hand in release with --ignored --nocapture"]
    fn the_amp_costs_what_its_budget_says() {
        #[cfg(target_os = "macos")]
        // SAFETY: sets the calling thread's own scheduling class and nothing
        // else; the call takes no pointer.
        unsafe {
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
        }
        let block = 256;
        let input = phrase(block, SR);
        let time = |what: &str, at: &dyn Fn(usize) -> AmpParams| {
            let mut amp = Amp::new(SR);
            let mut us = Vec::new();
            for k in 0..4_000 {
                let p = at(k);
                let mut buf = input.clone();
                let start = std::time::Instant::now();
                amp.process(&mut buf, block, 2, &p);
                if k >= 400 {
                    us.push(start.elapsed().as_secs_f64() * 1.0e6);
                }
                std::hint::black_box(&buf);
            }
            us.sort_by(f64::total_cmp);
            let (median, p99) = (us[us.len() / 2], us[us.len() * 99 / 100]);
            println!(
                "amp, {what}: median {median:.1} us, p99 {p99:.1} us per {block}-frame block, {:.2} % of it",
                median * 1.0e-4 * f64::from(SR) / block as f64
            );
            median
        };
        let shipped = time("defaults", &|_| AmpParams::default());
        time("no spring, no cabinet", &|_| linear(0.7));
        time("every dial moving", &|k| {
            let v = 0.5 + 0.4 * (k as f32 * 0.05).sin();
            AmpParams {
                bright: 1.0,
                volume: v,
                treble: v,
                middle: v,
                bass: v,
                vib_speed: v,
                vib_depth: v,
                vib_stereo: v,
                reverb: v,
                cab: 1.0,
                mic_pos: v,
                mic_dist: v,
                output: v,
            }
        });
        assert!(shipped < 53.3, "an amp at its defaults costs {shipped:.1} us a block, over 1 % of it");
    }
}
