//! Tangent Verb's kernel: rooms, halls, domes, plates, springs, gates and
//! reverses out of one engine.
//!
//! What it is, why it is built this way and every number in it are in
//! `docs/design/verb.md`; the tests at the end of this file are that page's
//! laws. In one breath: everything that goes in is written to one stereo
//! ring, read at a list of places, smeared by a diffuser with no feedback in
//! it, and either heard as it is or fed to a tank of sixteen lines whose
//! losses are solved so that the tail lasts what TIME says. Springs have a
//! core of their own beside it.
//!
//! ```text
//! in -> MIX's wet share -> LOW CUT -> DRIVE -> CHIRP (Plate) -> SEND RING
//! SEND RING -> taps -> a pole on each of 8 channels -> DIFFUSER, 3 stages
//!    DIFFUSER -> after stage 1: the first bounces  -> ears
//!             -> after stage 3: the diffuse part   -> ears
//!             -> TANK, 16 lines (Room, Hall, Dome, Plate) -> ears
//! SEND RING -> SPRINGS, 3 coils (Spring) -> ears
//! ears -> sum and difference -> top, warmth, WIDTH -> + dry x MIX's dry share
//! ```
//!
//! The dry sound is never delayed, filtered or multiplied by anything but
//! MIX. The wet is one chunk of 32 inner frames late, whatever the buffer.

use std::f64::consts::{PI, TAU};
use std::sync::LazyLock;

// ── the settings ────────────────────────────────────────────────────────────

/// The categories, in the order of CATEGORY's steps: step `i` stands at `i / 6`.
pub const KIND_LABELS: [&str; 7] = ["Room", "Hall", "Dome", "Plate", "Spring", "Gated", "Reverse"];

pub const ROOM: usize = 0;
pub const HALL: usize = 1;
pub const DOME: usize = 2;
pub const PLATE: usize = 3;
pub const SPRING: usize = 4;
pub const GATED: usize = 5;
pub const REVERSE: usize = 6;

/// Every dial, 0 to 1, in the order of its id. The default is the fresh bay
/// and the preset "Sitting Room": one plain room at home, heard a little.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct VerbParams {
    /// The category: step `i` of seven stands at `i / 6`.
    pub kind: f32,
    pub time: f32,
    pub size: f32,
    pub predelay: f32,
    pub tone: f32,
    pub bass: f32,
    pub low_cut: f32,
    pub distance: f32,
    pub echo: f32,
    pub chirp: f32,
    pub shape: f32,
    pub edge: f32,
    pub drive: f32,
    pub motion: f32,
    pub width: f32,
    pub mix: f32,
}

impl Default for VerbParams {
    fn default() -> Self {
        Self {
            kind: 0.0,
            time: 0.5,
            size: 0.5,
            predelay: 0.2,
            tone: 0.5,
            bass: 0.5,
            low_cut: 0.4,
            distance: 0.4,
            echo: 0.35,
            chirp: 0.5,
            shape: 0.5,
            edge: 0.4,
            drive: 0.0,
            motion: 0.0,
            width: 0.8,
            mix: 0.25,
        }
    }
}

impl VerbParams {
    /// The dial with this id, or `None` past the last.
    pub fn dial_mut(&mut self, id: u32) -> Option<&mut f32> {
        Some(match id {
            0 => &mut self.kind,
            1 => &mut self.time,
            2 => &mut self.size,
            3 => &mut self.predelay,
            4 => &mut self.tone,
            5 => &mut self.bass,
            6 => &mut self.low_cut,
            7 => &mut self.distance,
            8 => &mut self.echo,
            9 => &mut self.chirp,
            10 => &mut self.shape,
            11 => &mut self.edge,
            12 => &mut self.drive,
            13 => &mut self.motion,
            14 => &mut self.width,
            15 => &mut self.mix,
            _ => return None,
        })
    }

    /// From dial positions in the order of the ids; what a short list leaves
    /// out stands where a fresh bay has it.
    pub fn from_values(values: &[f32]) -> Self {
        let mut p = Self::default();
        for (id, v) in values.iter().enumerate() {
            if let Some(dial) = p.dial_mut(id as u32) {
                *dial = *v;
            }
        }
        p
    }

    /// What the engine works with: every dial a number from 0 to 1, and the
    /// category on its step.
    fn washed(&self) -> Self {
        let (mut p, rest) = (*self, Self::default());
        for id in 0..16 {
            let mut rest = rest;
            if let (Some(v), Some(rest)) = (p.dial_mut(id), rest.dial_mut(id)) {
                *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { *rest };
            }
        }
        p.kind = kind_of(p.kind) as f32 / 6.0;
        p
    }
}

// ── what the dials map to ───────────────────────────────────────────────────

/// The category a position of dial 0 stands for, an index into [`KIND_LABELS`].
pub fn kind_of(v: f32) -> usize {
    (v.clamp(0.0, 1.0) * 6.0).round() as usize
}

/// TIME at noon, seconds, category by category.
pub const TIME_NOON: [f32; 7] = [0.7, 2.0, 5.0, 2.0, 2.0, 0.25, 0.5];
/// SIZE at noon: metres, and in the Spring milliseconds of one trip.
pub const SIZE_NOON: [f32; 7] = [7.0, 40.0, 25.0, 2.0, 35.0, 10.0, 15.0];
/// TONE at noon, Hz.
pub const TONE_NOON: [f32; 7] = [7_000.0, 6_000.0, 3_500.0, 8_000.0, 2_600.0, 6_500.0, 5_000.0];

/// TIME, seconds: the tail's 60 dB, or how long a gate stands open or a
/// swell takes.
pub fn time_s(kind: usize, v: f32) -> f32 {
    TIME_NOON[kind] * 16f32.powf(v - 0.5)
}

/// SIZE as it reads: metres, and in the Spring milliseconds of one trip.
pub fn size_at(kind: usize, v: f32) -> f32 {
    SIZE_NOON[kind] * 8f32.powf(v - 0.5)
}

/// PRE-DELAY, seconds.
pub fn predelay_s(v: f32) -> f32 {
    0.2 * v * v
}

/// TONE, Hz: a quarter of noon at 0, and at 1 four times it or 20 kHz,
/// whichever is less.
pub fn tone_hz(kind: usize, v: f32) -> f32 {
    let (noon, v) = (TONE_NOON[kind], 2.0 * v - 1.0);
    noon * if v < 0.0 { 4.0 } else { (20_000.0 / noon).min(4.0) }.powf(v)
}

/// BASS where there is a tail: how many times longer the bottom lasts.
pub fn bass_at(v: f32) -> f32 {
    4f32.powf(v - 0.5)
}

/// BASS in Gated and Reverse, which have no decay to lengthen: a shelf under
/// 300 Hz, dB.
pub fn bass_db(v: f32) -> f32 {
    12.0 * (v - 0.5)
}

/// LOW CUT, Hz, or `None` at the bottom of its travel: off.
pub fn low_cut_hz(v: f32) -> Option<f32> {
    (v > 0.0).then(|| 20.0 * 40f32.powf(v))
}

/// SHAPE, dB: which way a gate leans while it is open, and everywhere else
/// how far a reverse rises.
pub fn shape_db(kind: usize, v: f32) -> f32 {
    if kind == GATED {
        48.0 * (v - 0.5)
    } else {
        6.0 + 48.0 * v
    }
}

/// EDGE, seconds: how long the gate takes to shut, or the swell to break.
pub fn edge_s(v: f32) -> f32 {
    0.002 * 250f32.powf(v)
}

/// What MIX multiplies the dry and the wet by. Up to noon the dry is
/// untouched, and past it the wet is whole.
pub fn mix_gains(v: f32) -> (f32, f32) {
    let g = |x: f32| (2.0 * x).min(1.0).powi(2);
    (g(1.0 - v), g(v))
}

/// MIX as it reads: the wet's share of the two.
pub fn mix_share(v: f32) -> f32 {
    let (dry, wet) = mix_gains(v);
    wet / (wet + dry)
}

// ── the engine's small parts ────────────────────────────────────────────────

/// Frames the engine works on at a time, at its inner rate (44.1 or 48 kHz).
/// The reverb is this much late and nothing else is: the dry sound is not.
const C: usize = 32;
/// Frames in front of every ring that mirror its end, so that no read wraps.
const G: usize = C + 8;
const LINES: usize = 16;
const CH: usize = 8;
const TAPS: usize = 192;
/// Fours of taps: every channel may have one that is not full.
const FOURS: usize = TAPS / 4 + CH;
/// Chunks a change of places (sizes, taps, category) takes: 32 ms at 48 kHz.
const FADE: usize = 48;

type Row = [f32; C];
type Win = [f32; C + 8];
static NOTHING: Win = [0.0; C + 8];
/// How far through a chunk each of its frames is.
static RAMP: Row = {
    let mut r = [0.0; C];
    let mut t = 0;
    while t < C {
        r[t] = t as f32 / C as f32;
        t += 1;
    }
    r
};

#[inline(always)]
fn row(w: &[f32]) -> &Row {
    w[..C].try_into().unwrap()
}
/// `a` fading into `b`, from `w0` on.
#[inline(always)]
fn fade_to(a: &Row, b: &Row, w0: f32) -> Row {
    std::array::from_fn(|t| a[t] + (b[t] - a[t]) * (w0 + (1.0 / FADE as f32) * RAMP[t]))
}

#[inline(always)]
fn mla(a: f32, b: f32, c: f32) -> f32 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// A delay line written a chunk at a time. Emptying it is a few hundred
/// bytes, whatever its length: before its first lap it answers with silence
/// for anything older than its start.
struct Ring {
    buf: Vec<f32>,
    len: usize,
    head: usize,
    lap: bool,
}

impl Ring {
    fn new(longest: usize) -> Self {
        let len = (longest + 2 * C).div_ceil(C) * C;
        let mut buf = vec![0.0; G + len + 8];
        // Fresh memory is only a promise until it is written to. Kept here,
        // where nobody is waiting, and not on the audio thread.
        std::hint::black_box(&mut buf[..]).fill(0.0);
        Self { buf, len, head: 0, lap: false }
    }
    #[inline(always)]
    fn put(&mut self, x: &Row) {
        let at = G + self.head;
        self.buf[at..at + C].copy_from_slice(x);
        if self.head + C == self.len {
            let len = self.len;
            self.buf.copy_within(len..len + G, 0);
        }
    }
    #[inline(always)]
    fn step(&mut self) {
        self.head += C;
        if self.head == self.len {
            self.head = 0;
            self.lap = true;
        }
    }
    /// The window that starts `back` frames before this chunk's first.
    #[inline(always)]
    fn win(&self, back: usize) -> &Win {
        let s = self.head + G;
        let at = if back <= s {
            s - back
        } else if self.lap {
            s + self.len - back
        } else {
            return &NOTHING;
        };
        self.buf[at..at + C + 8].try_into().unwrap()
    }
    fn clear(&mut self) {
        self.head = 0;
        self.lap = false;
        self.buf[..G].fill(0.0);
    }
}

/// Six point Lagrange, nodes at delays -2..=3 round the whole part.
#[inline]
fn six(mu: f32) -> [f32; 6] {
    let (a, b, c, d, e, f) = (mu + 2.0, mu + 1.0, mu, mu - 1.0, mu - 2.0, mu - 3.0);
    // In the order the window is read: oldest (node 3) first.
    [
        a * b * c * d * e / 120.0,
        a * b * c * d * f / -24.0,
        a * b * c * e * f / 12.0,
        a * b * d * e * f / -12.0,
        a * c * d * e * f / 24.0,
        b * c * d * e * f / -120.0,
    ]
}

/// One line read at a place that drifts from `d0` to `d1` over the chunk.
#[inline(always)]
fn drift(r: &Ring, d0: f32, d1: f32, out: &mut Row) {
    let n = d0.floor();
    let (c0, c1) = (six(d0 - n), six(d1 - n));
    let w = r.win(n as usize + 3);
    // The weights at the chunk's start, and what they gain by its end.
    let dc: [f32; 6] = std::array::from_fn(|i| c1[i] - c0[i]);
    for t in 0..C {
        let mut y = c0[0] * w[t];
        let mut z = dc[0] * w[t];
        for i in 1..6 {
            y = mla(c0[i], w[t + i], y);
            z = mla(dc[i], w[t + i], z);
        }
        out[t] = mla(z, RAMP[t], y);
    }
}

#[inline(always)]
fn butterfly(a: [f32; 8]) -> [f32; 8] {
    let b = [a[0] + a[1], a[0] - a[1], a[2] + a[3], a[2] - a[3], a[4] + a[5], a[4] - a[5], a[6] + a[7], a[6] - a[7]];
    let c = [b[0] + b[2], b[1] + b[3], b[0] - b[2], b[1] - b[3], b[4] + b[6], b[5] + b[7], b[4] - b[6], b[5] - b[7]];
    [c[0] + c[4], c[1] + c[5], c[2] + c[6], c[3] + c[7], c[0] - c[4], c[1] - c[5], c[2] - c[6], c[3] - c[7]]
}
const EIGHTH: f32 = 0.353_553_39;

/// Eight rows through a Hadamard matrix, scaled to keep their energy.
#[inline(always)]
fn h8(x: &[&Row; 8], out: &mut [Row; 8]) {
    for t in 0..C {
        let y = butterfly([x[0][t], x[1][t], x[2][t], x[3][t], x[4][t], x[5][t], x[6][t], x[7][t]]);
        for i in 0..8 {
            out[i][t] = y[i] * EIGHTH;
        }
    }
}

/// Two fours, each through its own: the sides stay apart.
#[inline(always)]
fn h4x2(x: &[&Row; 8], out: &mut [Row; 8]) {
    for t in 0..C {
        for k in [0, 4] {
            let (a, b, c, d) = (x[k][t], x[k + 1][t], x[k + 2][t], x[k + 3][t]);
            let (p, q, r, s) = (a + b, a - b, c + d, c - d);
            out[k][t] = (p + r) * 0.5;
            out[k + 1][t] = (q + s) * 0.5;
            out[k + 2][t] = (p - r) * 0.5;
            out[k + 3][t] = (q - s) * 0.5;
        }
    }
}

/// Four rows of four frames turned into four frames of four rows, or back.
#[inline(always)]
fn turn(a: [f32; 4], b: [f32; 4], c: [f32; 4], d: [f32; 4]) -> [[f32; 4]; 4] {
    let (p, q) = ([a[0], b[0], a[1], b[1]], [a[2], b[2], a[3], b[3]]);
    let (r, s) = ([c[0], d[0], c[1], d[1]], [c[2], d[2], c[3], d[3]]);
    [[p[0], p[1], r[0], r[1]], [p[2], p[3], r[2], r[3]], [q[0], q[1], s[0], s[1]], [q[2], q[3], s[2], s[3]]]
}

/// A coefficient at the chunk's start and what it gains each frame.
#[inline(always)]
fn way(from: &[f32], to: &[f32]) -> ([f32; 4], [f32; 4]) {
    let a: [f32; 4] = from.try_into().unwrap();
    let b: [f32; 4] = to.try_into().unwrap();
    (a, std::array::from_fn(|i| (b[i] - a[i]) * (1.0 / C as f32)))
}

/// `y = k0 h + k1 l`, where `h` is a one pole of the input and `l` a one pole
/// of `h`: four lines side by side. `M`: the settings are on their way, and
/// are drawn across the chunk instead of stepping at its edge.
#[inline(always)]
fn poles4<const M: bool>(x: [&Row; 4], out: &mut [Row], ah: (&[f32], &[f32]), al: f32, k0: (&[f32], &[f32]), k1: (&[f32], &[f32]), h: &mut [f32], l: &mut [f32]) {
    let out: &mut [Row; 4] = out.try_into().unwrap();
    let ((mut ah, da), (mut k0, d0), (mut k1, d1)) = (way(ah.0, ah.1), way(k0.0, k0.1), way(k1.0, k1.1));
    let mut hs: [f32; 4] = (&*h).try_into().unwrap();
    let mut ls: [f32; 4] = (&*l).try_into().unwrap();
    let four = |r: &Row, t: usize| -> [f32; 4] { [r[t], r[t + 1], r[t + 2], r[t + 3]] };
    let mut t = 0;
    while t < C {
        let mut f = turn(four(x[0], t), four(x[1], t), four(x[2], t), four(x[3], t));
        for v in f.iter_mut() {
            for i in 0..4 {
                if M {
                    ah[i] += da[i];
                    k0[i] += d0[i];
                    k1[i] += d1[i];
                }
                hs[i] = mla(ah[i], v[i] - hs[i], hs[i]);
                ls[i] = mla(al, hs[i] - ls[i], ls[i]);
                v[i] = mla(k1[i], ls[i], k0[i] * hs[i]);
            }
        }
        let b = turn(f[0], f[1], f[2], f[3]);
        for i in 0..4 {
            out[i][t..t + 4].copy_from_slice(&b[i]);
        }
        t += 4;
    }
    h.copy_from_slice(&hs);
    l.copy_from_slice(&ls);
}

// ── the settings and the seven categories ──

/// What a category is, in numbers. Times in seconds, places at SIZE noon.
#[derive(Clone, Copy)]
struct Kind {
    /// How much longer the bottom rings than the middle with BASS at noon.
    bass: f64,
    /// Shortest and longest line.
    lines: (f64, f64),
    /// The three stages of the diffuser: the longest wait in each.
    diff: [f64; 3],
    /// SIZE moves lines and diffuser by 8^(this * (v - 0.5)).
    grow: f64,
    /// The last butterfly between the two halves of the tank: 45 degrees is
    /// one tank, a few are two that leak.
    couple: f64,
    /// The top of the wet sound, and the shelf under 300 Hz, in dB.
    top: f64,
    warm: f64,
    /// Deepest drift of a line with MOTION full, seconds.
    drift: f64,
    /// Seed of the lengths and their order, the least coloured of a few dozen tried.
    seed: u64,
    /// Measured with pink noise so that every category is as loud, dB.
    trim: f64,
}

const KINDS: [Kind; 7] = [
    Kind { bass: 1.00, lines: (0.0290, 0.0730), diff: [0.0023, 0.0067, 0.0170], grow: 0.45, couple: 45.0, top: 12000.0, warm: 1.0, drift: 0.00055, seed: 6, trim: 1.5 },
    Kind { bass: 1.12, lines: (0.0670, 0.1630), diff: [0.0037, 0.0127, 0.0350], grow: 0.45, couple: 45.0, top: 10000.0, warm: 1.5, drift: 0.00080, seed: 30, trim: 2.0 },
    Kind { bass: 0.92, lines: (0.0730, 0.1990), diff: [0.0043, 0.0150, 0.0430], grow: 0.45, couple: 14.0, top: 9000.0, warm: 1.0, drift: 0.00080, seed: 1, trim: 2.3 },
    Kind { bass: 1.25, lines: (0.0470, 0.1270), diff: [0.0019, 0.0067, 0.0190], grow: 0.45, couple: 45.0, top: 10500.0, warm: 0.5, drift: 0.00075, seed: 2, trim: 0.6 },
    Kind { bass: 1.00, lines: (0.0230, 0.0610), diff: [0.0013, 0.0041, 0.0097], grow: 0.45, couple: 45.0, top: 9000.0, warm: 0.0, drift: 0.00075, seed: 1, trim: 3.6 },
    Kind { bass: 1.00, lines: (0.0230, 0.0610), diff: [0.0, 0.0, 0.0], grow: 0.50, couple: 45.0, top: 12000.0, warm: 1.0, drift: 0.0, seed: 1, trim: 0.2 },
    Kind { bass: 1.00, lines: (0.0230, 0.0610), diff: [0.0, 0.0, 0.0], grow: 0.50, couple: 45.0, top: 12000.0, warm: 0.5, drift: 0.0, seed: 1, trim: 0.6 },
];
/// Gain of a tap of each of the plate's three clusters: 1, 0.7 and 0.4 of the
/// first, and all of them together one unit of power a side.
const PLATE_CLUSTER: [f64; 3] = [0.38925, 0.27247, 0.15570];

/// The longest wait each stage of the diffuser may have, seconds.
const DIFF_MAX: [f64; 3] = [0.011, 0.030, 0.076];
const SEND_MAX_S: f64 = 2.75;

/// Two to the `x`, to about one part in ten million: what a moving dial costs
/// is mostly this, so it is not the library's.
#[inline(always)]
fn two_to(x: f64) -> f64 {
    let x = x.clamp(-120.0, 120.0);
    let n = x.round();
    let f = (x - n) * std::f64::consts::LN_2;
    let p = 1.0 + f * (1.0 + f * (0.5 + f * (1.0 / 6.0 + f * (1.0 / 24.0 + f * (1.0 / 120.0 + f * (1.0 / 720.0))))));
    p * f64::from_bits(((n as i64 + 1023) as u64) << 52)
}
/// Ten to the `x`.
#[inline(always)]
fn ten_to(x: f64) -> f64 {
    two_to(x * std::f64::consts::LOG2_10)
}

/// A small generator for the tables, which are worked out once, when the unit is built.
#[derive(Clone)]
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 { (self.next() >> 11) as f64 / (1u64 << 53) as f64 }
    fn shuffle(&mut self, v: &mut [usize]) {
        for i in (1..v.len()).rev() {
            v.swap(i, (self.next() % (i as u64 + 1)) as usize);
        }
    }
    fn normal(&mut self) -> f64 { (-2.0 * self.unit().max(1e-300).ln()).sqrt() * (TAU * self.unit()).cos() }
}

/// The signs the lines are written with. They cost nothing, and they keep the
/// ears' pickups from lining up with the rows of the matrix. One set for every
/// category: a sign cannot slide, so a set each would tick when they change.
const SIGN: [f32; LINES] = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0, 1.0, -1.0];

/// A tank's constants. Which lines each ear hears, and with what sign, is the
/// same for all: odd lines on the way, even ones at their ends, and right is
/// left with lines 4 to 7 of each half turned over.
#[derive(Clone)]
struct Tables {
    /// Where each line sits between the shortest and the longest.
    place: [f64; LINES],
    diff: [[f64; CH]; 3],
    /// How far along its line the pickup sits: 1 is the far end.
    heard: [f64; LINES],
}

fn tables(kind: usize, seed: u64) -> Tables {
    let mut r = Rng(seed.wrapping_mul(0x51ED_270B) ^ (kind as u64) << 40);
    let mut order: Vec<usize> = (0..LINES).collect();
    r.shuffle(&mut order);
    let place = std::array::from_fn(|i| {
        if kind == DOME {
            // Two tanks: the main space short, the one that answers long.
            let j = (i % 8) as f64;
            (j + 0.5 + 0.7 * (r.unit() - 0.5)) / 8.0
        } else {
            (order[i] as f64 + 0.5 + 0.7 * (r.unit() - 0.5)) / LINES as f64
        }
    });
    let diff = std::array::from_fn(|_| {
        let mut v: Vec<usize> = (0..CH).collect();
        r.shuffle(&mut v);
        std::array::from_fn(|i| (v[i] as f64 + if v[i] == 0 { 0.0 } else { 0.8 * (r.unit() - 0.5) }) / 7.4)
    });
    let mut spots: Vec<usize> = (0..8).collect();
    r.shuffle(&mut spots);
    let heard = std::array::from_fn(|i| if i % 2 == 0 { 1.0 } else { 0.10 + 0.75 * (spots[i / 2] as f64 + 0.8 * (r.unit() - 0.5)) / 7.5 });
    Tables { place, diff, heard }
}

/// One reflection of a box: how long after the straight sound, how loud, from
/// the left or not, and off how many walls.
#[derive(Clone, Copy)]
struct Bounce { t: f64, g: f64, left: bool, order: usize }

/// The strongest reflections in a box, by its mirror images: worked out once.
fn bounces(dim: [f64; 3], src: [f64; 3], ear: [f64; 3], keep: usize, first: f64, gap: f64, seed: u64) -> Vec<Bounce> {
    let mut r = Rng(seed);
    let dist = |p: [f64; 3]| (0..3).map(|i| (p[i] - ear[i]).powi(2)).sum::<f64>().sqrt();
    let straight = dist(src);
    let mut all = vec![];
    for a in -2i32..=2 {
        for b in -2i32..=2 {
            for c in -2i32..=2 {
                let order = (a.abs() + b.abs() + c.abs()) as usize;
                if order == 0 || order > 3 {
                    continue;
                }
                let m = |n: i32, d: f64, s: f64| if n.rem_euclid(2) == 0 { f64::from(n) * d + s } else { f64::from(n + 1) * d - s };
                let p = [m(a, dim[0], src[0]), m(b, dim[1], src[1]), m(c, dim[2], src[2])];
                let far = dist(p);
                all.push(Bounce { t: (far - straight) / 343.0 * (1.0 + 0.05 * (r.unit() - 0.5)), g: straight.max(1.0) / far * 0.82f64.powi(order as i32), left: p[0] < ear[0], order });
            }
        }
    }
    all.sort_by(|x, y| y.g.total_cmp(&x.g));
    let mut out: Vec<Bounce> = vec![];
    for b in all {
        if b.t > first && out.len() < keep && out.iter().all(|o| (o.t - b.t).abs() > gap) {
            out.push(b);
        }
    }
    out
}

/// The taps as they are thought of, before they are put in fours.
struct Taps {
    n: usize,
    ch: [u8; TAPS],
    src: [u8; TAPS],
    at: [u32; TAPS],
    gain: [f32; TAPS],
}

/// Every place sound is read from. Places cannot slide, so they are faded.
#[derive(Clone)]
struct Shape {
    /// Taps in fours that go to one channel, so that four cost less than
    /// twice what one does.
    n: usize,
    ch: [u8; FOURS],
    src: [[u8; 4]; FOURS],
    at: [[u32; 4]; FOURS],
    gain: [[f32; 4]; FOURS],
    farthest: u32,
    diff: [[u32; CH]; 3],
    line: [u32; LINES],
    /// Where a line is heard, when that is not its end, and the loss so far.
    hear: [u32; LINES],
    part: [f32; LINES],
    trip: [u32; 3],
    pre: u32,
}

/// Everything that can slide.
const E1: usize = 0;
const E3: usize = 1;
const FEED: usize = 2;
const OUT_A: usize = 3;
const OUT_B: usize = 4;
const SPRING_IN: usize = 5;
const SPRING_OUT: usize = 6;
const CHIRPED: usize = 7;
const WIDTH: usize = 8;
const SEND: usize = 10;
const DRY: usize = 11;
const PUSH: usize = 12;
const HOLD: usize = 13;
const DEPTH: usize = 14;
const GLIDES: usize = 16;

#[derive(Clone)]
struct Goal {
    glide: [f32; GLIDES],
    couple: (f32, f32),
    /// What each half of the tank is fed: the Dome's second space, nothing.
    door: (f32, f32),
    /// The tank's losses: top pole, middle gain, what the bottom adds.
    ah: [f32; LINES],
    k0: [f32; LINES],
    k1: [f32; LINES],
    /// One pole a channel ahead of the diffuser, and what is made of it.
    ca: [f32; CH],
    c0: [f32; CH],
    c1: [f32; CH],
    /// LOW CUT on both sides; and the way out, on the sum and the difference.
    way_in: Coefs,
    way_out: Coefs,
    /// The plate's chirp.
    bend: [f32; 32],
    /// The springs' own losses and the coefficient of their chirp.
    sh: [f32; 3],
    s0: [f32; 3],
    s1: [f32; 3],
    chirp: f32,
}

/// The part of a line's losses that every line shares.
struct Loss {
    /// Cosines of the frequency where the decay is half as long, and of 700 Hz.
    half: f64,
    mid: f64,
    /// The bottom's one pole, as it is at 700 Hz.
    lr: f64,
    ll: f64,
    a: f64,
    /// 3 log2(10) over the decay, in the middle and at the bottom.
    rate: f64,
    low: f64,
}

impl Loss {
    fn new(t60: f64, low: f64, half: f64, al: f64, fs: f64) -> Self {
        let mid = (TAU * 700.0 / fs).cos();
        let sin = (TAU * 700.0 / fs).sin();
        // L = al / (1 - (1 - al) e^-jw)
        let (re, im) = (1.0 - (1.0 - al) * mid, (1.0 - al) * sin);
        let d = re * re + im * im;
        let (lr, li) = (al * re / d, -al * im / d);
        let k = 3.0 * std::f64::consts::LOG2_10;
        Self { half: (TAU * half.min(0.47 * fs) / fs).cos(), mid, lr, ll: lr * lr + li * li, a: (1.0 - lr).powi(2) + li * li, rate: k / t60, low: k / low }
    }
    /// What a line of `m` seconds must lose: exact at the half-decay
    /// frequency (where it may take `m_half`), at 700 Hz, and at the bottom.
    #[inline(always)]
    fn of(&self, m: f64, m_half: f64) -> (f64, f64, f64) {
        let g2 = two_to(-2.0 * self.rate * (2.0 * m_half - m)).min(0.999_999_9);
        let b = 1.0 - g2 * self.half;
        let p = ((b - (b * b - (1.0 - g2).powi(2)).max(0.0).sqrt()) / (1.0 - g2)).clamp(0.0, 0.9995);
        let q2 = two_to(-2.0 * self.rate * m) * (1.0 - 2.0 * p * self.mid + p * p) / (1.0 - p).powi(2);
        let gl = two_to(-self.low * m).min(0.99995);
        let bb = gl * (self.lr - self.ll);
        let cc = gl * gl * self.ll - q2;
        let gm = ((-bb + (bb * bb - self.a * cc).max(0.0).sqrt()) / self.a).min(0.99995);
        (1.0 - p, gm, gl - gm)
    }
}

const LOW_HZ: f64 = 160.0;

struct Bounced { left: Vec<Bounce>, right: Vec<Bounce> }

/// The boxes of Room, Hall and Dome: worked out when the first unit is
/// built, on the thread that loads it.
static WALLS: LazyLock<[Bounced; 3]> = LazyLock::new(|| {
    let b = |dim: [f64; 3], sx: f64, sy: f64, ey: f64, h: f64, keep, first, gap, seed| {
        let ear = [dim[0] * 0.47, dim[1] * ey, dim[2] * h];
        let l = [dim[0] * (0.5 - sx), dim[1] * sy, dim[2] * h * 1.07];
        let r = [dim[0] * (0.5 + sx * 1.05), dim[1] * sy, dim[2] * h * 1.07];
        Bounced { left: bounces(dim, l, ear, keep, first, gap, seed), right: bounces(dim, r, ear, keep, first, gap, seed + 1) }
    };
    [
        b([5.6, 7.0, 2.9], 0.17, 0.72, 0.36, 0.43, 12, 0.0, 0.00045, 7),
        b([19.0, 40.0, 14.0], 0.20, 0.80, 0.40, 0.18, 12, 0.008, 0.0016, 11),
        b([25.0, 25.0, 31.0], 0.18, 0.70, 0.33, 0.06, 8, 0.012, 0.0040, 17),
    ]
});

/// One walk round the Dome's wall, seconds, at this share of SIZE's noon.
fn dome_round_s(metres: f64) -> f64 { PI * f64::from(SIZE_NOON[DOME]) * metres / 343.0 }
/// The walks after which the Dome's sound comes back, and how loud.
const DOME_RETURNS: [(f64, f64); 3] = [(1.0, 1.0), (2.0, 0.5), (3.0, 0.22)];

/// Sections in each of the eight parts of a trip down a spring.
const PART: usize = 17;
const PARTS: usize = 8;
const SPRING_LANES: usize = 6 * PARTS;
const TRIPS: [f64; 3] = [0.917, 1.0, 1.127];
const SPRING_LINE: usize = 1024;

/// One tap of a finite tail: where in the whole it stands, its sign, and the
/// channel that carries it.
#[derive(Clone, Copy)]
struct Cell { x: f64, sign: f64, ch: usize }
const CELLS: usize = 160;
fn cells(kind: usize) -> [Cell; CELLS] {
    let mut r = Rng(0xA5A5_1234 + kind as u64);
    std::array::from_fn(|i| {
        let x = (i as f64 + 0.5 + 0.85 * (r.unit() - 0.5)) / CELLS as f64;
        let sign = if r.next() & 1 == 0 { -1.0 } else { 1.0 };
        // Four channels carry any one stretch of time, a sliding set of the
        // eight; the later ones are the brighter in reverse and the darker in
        // a gate.
        let base = (x * 5.0 + r.unit() * 4.0) as usize;
        Cell { x, sign, ch: [0, 4, 1, 5, 2, 6, 3, 7][base.min(7)] }
    })
}

struct Plan {
    fs: f64,
    cells: [[Cell; CELLS]; 2],
    kinds: [Kind; 7],
    tab: [Tables; 7],
}

impl Plan {
    fn new(fs: f64) -> Self {
        Self {
            fs,
            cells: [cells(GATED), cells(REVERSE)],
            kinds: KINDS,
            tab: std::array::from_fn(|k| tables(k, KINDS[k].seed)),
        }
    }

    /// Settings in, places and goals out. Runs on the audio thread when a
    /// dial has moved, so it is arithmetic only.
    fn make(&self, p: &VerbParams) -> (Shape, Goal) {
        let fs = self.fs;
        let k = kind_of(p.kind);
        let kd = &self.kinds[k];
        let tab = &self.tab[k];
        let t60 = f64::from(time_s(k, p.time));
        let half = f64::from(tone_hz(k, p.tone));
        let grow = 8f64.powf(kd.grow * (f64::from(p.size) - 0.5));
        let metres = 8f64.powf(f64::from(p.size) - 0.5);
        let pre = (f64::from(predelay_s(p.predelay)) * fs).round();
        let at = |s: f64| (pre + s * fs).round().max(0.0) as u32;
        let bright = 16f64.powf(0.6 * (f64::from(p.tone) - 0.5));

        let mut list = Taps { n: 0, ch: [0; TAPS], src: [0; TAPS], at: [0; TAPS], gain: [0.0; TAPS] };
        let mut s = Shape { n: 0, ch: [0; FOURS], src: [[0; 4]; FOURS], at: [[0; 4]; FOURS], gain: [[0.0; 4]; FOURS], farthest: 0, diff: [[0; CH]; 3], line: [2000; LINES], hear: [0; LINES], part: [0.0; LINES], trip: [400; 3], pre: 0 };
        let mut g = Goal {
            glide: [0.0; GLIDES], couple: (0.0, 1.0), door: (1.0, 0.0), ah: [1.0; LINES], k0: [0.0; LINES], k1: [0.0; LINES],
            ca: [1.0; CH], c0: [1.0; CH], c1: [0.0; CH], way_in: [[0.0; 4]; 5], way_out: [[0.0; 4]; 5], bend: [0.0; 32], sh: [1.0; 3], s0: [0.0; 3], s1: [0.0; 3], chirp: 0.0,
        };
        let tap = |s: &mut Taps, ch: usize, src: usize, t: f64, gain: f64| {
            let i = s.n;
            (s.ch[i], s.src[i], s.at[i], s.gain[i]) = (ch as u8, src as u8, at(t), gain as f32);
            s.n += 1;
        };

        // ── the taps ──
        let mut spans = kd.diff.map(|d| d * grow);
        match k {
            ROOM | HALL | DOME => {
                for (src, walls) in [&WALLS[k].left, &WALLS[k].right].into_iter().enumerate() {
                    let sum: f64 = walls.iter().map(|b| b.g * b.g).sum::<f64>().sqrt();
                    let mut count = [0usize; 2];
                    for b in walls {
                        let side = usize::from(!b.left);
                        let late = usize::from(b.order > 1);
                        let ch = side * 4 + late * 2 + count[side] % 2;
                        count[side] += 1;
                        let sgn = if (count[side] * 7 + src * 3 + b.order) % 4 < 2 { 1.0 } else { -1.0 };
                        tap(&mut list, ch, src, b.t * metres, sgn * b.g / sum);
                    }
                }
                if k == DOME {
                    // Sound that has been round the wall comes back late,
                    // bright and in one piece, then again, fainter.
                    let round = dome_round_s(metres);
                    let e = f64::from(p.echo);
                    for (n, fall) in DOME_RETURNS {
                        let fall = fall * ten_to(-3.0 * round * n / t60 + 0.14);
                        for src in 0..2 {
                            let side = 3 + 4 * src;
                            tap(&mut list, side, src, round * n * (1.0 + 0.011 * n), 1.5 * e * e * fall);
                            tap(&mut list, 7 - 4 * src, src, round * n * (1.0 + 0.029 * n), -1.1 * e * e * fall);
                        }
                    }
                }
                let wall = if k == ROOM { [9500.0, 6000.0] } else { [8000.0, 4800.0] };
                for ch in 0..CH {
                    g.ca[ch] = pole((wall[(ch % 4) / 2] * bright).min(20_000.0), fs);
                    (g.c0[ch], g.c1[ch]) = (0.0, 1.0);
                }
                if k == DOME {
                    for ch in [3, 7] {
                        g.ca[ch] = pole(900.0, fs);
                        (g.c0[ch], g.c1[ch]) = (0.8, -0.6);
                    }
                }
            }
            PLATE => {
                // Three clusters: the blow itself, and two that carry the sheet
                // until its lines have come round, or there is a hole at 40 ms.
                for ch in 0..CH {
                    let (q, side) = (ch % 4, ch / 4);
                    tap(&mut list, ch, side, [0.0, 0.0011, 0.0019, 0.0026][q] * grow, PLATE_CLUSTER[0]);
                    let (a, b) = ([2, 7, 0, 5, 6, 3, 4, 1][ch], [5, 4, 7, 6, 1, 0, 3, 2][ch]);
                    tap(&mut list, a, side, (0.0200 + 0.0017 * q as f64 + 0.0006 * side as f64) * grow, if ch % 3 == 0 { PLATE_CLUSTER[1] } else { -PLATE_CLUSTER[1] });
                    tap(&mut list, b, side, (0.0420 + 0.0019 * q as f64 + 0.0007 * side as f64) * grow, if ch % 3 == 1 { PLATE_CLUSTER[2] } else { -PLATE_CLUSTER[2] });
                }
            }
            SPRING => {
                // The faint second family: the top the coil cannot carry in
                // its slow way, which crosses about twice as fast.
                let trip = 0.001 * f64::from(size_at(SPRING, p.size));
                let fall = t60 * 0.42;
                let mut sum = 0.0;
                for n in 0..8 {
                    for (j, m) in TRIPS.iter().enumerate() {
                        let t = trip * m * (0.47 * (2 * n + 1) as f64 + 0.013 * n as f64);
                        let a = ten_to(-3.0 * t / fall);
                        sum += a * a;
                        for src in 0..2 {
                            let near = if j == 2 { 0.7 } else if j == src { 1.0 } else { 0.4 };
                            tap(&mut list, (n * 3 + j + src * 5) % 8, src, t, if n % 2 == 0 { a * near } else { -a * near });
                        }
                    }
                }
                let n = 1.0 / f64::sqrt(sum);
                list.gain.iter_mut().for_each(|g| *g *= n as f32);
                for ch in 0..CH {
                    g.ca[ch] = pole(4800.0, fs);
                    (g.c0[ch], g.c1[ch]) = (1.0, -1.0);
                }
            }
            _ => {
                // A response with an end: taps under any envelope we like.
                let n = 160usize;
                let edge = f64::from(edge_s(p.edge));
                let whole = t60 + edge;
                let smear = (t60 * 0.10).min(3.0 * edge + 0.004).max(1.8 * whole / n as f64).min(0.050) * grow;
                spans = [0.13 * smear, 0.31 * smear, 0.56 * smear];
                let rise = f64::from(shape_db(k, p.shape));
                let span = (whole - 0.45 * smear).max(0.6 * whole);
                let shut = (t60 - 0.45 * smear).max(0.5 * span);
                let mut sum = 0.0;
                for (i, cell) in self.cells[k - GATED].iter().enumerate() {
                    let t = cell.x * span;
                    let mut a = ten_to(rise * (t / t60 - if k == REVERSE { 1.0 } else { 0.5 }) / 20.0);
                    if t > shut {
                        a *= (0.5 * PI * ((t - shut) / (span - shut)).min(1.0)).cos().powi(2);
                    }
                    a *= cell.sign;
                    sum += a * a;
                    tap(&mut list, cell.ch, i & 1, t, a);
                }
                // The smear fades the start in over its own length. One tap at
                // the very start, worth what is missing, makes it start flat.
                if k == GATED {
                    let lack = 0.42 * smear / span * sum * 10f64.powf(-rise * 0.5 / 10.0).min(4.0);
                    for (ch, src, t, part) in [(0, 0, 0.0, 0.6), (4, 1, 0.0002, 0.6), (5, 0, 0.0021, 0.4), (1, 1, 0.0026, 0.4)] {
                        tap(&mut list, ch, src, t, (0.5 * part * lack).sqrt());
                    }
                }
                let m = (2.0 / sum).sqrt() as f32;
                list.gain.iter_mut().for_each(|g| *g *= m);
                for pos in 0..CH {
                    let ch = [0, 4, 1, 5, 2, 6, 3, 7][pos];
                    let x = pos as f64 / 7.0;
                    let hz = if k == REVERSE { half * 2f64.powf(2.4 * x - 1.0) } else { half * 2f64.powf(0.9 - 0.9 * x) };
                    g.ca[ch] = pole(hz.min(20_000.0), fs);
                    (g.c0[ch], g.c1[ch]) = (0.0, 1.0);
                }
            }
        }
        for (st, span) in spans.iter().enumerate() {
            let span = span.min(DIFF_MAX[st]);
            s.diff[st] = tab.diff[st].map(|d| (d * span * fs).round() as u32);
        }

        let mut open = [(0usize, 4usize); CH];
        for i in 0..list.n {
            let o = &mut open[list.ch[i] as usize];
            if o.1 == 4 {
                *o = (s.n, 0);
                s.ch[s.n] = list.ch[i];
                s.n += 1;
            }
            (s.src[o.0][o.1], s.at[o.0][o.1], s.gain[o.0][o.1]) = (list.src[i], list.at[i], list.gain[i]);
            s.farthest = s.farthest.max(list.at[i]);
            o.1 += 1;
        }
        s.pre = pre as u32;

        // ── the tank ──
        let low = f64::from(bass_at(p.bass)) * kd.bass;
        let al = 1.0 - (-TAU * LOW_HZ / fs).exp();
        let near = f64::from(p.distance);
        if k <= PLATE {
            let (lo, hi) = (kd.lines.0 * grow, kd.lines.1 * grow);
            let span = if k == DOME { [(lo, hi * 0.8), (lo * 1.27, hi)] } else { [(lo, hi); 2] }.map(|(lo, hi)| (lo.log2(), (hi / lo).log2()));
            let mut energy = [0.0f64; 2];
            let laws = [if k == DOME { 0.60 } else { 1.0 }, if k == DOME { 1.05 } else { 1.0 }].map(|x| Loss::new(t60 * x, t60 * x * low, half, al, fs));
            // How much faster than the middle three pitches die.
            let hues = [(250.0, 0.35), (700.0, 0.35), (2200.0, 0.30)].map(|(hz, w)| (2.0 * (1.0 + f64::powi(hz / half, 2)) * if hz < 300.0 { 1.0 / (0.55 + 0.45 * low) } else { 1.0 }, w / 8.0));
            // The leak between the Dome's two spaces shrinks as the tail
            // grows, so that the bend between its slopes stays where it is.
            let angle = if k == DOME { kd.couple * (5.0 / t60).sqrt().min(2.0) } else { kd.couple }.to_radians();
            for i in 0..LINES {
                let b = usize::from(i >= 8);
                let n = (two_to(span[b].0 + span[b].1 * tab.place[i]) * fs).round();
                s.line[i] = n as u32;
                let m = n / fs;
                // The Dome's main space dies in 0.58 of the time the space
                // behind it takes.
                let law = &laws[b];
                let (ah, mut k0, mut k1) = law.of(m, m);
                if k == DOME && b == 1 {
                    // What leaks away is not lost twice.
                    let back = (1.0 / angle.cos()).min(0.5 + 0.5 / (k0 + k1.max(0.0)));
                    (k0, k1) = (k0 * back, k1 * back);
                }
                if tab.heard[i] < 1.0 {
                    s.hear[i] = (n * tab.heard[i]).round().max(C as f64) as u32;
                    s.part[i] = two_to(-law.rate * m * tab.heard[i]) as f32;
                }
                (g.ah[i], g.k0[i], g.k1[i]) = (ah as f32, k0 as f32, k1 as f32);
                // Energy of the line's part of the tail for a sound with
                // equal weight in each octave from 200 Hz to 3 kHz.
                for (fast, w) in hues {
                    let e = -law.rate * m * fast;
                    energy[b] += w * two_to(e * tab.heard[i]) / (1.0 - two_to(e));
                }
            }
            let a = angle;
            g.couple = (a.sin() as f32, a.cos() as f32);
            g.door = if k == DOME || kd.couple == 0.0 { (1.0, 0.0) } else { (0.5f32.sqrt(), 0.5f32.sqrt()) };
            // One unit of energy in, half a unit out at each ear, shared
            // between the first bounces and the tail.
            let (tail, oa, ob, e3);
            if k == DOME {
                let leak = a.sin().powi(2);
                let eb = leak * energy[0] * (1.0 + energy[1]);
                
                (oa, ob) = (1.0 - 0.5 * near, 0.9 + 1.0 * near);
                tail = oa * oa * energy[0] + ob * ob * eb;
                e3 = 0.75 * (1.0 - 0.6 * near);
            } else {
                (oa, ob) = (1.0, 1.0);
                tail = 0.5 * (energy[0] + energy[1]);
                e3 = match k { PLATE => 1.10, ROOM => 0.55 * (1.0 - 0.6 * near), _ => 0.60 * (1.0 - 0.5 * near) };
            }
            let early = match k { PLATE => 0.0, DOME => 0.40 * (1.0 - near).powf(1.3) + 0.01, _ => 0.62 * (1.0 - near).powf(1.3) + 0.02 };
            let tail_part = 1.0 - early;
            let gt = (0.5 * tail_part / (tail + e3 * e3)).sqrt();
            g.glide[FEED] = 1.0;
            g.glide[OUT_A] = (gt * oa) as f32;
            g.glide[OUT_B] = (gt * ob) as f32;
            g.glide[E3] = (gt * e3) as f32;
            g.glide[E1] = (0.5 * early).sqrt() as f32;
        } else if k == SPRING {
            // The bright family alone comes this way, 21 dB under the coils.
            g.glide[E3] = (0.062 * bright) as f32;
            let trip = 0.001 * f64::from(size_at(SPRING, p.size));
            let sfs = fs / spring_every(fs) as f64;
            let a = spring_chirp(p.chirp);
            g.chirp = a as f32;
            let sec = (PART * PARTS) as f64;
            let wait = |hz: f64| {
                let w = TAU * hz / sfs;
                sec * (1.0 - a * a) / (1.0 + 2.0 * a * w.cos() + a * a)
            };
            let al = 1.0 - (-TAU * LOW_HZ / sfs).exp();
            let hz = half.min(0.44 * sfs);
            let mut energy = 0.0;
            let law = Loss::new(t60, t60 * low, hz, al, sfs);
            for (j, m) in TRIPS.iter().enumerate() {
                let fixed = wait(0.0) + (PARTS - 1) as f64 + 1.0;
                let n = (trip * m * sfs - fixed).round().clamp(1.0, (SPRING_LINE - 2) as f64);
                s.trip[j] = n as u32;
                let round = |hz: f64| 2.0 * (n + (PARTS - 1) as f64 + 1.0 + wait(hz)) / sfs;
                let (ah, k0, k1) = law.of(round(700.0), round(hz));
                (g.sh[j], g.s0[j], g.s1[j]) = (ah as f32, k0 as f32, k1 as f32);
                let gg = 10f64.powf(-6.0 * round(700.0) * 1.15 / t60);
                energy += 1.0 / (1.0 - gg) / 3.0;
            }
            g.glide[SPRING_IN] = 1.0;
            g.glide[SPRING_OUT] = (0.5 / energy).sqrt() as f32;
        } else {
            g.glide[E3] = std::f32::consts::FRAC_1_SQRT_2;
        }
        let trim = 10f64.powf(kd.trim / 20.0) as f32;
        for i in [E1, E3, OUT_A, OUT_B, SPRING_OUT] {
            g.glide[i] *= trim;
        }
        g.glide[CHIRPED] = if k == PLATE { 1.0 } else { 0.0 };
        g.bend = chirp_coefs(if k == PLATE { p.chirp } else { 0.5 }, fs);
        g.glide[WIDTH] = p.width;
        // Where there is no decay to lengthen, BASS is a plain shelf.
        let warm = ten_to((kd.warm + if k >= GATED { f64::from(bass_db(p.bass)) } else { 0.0 }) / 20.0) - 1.0;
        let (dry, wet) = mix_gains(p.mix);
        g.glide[DRY] = dry;
        g.glide[SEND] = wet;
        let push = 1.0 + 15.0 * p.drive * p.drive;
        g.glide[PUSH] = if p.drive > 0.0 { push } else { 0.0 };
        let level = 0.2 * push;
        g.glide[HOLD] = 0.2 / (level / (1.0 + level * level).sqrt());
        // Long tails gather more bend, so they get less of it a pass.
        let calm = (2.0 / t60.max(2.0)).sqrt();
        g.glide[DEPTH] = (kd.drift * f64::from(p.motion).powi(2) * calm * fs) as f32;
        let top = butter((PI * (kd.top * bright).clamp(1500.0, 0.42 * fs) / fs).tan(), false);
        let cut = butter((PI * f64::from(low_cut_hz(p.low_cut).unwrap_or(5.0)) / fs).tan(), true);
        let one = |hz: f64| 1.0 - (-TAU * hz / fs).exp();
        g.way_in = lanes([cut; 2], [[1.0, 0.0, 0.0, 0.0, 0.0]; 2]);
        g.way_out = lanes([top; 2], [lifts(warm, one(WARM_HZ), 0.0, one(SIDE_HZ)), lifts(warm, one(WARM_HZ), -NARROW, one(SIDE_HZ))]);
        (s, g)
    }
}

fn pole(hz: f64, fs: f64) -> f32 { (1.0 - (-TAU * hz.min(0.48 * fs) / fs).exp()) as f32 }
fn spring_every(fs: f64) -> usize { (fs / 9_600.0).round() as usize }
/// Nothing at 0, the real wire at noon, too much of it at 1.
fn spring_chirp(v: f32) -> f64 { let v = f64::from(v); if v < 0.5 { 0.92 * v } else { 0.46 + 0.5 * (v - 0.5) } }

// ── the springs ──

/// Three coils, each a loop of two trips. A trip is a plain wait and 136 first
/// order allpasses at about 9.6 kHz, cut into eight parts so that all of them
/// run side by side.
struct Springs {
    every: usize,
    phase: usize,
    fir: Vec<f32>,
    inp: [Vec<f32>; 2],
    out: [Vec<f32>; 2],
    /// What stood at each joint of the chains one sample ago, sixteen parts
    /// at a time, so that a section fits the machine's registers.
    joints: Vec<[[f32; 16]; PART + 1]>,
    between: [f32; SPRING_LANES],
    lines: Vec<[f32; SPRING_LINE]>,
    head: usize,
    h: [f32; 3],
    l: [f32; 3],
    al: f32,
}

const COIL_IN: [[f32; 3]; 2] = [[0.80, 0.25, 0.54], [0.25, 0.80, 0.54]];
const COIL_OUT: [[f32; 3]; 2] = [[0.86, 0.28, 0.42], [0.28, 0.86, 0.42]];

impl Springs {
    fn new(fs: f64) -> Self {
        let every = spring_every(fs);
        // The band the coils work in, as one linear phase filter for both ways.
        let n = 112usize;
        let cut = 4_250.0 / fs;
        let mut fir: Vec<f32> = (0..n)
            .map(|i| {
                let x = i as f64 - (n as f64 - 1.0) / 2.0;
                let s = if x.abs() < 1e-9 { 2.0 * cut } else { (TAU * cut * x).sin() / (PI * x) };
                (s * kaiser(i, n, 5.6)) as f32
            })
            .collect();
        let sum: f32 = fir.iter().sum();
        fir.iter_mut().for_each(|h| *h /= sum);
        Self {
            every, phase: 0, inp: [vec![0.0; n + C], vec![0.0; n + C]], out: [vec![0.0; n + C], vec![0.0; n + C]], fir,
            joints: vec![[[0.0; 16]; PART + 1]; SPRING_LANES / 16], between: [0.0; SPRING_LANES],
            lines: vec![[0.0; SPRING_LINE]; 6], head: 0, h: [0.0; 3], l: [0.0; 3],
            al: (1.0 - (-TAU * LOW_HZ / (fs / every as f64)).exp()) as f32,
        }
    }

    fn clear(&mut self) {
        self.phase = 0;
        self.inp.iter_mut().chain(self.out.iter_mut()).for_each(|v| v.fill(0.0));
        self.joints.fill([[0.0; 16]; PART + 1]);
        self.between = [0.0; SPRING_LANES];
        self.lines.fill([0.0; SPRING_LINE]);
        (self.h, self.l) = ([0.0; 3], [0.0; 3]);
    }

    /// One sample of the coils' own time.
    #[inline(always)]
    fn sample(&mut self, x: [f32; 3], now: &[u32; 3], next: &[u32; 3], w: f32, wob: [f32; 3], g: &Live) -> [f32; 3] {
        self.head = (self.head + 1) % SPRING_LINE;
        let mut v = [0.0f32; SPRING_LANES];
        v[6..].copy_from_slice(&self.between[..SPRING_LANES - 6]);
        for way in 0..2 {
            for j in 0..3 {
                let line = &self.lines[way * 3 + j];
                let read = |n: u32| line[(self.head + SPRING_LINE - n as usize) % SPRING_LINE];
                v[way * 3 + j] = if w > 0.0 { (1.0 - w) * read(now[j]) + w * read(next[j]) } else { read(now[j]) };
            }
        }
        // A coil drifts by its allpasses and not by its wait: their gain is one
        // whatever their coefficient, where reading a slow line between its
        // samples would take the top off every trip.
        for (group, (v, joints)) in v.chunks_exact_mut(16).zip(&mut self.joints).enumerate() {
            let a: [f32; 16] = std::array::from_fn(|l| wob[(group * 16 + l) % 3]);
            let mut x: [f32; 16] = (&*v).try_into().unwrap();
            let mut z = joints[0];
            for s in 0..PART {
                let next = joints[s + 1];
                joints[s] = x;
                for l in 0..16 {
                    x[l] = mla(a[l], x[l] - next[l], z[l]);
                }
                z = next;
            }
            joints[PART] = x;
            v.copy_from_slice(&x);
        }
        self.between = v;
        let end = SPRING_LANES - 6;
        let mut far = [0.0f32; 3];
        for j in 0..3 {
            far[j] = v[end + j];
            let near = v[end + 3 + j];
            self.h[j] = mla(g.sh[j], near - self.h[j], self.h[j]);
            self.l[j] = mla(self.al, self.h[j] - self.l[j], self.l[j]);
            self.lines[j][self.head] = x[j] - (g.s0[j] * self.h[j] + g.s1[j] * self.l[j]);
            self.lines[3 + j][self.head] = far[j];
        }
        far
    }

    fn chunk(&mut self, x: &[Row; 2], shapes: (&Shape, Option<&Shape>), w0: f32, wob: [f32; 3], g: &Live) -> [Row; 2] {
        let n = self.fir.len();
        for (b, x) in self.inp.iter_mut().zip(x) {
            b.copy_within(C.., 0);
            b[n..].copy_from_slice(x);
        }
        let next = shapes.1.unwrap_or(shapes.0);
        let mut t = self.phase;
        while t < C {
            let mut in2 = [0.0f32; 2];
            for (s, b) in in2.iter_mut().zip(&self.inp) {
                let b = &b[t + 1..t + 1 + n];
                let mut acc = [0.0f32; 8];
                for (h, x) in self.fir.chunks_exact(8).zip(b.chunks_exact(8)) {
                    for i in 0..8 {
                        acc[i] = mla(h[i], x[i], acc[i]);
                    }
                }
                *s = acc.iter().sum();
            }
            let sends = std::array::from_fn(|j| COIL_IN[0][j] * in2[0] + COIL_IN[1][j] * in2[1]);
            let w = if shapes.1.is_some() { w0 + t as f32 / (C * FADE) as f32 } else { 0.0 };
            let far = self.sample(sends, &shapes.0.trip, &next.trip, w, wob, g);
            let up = self.every as f32;
            for (o, pan) in self.out.iter_mut().zip(&COIL_OUT) {
                let y = up * (pan[0] * far[0] + pan[1] * far[1] + pan[2] * far[2]);
                for (o, h) in o[t..t + n].iter_mut().zip(&self.fir) {
                    *o = mla(*h, y, *o);
                }
            }
            t += self.every;
        }
        self.phase = t - C;
        std::array::from_fn(|e| {
            let o = &mut self.out[e];
            let y: Row = o[..C].try_into().unwrap();
            o.copy_within(C.., 0);
            o[n..].fill(0.0);
            y
        })
    }
}

fn kaiser(i: usize, n: usize, beta: f64) -> f64 {
    let i0 = |x: f64| {
        let (mut s, mut t) = (1.0, 1.0);
        for k in 1..40 {
            t *= (x / 2.0 / f64::from(k)).powi(2);
            s += t;
        }
        s
    };
    let r = 2.0 * i as f64 / (n as f64 - 1.0) - 1.0;
    i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0(beta)
}

// ── the plate's own first moment ──

/// In a sheet the high notes cross first. Sixteen first order allpasses a
/// side, their corners spread so that the wait goes as one over the root of
/// the frequency, as a bending wave's does, and past noon sixteen more just
/// like them, which is the same as hanging the pickup twice as far off. The
/// dial brings each set down from above hearing so that the wait of a low note
/// follows it evenly. Only coefficients move, so it cannot comb.
struct Chirp {
    z: [[f32; 8]; 9],
    hand: [[f32; 3]; 2],
}
/// Corners in Hz with the dial at noon.
const CHIRP_HZ: [f64; 16] = [108.0, 178.0, 267.0, 379.0, 516.0, 681.0, 876.0, 1106.0, 1381.0, 1700.0, 2078.0, 2528.0, 3069.0, 3724.0, 4546.0, 5634.0];

/// A set that is not wanted has the coefficient 1, which is a plain wire.
fn chirp_coefs(v: f32, fs: f64) -> [f32; 32] {
    let v = f64::from(v);
    let wide = [2.0 * v, 2.0 * v - 1.0].map(|v| v.clamp(0.0, 1.0));
    std::array::from_fn(|i| {
        let w = wide[i / 16];
        if w <= 0.0 {
            return 1.0;
        }
        let x = PI * (CHIRP_HZ[i % 16] / w).min(0.4995 * fs) / fs;
        let t = x.tan();
        ((t - 1.0) / (t + 1.0)) as f32
    })
}

impl Chirp {
    fn new() -> Self {
        Self { z: [[0.0; 8]; 9], hand: [[0.0; 3]; 2] }
    }
    /// `R` rows of eight: 4 is one set, 8 is both.
    #[inline(never)]
    fn chunk<const R: usize, const M: bool>(&mut self, x: &mut [Row; 2], from: &[f32; 32], to: &[f32; 32], mix: (f32, f32)) {
        let lay = |c: &[f32; 32]| -> [[f32; 8]; R] { std::array::from_fn(|r| std::array::from_fn(|l| c[r * 4 + l % 4])) };
        let mut c = lay(from);
        let e = lay(to);
        let d: [[f32; 8]; R] = std::array::from_fn(|r| std::array::from_fn(|l| (e[r][l] - c[r][l]) * (1.0 / C as f32)));
        let mut z = self.z;
        let mut h = self.hand;
        for t in 0..C {
            let (a, b) = (x[0][t], x[1][t]);
            let mut v = [a, h[0][0], h[0][1], h[0][2], b, h[1][0], h[1][1], h[1][2]];
            for r in 0..R {
                let mut y = [0.0f32; 8];
                for l in 0..8 {
                    if M { c[r][l] += d[r][l]; }
                    y[l] = mla(c[r][l], v[l] - z[r + 1][l], z[r][l]);
                }
                z[r] = v;
                v = y;
            }
            z[R] = v;
            h = [[v[0], v[1], v[2]], [v[4], v[5], v[6]]];
            // Only a change of category ever rests between the two.
            let m = mla(mix.1 - mix.0, RAMP[t], mix.0);
            x[0][t] = a + m * (v[3] - a);
            x[1][t] = b + m * (v[7] - b);
        }
        // What a wire would hold, for when the second set comes back.
        for r in R + 1..9 { z[r] = z[R]; }
        for v in z.as_flattened_mut() { if v.abs() < 1.0e-20 { *v = 0.0; } }
        (self.z, self.hand) = (z, h);
    }
}

// ── the engine ──

/// What the goals have got to.
#[derive(Clone)]
struct Live {
    glide: [f32; GLIDES],
    couple: (f32, f32),
    /// What each half of the tank is fed: the Dome's second space, nothing.
    door: (f32, f32),
    ah: [f32; LINES],
    k0: [f32; LINES],
    k1: [f32; LINES],
    ca: [f32; CH],
    c0: [f32; CH],
    c1: [f32; CH],
    way_in: Coefs,
    way_out: Coefs,
    bend: [f32; 32],
    sh: [f32; 3],
    s0: [f32; 3],
    s1: [f32; 3],
    chirp: f32,
}

/// What the last butterfly and the feed do to each line: own half, other
/// half, feed, for the first eight and then for the second.
type Joints = [[[f32; 8]; 3]; 2];
fn joints(l: &Live) -> Joints {
    let (s, c) = (l.couple.0 * EIGHTH, l.couple.1 * EIGHTH);
    let (fa, fb) = l.door;
    let near = |k: f32| std::array::from_fn(|i| SIGN[i] * k);
    let far = |k: f32| std::array::from_fn(|i| SIGN[i + 8] * k);
    [[near(c), near(s), near(fa)], [far(s), far(-c), far(fb)]]
}
#[inline(always)]
fn mix<const M: bool>(r: &mut [Row; LINES], a: &[Row; CH], from: &Joints, to: &Joints) {
    let mut j = *from;
    let d: Joints = std::array::from_fn(|h| std::array::from_fn(|k| std::array::from_fn(|i| (to[h][k][i] - from[h][k][i]) * (1.0 / C as f32))));
    for t in 0..C {
        if M {
            for (j, d) in j.as_flattened_mut().as_flattened_mut().iter_mut().zip(d.as_flattened().as_flattened()) { *j += d; }
        }
        let u = butterfly([r[0][t], r[1][t], r[2][t], r[3][t], r[4][t], r[5][t], r[6][t], r[7][t]]);
        let v = butterfly([r[8][t], r[9][t], r[10][t], r[11][t], r[12][t], r[13][t], r[14][t], r[15][t]]);
        for i in 0..8 {
            r[i][t] = mla(j[0][2][i], a[i][t], mla(j[0][1][i], v[i], j[0][0][i] * u[i]));
            r[i + 8][t] = mla(j[1][2][i], a[i][t], mla(j[1][1][i], v[i], j[1][0][i] * u[i]));
        }
    }
}

struct Engine {
    plan: Plan,
    want: VerbParams,
    goal: Goal,
    live: Live,
    /// `live` as it was at the start of this chunk, while anything moves.
    was: Box<Live>,
    shape: Box<Shape>,
    next: Box<Shape>,
    waiting: Box<Shape>,
    has_waiting: bool,
    fade: usize,
    send: [Ring; 2],
    diff: Vec<Ring>,
    lines: Vec<Ring>,
    cs: ([f32; CH], [f32; CH]),
    ts: ([f32; LINES], [f32; LINES]),
    al: f32,
    lfo: [[f32; 2]; LINES],
    turn: [[f32; 2]; LINES],
    springs: Springs,
    chirp: Chirp,
    /// Chunks the old sound is kept while the springs' first trip is made.
    hold: usize,
    enter: Pair,
    leave: Pair,
    /// Chunks until every glide has landed, and a count of chunks.
    moving: usize,
    tick: usize,
    /// Set by a dial, taken up on the next fourth chunk.
    asked: VerbParams,
    last: ([f32; 2], [f32; 2]),
    tank_on: bool,
    spring_on: bool,
    diff_on: bool,
    /// Chunks since anything above the floor went in or round.
    still: usize,
    longest: usize,
}

/// 120 dB under full scale: a tail under this is over.
const FLOOR: f32 = 1.0e-6;
/// Chunks after which a glide of a twentieth a chunk is within 1e-5 of its goal.
const LANDING: usize = 226;
/// Motion: a rate for each line, Hz, none a simple multiple of another.
const LFO_HZ: [f64; LINES] = [0.113, 0.397, 0.171, 0.523, 0.211, 0.443, 0.137, 0.601, 0.307, 0.149, 0.479, 0.193, 0.557, 0.239, 0.353, 0.271];

impl Engine {
    fn new(fs: f64) -> Self {
        Self::with(Plan::new(fs))
    }
    fn with(plan: Plan) -> Self {
        let fs = plan.fs;
        let want = VerbParams::default();
        let (shape, goal) = plan.make(&want);
        let live = Self::landed(&goal);
        let grow = 8f64.powf(0.225);
        let longest = |i: usize| (0..=PLATE).map(|k| {
            let kd = &plan.kinds[k];
            let top = kd.lines.1 * if k == DOME && i < 8 { 0.8 } else { 1.0 };
            let lo = kd.lines.0 * if k == DOME && i >= 8 { 1.27 } else { 1.0 };
            lo * (top / lo).powf(plan.tab[k].place[i])
        }).fold(0.0, f64::max) * grow;
        let lines: Vec<Ring> = (0..LINES).map(|i| Ring::new((longest(i) * fs) as usize + 48)).collect();
        let diff = (0..3 * CH).map(|i| Ring::new((DIFF_MAX[i / CH] * 1.05 * fs) as usize + 8)).collect();
        let n = (SEND_MAX_S * fs) as usize;
        Self {
            want, goal, was: Box::new(live.clone()), live, next: Box::new(shape.clone()), waiting: Box::new(shape.clone()), shape: Box::new(shape), has_waiting: false, fade: 0,
            send: [Ring::new(n), Ring::new(n)], diff, lines,
            cs: Default::default(), ts: Default::default(),
            al: (1.0 - (-TAU * LOW_HZ / fs).exp()) as f32,
            lfo: std::array::from_fn(|i| { let a = 2.399_963 * i as f32; [a.cos(), a.sin()] }),
            turn: std::array::from_fn(|i| { let a = TAU * LFO_HZ[i] * C as f64 / fs; [a.cos() as f32, a.sin() as f32] }),
            springs: Springs::new(fs), chirp: Chirp::new(), hold: 0,
            enter: Pair::default(), leave: Pair::default(), moving: 0, tick: 0, asked: VerbParams::default(), last: ([0.0; 2], [1.0; 2]),
            tank_on: true, spring_on: false, diff_on: true, still: 0, longest: 0, plan,
        }
    }

    fn landed(g: &Goal) -> Live {
        Live { glide: g.glide, couple: g.couple, door: g.door, ah: g.ah, k0: g.k0, k1: g.k1, ca: g.ca, c0: g.c0, c1: g.c1, way_in: g.way_in, way_out: g.way_out, bend: g.bend, sh: g.sh, s0: g.s0, s1: g.s1, chirp: g.chirp }
    }

    /// New settings: what can slide starts sliding, what cannot waits its
    /// turn to be faded to. Only the newest places ever wait.
    fn set(&mut self, p: &VerbParams) {
        self.asked = *p;
    }
    fn take(&mut self) {
        let p = &self.asked.clone();
        if *p == self.want {
            return;
        }
        self.moving = LANDING;
        let places = |p: &VerbParams| (p.kind, p.size,  p.predelay, p.echo, p.chirp, if kind_of(p.kind) >= SPRING { [p.time, p.shape, p.edge] } else { [0.0; 3] });
        let moved = places(p) != places(&self.want);
        let kind = p.kind != self.want.kind;
        if kind && kind_of(self.want.kind) == SPRING {
            self.hold = (0.018 * self.plan.fs) as usize / C;
        }
        self.want = *p;
        let (shape, goal) = self.plan.make(p);
        if kind {
            // A tank, or a set of coils, that nothing was in is started at
            // the new place at once and not faded to it.
            let tank = kind_of(p.kind) <= PLATE;
            if tank && !self.tank_on {
                self.shape.line = shape.line;
                self.next.line = shape.line;
                (self.live.ah, self.live.k0, self.live.k1, self.live.couple, self.live.door) = (goal.ah, goal.k0, goal.k1, goal.couple, goal.door);
                self.tank_on = true;
            }
            if kind_of(p.kind) == SPRING && !self.spring_on {
                self.shape.trip = shape.trip;
                self.next.trip = shape.trip;
                (self.live.sh, self.live.s0, self.live.s1, self.live.chirp) = (goal.sh, goal.s0, goal.s1, goal.chirp);
                self.spring_on = true;
                self.hold = ((0.001 * f64::from(size_at(SPRING, p.size)) * 1.1 + f64::from(predelay_s(p.predelay)) + 0.003) * self.plan.fs) as usize / C;
            }
        }
        self.goal = goal;
        if moved {
            *self.waiting = shape;
            self.has_waiting = true;
        }
    }

    /// While nothing sounds, dials land where they point.
    fn settle(&mut self) {
        self.want = self.asked;
        self.moving = 0;
        let (shape, goal) = self.plan.make(&self.want);
        *self.shape = shape;
        self.live = Self::landed(&goal);
        self.goal = goal;
        (self.fade, self.has_waiting) = (0, false);
        self.hold = 0;
        self.tank_on = kind_of(self.want.kind) <= PLATE;
        self.spring_on = kind_of(self.want.kind) == SPRING;
    }

    fn clear(&mut self) {
        self.send.iter_mut().chain(self.diff.iter_mut()).chain(self.lines.iter_mut()).for_each(Ring::clear);
        (self.cs, self.ts) = Default::default();
        if self.spring_on {
            self.springs.clear();
        }
        self.chirp.z = [[0.0; 8]; 9];
        self.chirp.hand = [[0.0; 3]; 2];
        (self.enter, self.leave) = Default::default();
        self.last = ([0.0; 2], [1.0; 2]);
        self.still = 0;
        self.settle();
    }

    /// One chunk in, one chunk of reverb out. True when it is all over.
    fn chunk(&mut self, x: &[Row; 2], out: &mut [Row; 2]) -> bool {
        if self.tick % 4 == 0 {
            self.take();
        }
        self.tick = self.tick.wrapping_add(1);
        if self.fade == 0 && self.has_waiting {
            std::mem::swap(&mut self.next, &mut self.waiting);
            self.has_waiting = false;
            self.fade = 1;
        }
        let fading = self.fade > 0;
        let w0 = if fading { (self.fade - 1) as f32 / FADE as f32 } else { 0.0 };

        // ── glides: a tenth of the way every chunk, a straight line inside it ──
        const K: f32 = 0.10;
        let from = self.live.glide;
        let wait = self.hold > 0;
        self.hold = self.hold.saturating_sub(1);
        let moving = self.moving > 0 || wait;
        if moving {
            *self.was = self.live.clone();
            self.moving = self.moving.saturating_sub(1);
            for (i, (l, g)) in self.live.glide.iter_mut().zip(&self.goal.glide).enumerate() {
                if wait && if kind_of(self.want.kind) == SPRING { matches!(i, E1 | E3 | OUT_A | OUT_B | FEED) } else { i == SPRING_OUT } {
                    continue;
                }
                let d = g - *l;
                *l = if d.abs() < 1.0e-5 { *g } else { *l + K * d };
            }
            let (l, g) = (&mut self.live, &self.goal);
            if self.moving == 0 {
                let glide = l.glide;
                *l = Self::landed(g);
                l.glide = glide;
            } else {
                let ease = |l: &mut [f32], g: &[f32], k: f32| for (l, g) in l.iter_mut().zip(g) { *l += k * (*g - *l) };
                ease(&mut l.ah, &g.ah, 0.05);
                ease(&mut l.k0, &g.k0, 0.05);
                ease(&mut l.k1, &g.k1, 0.05);
                ease(&mut l.ca, &g.ca, K);
                ease(&mut l.c0, &g.c0, K);
                ease(&mut l.c1, &g.c1, K);
                ease(&mut l.bend, &g.bend, K);
                ease(&mut l.sh, &g.sh, K);
                ease(&mut l.s0, &g.s0, K);
                ease(&mut l.s1, &g.s1, K);
                ease(l.way_in.as_flattened_mut(), g.way_in.as_flattened(), K);
                ease(l.way_out.as_flattened_mut(), g.way_out.as_flattened(), K);
                l.chirp += K * (g.chirp - l.chirp);
                // The angle's sine moves; its cosine follows, so it stays lossless.
                l.couple.0 += K * (g.couple.0 - l.couple.0);
                l.couple.1 = (1.0 - l.couple.0 * l.couple.0).sqrt();
                l.door.1 += K * (g.door.1 - l.door.1);
                l.door.0 = (1.0 - l.door.1 * l.door.1).sqrt();
            }
        }
        let was = if moving { &*self.was } else { &self.live };
        let to = self.live.glide;
        let slide = |i: usize, t: usize| mla(to[i] - from[i], RAMP[t], from[i]);
        let level = |i: usize| -> Row { std::array::from_fn(|t| slide(i, t)) };
        // ── on the way in: MIX's share, LOW CUT, DRIVE ──
        let mut v = [[0.0f32; C]; 2];
        let mut loud = 0.0f32;
        for (v, x) in v.iter_mut().zip(x) {
            for t in 0..C {
                // Anything that is not a number, or 36 dB over full scale, would
                // go round for ever: it is not let in.
                let u = x[t] * slide(SEND, t);
                v[t] = if u.abs() <= 64.0 { u } else { 0.0 };
                loud = loud.max(v[t].abs());
            }
        }
        if moving { self.enter.run::<true>(&mut v, &was.way_in, &self.live.way_in) } else { self.enter.run::<false>(&mut v, &self.live.way_in, &self.live.way_in) }
        if from[PUSH] > 0.0 || to[PUSH] > 0.0 {
            for (e, v) in v.iter_mut().enumerate() {
                let mut u = [0.0f32; C + 1];
                let mut r = [0.0f32; C + 1];
                (u[0], r[0]) = (self.last.0[e], self.last.1[e]);
                for t in 0..C {
                    u[t + 1] = v[t] * slide(PUSH, t);
                    r[t + 1] = (1.0 + u[t + 1] * u[t + 1]).sqrt();
                }
                // The curve's mean over the frame, which for this curve is
                // no harder than the curve: it folds back far less.
                for t in 0..C {
                    v[t] = (u[t + 1] + u[t]) / (r[t + 1] + r[t]) * slide(HOLD, t);
                }
                (self.last.0[e], self.last.1[e]) = (u[C], r[C]);
            }
        }
        if from[CHIRPED] > 0.0 || to[CHIRPED] > 0.0 {
            let (a, b, m) = (&was.bend, &self.live.bend, (from[CHIRPED], to[CHIRPED]));
            match (b[16] == 1.0 && a[16] == 1.0, moving) {
                (true, false) => self.chirp.chunk::<4, false>(&mut v, a, b, m),
                (true, true) => self.chirp.chunk::<4, true>(&mut v, a, b, m),
                (false, false) => self.chirp.chunk::<8, false>(&mut v, a, b, m),
                (false, true) => self.chirp.chunk::<8, true>(&mut v, a, b, m),
            }
        }
        self.send[0].put(&v[0]);
        self.send[1].put(&v[1]);
        // ── taps into eight channels, a pole on each, then the diffuser ──
        let mut a = [[0.0f32; C]; CH];
        self.taps(&self.shape, &mut a);
        if fading {
            let mut b = [[0.0f32; C]; CH];
            self.taps(&self.next, &mut b);
            for (a, b) in a.iter_mut().zip(&b) {
                *a = fade_to(a, b, w0);
            }
        }
        let plain = !moving && self.live.c1.iter().zip(&self.live.c0).all(|(a, b)| a.abs() < 1.0e-5 && (b - 1.0).abs() < 1.0e-5);
        for h in 0..if plain { 0 } else { 2 } {
            let r = h * 4..h * 4 + 4;
            let (l, z) = (&self.live, &mut self.cs.0[r.clone()]);
            let (p, q, s) = ((&was.ca[r.clone()], &l.ca[r.clone()]), (&was.c0[r.clone()], &l.c0[r.clone()]), (&was.c1[r.clone()], &l.c1[r.clone()]));
            if moving { tones4::<true>(&mut a[r], p, q, s, z) } else { tones4::<false>(&mut a[r], p, q, s, z) }
        }
        let mut first = [[0.0f32; C]; 2];
        let mut late = [[0.0f32; C]; 2];
        for st in 0..3 {
            let rings = &mut self.diff[st * CH..st * CH + CH];
            for (r, a) in rings.iter_mut().zip(&a) {
                r.put(a);
            }
            let (n, m) = (&self.shape.diff[st], &self.next.diff[st]);
            let mut held = [[0.0f32; C]; CH];
            if fading {
                for i in 0..CH {
                    held[i] = fade_to(row(rings[i].win(n[i] as usize)), row(rings[i].win(m[i] as usize)), w0);
                }
            }
            let x: [&Row; 8] = std::array::from_fn(|i| if fading { &held[i] } else { row(rings[i].win(n[i] as usize)) });
            match st {
                0 => {
                    h4x2(&x, &mut a);
                    for t in 0..C {
                        first[0][t] = a[0][t] + a[1][t] - a[2][t] + a[3][t];
                        first[1][t] = a[4][t] - a[5][t] + a[6][t] + a[7][t];
                    }
                }
                1 => h8(&x, &mut a),
                _ => {
                    // Heard before the last mix, so that every wait of the
                    // last stage reaches both ears alike.
                    for t in 0..C {
                        let p = x[0][t] - x[1][t] + x[2][t] + x[3][t];
                        let q = x[4][t] + x[5][t] - x[6][t] + x[7][t];
                        late[0][t] = p + q;
                        late[1][t] = p - q;
                    }
                    h8(&x, &mut a);
                }
            }
            rings.iter_mut().for_each(Ring::step);
        }
        self.send[0].step();
        self.send[1].step();
        // ── the first bounces and the diffuse part, straight to the ears ──
        let mut y = [[0.0f32; C]; 2];
        let (e1, e3) = (level(E1), level(E3));
        for t in 0..C {
            y[0][t] = e1[t] * (0.95 * first[0][t] + 0.31 * first[1][t]) + e3[t] * late[0][t];
            y[1][t] = e1[t] * (0.31 * first[0][t] + 0.95 * first[1][t]) + e3[t] * late[1][t];
        }
        // ── the tank ──
        let mut round = 0.0f32;
        let quiet = loud < FLOOR;
        if self.tank_on {
            // Half the lines drift, those that are heard at their ends.
            let depth = (from[DEPTH], to[DEPTH]);
            let still = depth.0 == 0.0 && depth.1 == 0.0;
            let mut held = [[0.0f32; C]; LINES];
            let (now, then) = (&self.shape, &self.next);
            if !still {
                for i in (0..LINES).step_by(2) {
                    let [c, s] = self.lfo[i];
                    let [tc, ts] = self.turn[i];
                    let c1 = c * tc - s * ts;
                    let s1 = s * tc + c * ts;
                    // Held to the circle, so that hours do not wind it up.
                    let m = 1.5 - 0.5 * (c1 * c1 + s1 * s1);
                    self.lfo[i] = [c1 * m, s1 * m];
                    let (d0, d1) = (depth.0 * s, depth.1 * s1 * m);
                    let n = now.line[i] as f32;
                    drift(&self.lines[i], n + d0, n + d1, &mut held[i]);
                    if fading {
                        let mut b = [0.0f32; C];
                        let n = then.line[i] as f32;
                        drift(&self.lines[i], n + d0, n + d1, &mut b);
                        held[i] = fade_to(&held[i], &b, w0);
                    }
                }
            }
            if fading {
                for i in (usize::from(!still)..LINES).step_by(2 - usize::from(still)) {
                    held[i] = fade_to(row(self.lines[i].win(now.line[i] as usize)), row(self.lines[i].win(then.line[i] as usize)), w0);
                }
            }
            let mut r = [[0.0f32; C]; LINES];
            {
                let lines = &self.lines;
                let end = |i: usize| -> &Row { if fading || (!still && i % 2 == 0) { &held[i] } else { row(lines[i].win(now.line[i] as usize)) } };
                for h in 0..4 {
                    let q = h * 4..h * 4 + 4;
                    let x = [end(h * 4), end(h * 4 + 1), end(h * 4 + 2), end(h * 4 + 3)];
                    let l = &self.live;
                    let (a, k0, k1) = ((&was.ah[q.clone()], &l.ah[q.clone()]), (&was.k0[q.clone()], &l.k0[q.clone()]), (&was.k1[q.clone()], &l.k1[q.clone()]));
                    let (h, z) = (&mut self.ts.0[q.clone()], &mut self.ts.1[q.clone()]);
                    if moving { poles4::<true>(x, &mut r[q], a, self.al, k0, k1, h, z) } else { poles4::<false>(x, &mut r[q], a, self.al, k0, k1, h, z) }
                }
            }
            // The ears hear half the lines at their ends, and half on the way
            // there, so that the tail begins before the shortest line is up.
            for half in 0..2 {
                let base = half * 8;
                let mut mid = [[0.0f32; C]; 4];
                if fading {
                    for (j, m) in mid.iter_mut().enumerate() {
                        let i = base + 2 * j + 1;
                        let (p, q) = (row(self.lines[i].win(now.hear[i] as usize)), row(self.lines[i].win(then.hear[i] as usize)));
                        let (gp, gq) = (now.part[i], then.part[i]);
                        for t in 0..C {
                            m[t] = gp * p[t] + (gq * q[t] - gp * p[t]) * (w0 + (1.0 / FADE as f32) * RAMP[t]);
                        }
                    }
                }
                let w: [&Row; 4] = std::array::from_fn(|j| if fading { &mid[j] } else { row(self.lines[base + 2 * j + 1].win(now.hear[base + 2 * j + 1] as usize)) });
                let p: [f32; 4] = std::array::from_fn(|j| if fading { 1.0 } else { now.part[base + 2 * j + 1] });
                let e: &[Row; 8] = r[base..base + 8].try_into().unwrap();
                let g = level(OUT_A + half);
                let (y0, y1) = y.split_at_mut(1);
                let (y0, y1) = (&mut y0[0], &mut y1[0]);
                for t in 0..C {
                    let same = mla(p[1], w[1][t], mla(p[0], w[0][t], e[0][t] + e[2][t]));
                    let turned = mla(p[3], w[3][t], mla(p[2], w[2][t], e[4][t] + e[6][t]));
                    y0[t] = mla(g[t], same + turned, y0[t]);
                    y1[t] = mla(g[t], same - turned, y1[t]);
                }
            }
            // One line a chunk: all of them are looked at many times over before
            // it may sleep, and a tail costs what the sound itself does.
            if quiet {
                round = r[self.tick % LINES].iter().fold(round, |m, v| m.max(v.abs()));
            }
            if from[FEED] != 1.0 || to[FEED] != 1.0 {
                let f = level(FEED);
                for a in &mut a {
                    for t in 0..C {
                        a[t] *= f[t];
                    }
                }
            }
            // Eight and eight through their matrices, then the two halves
            // turned into each other: 45 degrees makes one matrix of sixteen,
            // a few make two rooms with a door between.
            if was.couple != self.live.couple || was.door != self.live.door {
                mix::<true>(&mut r, &a, &joints(&was), &joints(&self.live));
            } else {
                mix::<false>(&mut r, &a, &joints(&self.live), &joints(&self.live));
            }
            for (l, r) in self.lines.iter_mut().zip(&r) {
                l.put(r);
                l.step();
            }
            if to[OUT_A] == 0.0 && to[FEED] == 0.0 && kind_of(self.want.kind) > PLATE {
                self.tank_on = false;
                self.lines.iter_mut().for_each(Ring::clear);
                self.ts = Default::default();
            }
        }
        // ── the springs ──
        if self.spring_on {
            let mut x = [[0.0f32; C]; 2];
            // The ring has stepped, so its last chunk is one chunk back.
            for e in 0..2 {
                let w = row(self.send[e].win(self.shape.pre as usize + C));
                x[e] = if fading { fade_to(w, row(self.send[e].win(self.next.pre as usize + C)), w0) } else { *w };
                for t in 0..C {
                    x[e][t] *= slide(SPRING_IN, t);
                }
            }
            let a = self.live.chirp;
            // How many samples of wait a trip loses for each part of the
            // coefficient, turned round.
            let lean = (1.0 + a) * (1.0 + a) / (2.0 * (PART * PARTS) as f32 * self.springs.every as f32);
            let wob = std::array::from_fn(|j| {
                let i = 2 * j;
                let ([c, s], [tc, ts]) = (self.lfo[i], self.turn[i]);
                let (c1, s1) = (c * tc - s * ts, s * tc + c * ts);
                let m = 1.5 - 0.5 * (c1 * c1 + s1 * s1);
                if !self.tank_on {
                    self.lfo[i] = [c1 * m, s1 * m];
                }
                (a + (to[DEPTH] * lean).min(0.04) * s).clamp(0.0, 0.78)
            });
            let s = self.springs.chunk(&x, (&self.shape, fading.then_some(&*self.next)), w0, wob, &self.live);
            for e in 0..2 {
                for t in 0..C {
                    y[e][t] += s[e][t] * slide(SPRING_OUT, t);
                }
            }
            if quiet {
                for v in self.springs.lines.iter().map(|l| l[self.springs.head]).chain(self.springs.between) {
                    round = round.max(v.abs());
                }
            }
            if to[SPRING_OUT] == 0.0 && kind_of(self.want.kind) != SPRING {
                self.spring_on = false;
                self.springs.clear();
            }
        }
        // ── the way out: the top, the bottom, the width ──
        // On the sum and the difference. Under 300 Hz a shelf; and low notes
        // reach both ears alike, as they do in a room.
        for t in 0..C {
            let (l, r) = (y[0][t], y[1][t]);
            y[0][t] = 0.5 * (l + r);
            y[1][t] = 0.5 * (l - r);
        }
        if moving { self.leave.run::<true>(&mut y, &was.way_out, &self.live.way_out) } else { self.leave.run::<false>(&mut y, &self.live.way_out, &self.live.way_out) }
        let wide = level(WIDTH);
        for t in 0..C {
            let (m, s) = (y[0][t], y[1][t] * wide[t]);
            out[0][t] = m + s;
            out[1][t] = m - s;
        }
        for v in &mut self.cs.0 {
            if v.abs() < 1.0e-20 {
                *v = 0.0;
            }
        }
        if fading {
            self.fade += 1;
            if self.fade > FADE {
                self.fade = 0;
                std::mem::swap(&mut self.shape, &mut self.next);
            }
        }

        // ── is it over? judged on what is still inside, not on what is heard ──
        if quiet && round < FLOOR {
            if self.still == 0 {
                let taps = self.shape.farthest as usize;
                let diff: usize = self.shape.diff.iter().map(|d| *d.iter().max().unwrap() as usize).sum();
                let line = *self.shape.line.iter().max().unwrap() as usize;
                self.longest = (taps + diff + line) / C + 24;
            }
            self.still += 1;
            return self.still > self.longest;
        }
        self.still = 0;
        false
    }

    #[inline(always)]
    fn taps(&self, s: &Shape, a: &mut [Row; CH]) {
        for i in 0..s.n {
            let w: [&Row; 4] = std::array::from_fn(|j| row(self.send[(s.src[i][j] & 1) as usize].win(s.at[i][j] as usize)));
            let (g, a) = (s.gain[i], &mut a[s.ch[i] as usize & 7]);
            for t in 0..C {
                a[t] = mla(g[3], w[3][t], mla(g[2], w[2][t], mla(g[1], w[1][t], mla(g[0], w[0][t], a[t]))));
            }
        }
    }
}

const WARM_HZ: f64 = 300.0;
const SIDE_HZ: f64 = 180.0;
/// How much of the difference of the ears is taken out at the bottom.
const NARROW: f64 = 0.6;

/// `y = c0 x + c1 lp(x)` on four channels side by side.
#[inline(always)]
fn tones4<const M: bool>(x: &mut [Row], a: (&[f32], &[f32]), c0: (&[f32], &[f32]), c1: (&[f32], &[f32]), z: &mut [f32]) {
    let x: &mut [Row; 4] = x.try_into().unwrap();
    let ((mut a, da), (mut c0, d0), (mut c1, d1)) = (way(a.0, a.1), way(c0.0, c0.1), way(c1.0, c1.1));
    let mut s: [f32; 4] = (&*z).try_into().unwrap();
    let four = |r: &Row, t: usize| -> [f32; 4] { [r[t], r[t + 1], r[t + 2], r[t + 3]] };
    let mut t = 0;
    while t < C {
        let mut f = turn(four(&x[0], t), four(&x[1], t), four(&x[2], t), four(&x[3], t));
        for v in f.iter_mut() {
            for i in 0..4 {
                if M {
                    a[i] += da[i];
                    c0[i] += d0[i];
                    c1[i] += d1[i];
                }
                s[i] = mla(a[i], v[i] - s[i], s[i]);
                v[i] = mla(c1[i], s[i], c0[i] * v[i]);
            }
        }
        let b = turn(f[0], f[1], f[2], f[3]);
        for i in 0..4 {
            x[i][t..t + 4].copy_from_slice(&b[i]);
        }
        t += 4;
    }
    z.copy_from_slice(&s);
}

/// Two second order sections for two channels in one register: lanes 0 and 1
/// are the first section, lanes 2 and 3 the second, which takes what the first
/// gave a frame ago. Coefficients are drawn across the chunk when they move.
#[derive(Clone, Copy, Default)]
struct Pair { s0: [f32; 4], s1: [f32; 4], y: [f32; 4] }
/// b0 b1 b2 -a1 -a2, each for the four lanes.
type Coefs = [[f32; 4]; 5];
impl Pair {
    #[inline(never)]
    fn run<const M: bool>(&mut self, x: &mut [Row; 2], from: &Coefs, to: &Coefs) {
        let mut c = *from;
        let d: Coefs = std::array::from_fn(|k| std::array::from_fn(|i| (to[k][i] - from[k][i]) * (1.0 / C as f32)));
        let (mut s0, mut s1, mut y) = (self.s0, self.s1, self.y);
        let [l, r] = x;
        for t in 0..C {
            if M {
                for k in 0..5 { for i in 0..4 { c[k][i] += d[k][i]; } }
            }
            let v = [l[t], r[t], y[0], y[1]];
            for i in 0..4 { y[i] = mla(v[i], c[0][i], s0[i]); }
            for i in 0..4 { s0[i] = mla(v[i], c[1][i], mla(y[i], c[3][i], s1[i])); }
            for i in 0..4 { s1[i] = mla(v[i], c[2][i], y[i] * c[4][i]); }
            l[t] = y[2];
            r[t] = y[3];
        }
        for v in s0.iter_mut().chain(&mut s1).chain(&mut y) {
            if v.abs() < 1.0e-20 { *v = 0.0; }
        }
        (self.s0, self.s1, self.y) = (s0, s1, y);
    }
}
/// Second order Butterworth, low or high pass, `g` = tan(pi f / fs).
fn butter(g: f64, high: bool) -> [f64; 5] {
    let n = 1.0 / (1.0 + std::f64::consts::SQRT_2 * g + g * g);
    let (a1, a2) = (2.0 * (g * g - 1.0) * n, (1.0 - std::f64::consts::SQRT_2 * g + g * g) * n);
    if high { [n, -2.0 * n, n, -a1, -a2] } else { [g * g * n, 2.0 * g * g * n, g * g * n, -a1, -a2] }
}
/// `1 + w lp(a) + v lp(b)`, one poles, as one second order section.
fn lifts(w: f64, a: f64, v: f64, b: f64) -> [f64; 5] {
    let (p, q) = (1.0 - a, 1.0 - b);
    [1.0 + w * a + v * b, -(p + q) - w * a * q - v * b * p, p * q, p + q, -p * q]
}
fn lanes(first: [[f64; 5]; 2], second: [[f64; 5]; 2]) -> Coefs {
    std::array::from_fn(|k| [first[0][k] as f32, first[1][k] as f32, second[0][k] as f32, second[1][k] as f32])
}

// ── twice the rate, down and up ──

/// Half band filters: the engine works at 44.1 or 48 kHz whatever the session.
#[derive(Clone)]
struct Halver { h: Vec<f32>, even: [Vec<f32>; 2], odd: [Vec<f32>; 2], up: [Vec<f32>; 2], n: usize }

impl Halver {
    /// `k` is a quarter of the length plus one; `n` the frames at the low rate.
    fn new(k: usize, beta: f64, n: usize) -> Self {
        let len = 4 * k - 1;
        let mid = (len / 2) as f64;
        let mut h: Vec<f64> = (0..2 * k).map(|j| { let x = (2 * j) as f64 - mid; (PI * x / 2.0).sin() / (PI * x) * kaiser(2 * j, len, beta) }).collect();
        let sum: f64 = h.iter().sum();
        h.iter_mut().for_each(|v| *v *= 0.5 / sum);
        let z = || [vec![0.0; 2 * k + n], vec![0.0; 2 * k + n]];
        Self { h: h.iter().map(|v| *v as f32).collect(), even: z(), odd: z(), up: z(), n }
    }
    fn clear(&mut self) {
        self.even.iter_mut().chain(&mut self.odd).chain(&mut self.up).for_each(|v| v.fill(0.0));
    }
    #[inline(always)]
    fn fold(h: &[f32], b: &[f32], out: &mut [f32], g: f32) {
        // Symmetric, so the taps are taken in pairs.
        let k = h.len();
        let n = out.len();
        out.fill(0.0);
        for j in 0..k / 2 {
            let c = h[j] * g;
            let (p, q) = (&b[k - j..k - j + n], &b[1 + j..1 + j + n]);
            for t in 0..n {
                out[t] = mla(c, p[t] + q[t], out[t]);
            }
        }
    }
    fn down(&mut self, e: usize, x: &[f32], out: &mut [f32]) {
        let (k, n) = (self.h.len(), self.n);
        self.even[e].copy_within(n.., 0);
        self.odd[e].copy_within(n.., 0);
        for t in 0..n {
            self.even[e][k + t] = x[2 * t];
            self.odd[e][k + t] = x[2 * t + 1];
        }
        Self::fold(&self.h, &self.even[e], out, 1.0);
        let o = &self.odd[e][k - k / 2..k - k / 2 + n];
        for t in 0..n {
            out[t] += 0.5 * o[t];
        }
    }
    fn up(&mut self, e: usize, x: &[f32], out: &mut [f32]) {
        let (k, n) = (self.h.len(), self.n);
        self.up[e].copy_within(n.., 0);
        self.up[e][k..].copy_from_slice(x);
        let mut y = [0.0f32; 2 * C];
        Self::fold(&self.h, &self.up[e], &mut y[..n], 2.0);
        let o = &self.up[e][k - (k / 2 - 1)..k - (k / 2 - 1) + n];
        for t in 0..n {
            out[2 * t] = y[t];
            out[2 * t + 1] = o[t];
        }
    }
}

/// The unit: any block size, any rate, dry straight through.
pub struct Verb {
    engine: Box<Engine>,
    halves: Vec<Halver>,
    over: usize,
    fill: usize,
    inp: [Vec<f32>; 2],
    wet: [Vec<f32>; 2],
    /// What the dry sound is multiplied by, from this chunk's start to its end.
    dry: (f32, f32),
    asleep: bool,
}

impl Verb {
    /// Everything it will ever need, for this rate. The one call that
    /// allocates, and it is made on the thread that loads.
    pub fn new(sample_rate: f32) -> Self {
        let rate = f64::from(sample_rate);
        let _ = &*WALLS;
        let over = if rate > 150_000.0 { 4 } else if rate > 70_000.0 { 2 } else { 1 };
        let halves = match over { 1 => vec![], 2 => vec![Halver::new(12, 7.0, C)], _ => vec![Halver::new(12, 7.0, C), Halver::new(4, 5.0, 2 * C)] };
        let z = || [vec![0.0; C * over], vec![0.0; C * over]];
        let engine = Box::new(Engine::new(rate / over as f64));
        let d = engine.live.glide[DRY];
        Self { engine, halves, over, fill: 0, inp: z(), wet: z(), dry: (d, d), asleep: true }
    }
    /// New settings. What can glide starts gliding on the next fourth chunk;
    /// a sleeping unit takes them at once.
    pub fn set(&mut self, p: &VerbParams) {
        self.engine.set(&p.washed());
        if self.asleep {
            self.engine.settle();
            let d = self.engine.live.glide[DRY];
            self.dry = (d, d);
        }
    }
    /// Every sound in it let go, and every setting landed.
    pub fn clear(&mut self) {
        self.engine.clear();
        self.halves.iter_mut().for_each(Halver::clear);
        self.inp.iter_mut().chain(&mut self.wet).for_each(|v| v.fill(0.0));
        self.fill = 0;
        let d = self.engine.live.glide[DRY];
        self.dry = (d, d);
        self.asleep = true;
    }
    /// A dial turned while nobody can hear the unit: what was ringing is let
    /// go, and everything stands where it was asked to.
    pub fn land(&mut self) {
        self.clear();
    }
    fn turn_chunk(&mut self) {
        let mut x = [[0.0f32; C]; 2];
        let mut y = [[0.0f32; C]; 2];
        for e in 0..2 {
            match self.over {
                1 => x[e].copy_from_slice(&self.inp[e]),
                2 => self.halves[0].down(e, &self.inp[e], &mut x[e]),
                _ => {
                    let mut m = [0.0f32; 2 * C];
                    self.halves[1].down(e, &self.inp[e], &mut m);
                    self.halves[0].down(e, &m, &mut x[e]);
                }
            }
        }
        let over = self.engine.chunk(&x, &mut y);
        self.dry = (self.dry.1, self.engine.live.glide[DRY]);
        for e in 0..2 {
            match self.over {
                1 => self.wet[e].copy_from_slice(&y[e]),
                2 => self.halves[0].up(e, &y[e], &mut self.wet[e]),
                _ => {
                    let mut m = [0.0f32; 2 * C];
                    self.halves[0].up(e, &y[e], &mut m);
                    self.halves[1].up(e, &m, &mut self.wet[e]);
                }
            }
        }
        if over {
            self.clear();
        }
    }
    /// Nothing but the dry gain until something arrives: the frame it does.
    fn doze(&self, io: &mut [&mut [f32]; 2], from: usize, frames: usize) -> usize {
        let [l, r] = io;
        let (l, r) = (&mut l[from..frames], &mut r[from..frames]);
        let peak = l.iter().chain(&*r).fold(0.0f32, |m, v| m.max(v.abs()));
        let first = if peak < 1.0e-7 { l.len() } else { l.iter().zip(&*r).position(|(a, b)| a.abs().max(b.abs()) >= 1.0e-7).unwrap_or(l.len()) };
        if self.dry.1 != 1.0 {
            l[..first].iter_mut().chain(&mut r[..first]).for_each(|v| *v *= self.dry.1);
        }
        from + first
    }
    /// Two ears in place, any number of frames.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let io = &mut [left, right];
        let mut at = 0;
        let whole = C * self.over;
        while at < frames {
            if self.asleep {
                at = self.doze(io, at, frames);
                if at == frames {
                    return;
                }
                self.asleep = false;
            }
            let n = (frames - at).min(whole - self.fill);
            let f = self.fill;
            let step = (self.dry.1 - self.dry.0) / whole as f32;
            for e in 0..2 {
                let io = &mut io[e][at..at + n];
                self.inp[e][f..f + n].copy_from_slice(io);
                let wet = &self.wet[e][f..f + n];
                if self.dry == (1.0, 1.0) {
                    for t in 0..n {
                        io[t] += wet[t];
                    }
                } else {
                    for t in 0..n {
                        io[t] = io[t] * (self.dry.0 + step * (f + t) as f32) + wet[t];
                    }
                }
            }
            self.fill += n;
            at += n;
            if self.fill == whole {
                self.fill = 0;
                self.turn_chunk();
            }
        }
    }
    /// One channel in place: both ears get it, and half their sum comes out.
    pub fn process_mono(&mut self, x: &mut [f32]) {
        for x in x.chunks_mut(64) {
            let mut ears = [[0.0f32; 64]; 2];
            let [l, r] = &mut ears;
            let (l, r) = (&mut l[..x.len()], &mut r[..x.len()]);
            l.copy_from_slice(x);
            r.copy_from_slice(x);
            self.process(l, r);
            for ((x, l), r) in x.iter_mut().zip(l).zip(r) {
                *x = 0.5 * (*l + *r);
            }
        }
    }
    /// What it holds, bytes.
    pub fn bytes(&self) -> usize {
        let r = |r: &Ring| r.buf.len() * 4;
        let e = &self.engine;
        let v = |v: &[Vec<f32>; 2]| (v[0].len() + v[1].len()) * 4;
        size_of::<Self>() + 3 * size_of::<Shape>()
            + e.send.iter().chain(&e.diff).chain(&e.lines).map(r).sum::<usize>()
            + e.springs.lines.len() * SPRING_LINE * 4 + (PART + 1) * SPRING_LANES * 4
            + v(&e.springs.inp) + v(&e.springs.out)
            + self.halves.iter().map(|h| v(&h.even) + v(&h.odd) + v(&h.up)).sum::<usize>()
    }
}

// ── the picture ─────────────────────────────────────────────────────────────

/// Columns of each of the picture's three lines.
pub const PICTURE_COLUMNS: usize = 96;
/// How many seconds the glass spans, category by category: fixed, so that
/// TIME is seen to move the tail.
pub const PICTURE_SPAN: [f32; 7] = [3.0, 8.5, 21.0, 8.5, 8.5, 1.7, 2.7];
/// What silence is drawn at once a tail has shut, dB.
const PICTURE_FLOOR: f64 = -120.0;

/// The tail as the settings make it, for the glass: `3 + 3 x 96 + 3 n`
/// numbers.
///
/// `[0]` is the span in seconds, `[1]` and `[2]` the wet's and the dry's
/// level from MIX in dB, -60 at the least. Then three lines of 96 columns in
/// dB: the middle, 4 kHz and 125 Hz, column `i` standing at
/// `span x ((i + 0.5) / 96)^2`. Then `n` strokes, three numbers each: the
/// time of the foot in seconds, the level in dB, the time of the head. 0 dB
/// is the dry sound; what lies under -60 or over 0 is for the glass to cut.
pub fn picture(p: &VerbParams) -> Vec<f32> {
    let p = &p.washed();
    let k = kind_of(p.kind);
    let db = |g: f64| 20.0 * g.max(1.0e-6).log10();
    let (dry, wet) = mix_gains(p.mix);
    let (dry, wet) = (db(f64::from(dry)).max(-60.0), db(f64::from(wet)).max(-60.0));
    let (t60, tone) = (f64::from(time_s(k, p.time)), f64::from(tone_hz(k, p.tone)));
    let (pre, span) = (f64::from(predelay_s(p.predelay)), f64::from(PICTURE_SPAN[k]));
    let (edge, shape) = (f64::from(edge_s(p.edge)), f64::from(shape_db(k, p.shape)));
    let (near, bottom) = (f64::from(p.distance), KINDS[k].bass * f64::from(bass_at(p.bass)));
    let top = wet - 4.0;
    let dull = (4_000.0 / tone).powi(2);
    let cut = low_cut_hz(p.low_cut).map_or(0.0, |hz| 10.0 * (1.0 + (f64::from(hz) / 125.0).powi(4)).log10());
    // Each line is a time and how much lower it starts.
    let lines = if k >= GATED {
        [(t60, 0.0), (t60, 10.0 * (1.0 + dull).log10()), (t60, cut - f64::from(bass_db(p.bass)))]
    } else {
        [(t60, 0.0), (t60 / (1.0 + dull), 0.0), (t60 * (0.35 + 0.65 * bottom), cut)]
    };
    let level = |t: f64, lower: f64, s: f64| -> f64 {
        let line = match k {
            DOME => {
                let power = |db: f64| 10f64.powf(db / 10.0);
                let (front, back) = (-60.0 * s / (0.60 * t), -60.0 * s / (1.05 * t) - 10.0 * (1.0 - near));
                10.0 * (power(front) + power(back)).max(1.0e-30).log10()
            }
            GATED | REVERSE => {
                let lean = shape * (s / t - if k == GATED { 0.5 } else { 1.0 });
                let shut = ((s - t) / edge).clamp(0.0, 1.0);
                lean + 2.0 * db((0.5 * PI * shut).cos())
            }
            _ => -60.0 * s / t,
        };
        (top + line - lower).max(PICTURE_FLOOR)
    };
    let mut out = vec![PICTURE_SPAN[k], wet as f32, dry as f32];
    for (t, lower) in lines {
        out.extend((0..PICTURE_COLUMNS).map(|i| {
            let s = span * ((i as f64 + 0.5) / PICTURE_COLUMNS as f64).powi(2) - pre;
            if s < 0.0 { -60.0 } else { level(t, lower, s) as f32 }
        }));
    }
    let mut stroke = |foot: f64, level: f64, head: f64| {
        out.extend([(pre + foot) as f32, level.max(PICTURE_FLOOR) as f32, (pre + head) as f32]);
    };
    match k {
        ROOM | HALL | DOME => {
            let metres = f64::from(size_at(k, p.size) / SIZE_NOON[k]);
            let walls = &WALLS[k].left;
            let loudest = walls.iter().fold(0.0, |m: f64, b| m.max(b.g));
            let first = 10.0 * ((1.0 - near).powf(1.3) + 0.03).log10();
            for b in walls {
                stroke(b.t * metres, top + db(b.g / loudest) + first, b.t * metres);
            }
            if k == DOME {
                let (round, echo) = (dome_round_s(metres), f64::from(p.echo));
                for (n, fall) in DOME_RETURNS {
                    stroke(round * n, top + 2.0 * db(echo) + db(fall * ten_to(-3.0 * round * n / t60 + 0.14)), round * n);
                }
            }
        }
        PLATE => stroke(0.040 * f64::from(p.chirp), top, 0.0),
        SPRING => {
            let trip = 0.001 * f64::from(size_at(SPRING, p.size));
            for n in 0..6 {
                let s = trip * f64::from(2 * n + 1);
                stroke(s, top - 60.0 * s / t60 + 3.0, s + 0.6 * trip * f64::from(p.chirp));
            }
        }
        _ => {}
    }
    out
}
