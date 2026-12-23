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

use std::f64::consts::{PI, SQRT_2, TAU};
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
            echo: 0.5,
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
    #[cfg_attr(not(feature = "recorder"), allow(dead_code))]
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
const FRONT: usize = C + 8;
const LINES: usize = 16;
/// Channels of the diffuser: 0 to 3 are left, 4 to 7 right.
const CH: usize = 8;
const TAPS: usize = 4 + CELLS_MOST;
/// Fours of taps: every channel may have one that is not full.
const FOURS: usize = TAPS / 4 + CH;
/// Chunks a change of places (sizes, taps, category) takes: 32 ms at 48 kHz.
const FADE: usize = 48;
/// Chunks after one such change before the next. While one runs every place is
/// read twice; a dial that is being turned gets one in 64 ms, which is as even
/// to the ear as one after another and costs half as much.
const PAUSE: usize = 48;

/// One chunk of one channel.
type Row = [f32; C];
/// A chunk as it is read from a ring, with room for a reader between frames.
type Win = [f32; FRONT];
static NOTHING: Win = [0.0; FRONT];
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

/// `a b + c`, in one step where the machine has it. Where it has not, the two
/// steps are taken: the library's stand-in would cost a hundred.
#[inline(always)]
fn mla(a: f32, b: f32, c: f32) -> f32 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// One sound fading from an old place to a new one.
///
/// Two places that hear the same thing share it in a straight line. Two that
/// hear unlike things would be 3 dB down half way, and in a tank that is lost
/// again at every pass: a hall would sink under a hand on SIZE. Which of the
/// two it is depends on the note, and low ones are alike at any small distance.
/// So it is measured: how loud either place is and how much they have in
/// common, over the last few milliseconds, and the middle of the fade is
/// lifted by what the sum of the two would lack.
#[derive(Clone, Copy, Default)]
struct Blend {
    old: f32,
    new: f32,
    both: f32,
    lift: f32,
}

impl Blend {
    /// What is known of the two so far, let go by `keep`, and these on top.
    #[inline(always)]
    fn hear(&mut self, keep: f32, [old, new, both]: [f32; 3]) {
        self.old = mla(keep, self.old, old);
        self.new = mla(keep, self.new, new);
        self.both = mla(keep, self.both, both);
        // Half way there each has half its gain. Two of a kind that are turned
        // over would ask for more than unlike ones ever can: that is let be.
        let (each, sum) = (self.old + self.new, self.old + self.new + 2.0 * self.both);
        let lack = if sum > each { (2.0 * each / sum).sqrt() } else { 2.0f32.sqrt() } - 1.0;
        self.lift += (1.0 - keep) * (lack.max(0.0) - self.lift);
    }

    /// What both are multiplied by, `w` of the way there: nothing at the ends.
    #[inline(always)]
    fn over(&self, w: f32) -> f32 {
        mla(4.0 * self.lift, w * (1.0 - w), 1.0)
    }

    /// A chunk of `a` fading into `b`, each with its gain, `w0` of the way
    /// there at the start.
    #[inline(always)]
    fn fade(&mut self, (a, ga): (&Row, f32), (b, gb): (&Row, f32), w0: f32) -> Row {
        const KEEP: f32 = 0.90;
        if w0 == 0.0 {
            *self = Self::default();
        }
        // Half of the chunk says as much of either as the whole.
        let mut acc = [[0.0f32; 4]; 3];
        for (a, b) in a[..C / 2].chunks_exact(4).zip(b[..C / 2].chunks_exact(4)) {
            for i in 0..4 {
                acc[0][i] = mla(a[i], a[i], acc[0][i]);
                acc[1][i] = mla(b[i], b[i], acc[1][i]);
                acc[2][i] = mla(a[i], b[i], acc[2][i]);
            }
        }
        let [aa, bb, ab] = acc.map(|v| (v[0] + v[2]) + (v[1] + v[3]));
        let l0 = self.over(w0);
        self.hear(KEEP, [ga * ga * aa, gb * gb * bb, ga * gb * ab]);
        let w1 = w0 + 1.0 / FADE as f32;
        let l1 = self.over(w1);
        let (p, q) = ((1.0 - w0) * l0 * ga, w0 * l0 * gb);
        let (dp, dq) = ((1.0 - w1) * l1 * ga - p, w1 * l1 * gb - q);
        std::array::from_fn(|t| mla(a[t], mla(dp, RAMP[t], p), b[t] * mla(dq, RAMP[t], q)))
    }

    /// The same for one sample of the coils' time.
    #[inline(always)]
    fn step(&mut self, a: f32, b: f32, w: f32) -> f32 {
        self.hear(0.985, [a * a, b * b, a * b]);
        self.over(w) * mla(w, b - a, a)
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
        Self { buf: vec![0.0; FRONT + len + 8], len, head: 0, lap: false }
    }

    /// Fresh memory is only a promise until it is written to. Kept here,
    /// where nobody is waiting, and not on the audio thread.
    fn warm(&mut self) {
        std::hint::black_box(&mut self.buf[..]).fill(0.0);
    }

    #[inline(always)]
    fn put(&mut self, x: &Row) {
        let at = FRONT + self.head;
        self.buf[at..at + C].copy_from_slice(x);
        if self.head + C == self.len {
            let len = self.len;
            self.buf.copy_within(len..len + FRONT, 0);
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
        let s = self.head + FRONT;
        let at = if back <= s {
            s - back
        } else if self.lap {
            s + self.len - back
        } else {
            return &NOTHING;
        };
        self.buf[at..at + FRONT].try_into().unwrap()
    }

    fn clear(&mut self) {
        self.head = 0;
        self.lap = false;
        self.buf[..FRONT].fill(0.0);
    }
}

/// Six point Lagrange, nodes at delays -2 to 3 round the whole part, in the
/// order a window is read: the oldest first.
#[inline]
fn six(mu: f32) -> [f32; 6] {
    let (a, b, c, d, e, f) = (mu + 2.0, mu + 1.0, mu, mu - 1.0, mu - 2.0, mu - 3.0);
    [
        a * b * c * d * e / 120.0,
        a * b * c * d * f / -24.0,
        a * b * c * e * f / 12.0,
        a * b * d * e * f / -12.0,
        a * c * d * e * f / 24.0,
        b * c * d * e * f / -120.0,
    ]
}

/// One line read at a place that drifts from `d0` to `d1` over the chunk. Each
/// end has a window of its own: MOTION thrown moves the place by frames in one
/// chunk, and weights for a place outside their nodes are huge.
#[inline(always)]
fn drift(r: &Ring, d0: f32, d1: f32, out: &mut Row) {
    let read = |d: f32| {
        let n = d.floor();
        (six(d - n), r.win(n as usize + 3))
    };
    let ((c0, w0), (c1, w1)) = (read(d0), read(d1));
    for t in 0..C {
        let mut y = c0[0] * w0[t];
        let mut z = c1[0] * w1[t];
        for i in 1..6 {
            y = mla(c0[i], w0[t + i], y);
            z = mla(c1[i], w1[t + i], z);
        }
        out[t] = mla(z - y, RAMP[t], y);
    }
}

/// Eight numbers through a Hadamard matrix, not scaled.
#[inline(always)]
fn butterfly(a: [f32; 8]) -> [f32; 8] {
    let b = [a[0] + a[1], a[0] - a[1], a[2] + a[3], a[2] - a[3], a[4] + a[5], a[4] - a[5], a[6] + a[7], a[6] - a[7]];
    let c = [b[0] + b[2], b[1] + b[3], b[0] - b[2], b[1] - b[3], b[4] + b[6], b[5] + b[7], b[4] - b[6], b[5] - b[7]];
    [c[0] + c[4], c[1] + c[5], c[2] + c[6], c[3] + c[7], c[0] - c[4], c[1] - c[5], c[2] - c[6], c[3] - c[7]]
}
/// One over the root of eight: what makes it keep the energy.
const EIGHTH: f32 = 0.353_553_39;

/// Eight rows through a Hadamard matrix, scaled to keep their energy.
#[inline(always)]
fn h8(x: &[&Row; 8], out: &mut [Row; 8]) {
    for t in 0..C {
        let y = butterfly(std::array::from_fn(|i| x[i][t]));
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
fn turn4(a: [f32; 4], b: [f32; 4], c: [f32; 4], d: [f32; 4]) -> [[f32; 4]; 4] {
    let (p, q) = ([a[0], b[0], a[1], b[1]], [a[2], b[2], a[3], b[3]]);
    let (r, s) = ([c[0], d[0], c[1], d[1]], [c[2], d[2], c[3], d[3]]);
    [[p[0], p[1], r[0], r[1]], [p[2], p[3], r[2], r[3]], [q[0], q[1], s[0], s[1]], [q[2], q[3], s[2], s[3]]]
}

/// Four frames of a row.
#[inline(always)]
fn four(r: &Row, t: usize) -> [f32; 4] {
    [r[t], r[t + 1], r[t + 2], r[t + 3]]
}

/// Four settings at the chunk's start, and what each gains a frame.
#[inline(always)]
fn way(from: &[f32], to: &[f32]) -> ([f32; 4], [f32; 4]) {
    let a: [f32; 4] = from.try_into().unwrap();
    let b: [f32; 4] = to.try_into().unwrap();
    (a, std::array::from_fn(|i| (b[i] - a[i]) * (1.0 / C as f32)))
}

/// Where a setting stands at a chunk's start and at its end.
type Span<'a> = (&'a [f32], &'a [f32]);

/// `y = k0 h + k1 l`, where `h` is a one pole of the input and `l` a one pole
/// of `h`: four lines side by side. `M`: the settings are on their way, and
/// are drawn across the chunk instead of stepping at its edge.
#[inline(always)]
fn poles4<const M: bool>(x: [&Row; 4], out: &mut [Row], [ah, k0, k1]: [Span<'_>; 3], al: f32, h: &mut [f32], l: &mut [f32]) {
    let out: &mut [Row; 4] = out.try_into().unwrap();
    let ((mut ah, da), (mut k0, d0), (mut k1, d1)) = (way(ah.0, ah.1), way(k0.0, k0.1), way(k1.0, k1.1));
    let mut hs: [f32; 4] = (&*h).try_into().unwrap();
    let mut ls: [f32; 4] = (&*l).try_into().unwrap();
    let mut t = 0;
    while t < C {
        let mut f = turn4(four(x[0], t), four(x[1], t), four(x[2], t), four(x[3], t));
        for v in &mut f {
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
        let f = turn4(f[0], f[1], f[2], f[3]);
        for i in 0..4 {
            out[i][t..t + 4].copy_from_slice(&f[i]);
        }
        t += 4;
    }
    h.copy_from_slice(&hs);
    l.copy_from_slice(&ls);
}

/// `y = c0 x + c1 lp(x)` on four channels side by side.
#[inline(always)]
fn tones4<const M: bool>(x: &mut [Row], [a, c0, c1]: [Span<'_>; 3], z: &mut [f32]) {
    let x: &mut [Row; 4] = x.try_into().unwrap();
    let ((mut a, da), (mut c0, d0), (mut c1, d1)) = (way(a.0, a.1), way(c0.0, c0.1), way(c1.0, c1.1));
    let mut s: [f32; 4] = (&*z).try_into().unwrap();
    let mut t = 0;
    while t < C {
        let mut f = turn4(four(&x[0], t), four(&x[1], t), four(&x[2], t), four(&x[3], t));
        for v in &mut f {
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
        let f = turn4(f[0], f[1], f[2], f[3]);
        for i in 0..4 {
            x[i][t..t + 4].copy_from_slice(&f[i]);
        }
        t += 4;
    }
    z.copy_from_slice(&s);
}

/// Two second order sections for two channels in one register: lanes 0 and 1
/// are the first section, lanes 2 and 3 the second, which takes what the first
/// gave a frame ago. Coefficients are drawn across the chunk when they move.
#[derive(Clone, Copy, Default)]
struct Pair {
    s0: [f32; 4],
    s1: [f32; 4],
    y: [f32; 4],
}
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
                for (c, d) in c.as_flattened_mut().iter_mut().zip(d.as_flattened()) {
                    *c += d;
                }
            }
            let v = [l[t], r[t], y[0], y[1]];
            for i in 0..4 {
                y[i] = mla(v[i], c[0][i], s0[i]);
            }
            for i in 0..4 {
                s0[i] = mla(v[i], c[1][i], mla(y[i], c[3][i], s1[i]));
            }
            for i in 0..4 {
                s1[i] = mla(v[i], c[2][i], y[i] * c[4][i]);
            }
            l[t] = y[2];
            r[t] = y[3];
        }
        settle_down(&mut s0);
        settle_down(&mut s1);
        settle_down(&mut y);
        (self.s0, self.s1, self.y) = (s0, s1, y);
    }
}

/// A state that has died away is nothing, and not a denormal.
#[inline(always)]
fn settle_down(z: &mut [f32]) {
    for v in z {
        if v.abs() < 1.0e-20 {
            *v = 0.0;
        }
    }
}

/// Second order Butterworth, low or high pass, `g = tan(pi f / fs)`.
fn butter(g: f64, high: bool) -> [f64; 5] {
    let n = 1.0 / (1.0 + SQRT_2 * g + g * g);
    let (a1, a2) = (2.0 * (g * g - 1.0) * n, (1.0 - SQRT_2 * g + g * g) * n);
    if high {
        [n, -2.0 * n, n, -a1, -a2]
    } else {
        [g * g * n, 2.0 * g * g * n, g * g * n, -a1, -a2]
    }
}

/// `1 + w lp(a) + v lp(b)`, one poles, as one second order section.
fn lifts(w: f64, a: f64, v: f64, b: f64) -> [f64; 5] {
    let (p, q) = (1.0 - a, 1.0 - b);
    [1.0 + w * a + v * b, -(p + q) - w * a * q - v * b * p, p * q, p + q, -p * q]
}

fn lanes(first: [[f64; 5]; 2], second: [[f64; 5]; 2]) -> Coefs {
    std::array::from_fn(|k| [first[0][k] as f32, first[1][k] as f32, second[0][k] as f32, second[1][k] as f32])
}

/// The coefficient of a one pole at `hz`.
fn pole(hz: f64, fs: f64) -> f64 {
    1.0 - (-TAU * hz.min(0.48 * fs) / fs).exp()
}

/// Kaiser's window, point `i` of `n`.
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

// ── what a category is ──────────────────────────────────────────────────────

/// What a category is, in numbers. Times in seconds, at SIZE's noon.
#[derive(Clone, Copy)]
struct Kind {
    /// How much longer the bottom lasts than the middle, with BASS at noon.
    bass: f64,
    /// The shortest and the longest line. Not used where there is no tank.
    lines: (f64, f64),
    /// The longest wait of each stage of the diffuser. Gated and Reverse work
    /// theirs out from how long they stand open.
    diff: [f64; 3],
    /// SIZE moves lines and diffuser by `8^(this x (v - 0.5))`.
    grow: f64,
    /// How far the two halves of the tank are turned into each other: at 45
    /// degrees they are one tank, at a few they are two with a door between.
    join: f64,
    /// Where the wet sound's top ends, Hz, and the shelf under 300 Hz, dB.
    top: f64,
    warm: f64,
    /// The deepest drift of a line, MOTION full.
    drift: f64,
    /// Where its tables start: the least coloured and most even of 400 tried.
    seed: u64,
    /// What pink noise still found between the categories, dB.
    trim: f64,
}

const KINDS: [Kind; 7] = [
    Kind {
        bass: 1.00,
        lines: (0.0464, 0.1168),
        diff: [0.0023, 0.0067, 0.0170],
        grow: 0.45,
        join: 45.0,
        top: 12_000.0,
        warm: 1.0,
        drift: 0.000_55,
        seed: 142,
        trim: 1.1,
    },
    Kind {
        bass: 1.12,
        lines: (0.0840, 0.2040),
        diff: [0.0037, 0.0127, 0.0350],
        grow: 0.45,
        join: 45.0,
        top: 10_000.0,
        warm: 1.5,
        drift: 0.000_80,
        seed: 188,
        trim: 1.6,
    },
    Kind {
        bass: 0.92,
        lines: (0.0880, 0.2390),
        diff: [0.0043, 0.0150, 0.0430],
        grow: 0.45,
        join: 14.0,
        top: 9_000.0,
        warm: 1.0,
        drift: 0.000_80,
        seed: 292,
        trim: 2.2,
    },
    Kind {
        bass: 1.25,
        lines: (0.0700, 0.1900),
        diff: [0.0019, 0.0067, 0.0190],
        grow: 0.45,
        join: 45.0,
        top: 10_500.0,
        warm: 0.5,
        drift: 0.000_75,
        seed: 256,
        trim: 0.6,
    },
    Kind {
        bass: 1.00,
        lines: (0.0, 0.0),
        diff: [0.0013, 0.0041, 0.0097],
        grow: 0.45,
        join: 45.0,
        top: 9_000.0,
        warm: 0.0,
        drift: 0.000_75,
        seed: 1,
        trim: 3.8,
    },
    Kind {
        bass: 1.00,
        lines: (0.0, 0.0),
        diff: [0.0; 3],
        grow: 0.50,
        join: 45.0,
        top: 12_000.0,
        warm: 1.0,
        drift: 0.0,
        seed: 1,
        trim: 0.4,
    },
    Kind {
        bass: 1.00,
        lines: (0.0, 0.0),
        diff: [0.0; 3],
        grow: 0.50,
        join: 45.0,
        top: 12_000.0,
        warm: 0.5,
        drift: 0.0,
        seed: 1,
        trim: 0.6,
    },
];

/// The longest wait each stage of the diffuser may have, seconds.
const DIFF_MAX: [f64; 3] = [0.011, 0.030, 0.076];
/// The longest swell, edge and pre-delay together, and room. It is also the
/// longest it can hold a sound back, which is what an export waits for
/// (`tail_desk::unit_gap_s`).
pub(crate) const SEND_MAX_S: f64 = 2.75;
/// Under this the losses of a line are BASS's, Hz.
const LOW_HZ: f64 = 160.0;
/// The shelf that warms the wet sound, and where its two sides become one.
const WARM_HZ: f64 = 300.0;
const SIDE_HZ: f64 = 180.0;
/// How much of the difference of the ears is taken out at the bottom.
const NARROW: f64 = 0.6;

/// The signs the lines are written with. They cost nothing, and they keep the
/// ears' pickups from lining up with the rows of the matrix. One set for every
/// category: a sign cannot slide, so a set each would tick when they change.
const SIGN: [f32; LINES] = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0, 1.0, -1.0];

/// A small generator for the tables, which are worked out when a unit is built.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// From 0 up to 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// From half under nothing to half over it.
    fn about(&mut self) -> f64 {
        self.unit() - 0.5
    }
    fn shuffled<const N: usize>(&mut self) -> [usize; N] {
        let mut v = std::array::from_fn(|i| i);
        for i in (1..N).rev() {
            v.swap(i, (self.next() % (i as u64 + 1)) as usize);
        }
        v
    }
}

/// Where a category's lines, waits and pickups stand, as shares. Which ear
/// hears which line, and with what sign, is the same for all: even lines at
/// their ends, odd ones on the way there, and the right ear is the left with
/// lines 4 to 7 of each half turned over.
struct Tables {
    /// Where each line sits between the shortest and the longest.
    place: [f64; LINES],
    /// Each stage's waits, as shares of its longest.
    diff: [[f64; CH]; 3],
    /// How far along its line a pickup sits: 1 is the far end.
    heard: [f64; LINES],
}

impl Tables {
    fn new(kind: usize, seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x51ED_270B) ^ ((kind as u64) << 40));
        let order = r.shuffled::<LINES>();
        let place = std::array::from_fn(|i| {
            if kind == DOME {
                // Two spaces, each with its own eight, shortest first.
                ((i % 8) as f64 + 0.5 + 0.7 * r.about()) / 8.0
            } else {
                (order[i] as f64 + 0.5 + 0.7 * r.about()) / LINES as f64
            }
        });
        let diff = std::array::from_fn(|_| {
            let v = r.shuffled::<CH>();
            v.map(|v| (v as f64 + if v == 0 { 0.0 } else { 0.8 * r.about() }) / 7.4)
        });
        let spots = r.shuffled::<8>();
        let heard = std::array::from_fn(|i| {
            if i % 2 == 0 {
                1.0
            } else {
                0.10 + 0.75 * (spots[i / 2] as f64 + 0.8 * r.about()) / 7.5
            }
        });
        Self { place, diff, heard }
    }
}

/// One reflection of a box: how long after the straight sound, how loud, from
/// the left or not, and off how many walls.
#[derive(Clone, Copy)]
struct Bounce {
    t: f64,
    g: f64,
    left: bool,
    walls: usize,
}

/// The strongest reflections of a box from a source left of the middle and
/// from one right of it.
struct Walls {
    left: Vec<Bounce>,
    right: Vec<Bounce>,
}

/// The boxes of Room, Hall and Dome, by their mirror images. Worked out when
/// the first unit is built, on the thread that loads it.
static WALLS: LazyLock<[Walls; 3]> = LazyLock::new(|| {
    [
        // Width, depth and height; how far off the middle the sources stand,
        // how deep they and the listener; at what height; how many are kept,
        // the first no sooner than, and no two nearer than, seconds.
        Walls::new([5.6, 7.0, 2.9], 0.17, (0.72, 0.36), 0.43, 12, (0.0, 0.000_45), 7),
        Walls::new([19.0, 40.0, 14.0], 0.20, (0.80, 0.40), 0.18, 12, (0.008, 0.001_6), 11),
        Walls::new([25.0, 25.0, 31.0], 0.18, (0.70, 0.33), 0.06, 8, (0.012, 0.004_0), 17),
    ]
});

impl Walls {
    fn new(room: [f64; 3], off: f64, deep: (f64, f64), high: f64, keep: usize, apart: (f64, f64), seed: u64) -> Self {
        let ear = [room[0] * 0.47, room[1] * deep.1, room[2] * high];
        let source = |x: f64| [room[0] * (0.5 + x), room[1] * deep.0, room[2] * high * 1.07];
        Self {
            left: bounces(room, source(-off), ear, keep, apart, seed),
            right: bounces(room, source(1.05 * off), ear, keep, apart, seed + 1),
        }
    }
}

fn bounces(room: [f64; 3], from: [f64; 3], ear: [f64; 3], keep: usize, apart: (f64, f64), seed: u64) -> Vec<Bounce> {
    let mut r = Rng(seed);
    let far = |p: [f64; 3]| (0..3).map(|i| (p[i] - ear[i]).powi(2)).sum::<f64>().sqrt();
    let straight = far(from);
    let image = |n: i32, i: usize| {
        if n % 2 == 0 {
            f64::from(n) * room[i] + from[i]
        } else {
            f64::from(n + 1) * room[i] - from[i]
        }
    };
    let mut all = vec![];
    for a in -2i32..=2 {
        for b in -2i32..=2 {
            for c in -2i32..=2 {
                let walls = a.abs() + b.abs() + c.abs();
                if walls == 0 || walls > 3 {
                    continue;
                }
                let p = [image(a, 0), image(b, 1), image(c, 2)];
                all.push(Bounce {
                    // No wall stands quite where a box would have it.
                    t: (far(p) - straight) / 343.0 * (1.0 + 0.05 * r.about()),
                    g: straight.max(1.0) / far(p) * 0.82f64.powi(walls),
                    left: p[0] < ear[0],
                    walls: walls as usize,
                });
            }
        }
    }
    all.sort_by(|x, y| y.g.total_cmp(&x.g));
    let mut out: Vec<Bounce> = vec![];
    for b in all {
        if b.t > apart.0 && out.len() < keep && out.iter().all(|o| (o.t - b.t).abs() > apart.1) {
            out.push(b);
        }
    }
    out
}

/// One walk round the Dome's wall, seconds, at this share of SIZE's noon.
fn dome_round_s(metres: f64) -> f64 {
    PI * f64::from(SIZE_NOON[DOME]) * metres / 343.0
}
/// After how many walks the Dome's sound comes back, and how loud.
const DOME_RETURNS: [(f64, f64); 3] = [(1.0, 1.0), (2.0, 0.5), (3.0, 0.22)];

/// The Plate's four clusters of eight taps, one a channel: when each begins,
/// how far apart its channels stand and how much later the right side is, all
/// in seconds, and how loud it is before the sheet's own decay. The first is
/// the blow; the others carry the sheet until its lines have come round, or
/// there is a hole 45 ms in.
const PLATE_CLUSTERS: [(f64, f64, f64, f64); 4] = [
    (0.0, 0.0009, 0.0002, 1.0),
    (0.0200, 0.0017, 0.0006, 0.70),
    (0.0420, 0.0019, 0.0007, 0.40),
    (0.0660, 0.0021, 0.0005, 0.25),
];
/// Which channel takes which tap of a cluster: a different way through the
/// diffuser for each.
const PLATE_WAYS: [[usize; CH]; 4] = [
    [0, 1, 2, 3, 4, 5, 6, 7],
    [2, 7, 0, 5, 6, 3, 4, 1],
    [5, 4, 7, 6, 1, 0, 3, 2],
    [3, 6, 5, 0, 7, 2, 1, 4],
];

/// Taps of a tail that has an end, and as many as it may have: one that lasts
/// longer than this many seconds gets more of them.
const CELLS: usize = 160;
const CELLS_MOST: usize = 320;
const CELLS_FOR_S: f64 = 0.55;
/// One of them: where in its own share of the whole it stands, its sign, and
/// which of the four channels of its time it takes.
#[derive(Clone, Copy)]
struct Cell {
    off: f64,
    sign: f64,
    way: f64,
}
/// The channels in the order a finite tail runs through them: the later ones
/// are the darker in a gate and the brighter in a reverse.
const RUN: [usize; CH] = [0, 4, 1, 5, 2, 6, 3, 7];

fn cells(kind: usize) -> [Cell; CELLS_MOST] {
    let mut r = Rng(0xA5A5_1234 + kind as u64);
    std::array::from_fn(|_| {
        let off = 0.5 + 0.85 * r.about();
        let sign = if r.next() & 1 == 0 { -1.0 } else { 1.0 };
        Cell { off, sign, way: r.unit() * 4.0 }
    })
}

/// Allpasses in each of the eight parts of a trip down a spring: so many of the
/// second order, and one of the first.
const PAIRS: usize = 8;
const PARTS: usize = 8;
/// Three coils, there and back, each in eight parts: all side by side.
const COIL_LANES: usize = 6 * PARTS;
/// The coils' trips against SIZE's: the left one, the right one, and the one in
/// the middle. That is the shortest, so a spring speaks from where the sound is
/// and the sides open after it.
const TRIPS: [f64; 3] = [1.0, 1.127, 0.917];
/// Samples a coil's plain wait may take, at its own rate.
const COIL_WAIT: usize = 1024;
/// What each coil takes from each side, and gives to it.
const COIL_IN: [[f32; 3]; 2] = [[0.80, 0.25, 0.54], [0.25, 0.80, 0.54]];
const COIL_OUT: [[f32; 3]; 2] = [[0.86, 0.28, 0.42], [0.28, 0.86, 0.42]];

/// One trip of the wire, seconds.
fn trip_s(size: f32) -> f64 {
    0.001 * f64::from(size_at(SPRING, size))
}

/// Frames of the engine to one of the coils', about 9.6 kHz.
fn coil_every(fs: f64) -> usize {
    (fs / 9_600.0).round() as usize
}

/// The wire at each sixteenth of CHIRP for coils that run at 8.82 kHz: the two
/// coefficients that part every pitch from 1 to 4 kHz from the lowest by as
/// much time as [`wire`]'s own do at 9.6 kHz, by least squares, to 0.2 ms up to
/// noon and 1 ms past it.
const SLOW_WIRE: [(f64, f64); 17] = [
    (0.0, 0.0), (0.0979, 0.0), (0.1920, 0.0037), (0.2819, 0.0102), (0.3669, 0.0188), (0.4460, 0.0286),
    (0.5183, 0.0385), (0.5823, 0.0472), (0.6361, 0.0531), (0.6677, 0.0678), (0.7004, 0.0851), (0.7337, 0.1048),
    (0.7667, 0.1268), (0.7983, 0.1507), (0.8276, 0.1762), (0.8540, 0.2027), (0.8770, 0.2298),
];

/// The two coefficients of the coils' allpasses. Nothing at 0, the real wire at
/// noon, and past it more of a wire than there is.
///
/// Up to noon both poles stand on the same place under the highest pitch, and
/// further out the more CHIRP. Further than at noon they part only the last few
/// hundred Hz any more and bring the rest together again, so past noon they
/// come down towards 3.8 kHz as a pair instead: every pitch goes on coming
/// later as the dial goes up.
///
/// The dial is laid out at 9.6 kHz. A session at 44.1 kHz has coils at 8.82,
/// where the same coefficients would be another wire.
fn wire(v: f64, fs: f64) -> (f64, f64) {
    if fs > 9_200.0 {
        let past = (2.0 * v - 1.0).max(0.0);
        let far = 0.92 * v.min(0.5) + 0.12 * past;
        return (2.0 * far * (0.215 * PI * past.sqrt()).cos(), far * far);
    }
    let i = ((16.0 * v) as usize).min(15);
    let (a, b, w) = (SLOW_WIRE[i], SLOW_WIRE[i + 1], 16.0 * v - i as f64);
    (a.0 + (b.0 - a.0) * w, a.1 + (b.1 - a.1) * w)
}

/// How long the allpasses of one trip make a pitch wait, and the joints between
/// its eight parts, a sample each: samples of the coils' own.
fn wire_waits((c, d): (f64, f64), hz: f64, fs: f64) -> f64 {
    // The wait of 1 + c / z + d / z^2 turned round, and of the first order
    // that goes with every eight of them.
    let (cos, a) = ((TAU * hz / fs).cos(), 0.5 * c);
    let pair = {
        let (re, im) = (1.0 + c * cos + d * (2.0 * cos * cos - 1.0), (1.0 - cos * cos).max(0.0).sqrt() * (c + 2.0 * d * cos));
        let (p, q) = (c * cos + 2.0 * d * (2.0 * cos * cos - 1.0), (1.0 - cos * cos).max(0.0).sqrt() * (c + 4.0 * d * cos));
        2.0 - 2.0 * (p * re + q * im) / (re * re + im * im)
    };
    let one = (1.0 - a * a) / (1.0 + 2.0 * a * cos + a * a);
    PARTS as f64 * (PAIRS as f64 * pair + one + 1.0)
}

// ── settings into places and goals ──────────────────────────────────────────

/// Every place sound is read from, and the gains that belong to a place. A
/// place cannot slide without bending the pitch, so it is faded from the old
/// list to the new one.
#[derive(Clone)]
struct Places {
    /// Taps in fours that share a channel, so that four cost less than twice
    /// what one does.
    fours: usize,
    ch: [u8; FOURS],
    side: [[u8; 4]; FOURS],
    at: [[u32; 4]; FOURS],
    gain: [[f32; 4]; FOURS],
    farthest: u32,
    diff: [[u32; CH]; 3],
    line: [u32; LINES],
    /// Where an odd line is heard, and the loss up to there.
    hear: [u32; LINES],
    part: [f32; LINES],
    /// The coils' plain waits, at their own rate.
    trip: [u32; 3],
    /// The pre-delay.
    pre: u32,
}

impl Places {
    fn none() -> Self {
        Self {
            fours: 0,
            ch: [0; FOURS],
            side: [[0; 4]; FOURS],
            at: [[0; 4]; FOURS],
            gain: [[0.0; 4]; FOURS],
            farthest: 0,
            diff: [[0; CH]; 3],
            line: [2_000; LINES],
            hear: [C as u32; LINES],
            part: [0.0; LINES],
            trip: [400; 3],
            pre: 0,
        }
    }
}

/// The taps as they are thought of, before they are put in fours.
struct Taps {
    n: usize,
    ch: [u8; TAPS],
    side: [u8; TAPS],
    at: [f64; TAPS],
    gain: [f64; TAPS],
}

impl Taps {
    fn add(&mut self, ch: usize, side: usize, at: f64, gain: f64) {
        let i = self.n;
        (self.ch[i], self.side[i], self.at[i], self.gain[i]) = (ch as u8, side as u8, at, gain);
        self.n += 1;
    }

    /// Everything so far, as loud as `power` a side.
    fn scale(&mut self, power: f64) {
        let sum: f64 = self.gain[..self.n].iter().map(|g| g * g).sum();
        let g = (2.0 * power / sum).sqrt();
        self.gain[..self.n].iter_mut().for_each(|v| *v *= g);
    }

    fn seat(&self, p: &mut Places, fs: f64) {
        let mut open = [(0usize, 4usize); CH];
        for i in 0..self.n {
            let o = &mut open[usize::from(self.ch[i])];
            if o.1 == 4 {
                *o = (p.fours, 0);
                p.ch[p.fours] = self.ch[i];
                p.fours += 1;
            }
            let at = p.pre + (self.at[i] * fs).round() as u32;
            (p.side[o.0][o.1], p.at[o.0][o.1], p.gain[o.0][o.1]) = (self.side[i], at, self.gain[i] as f32);
            p.farthest = p.farthest.max(at);
            o.1 += 1;
        }
    }
}

// The settings that glide one by one, by their place in `Slides::glide`.
/// The first bounces and the diffuse part, straight to the ears.
const E1: usize = 0;
const E3: usize = 1;
/// What the tank is fed, and what is heard of each half of it.
const FEED: usize = 2;
const OUT_A: usize = 3;
const OUT_B: usize = 4;
const COILS_IN: usize = 5;
const COILS_OUT: usize = 6;
const CHIRPED: usize = 7;
const WIDTH: usize = 8;
/// MIX: the wet's share on the way in, and the dry's.
const SEND: usize = 9;
const DRY: usize = 10;
/// How hard DRIVE leans on the sound, what gives it its level back, and how
/// much of what goes in has been through it: at 0 the stage is out of circuit.
const PUSH: usize = 11;
const HOLD: usize = 12;
const DRIVEN: usize = 13;
/// MOTION, frames.
const DEPTH: usize = 14;
/// The diffuser's first matrix: 0 keeps the two sides apart, the sine of 45
/// degrees gives every channel to both.
const CROSS: usize = 15;
const GLIDES: usize = 16;

/// Everything that can slide: where the dials want it, and where it is.
#[derive(Clone)]
struct Slides {
    glide: [f32; GLIDES],
    /// The join of the two halves of the tank: its sine and cosine.
    join: (f32, f32),
    /// What each half is fed: the Dome's space behind, nothing.
    door: (f32, f32),
    /// The tank's losses: the top's pole, the middle's gain, and what the
    /// bottom gets more.
    top: [f32; LINES],
    mid: [f32; LINES],
    low: [f32; LINES],
    /// One pole a channel ahead of the diffuser, and what is made of it.
    pole: [f32; CH],
    plain: [f32; CH],
    dull: [f32; CH],
    /// LOW CUT on both sides; and the way out, on the sum and the difference.
    way_in: Coefs,
    way_out: Coefs,
    /// The Plate's chirp: how many frames each of its allpasses makes the
    /// lowest notes wait. 0 is a wire.
    bend: [f32; 32],
    /// The coils' losses, as the tank's, and the two coefficients of their
    /// chirp.
    coil_top: [f32; 3],
    coil_mid: [f32; 3],
    coil_low: [f32; 3],
    wire: [f32; 2],
}

impl Slides {
    /// Another chunk of the way to `to`: a tenth, and the lines' losses a
    /// twentieth. The one-by-one glides and, while an old place is kept, the
    /// poles ahead of the diffuser are not moved here.
    fn ease(&mut self, to: &Self, poles: bool) {
        fn go(l: &mut [f32], g: &[f32], k: f32) {
            for (l, g) in l.iter_mut().zip(g) {
                *l += k * (*g - *l);
            }
        }
        go(&mut self.top, &to.top, 0.5 * EASE);
        go(&mut self.mid, &to.mid, 0.5 * EASE);
        go(&mut self.low, &to.low, 0.5 * EASE);
        if poles {
            go(&mut self.pole, &to.pole, EASE);
            go(&mut self.plain, &to.plain, EASE);
            go(&mut self.dull, &to.dull, EASE);
        }
        // A wait that shrinks is heard as a pitch that rises, so this one
        // goes no faster than a semitone and a half.
        let far: f32 = self.bend.iter().zip(&to.bend).map(|(l, g)| (g - l).abs()).sum();
        go(&mut self.bend, &to.bend, EASE.min(ZIP / far.max(ZIP)));
        go(&mut self.coil_top, &to.coil_top, EASE);
        go(&mut self.coil_mid, &to.coil_mid, EASE);
        go(&mut self.coil_low, &to.coil_low, EASE);
        go(self.way_in.as_flattened_mut(), to.way_in.as_flattened(), EASE);
        go(self.way_out.as_flattened_mut(), to.way_out.as_flattened(), EASE);
        // Every place between two that are stable is.
        go(&mut self.wire, &to.wire, EASE);
        // One of each pair moves and the other follows, so that the matrix
        // loses nothing on the way.
        self.join.0 += EASE * (to.join.0 - self.join.0);
        self.join.1 = (1.0 - self.join.0 * self.join.0).sqrt();
        self.door.1 += EASE * (to.door.1 - self.door.1);
        self.door.0 = (1.0 - self.door.1 * self.door.1).sqrt();
    }
}

/// The part of a line's losses that every line shares.
struct Loss {
    /// Cosines of the pitch that lasts half as long, and of 700 Hz.
    half: f64,
    mid: f64,
    /// The bottom's one pole as it is at 700 Hz: its real part, its power, and
    /// the power of what it leaves.
    re: f64,
    power: f64,
    rest: f64,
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
        let (re, im) = (al * re / d, -al * im / d);
        let k = 3.0 * std::f64::consts::LOG2_10;
        Self {
            half: (TAU * half.min(0.47 * fs) / fs).cos(),
            mid,
            re,
            power: re * re + im * im,
            rest: (1.0 - re).powi(2) + im * im,
            rate: k / t60,
            low: k / low,
        }
    }

    /// What a line of `m` seconds must lose, exact at the pitch that lasts
    /// half as long (where a pass may take `m_half`), at 700 Hz, and at the
    /// bottom: the pole of its top, its middle's gain, and what the bottom
    /// gets more.
    #[inline(always)]
    fn of(&self, m: f64, m_half: f64) -> (f64, f64, f64) {
        let g2 = two_to(-2.0 * self.rate * (2.0 * m_half - m)).min(0.999_999_9);
        let b = 1.0 - g2 * self.half;
        let p = ((b - (b * b - (1.0 - g2).powi(2)).max(0.0).sqrt()) / (1.0 - g2)).clamp(0.0, 0.9995);
        let q2 = two_to(-2.0 * self.rate * m) * (1.0 - 2.0 * p * self.mid + p * p) / (1.0 - p).powi(2);
        let gl = two_to(-self.low * m).min(0.99995);
        let bb = gl * (self.re - self.power);
        let cc = gl * gl * self.power - q2;
        let gm = ((-bb + (bb * bb - self.rest * cc).max(0.0).sqrt()) / self.rest).min(0.99995);
        (1.0 - p, gm, gl - gm)
    }
}

/// What is worked out once: the tables of every category at this rate.
struct Plan {
    fs: f64,
    kinds: [Kind; 7],
    tables: [Tables; 7],
    cells: [[Cell; CELLS_MOST]; 2],
}

/// What every part of [`Plan::make`] wants to know.
struct Ask<'a> {
    p: &'a VerbParams,
    k: usize,
    /// TIME and TONE, seconds and Hz.
    t60: f64,
    half: f64,
    /// SIZE for lines and diffuser, and by its full law.
    grow: f64,
    metres: f64,
    /// How much of the top TONE leaves on what is not in the tank.
    bright: f64,
}

impl Plan {
    fn new(fs: f64) -> Self {
        LazyLock::force(&WALLS);
        Self {
            fs,
            kinds: KINDS,
            tables: std::array::from_fn(|k| Tables::new(k, KINDS[k].seed)),
            cells: [cells(GATED), cells(REVERSE)],
        }
    }

    /// Settings in, places and goals out. It runs on the audio thread when a
    /// dial has moved, so it is arithmetic only.
    fn make(&self, p: &VerbParams) -> (Places, Slides) {
        let (fs, k) = (self.fs, kind_of(p.kind));
        let kind = &self.kinds[k];
        let ask = Ask {
            p,
            k,
            t60: f64::from(time_s(k, p.time)),
            half: f64::from(tone_hz(k, p.tone)),
            grow: 8f64.powf(kind.grow * (f64::from(p.size) - 0.5)),
            metres: 8f64.powf(f64::from(p.size) - 0.5),
            bright: 16f64.powf(0.6 * (f64::from(p.tone) - 0.5)),
        };
        let mut s = Places::none();
        s.pre = (f64::from(predelay_s(p.predelay)) * fs).round() as u32;
        let mut g = Slides {
            glide: [0.0; GLIDES],
            join: (0.0, 1.0),
            door: (1.0, 0.0),
            top: [1.0; LINES],
            mid: [0.0; LINES],
            low: [0.0; LINES],
            pole: [1.0; CH],
            plain: [1.0; CH],
            dull: [0.0; CH],
            way_in: [[0.0; 4]; 5],
            way_out: [[0.0; 4]; 5],
            bend: chirp_waits(if k == PLATE { p.chirp } else { 0.5 }, fs),
            coil_top: [1.0; 3],
            coil_mid: [0.0; 3],
            coil_low: [0.0; 3],
            wire: [0.0; 2],
        };
        let mut taps = Taps { n: 0, ch: [0; TAPS], side: [0; TAPS], at: [0.0; TAPS], gain: [0.0; TAPS] };
        let mut spans = kind.diff.map(|d| d * ask.grow);
        match k {
            ROOM | HALL | DOME => self.walls(&ask, &mut taps, &mut g),
            PLATE => blows(&ask, &mut taps),
            SPRING => self.splash(&ask, &mut taps, &mut g),
            _ => spans = self.finite(&ask, &mut taps, &mut g),
        }
        taps.seat(&mut s, fs);
        for (st, (waits, span)) in s.diff.iter_mut().zip(spans).enumerate() {
            *waits = self.tables[k].diff[st].map(|d| (d * span.min(DIFF_MAX[st]) * fs).round() as u32);
        }
        match k {
            ROOM..=PLATE => self.tank(&ask, &mut s, &mut g),
            SPRING => self.coils(&ask, &mut s, &mut g),
            _ => {
                g.glide[E3] = (ten_to(kind.trim / 20.0) * 0.5f64.sqrt()) as f32;
                // No first bounce is heard here that has to stay on its side,
                // and with it every tap is twice as many arrivals.
                g.glide[CROSS] = 0.5f32.sqrt();
            }
        }
        self.ways(&ask, &mut g);
        (s, g)
    }

    /// Room, Hall and Dome: the first bounces, and the Dome's returns.
    fn walls(&self, ask: &Ask<'_>, taps: &mut Taps, g: &mut Slides) {
        for (from, walls) in [&WALLS[ask.k].left, &WALLS[ask.k].right].into_iter().enumerate() {
            let whole = walls.iter().map(|b| b.g * b.g).sum::<f64>().sqrt();
            let mut count = [0usize; 2];
            for b in walls {
                let side = usize::from(!b.left);
                let ch = side * 4 + usize::from(b.walls > 1) * 2 + count[side] % 2;
                count[side] += 1;
                let sign = if (count[side] * 7 + from * 3 + b.walls) % 4 < 2 { 1.0 } else { -1.0 };
                taps.add(ch, from, b.t * ask.metres, sign * b.g / whole);
            }
        }
        // One wall takes a little of the top, more walls more.
        let wall = if ask.k == ROOM { [9_500.0, 6_000.0] } else { [8_000.0, 4_800.0] };
        for ch in 0..CH {
            g.pole[ch] = pole((wall[(ch % 4) / 2] * ask.bright).min(20_000.0), self.fs) as f32;
            (g.plain[ch], g.dull[ch]) = (0.0, 1.0);
        }
        if ask.k == DOME {
            // Sound that has been round the wall comes back late, bright and
            // in one piece, on a channel of its own, then again, fainter.
            let round = dome_round_s(ask.metres);
            let e = f64::from(ask.p.echo).powi(2);
            for (n, fall) in DOME_RETURNS {
                let e = e * fall * ten_to(-3.0 * round * n / ask.t60 + 0.14);
                for side in 0..2 {
                    taps.add(3 + 4 * side, side, round * n * (1.0 + 0.011 * n), 1.5 * e);
                    taps.add(7 - 4 * side, side, round * n * (1.0 + 0.029 * n), -1.1 * e);
                }
            }
            for ch in [3, 7] {
                g.pole[ch] = pole(900.0, self.fs) as f32;
                (g.plain[ch], g.dull[ch]) = (0.8, -0.6);
            }
        }
    }

    /// The Spring's faint second family: the top that the coil cannot carry
    /// in its slow way, which crosses about twice as fast.
    fn splash(&self, ask: &Ask<'_>, taps: &mut Taps, g: &mut Slides) {
        let trip = trip_s(ask.p.size);
        for n in 0..8 {
            for (j, m) in TRIPS.iter().enumerate() {
                let t = trip * m * (0.47 * (2 * n + 1) as f64 + 0.013 * n as f64);
                let a = ten_to(-3.0 * t / (0.42 * ask.t60)) * if n % 2 == 0 { 1.0 } else { -1.0 };
                for side in 0..2 {
                    let near = if j == 2 { 0.7 } else if j == side { 1.0 } else { 0.4 };
                    taps.add((n * 3 + j + side * 5) % CH, side, t, a * near);
                }
            }
        }
        // Together a side has what one coil of full gain would.
        taps.scale(0.55);
        for ch in 0..CH {
            g.pole[ch] = pole(4_800.0, self.fs) as f32;
            (g.plain[ch], g.dull[ch]) = (1.0, -1.0);
        }
    }

    /// Gated and Reverse: a tail with an end, taps under any envelope we
    /// like. The envelope is straight in dB, and shuts by a squared cosine.
    /// Answers with the diffuser's longest waits, so that the grain follows.
    fn finite(&self, ask: &Ask<'_>, taps: &mut Taps, g: &mut Slides) -> [f64; 3] {
        let (t60, edge) = (ask.t60, f64::from(edge_s(ask.p.edge)));
        let whole = t60 + edge;
        // As many as at noon up to half a second, and then as many more as it
        // is longer: spread further apart they are heard one by one.
        let n = (CELLS as f64 * whole / CELLS_FOR_S).clamp(CELLS as f64, CELLS_MOST as f64);
        let smear = (0.10 * t60).min(3.0 * edge + 0.004).max(1.8 * whole / n).min(0.050) * ask.grow;
        let lean = f64::from(shape_db(ask.k, ask.p.shape));
        let span = (whole - 0.45 * smear).max(0.6 * whole);
        let shut = (t60 - 0.45 * smear).max(0.5 * t60);
        let mut sum = 0.0;
        for (i, cell) in self.cells[ask.k - GATED][..n as usize].iter().enumerate() {
            let x = (i as f64 + cell.off) / n;
            let t = x * span;
            // What rises has risen by TIME: through the edge it only falls, or
            // the top would come long after the moment the dial reads.
            let far = if lean > 0.0 { t.min(t60) } else { t } / t60;
            let mut a = cell.sign * ten_to(lean * (far - if ask.k == REVERSE { 1.0 } else { 0.5 }) / 20.0);
            if t > shut {
                a *= (0.5 * PI * ((t - shut) / (span - shut)).min(1.0)).cos().powi(2);
            }
            sum += a * a;
            // Four channels carry any one stretch of time, a sliding set of
            // the eight.
            let at = (x * 5.0 + cell.way) as usize;
            taps.add(RUN[at.min(CH - 1)], i & 1, t, a);
        }
        let g_all = (2.0 / sum).sqrt();
        // The smear fades the start in over its own length. A gate gets four
        // taps at the very start, worth what is missing, that make it flat.
        if ask.k == GATED {
            let lack = 0.42 * smear / span * sum * ten_to(-lean * 0.5 / 10.0).min(4.0);
            for (ch, side, t, part) in [(0, 0, 0.0, 0.6), (4, 1, 0.0002, 0.6), (5, 0, 0.0021, 0.4), (1, 1, 0.0026, 0.4)] {
                taps.add(ch, side, t, (0.5 * part * lack).sqrt());
            }
        }
        taps.gain[..taps.n].iter_mut().for_each(|v| *v *= g_all);
        for (i, ch) in RUN.into_iter().enumerate() {
            let x = i as f64 / 7.0;
            let hz = ask.half * if ask.k == REVERSE { 2f64.powf(2.4 * x - 1.0) } else { 2f64.powf(0.9 - 0.9 * x) };
            g.pole[ch] = pole(hz.min(20_000.0), self.fs) as f32;
            (g.plain[ch], g.dull[ch]) = (0.0, 1.0);
        }
        [0.13 * smear, 0.31 * smear, 0.56 * smear]
    }

    /// The tank's lines, losses and pickups, and how loud everything is.
    fn tank(&self, ask: &Ask<'_>, s: &mut Places, g: &mut Slides) {
        let (fs, k, t60, grow) = (self.fs, ask.k, ask.t60, ask.grow);
        let (kind, tab) = (&self.kinds[k], &self.tables[k]);
        let low = f64::from(bass_at(ask.p.bass)) * kind.bass;
        let near = f64::from(ask.p.distance);
        let al = pole(LOW_HZ, fs);
        let (lo, hi) = (kind.lines.0 * grow, kind.lines.1 * grow);
        // The Dome's space in front is shorter than the one behind it.
        let spans = if k == DOME { [(lo, hi * 0.8), (lo * 1.27, hi)] } else { [(lo, hi); 2] };
        let spans = spans.map(|(lo, hi)| (lo.log2(), (hi / lo).log2()));
        // It dies in 0.60 of TIME, and the one behind in 1.05. But where one
        // pass is a seventh of TIME or more there are too few of them for
        // that, and the front is asked for more.
        let front = 0.60 + 1.4 * (hi / t60 - 0.15).max(0.0);
        let lasts = if k == DOME { [front, 1.05] } else { [1.0; 2] };
        let laws = lasts.map(|x| Loss::new(t60 * x, t60 * x * low, ask.half, al, fs));
        // How much faster than 700 Hz three pitches die, and what each weighs.
        let hues = [(250.0, 0.35), (700.0, 0.35), (2_200.0, 0.30)].map(|(hz, w)| {
            let bottom = if hz < 300.0 { 1.0 / (0.55 + 0.45 * low) } else { 1.0 };
            (2.0 * (1.0 + (hz / ask.half).powi(2)) * bottom, w / 8.0)
        });
        // The leak between the Dome's two spaces is so much a second and not
        // so much a pass: so the bend between its slopes stays where it is,
        // however long the tail and the lines are.
        let leak = if k == DOME { (5.0 * grow.max(1.0) / t60).sqrt().min(2.0) } else { 1.0 };
        let (sin, cos) = (kind.join * leak).to_radians().sin_cos();
        let mut energy = [0.0f64; 2];
        for i in 0..LINES {
            let b = usize::from(i >= 8);
            let n = (two_to(spans[b].0 + spans[b].1 * tab.place[i]) * fs).round();
            let m = n / fs;
            let law = &laws[b];
            let (top, mut mid, mut bottom) = law.of(m, m);
            if k == DOME && b == 1 {
                // What leaks away is not lost twice.
                let back = (1.0 / cos).min(0.5 + 0.5 / (mid + bottom.max(0.0)));
                (mid, bottom) = (mid * back, bottom * back);
            }
            s.line[i] = n as u32;
            if tab.heard[i] < 1.0 {
                s.hear[i] = (n * tab.heard[i]).round().max(C as f64) as u32;
                s.part[i] = two_to(-law.rate * m * tab.heard[i]) as f32;
            }
            (g.top[i], g.mid[i], g.low[i]) = (top as f32, mid as f32, bottom as f32);
            // A line that keeps the power G a pass gives G^heard / (1 - G).
            for (fast, w) in hues {
                let e = -law.rate * m * fast;
                energy[b] += w * two_to(e * tab.heard[i]) / (1.0 - two_to(e));
            }
        }
        g.join = (sin as f32, cos as f32);
        g.door = if k == DOME { (1.0, 0.0) } else { (0.5f32.sqrt(), 0.5f32.sqrt()) };
        // One unit of power in and half a unit out at each ear, shared between
        // the first bounces and the rest; and the diffuse part against the
        // tail, by its amplitude.
        let (outs, tail, diffuse, first) = match k {
            DOME => {
                let behind = sin * sin * energy[0] * (1.0 + energy[1]);
                let (a, b) = (1.0 - 0.5 * near, 0.9 + near);
                let tail = a * a * energy[0] + b * b * behind;
                ([a, b], tail, 0.75 * (1.0 - 0.6 * near), 0.40 * (1.0 - near).powf(1.3) + 0.01)
            }
            _ => {
                let (diffuse, first) = match k {
                    ROOM => (0.55 * (1.0 - 0.6 * near), 0.62 * (1.0 - near).powf(1.3) + 0.02),
                    HALL => (0.60 * (1.0 - 0.5 * near), 0.62 * (1.0 - near).powf(1.3) + 0.02),
                    _ => (1.10, 0.0),
                };
                ([1.0; 2], 0.5 * (energy[0] + energy[1]), diffuse, first)
            }
        };
        let all = (0.5 * (1.0 - first) / (tail + diffuse * diffuse)).sqrt();
        let trim = ten_to(kind.trim / 20.0);
        // On what the tank is fed and not on what is heard of it: a long tail
        // is a full tank, and with the gain behind it, TIME pulled down would
        // turn up all that is in there (7 dB in the Hall for 50 ms).
        g.glide[FEED] = (trim * all) as f32;
        (g.glide[OUT_A], g.glide[OUT_B]) = (outs[0] as f32, outs[1] as f32);
        g.glide[E3] = (trim * all * diffuse) as f32;
        g.glide[E1] = (trim * (0.5 * first).sqrt()) as f32;
    }

    /// The Spring's waits, losses and chirp.
    fn coils(&self, ask: &Ask<'_>, s: &mut Places, g: &mut Slides) {
        let fs = self.fs / coil_every(self.fs) as f64;
        // With hardly any CHIRP the allpasses alone take longer than a very
        // short trip: then it gets as much of it as makes them fit, or SIZE
        // would not be what it reads and the three coils would be one.
        let room = trip_s(ask.p.size) * TRIPS.iter().fold(f64::MAX, |m, t| m.min(*t)) * fs - 1.0;
        let mut v = f64::from(ask.p.chirp);
        while v < 0.5 && wire_waits(wire(v, fs), 0.0, fs) > room {
            v += 1.0 / 64.0;
        }
        let of = wire(v, fs);
        let wait = |hz: f64| wire_waits(of, hz, fs);
        let hz = ask.half.min(0.44 * fs);
        let low = f64::from(bass_at(ask.p.bass)) * self.kinds[SPRING].bass;
        let law = Loss::new(ask.t60, ask.t60 * low, hz, pole(LOW_HZ, fs), fs);
        let mut energy = 0.0;
        for (j, m) in TRIPS.iter().enumerate() {
            let n = (trip_s(ask.p.size) * m * fs - wait(0.0)).round().clamp(1.0, (COIL_WAIT - 2) as f64);
            let round = |hz: f64| 2.0 * (n + wait(hz)) / fs;
            let (top, mid, bottom) = law.of(round(700.0), round(hz));
            s.trip[j] = n as u32;
            (g.coil_top[j], g.coil_mid[j], g.coil_low[j]) = (top as f32, mid as f32, bottom as f32);
            energy += 1.0 / (1.0 - ten_to(-6.0 * round(700.0) * 1.15 / ask.t60)) / 3.0;
        }
        let trim = ten_to(self.kinds[SPRING].trim / 20.0);
        g.wire = [of.0 as f32, of.1 as f32];
        // On the way in, as the tank's.
        g.glide[COILS_IN] = (trim * (0.5 / energy).sqrt()) as f32;
        g.glide[COILS_OUT] = 1.0;
        // The second family is 21 dB under the coils.
        g.glide[E3] = (trim * 0.062 * ask.bright) as f32;
    }

    /// The way in and the way out, and MIX, DRIVE, MOTION and WIDTH.
    fn ways(&self, ask: &Ask<'_>, g: &mut Slides) {
        let (fs, p, k, kind) = (self.fs, ask.p, ask.k, &self.kinds[ask.k]);
        g.glide[CHIRPED] = if k == PLATE { 1.0 } else { 0.0 };
        g.glide[WIDTH] = p.width;
        (g.glide[DRY], g.glide[SEND]) = mix_gains(p.mix);
        // A level of 0.2 comes out as 0.2 however hard it is pushed. At 0 the
        // stage is out of circuit, and it is let in and taken out as a share
        // of what goes in: a gain that slid to 0 would take the sound along.
        let push = 1.0 + 15.0 * p.drive * p.drive;
        g.glide[PUSH] = push;
        g.glide[HOLD] = (1.0 + (0.2 * push).powi(2)).sqrt() / push;
        g.glide[DRIVEN] = if p.drive > 0.0 { 1.0 } else { 0.0 };
        // Long tails gather more bend, so they get less of it a pass.
        let calm = (2.0 / ask.t60.max(2.0)).sqrt();
        g.glide[DEPTH] = (kind.drift * f64::from(p.motion).powi(2) * calm * fs) as f32;
        // Off, it still keeps out what is no sound at all; and not lower than
        // this, or it would ring on longer than the unit waits before it rests.
        let cut = f64::from(low_cut_hz(p.low_cut).unwrap_or(12.0));
        let cut = butter((PI * cut / fs).tan(), true);
        let top = (kind.top * ask.bright).clamp(1_500.0, 0.42 * fs);
        let top = butter((PI * top / fs).tan(), false);
        // Where there is no decay to lengthen, BASS is a plain shelf.
        let bass = if k >= GATED { f64::from(bass_db(p.bass)) } else { 0.0 };
        let warm = ten_to((kind.warm + bass) / 20.0) - 1.0;
        let (a, b) = (pole(WARM_HZ, fs), pole(SIDE_HZ, fs));
        g.way_in = lanes([cut; 2], [[1.0, 0.0, 0.0, 0.0, 0.0]; 2]);
        g.way_out = lanes([top; 2], [lifts(warm, a, 0.0, b), lifts(warm, a, -NARROW, b)]);
    }
}

/// The Plate: four clusters, one unit of power a side whatever TIME is.
fn blows(ask: &Ask<'_>, taps: &mut Taps) {
    for (c, (from, apart, right, gain)) in PLATE_CLUSTERS.into_iter().enumerate() {
        let gain = gain * ten_to(-3.0 * from * ask.grow / ask.t60);
        for (i, &ch) in PLATE_WAYS[c].iter().enumerate() {
            let (q, side) = (i % 4, i / 4);
            let sign = if c == 0 || i % 3 == c % 3 { 1.0 } else { -1.0 };
            taps.add(ch, side, (from + apart * q as f64 + right * side as f64) * ask.grow, sign * gain);
        }
    }
    taps.scale(1.0);
}

// ── the parts that sound ────────────────────────────────────────────────────

/// What a chunk is worked out from: every setting at its start and at its
/// end, and the places, with the new ones while a fade to them runs.
#[derive(Clone, Copy)]
struct Turn<'a> {
    from: &'a Slides,
    to: &'a Slides,
    /// Whether anything slides: if not, `from` is `to`.
    moving: bool,
    here: &'a Places,
    /// The places faded to, and how far the fade is at the chunk's start.
    there: Option<(&'a Places, f32)>,
    /// MOTION's sines, if it is not at 0.
    sines: Option<[Sine; LINES / 2]>,
}

impl Turn<'_> {
    /// One of the glides, a frame of the chunk.
    #[inline(always)]
    fn at(&self, i: usize, t: usize) -> f32 {
        let from = self.from.glide[i];
        mla(self.to.glide[i] - from, RAMP[t], from)
    }

    #[inline(always)]
    fn over(&self, i: usize) -> Row {
        std::array::from_fn(|t| self.at(i, t))
    }

    /// Whether a glide has been anything but `v` in this chunk.
    #[inline(always)]
    fn strays(&self, i: usize, v: f32) -> bool {
        self.from.glide[i] != v || self.to.glide[i] != v
    }
}

/// Two seconds and three quarters of everything that went in, both sides.
type Send = [Ring; 2];

/// The taps' eight channels, a pole on each, and three stages of waits and
/// matrices. It has no feedback and cannot ring.
struct Diffuser {
    rings: Vec<Ring>,
    poles: [f32; CH],
    /// The waits of each stage, and then the taps.
    blends: [[Blend; CH]; 4],
}

impl Diffuser {
    fn new(fs: f64) -> Self {
        let longest = |st: usize| (DIFF_MAX[st] * 1.05 * fs) as usize + 8;
        let rings = (0..3 * CH).map(|i| Ring::new(longest(i / CH))).collect();
        Self { rings, poles: [0.0; CH], blends: Default::default() }
    }

    #[inline(always)]
    fn taps(send: &Send, p: &Places, a: &mut [Row; CH]) {
        for i in 0..p.fours {
            let w: [&Row; 4] = std::array::from_fn(|j| row(send[usize::from(p.side[i][j] & 1)].win(p.at[i][j] as usize)));
            let (g, a) = (p.gain[i], &mut a[usize::from(p.ch[i] & 7)]);
            for t in 0..C {
                a[t] = mla(g[3], w[3][t], mla(g[2], w[2][t], mla(g[1], w[1][t], mla(g[0], w[0][t], a[t]))));
            }
        }
    }

    /// The first bounces and the diffuse part are added to the ears; what
    /// comes back is what the tank is fed.
    #[inline(always)]
    fn chunk(&mut self, send: &Send, turn: &Turn<'_>, ears: &mut [Row; 2]) -> [Row; CH] {
        let mut a = [[0.0f32; C]; CH];
        Self::taps(send, turn.here, &mut a);
        if let Some((there, w0)) = turn.there {
            let mut b = [[0.0f32; C]; CH];
            Self::taps(send, there, &mut b);
            for ((a, b), blend) in a.iter_mut().zip(&b).zip(&mut self.blends[3]) {
                *a = blend.fade((a, 1.0), (b, 1.0), w0);
            }
        }
        // The Plate has no poles here.
        let plain = !turn.moving && turn.to.dull.iter().zip(&turn.to.plain).all(|(a, b)| a.abs() < 1.0e-5 && (b - 1.0).abs() < 1.0e-5);
        for h in 0..if plain { 0 } else { 2 } {
            let r = h * 4..h * 4 + 4;
            let (from, to) = (turn.from, turn.to);
            let set = [
                (&from.pole[r.clone()], &to.pole[r.clone()]),
                (&from.plain[r.clone()], &to.plain[r.clone()]),
                (&from.dull[r.clone()], &to.dull[r.clone()]),
            ];
            let z = &mut self.poles[r.clone()];
            if turn.moving {
                tones4::<true>(&mut a[r], set, z);
            } else {
                tones4::<false>(&mut a[r], set, z);
            }
        }
        settle_down(&mut self.poles);
        let (first, late) = (turn.over(E1), turn.over(E3));
        for st in 0..3 {
            let rings = &mut self.rings[st * CH..st * CH + CH];
            for (r, a) in rings.iter_mut().zip(&a) {
                r.put(a);
            }
            let n = &turn.here.diff[st];
            let mut held = [[0.0f32; C]; CH];
            if let Some((there, w0)) = turn.there {
                for (i, (held, blend)) in held.iter_mut().zip(&mut self.blends[st]).enumerate() {
                    let at = |n: u32| (row(rings[i].win(n as usize)), 1.0);
                    *held = blend.fade(at(n[i]), at(there.diff[st][i]), w0);
                }
            }
            let x: [&Row; CH] = std::array::from_fn(|i| if turn.there.is_some() { &held[i] } else { row(rings[i].win(n[i] as usize)) });
            match st {
                0 => {
                    h4x2(&x, &mut a);
                    for t in 0..C {
                        let l = a[0][t] + a[1][t] - a[2][t] + a[3][t];
                        let r = a[4][t] - a[5][t] + a[6][t] + a[7][t];
                        ears[0][t] += first[t] * (0.95 * l + 0.31 * r);
                        ears[1][t] += first[t] * (0.31 * l + 0.95 * r);
                    }
                    if turn.strays(CROSS, 0.0) {
                        let cos = |s: &Slides| (1.0 - s.glide[CROSS].powi(2)).sqrt();
                        let (c0, c1) = (cos(turn.from), cos(turn.to));
                        let (near, far) = a.split_at_mut(CH / 2);
                        for (p, q) in near.iter_mut().zip(far.iter_mut().rev()) {
                            for t in 0..C {
                                let (s, c) = (turn.at(CROSS, t), mla(c1 - c0, RAMP[t], c0));
                                (p[t], q[t]) = (mla(c, p[t], s * q[t]), mla(c, q[t], -s * p[t]));
                            }
                        }
                    }
                }
                1 => h8(&x, &mut a),
                _ => {
                    // Heard before the last matrix, so that every wait of the
                    // last stage reaches both ears alike.
                    for t in 0..C {
                        let p = x[0][t] - x[1][t] + x[2][t] + x[3][t];
                        let q = x[4][t] + x[5][t] - x[6][t] + x[7][t];
                        ears[0][t] += late[t] * (p + q);
                        ears[1][t] += late[t] * (p - q);
                    }
                    h8(&x, &mut a);
                }
            }
            rings.iter_mut().for_each(Ring::step);
        }
        a
    }

    fn clear(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.poles = [0.0; CH];
    }
}

/// Sixteen lines round one matrix, or in the Dome eight and eight round two
/// that lean into each other.
struct Tank {
    lines: Vec<Ring>,
    /// The losses' two poles.
    top: [f32; LINES],
    low: [f32; LINES],
    al: f32,
    on: bool,
    /// The lines, and the places on them that are heard.
    blends: [Blend; LINES],
    heard: [Blend; LINES / 2],
}

/// What the join and the feed do to each line: own half, other half, feed, for
/// the first eight and then for the second.
type Joints = [[[f32; 8]; 3]; 2];

fn joints(l: &Slides, fed: f32) -> Joints {
    let (s, c) = (l.join.0 * EIGHTH, l.join.1 * EIGHTH);
    let near = |k: f32| std::array::from_fn(|i| SIGN[i] * k);
    let far = |k: f32| std::array::from_fn(|i| SIGN[i + 8] * k);
    [[near(c), near(s), near(fed * l.door.0)], [far(s), far(-c), far(fed * l.door.1)]]
}

/// Eight and eight through their matrices, then the two halves turned into
/// each other, and what is fed added.
#[inline(always)]
fn join<const M: bool>(r: &mut [Row; LINES], a: &[Row; CH], from: &Joints, to: &Joints) {
    let mut j = *from;
    let d: Joints = std::array::from_fn(|h| std::array::from_fn(|k| std::array::from_fn(|i| (to[h][k][i] - from[h][k][i]) * (1.0 / C as f32))));
    for t in 0..C {
        if M {
            for (j, d) in j.as_flattened_mut().as_flattened_mut().iter_mut().zip(d.as_flattened().as_flattened()) {
                *j += d;
            }
        }
        let u = butterfly([r[0][t], r[1][t], r[2][t], r[3][t], r[4][t], r[5][t], r[6][t], r[7][t]]);
        let v = butterfly([r[8][t], r[9][t], r[10][t], r[11][t], r[12][t], r[13][t], r[14][t], r[15][t]]);
        for i in 0..8 {
            r[i][t] = mla(j[0][2][i], a[i][t], mla(j[0][1][i], v[i], j[0][0][i] * u[i]));
            r[i + 8][t] = mla(j[1][2][i], a[i][t], mla(j[1][1][i], v[i], j[1][0][i] * u[i]));
        }
    }
}

impl Tank {
    fn new(plan: &Plan) -> Self {
        // SIZE full, in the category whose line is the longest.
        let longest = |i: usize| {
            let far = (ROOM..=PLATE).map(|k| {
                let (kind, half) = (&plan.kinds[k], i / 8);
                let (lo, hi) = kind.lines;
                let (lo, hi) = if k == DOME { [(lo, 0.8 * hi), (1.27 * lo, hi)][half] } else { (lo, hi) };
                lo * (hi / lo).powf(plan.tables[k].place[i]) * 8f64.powf(0.5 * kind.grow)
            });
            (far.fold(0.0, f64::max) * plan.fs) as usize + 48
        };
        Self {
            lines: (0..LINES).map(|i| Ring::new(longest(i))).collect(),
            top: [0.0; LINES],
            low: [0.0; LINES],
            al: pole(LOW_HZ, plan.fs) as f32,
            on: true,
            blends: Default::default(),
            heard: Default::default(),
        }
    }

    /// Once round. The loudest of one line comes back when `listen` is a
    /// line's number.
    #[inline(always)]
    fn chunk(&mut self, a: &mut [Row; CH], turn: &Turn<'_>, listen: Option<usize>, ears: &mut [Row; 2]) -> f32 {
        let (from, to, here) = (turn.from, turn.to, turn.here);
        // Half the lines drift, those that are heard at their ends.
        let still = turn.sines.is_none();
        let mut held = [[0.0f32; C]; LINES];
        if let Some(sines) = turn.sines {
            for i in (0..LINES).step_by(2) {
                let (s0, s1) = sines[i / 2];
                let (d0, d1) = (from.glide[DEPTH] * s0, to.glide[DEPTH] * s1);
                let n = here.line[i] as f32;
                drift(&self.lines[i], n + d0, n + d1, &mut held[i]);
                if let Some((there, w0)) = turn.there {
                    let mut b = [0.0f32; C];
                    let n = there.line[i] as f32;
                    drift(&self.lines[i], n + d0, n + d1, &mut b);
                    held[i] = self.blends[i].fade((&held[i], 1.0), (&b, 1.0), w0);
                }
            }
        }
        if let Some((there, w0)) = turn.there {
            for i in (usize::from(!still)..LINES).step_by(2 - usize::from(still)) {
                let at = |p: &Places| (row(self.lines[i].win(p.line[i] as usize)), 1.0);
                held[i] = self.blends[i].fade(at(here), at(there), w0);
            }
        }
        // The far ends, through their losses.
        let mut r = [[0.0f32; C]; LINES];
        for q in 0..4 {
            let q = q * 4..q * 4 + 4;
            let x: [&Row; 4] = std::array::from_fn(|j| {
                let i = q.start + j;
                if turn.there.is_some() || (!still && i % 2 == 0) {
                    &held[i]
                } else {
                    row(self.lines[i].win(here.line[i] as usize))
                }
            });
            let set = [
                (&from.top[q.clone()], &to.top[q.clone()]),
                (&from.mid[q.clone()], &to.mid[q.clone()]),
                (&from.low[q.clone()], &to.low[q.clone()]),
            ];
            let (h, l) = (&mut self.top[q.clone()], &mut self.low[q.clone()]);
            if turn.moving {
                poles4::<true>(x, &mut r[q], set, self.al, h, l);
            } else {
                poles4::<false>(x, &mut r[q], set, self.al, h, l);
            }
        }
        // The ears hear half the lines at their ends, and half on the way
        // there, so that the tail begins before the shortest line is up.
        for half in 0..2 {
            let odd = |j: usize| half * 8 + 2 * j + 1;
            let mut mid = [[0.0f32; C]; 4];
            if let Some((there, w0)) = turn.there {
                for (j, held) in mid.iter_mut().enumerate() {
                    let i = odd(j);
                    let at = |p: &Places| (row(self.lines[i].win(p.hear[i] as usize)), p.part[i]);
                    *held = self.heard[i / 2].fade(at(here), at(there), w0);
                }
            }
            let fading = turn.there.is_some();
            let w: [&Row; 4] = std::array::from_fn(|j| if fading { &mid[j] } else { row(self.lines[odd(j)].win(here.hear[odd(j)] as usize)) });
            let p: [f32; 4] = std::array::from_fn(|j| if fading { 1.0 } else { here.part[odd(j)] });
            let e: &[Row; 8] = r[half * 8..half * 8 + 8].try_into().unwrap();
            let g = turn.over(OUT_A + half);
            let [left, right] = &mut *ears;
            for t in 0..C {
                let same = mla(p[1], w[1][t], mla(p[0], w[0][t], e[0][t] + e[2][t]));
                let turned = mla(p[3], w[3][t], mla(p[2], w[2][t], e[4][t] + e[6][t]));
                left[t] = mla(g[t], same + turned, left[t]);
                right[t] = mla(g[t], same - turned, right[t]);
            }
        }
        let loud = listen.map_or(0.0, |i| r[i].iter().fold(0.0, |m: f32, v| m.max(v.abs())));
        // How much is fed slides on the eight channels: that is cheaper than
        // drawing it through the matrix.
        let mut fed = to.glide[FEED];
        if from.glide[FEED] != fed {
            fed = 1.0;
            let f = turn.over(FEED);
            for a in a.iter_mut() {
                for (a, f) in a.iter_mut().zip(&f) {
                    *a *= f;
                }
            }
        }
        if from.join != to.join || from.door != to.door {
            join::<true>(&mut r, a, &joints(from, fed), &joints(to, fed));
        } else {
            join::<false>(&mut r, a, &joints(to, fed), &joints(to, fed));
        }
        for (l, r) in self.lines.iter_mut().zip(&r) {
            l.put(r);
            l.step();
        }
        loud
    }

    fn clear(&mut self) {
        self.lines.iter_mut().for_each(Ring::clear);
        (self.top, self.low) = ([0.0; LINES], [0.0; LINES]);
    }
}

/// Three coils, each a loop of two trips. A trip is a plain wait and 64 second
/// order allpasses at about 9.6 kHz with 8 of the first order, cut into eight
/// parts so that all of them run side by side. In and out go through one linear
/// phase filter.
struct Coils {
    every: usize,
    phase: usize,
    fir: Vec<f32>,
    inp: [Vec<f32>; 2],
    out: [Vec<f32>; 2],
    /// What stood at each joint of the chains one sample ago and two, a few
    /// parts at a time, so that a section fits the machine's registers.
    chains: Vec<Chain>,
    between: [f32; COIL_LANES],
    /// The way there and then the way back, coil by coil.
    waits: Vec<[f32; COIL_WAIT]>,
    head: usize,
    top: [f32; 3],
    low: [f32; 3],
    al: f32,
    on: bool,
    blends: [Blend; 6],
}

/// Parts of a trip that are worked on in one go.
const WIDE: usize = 16;
type Chain = [[[f32; WIDE]; 2]; PAIRS + 2];

impl Coils {
    fn new(fs: f64) -> Self {
        let every = coil_every(fs);
        let n = 112usize;
        let cut = 4_250.0 / fs;
        let fir = |i: usize| {
            let x = i as f64 - (n as f64 - 1.0) / 2.0;
            (TAU * cut * x).sin() / (PI * x) * kaiser(i, n, 5.6)
        };
        let whole: f64 = (0..n).map(fir).sum();
        Self {
            every,
            phase: 0,
            fir: (0..n).map(|i| (fir(i) / whole) as f32).collect(),
            inp: [vec![0.0; n + C], vec![0.0; n + C]],
            out: [vec![0.0; n + C], vec![0.0; n + C]],
            chains: vec![[[[0.0; WIDE]; 2]; PAIRS + 2]; COIL_LANES / WIDE],
            between: [0.0; COIL_LANES],
            waits: vec![[0.0; COIL_WAIT]; 6],
            head: 0,
            top: [0.0; 3],
            low: [0.0; 3],
            al: pole(LOW_HZ, fs / every as f64) as f32,
            on: false,
            blends: Default::default(),
        }
    }

    fn clear(&mut self) {
        self.phase = 0;
        self.inp.iter_mut().chain(&mut self.out).for_each(|v| v.fill(0.0));
        self.chains.fill([[[0.0; WIDE]; 2]; PAIRS + 2]);
        self.between = [0.0; COIL_LANES];
        self.waits.fill([0.0; COIL_WAIT]);
        (self.top, self.low) = ([0.0; 3], [0.0; 3]);
    }

    /// One sample of the coils' own time: what goes in, and what has crossed.
    /// `trips` are the waits, those faded to, and how far the fade is.
    #[inline(always)]
    fn sample(&mut self, x: [f32; 3], trips: (&[u32; 3], &[u32; 3], f32), wires: &[[f32; 2]; 3], g: &Slides) -> [f32; 3] {
        let (here, there, w) = trips;
        self.head = (self.head + 1) % COIL_WAIT;
        let mut v = [0.0f32; COIL_LANES];
        v[6..].copy_from_slice(&self.between[..COIL_LANES - 6]);
        for way in 0..2 {
            for j in 0..3 {
                let wait = &self.waits[way * 3 + j];
                let read = |n: u32| wait[(self.head + COIL_WAIT - n as usize) % COIL_WAIT];
                v[way * 3 + j] = if w > 0.0 {
                    self.blends[way * 3 + j].step(read(here[j]), read(there[j]), w)
                } else {
                    read(here[j])
                };
            }
        }
        // A coil drifts by its allpasses and not by its wait: their gain is
        // one whatever their coefficient, where reading a slow line between
        // its samples would take the top off every trip.
        for (group, (v, chain)) in v.chunks_exact_mut(WIDE).zip(&mut self.chains).enumerate() {
            let [c, d]: [[f32; WIDE]; 2] = std::array::from_fn(|k| std::array::from_fn(|l| wires[(group * WIDE + l) % 3][k]));
            let mut x: [f32; WIDE] = (&*v).try_into().unwrap();
            let [mut x1, mut x2] = chain[0];
            for s in 0..PAIRS {
                let [y1, y2] = chain[s + 1];
                chain[s] = [x, x1];
                for l in 0..WIDE {
                    x[l] = mla(d[l], x[l] - y2[l], mla(c[l], x1[l] - y1[l], x2[l]));
                }
                (x1, x2) = (y1, y2);
            }
            let [y1, _] = chain[PAIRS + 1];
            chain[PAIRS] = [x, x1];
            for l in 0..WIDE {
                x[l] = mla(0.5 * c[l], x[l] - y1[l], x1[l]);
            }
            chain[PAIRS + 1][0] = x;
            v.copy_from_slice(&x);
        }
        self.between = v;
        let end = COIL_LANES - 6;
        let far: [f32; 3] = std::array::from_fn(|j| v[end + j]);
        for j in 0..3 {
            let back = v[end + 3 + j];
            self.top[j] = mla(g.coil_top[j], back - self.top[j], self.top[j]);
            self.low[j] = mla(self.al, self.top[j] - self.low[j], self.low[j]);
            // The end is clamped, so the sound comes back turned over.
            self.waits[j][self.head] = x[j] - (g.coil_mid[j] * self.top[j] + g.coil_low[j] * self.low[j]);
            self.waits[3 + j][self.head] = far[j];
        }
        far
    }

    /// A chunk of the engine's time, added to the ears.
    #[inline(always)]
    fn chunk(&mut self, x: &[Row; 2], turn: &Turn<'_>, ears: &mut [Row; 2]) {
        let n = self.fir.len();
        for (b, x) in self.inp.iter_mut().zip(x) {
            b.copy_within(C.., 0);
            b[n..].copy_from_slice(x);
        }
        let bent = |s: &Slides| -> [[f32; 2]; 3] {
            let [c, d] = s.wire;
            // How far the poles go for a trip that is one frame of the
            // engine's longer.
            let lean = (1.0 + 0.5 * c).powi(2) / (2.0 * ((2 * PAIRS + 1) * PARTS * self.every) as f32);
            let deep = (s.glide[DEPTH] * lean).min(0.04);
            std::array::from_fn(|j| {
                let by = deep * turn.sines.map_or(0.0, |s| s[j].0);
                [c + 2.0 * by, d + by * (c + by)]
            })
        };
        let mut wires = bent(turn.to);
        let slides = turn.moving && turn.from.wire != turn.to.wire;
        let from = if slides { bent(turn.from) } else { wires };
        let to = wires;
        if turn.there.is_some_and(|(_, w0)| w0 == 0.0) {
            self.blends = Default::default();
        }
        let mut t = self.phase;
        while t < C {
            let mut ears = [0.0f32; 2];
            for (s, b) in ears.iter_mut().zip(&self.inp) {
                let b = &b[t + 1..t + 1 + n];
                let mut acc = [0.0f32; 8];
                for (h, x) in self.fir.chunks_exact(8).zip(b.chunks_exact(8)) {
                    for i in 0..8 {
                        acc[i] = mla(h[i], x[i], acc[i]);
                    }
                }
                *s = acc.iter().sum();
            }
            let into = std::array::from_fn(|j| COIL_IN[0][j] * ears[0] + COIL_IN[1][j] * ears[1]);
            let here = &turn.here.trip;
            let trips = turn.there.map_or((here, here, 0.0), |(p, w0)| (here, &p.trip, w0 + t as f32 / (C * FADE) as f32));
            if slides {
                let w = (t + 1) as f32 / C as f32;
                wires = std::array::from_fn(|j| std::array::from_fn(|k| from[j][k] + w * (to[j][k] - from[j][k])));
            }
            let far = self.sample(into, trips, &wires, turn.to);
            for (o, pan) in self.out.iter_mut().zip(&COIL_OUT) {
                let y = self.every as f32 * (pan[0] * far[0] + pan[1] * far[1] + pan[2] * far[2]);
                for (o, h) in o[t..t + n].iter_mut().zip(&self.fir) {
                    *o = mla(*h, y, *o);
                }
            }
            t += self.every;
        }
        self.phase = t - C;
        for (o, ear) in self.out.iter_mut().zip(ears) {
            for t in 0..C {
                ear[t] += o[t] * turn.at(COILS_OUT, t);
            }
            o.copy_within(C.., 0);
            o[n..].fill(0.0);
        }
    }

    /// The loudest of what is under way: with the waits as long as they are,
    /// a loop passes here whole in one trip.
    fn loud(&self) -> f32 {
        let new = self.waits.iter().map(|w| w[self.head]);
        new.chain(self.between).fold(0.0, |m, v| m.max(v.abs()))
    }
}

/// The Plate's own first moment. In a sheet the high notes cross first:
/// sixteen first order allpasses a side, their corners spread so that the wait
/// goes as one over the root of the pitch, as a bending wave's does, and past
/// noon sixteen more just like them, which is the same as hanging the pickup
/// twice as far off. The dial brings each set down from above hearing, so that
/// the wait of a low note follows it evenly. Only coefficients move, so it
/// cannot comb.
struct Chirp {
    z: [[f32; 8]; 9],
    hand: [[f32; 3]; 2],
}
/// Corners in Hz with the dial at noon.
const CHIRP_HZ: [f64; 16] = [
    108.0, 178.0, 267.0, 379.0, 516.0, 681.0, 876.0, 1106.0, 1381.0, 1700.0, 2078.0, 2528.0, 3069.0, 3724.0, 4546.0,
    5634.0,
];

/// How long each allpass makes the lowest notes wait, frames. A set that is not
/// wanted is a plain wire: no wait at all.
fn chirp_waits(v: f32, fs: f64) -> [f32; 32] {
    let v = f64::from(v);
    let wide = [2.0 * v, 2.0 * v - 1.0].map(|v| v.clamp(0.0, 1.0));
    std::array::from_fn(|i| {
        let w = wide[i / 16];
        if w <= 0.0 {
            return 0.0;
        }
        (1.0 / (PI * (CHIRP_HZ[i % 16] / w).min(0.4995 * fs) / fs).tan()) as f32
    })
}

/// How many frames of its low notes' wait the chirp may lose or gain in one
/// chunk of 32.
const ZIP: f32 = 2.5;

impl Chirp {
    fn new() -> Self {
        Self { z: [[0.0; 8]; 9], hand: [[0.0; 3]; 2] }
    }

    #[inline(always)]
    fn chunk(&mut self, x: &mut [Row; 2], turn: &Turn<'_>) {
        // At noon and under the second set is a wire, and is not run; and at
        // 0 neither is. Run as allpasses, wires have a pole on the unit
        // circle: what rounding left there would go round in them for ever.
        let runs = |set: usize| turn.from.bend[set] != 0.0 || turn.to.bend[set] != 0.0;
        match (runs(0), runs(16), turn.moving) {
            (false, false, _) => self.wire(x, turn),
            (true, false, false) => self.run::<4, false>(x, turn),
            (true, false, true) => self.run::<4, true>(x, turn),
            (_, true, false) => self.run::<8, false>(x, turn),
            (_, true, true) => self.run::<8, true>(x, turn),
        }
    }

    /// Neither set: the three frames the lanes are apart, and no more.
    fn wire(&mut self, x: &mut [Row; 2], turn: &Turn<'_>) {
        for (e, x) in x.iter_mut().enumerate() {
            let [h0, h1, h2] = self.hand[e];
            let last = [x[C - 1], x[C - 2], x[C - 3], x[C - 4]];
            let late: Row = std::array::from_fn(|t| [h2, h1, h0].get(t).copied().unwrap_or_else(|| x[t - 3]));
            for (t, x) in x.iter_mut().enumerate() {
                *x += turn.at(CHIRPED, t) * (late[t] - *x);
            }
            // What a wire holds, for when the dial comes up again.
            self.hand[e].copy_from_slice(&last[..3]);
            self.z.iter_mut().for_each(|z| z[e * 4..e * 4 + 4].copy_from_slice(&last));
        }
    }

    /// `R` rows of eight: 4 is one set, 8 is both.
    #[inline(never)]
    fn run<const R: usize, const M: bool>(&mut self, x: &mut [Row; 2], turn: &Turn<'_>) {
        // An allpass whose lowest notes wait `w` frames.
        let lay = |w: &[f32; 32]| -> [[f32; 8]; R] {
            std::array::from_fn(|r| std::array::from_fn(|l| w[r * 4 + l % 4]).map(|w: f32| (1.0 - w) / (1.0 + w)))
        };
        let (mut c, e) = (lay(&turn.from.bend), lay(&turn.to.bend));
        let d: [[f32; 8]; R] = std::array::from_fn(|r| std::array::from_fn(|l| (e[r][l] - c[r][l]) * (1.0 / C as f32)));
        let (mut z, mut h) = (self.z, self.hand);
        for t in 0..C {
            let (a, b) = (x[0][t], x[1][t]);
            let mut v = [a, h[0][0], h[0][1], h[0][2], b, h[1][0], h[1][1], h[1][2]];
            for r in 0..R {
                let mut y = [0.0f32; 8];
                for l in 0..8 {
                    if M {
                        c[r][l] += d[r][l];
                    }
                    y[l] = mla(c[r][l], v[l] - z[r + 1][l], z[r][l]);
                }
                z[r] = v;
                v = y;
            }
            z[R] = v;
            h = [[v[0], v[1], v[2]], [v[4], v[5], v[6]]];
            // Only a change of category ever rests between the two.
            let m = turn.at(CHIRPED, t);
            x[0][t] = a + m * (v[3] - a);
            x[1][t] = b + m * (v[7] - b);
        }
        // What a wire would hold, for when the second set comes back.
        for r in R + 1..9 {
            z[r] = z[R];
        }
        settle_down(z.as_flattened_mut());
        (self.z, self.hand) = (z, h);
    }
}

/// MOTION's sines, one a line, Hz: none a simple multiple of another. Only the
/// even lines drift, and the coils take the first three of theirs.
const WHEEL_HZ: [f64; LINES / 2] = [0.113, 0.171, 0.211, 0.137, 0.307, 0.479, 0.557, 0.353];
/// A sine at the chunk's start and at its end.
type Sine = (f32, f32);

/// The sines themselves, each a point carried round a circle.
struct Wheels {
    at: [[f32; 2]; LINES / 2],
    by: [[f32; 2]; LINES / 2],
}

impl Wheels {
    fn new(fs: f64) -> Self {
        Self {
            at: std::array::from_fn(|i| {
                let a = 4.799_926 * i as f32;
                [a.cos(), a.sin()]
            }),
            by: WHEEL_HZ.map(|hz| {
                let a = TAU * hz * C as f64 / fs;
                [a.cos() as f32, a.sin() as f32]
            }),
        }
    }

    fn turn(&mut self) -> [Sine; LINES / 2] {
        std::array::from_fn(|i| {
            let ([c, s], [tc, ts]) = (self.at[i], self.by[i]);
            let (c1, s1) = (c * tc - s * ts, s * tc + c * ts);
            // Held to the circle, so that hours do not wind it up.
            let m = 1.5 - 0.5 * (c1 * c1 + s1 * s1);
            self.at[i] = [c1 * m, s1 * m];
            (s, s1 * m)
        })
    }
}

// ── the engine ──────────────────────────────────────────────────────────────

/// 120 dB under full scale: a tail under this is over.
const FLOOR: f32 = 1.0e-6;
/// How far a glide goes in a chunk.
const EASE: f32 = 0.10;
/// Chunks after which a glide of a twentieth a chunk is within 1e-5 of its
/// goal, and is set to it.
const LANDING: usize = 226;
/// After the longest trip of the coils is over, how long until what they say
/// is worth more than what the old place does, seconds.
const SPEAK_S: f64 = 0.012;
/// How long a gate or a swell is still heard after another key was pressed.
const FILL_S: f64 = 0.060;
/// How long a tank or a set of coils is still heard after it was last fed.
const RING_S: f64 = 0.100;

struct Engine {
    plan: Plan,
    /// The dials as they were last set. They are taken up on every fourth
    /// chunk of the count, whatever the host's blocks are.
    asked: VerbParams,
    want: VerbParams,
    goal: Slides,
    live: Slides,
    /// `live` as it was at the start of this chunk, while anything moves.
    was: Box<Slides>,
    here: Box<Places>,
    there: Box<Places>,
    /// The newest wish, while a fade runs or an old place is kept.
    waiting: Box<Places>,
    waits: bool,
    /// Chunks into the fade from `here` to `there`; 0 when none runs. And
    /// chunks until another may begin.
    fade: usize,
    pause: usize,
    /// Chunks an old place is still kept, because the new one says nothing yet.
    keep: usize,
    /// Chunks a tank or a set of coils that is fed no more may still be heard.
    ring: usize,
    /// Chunks until every glide has landed, and a count of chunks.
    moving: usize,
    count: usize,
    send: Send,
    diffuser: Diffuser,
    tank: Tank,
    coils: Coils,
    /// The coils' PRE-DELAY, a side each.
    waits_in: [Blend; 2],
    chirp: Chirp,
    wheels: Wheels,
    enter: Pair,
    leave: Pair,
    /// DRIVE's last frame a side, and its root.
    pushed: [(f32, f32); 2],
    /// Chunks since anything above the floor went in or round, and how many
    /// of them make sure that nothing is left on the way.
    still: usize,
    longest: usize,
}

impl Engine {
    fn new(plan: Plan) -> Self {
        let fs = plan.fs;
        let want = VerbParams::default();
        let (here, goal) = plan.make(&want);
        let send = || Ring::new((SEND_MAX_S * fs) as usize);
        Self {
            asked: want,
            want,
            live: goal.clone(),
            was: Box::new(goal.clone()),
            goal,
            there: Box::new(here.clone()),
            waiting: Box::new(here.clone()),
            here: Box::new(here),
            waits: false,
            fade: 0,
            pause: 0,
            keep: 0,
            ring: 0,
            moving: 0,
            count: 0,
            send: [send(), send()],
            diffuser: Diffuser::new(fs),
            tank: Tank::new(&plan),
            coils: Coils::new(fs),
            waits_in: Default::default(),
            chirp: Chirp::new(),
            wheels: Wheels::new(fs),
            enter: Pair::default(),
            leave: Pair::default(),
            pushed: [(0.0, 1.0); 2],
            still: 0,
            longest: 0,
            plan,
        }
    }

    /// Its delay lines, which are nearly all of what it holds.
    fn rings(&mut self) -> impl Iterator<Item = &mut Ring> {
        self.send.iter_mut().chain(&mut self.diffuser.rings).chain(&mut self.tank.lines)
    }

    /// The dials as they stand now: what can slide starts sliding, what cannot
    /// waits its turn to be faded to. Only the newest places ever wait.
    fn take(&mut self) {
        let p = self.asked;
        if p == self.want {
            return;
        }
        self.moving = LANDING;
        // TIME moves no place where there is a tank, but how loud a line is
        // heard on its way, the Plate's clusters and the Dome's returns all
        // follow it, and those are kept with the places.
        let places = |p: &VerbParams| {
            let finite = if kind_of(p.kind) >= GATED { [p.shape, p.edge] } else { [0.0; 2] };
            (p.kind, p.time, p.size, p.predelay, p.echo, p.chirp, finite)
        };
        let moved = places(&p) != places(&self.want);
        let (was, now) = (kind_of(self.want.kind), kind_of(p.kind));
        self.want = p;
        let (mut s, mut g) = self.plan.make(&p);
        // A tank or a set of coils that is being left keeps its lines and its
        // losses, and rings out as it would have.
        let newest = if self.waits {
            &self.waiting
        } else if self.fade > 0 {
            &self.there
        } else {
            &self.here
        };
        if now > PLATE && self.tank.on {
            let old = &self.goal;
            (g.top, g.mid, g.low, g.join, g.door) = (old.top, old.mid, old.low, old.join, old.door);
            (s.line, s.hear, s.part) = (newest.line, newest.hear, newest.part);
        }
        if now != SPRING && self.coils.on {
            let old = &self.goal;
            (g.coil_top, g.coil_mid, g.coil_low) = (old.coil_top, old.coil_mid, old.coil_low);
            g.wire = old.wire;
            s.trip = newest.trip;
        }
        if was != now {
            self.pause = 0;
            let chunks = |seconds: f64| (seconds * self.plan.fs) as usize / C;
            // A gate or a swell has nothing in it that could ring out, so it
            // is kept until the new place has begun to fill.
            self.keep = if was >= GATED { chunks(FILL_S) } else { 0 };
            // What nothing was in is started at the new place at once.
            if now <= PLATE && !self.tank.on {
                (self.here.line, self.there.line) = (s.line, s.line);
                let l = &mut self.live;
                (l.top, l.mid, l.low, l.join, l.door) = (g.top, g.mid, g.low, g.join, g.door);
                self.tank.on = true;
            }
            if now == SPRING && !self.coils.on {
                (self.here.trip, self.there.trip) = (s.trip, s.trip);
                let l = &mut self.live;
                (l.coil_top, l.coil_mid, l.coil_low) = (g.coil_top, g.coil_mid, g.coil_low);
                l.wire = g.wire;
                self.coils.on = true;
                // The coils say nothing until the sound has crossed them.
                self.keep = chunks(1.1 * trip_s(p.size) + f64::from(predelay_s(p.predelay)) + SPEAK_S);
            }
            let left = self.tank.on && now > PLATE || self.coils.on && now != SPRING;
            self.ring = if left { self.keep + chunks(RING_S) } else { self.keep };
        }
        self.goal = g;
        if moved {
            // What is already on its way may have further to go now.
            self.longest = self.longest.max(self.reach(&s));
            *self.waiting = s;
            self.waits = true;
        }
    }

    /// The longest anything that went in can still be under way to where it is
    /// heard or goes round, chunks.
    fn reach(&self, p: &Places) -> usize {
        let most = |v: &[u32]| v.iter().fold(0, |m, v| m.max(*v)) as usize;
        let diffuser: usize = p.diff.iter().map(|d| most(d)).sum();
        let trips = p.pre as usize + 2 * self.coils.every * (most(&p.trip) + PARTS);
        (p.farthest as usize + diffuser + most(&p.line).max(trips)) / C + 24
    }

    /// While nothing sounds, dials land where they point.
    fn settle(&mut self) {
        self.want = self.asked;
        let (here, goal) = self.plan.make(&self.want);
        *self.here = here;
        self.live = goal.clone();
        self.goal = goal;
        self.waits = false;
        (self.fade, self.pause, self.keep, self.ring, self.moving) = (0, 0, 0, 0, 0);
        self.tank.on = kind_of(self.want.kind) <= PLATE;
        self.coils.on = kind_of(self.want.kind) == SPRING;
    }

    fn clear(&mut self) {
        self.send.iter_mut().for_each(Ring::clear);
        self.diffuser.clear();
        self.tank.clear();
        // Coils that are not on were emptied when they went off.
        if self.coils.on {
            self.coils.clear();
        }
        self.chirp = Chirp::new();
        (self.enter, self.leave) = Default::default();
        self.pushed = [(0.0, 1.0); 2];
        self.still = 0;
        self.settle();
    }

    /// The glides, another chunk of their way.
    #[inline(always)]
    fn glide(&mut self) {
        let (keeps, rings, now) = (self.keep > 0, self.ring > 0, kind_of(self.want.kind));
        self.keep = self.keep.saturating_sub(1);
        self.ring = self.ring.saturating_sub(1);
        // The Plate's chirp may be longer on its way than all the others.
        let bends = self.moving == 1 && self.live.bend.iter().zip(&self.goal.bend).any(|(l, g)| (l - g).abs() > 1.0e-3);
        if !rings && !bends {
            self.moving -= 1;
        }
        (*self.was).clone_from(&self.live);
        for (i, (l, g)) in self.live.glide.iter_mut().zip(&self.goal.glide).enumerate() {
            // What is being left is heard a while longer, and goes slower.
            let left = match i {
                OUT_A | OUT_B => now > PLATE,
                COILS_OUT => now != SPRING,
                _ => false,
            };
            // The old place goes on as it was, with the Plate's chirp or
            // without, and goes on feeding an old tank, not a new one.
            let kept = matches!(i, E1 | E3 | CHIRPED | CROSS) || i == FEED && now > PLATE;
            if (left && rings) || (kept && keeps) {
                continue;
            }
            let d = g - *l;
            *l = if d.abs() < 1.0e-5 { *g } else { *l + if left { 0.5 * EASE } else { EASE } * d };
        }
        if self.moving == 0 {
            // All of them: a glide of a twentieth that starts from more than 1
            // is not within 1e-5 yet, and the Dome's tank, waiting for an
            // exact 0 to be switched off, would run on empty for ever.
            self.live.clone_from(&self.goal);
        } else {
            self.live.ease(&self.goal, !keeps);
        }
    }

    /// One chunk in, one chunk of reverb out. True when it is all over.
    fn chunk(&mut self, x: &[Row; 2], out: &mut [Row; 2]) -> bool {
        if self.count % 4 == 0 {
            self.take();
        }
        self.count = self.count.wrapping_add(1);
        self.pause = self.pause.saturating_sub(1);
        if self.fade == 0 && self.waits && self.keep == 0 && self.pause == 0 {
            std::mem::swap(&mut self.there, &mut self.waiting);
            self.waits = false;
            self.fade = 1;
        }
        let moving = self.moving > 0;
        if moving {
            self.glide();
        }
        let from = if moving { &*self.was } else { &self.live };
        let drifts = from.glide[DEPTH] != 0.0 || self.live.glide[DEPTH] != 0.0;
        let turn = Turn {
            from,
            to: &self.live,
            moving,
            here: &self.here,
            there: (self.fade > 0).then(|| (&*self.there, (self.fade - 1) as f32 / FADE as f32)),
            sines: drifts.then(|| self.wheels.turn()),
        };

        // ── the way in: MIX's share, LOW CUT, DRIVE, the Plate's chirp ──
        let mut v = [[0.0f32; C]; 2];
        let mut loud = 0.0f32;
        for (v, x) in v.iter_mut().zip(x) {
            for t in 0..C {
                // Anything that is not a number, or 36 dB over full scale,
                // would go round for ever: it is not let in.
                let u = x[t] * turn.at(SEND, t);
                v[t] = if u.abs() <= 64.0 { u } else { 0.0 };
                loud = loud.max(v[t].abs());
            }
        }
        if moving {
            self.enter.run::<true>(&mut v, &from.way_in, &self.live.way_in);
        } else {
            self.enter.run::<false>(&mut v, &from.way_in, &self.live.way_in);
        }
        if turn.strays(DRIVEN, 0.0) {
            for (v, last) in v.iter_mut().zip(&mut self.pushed) {
                let mut u = [last.0; C + 1];
                let mut r = [last.1; C + 1];
                for t in 0..C {
                    u[t + 1] = v[t] * turn.at(PUSH, t);
                    r[t + 1] = (1.0 + u[t + 1] * u[t + 1]).sqrt();
                }
                // The curve's mean over the frame, which for this curve is no
                // harder than the curve: it folds back far less.
                for t in 0..C {
                    let hit = (u[t + 1] + u[t]) / (r[t + 1] + r[t]) * turn.at(HOLD, t);
                    v[t] = mla(turn.at(DRIVEN, t), hit - v[t], v[t]);
                }
                *last = (u[C], r[C]);
            }
        }
        if turn.strays(CHIRPED, 0.0) {
            self.chirp.chunk(&mut v, &turn);
        }
        for (ring, v) in self.send.iter_mut().zip(&v) {
            ring.put(v);
        }

        // ── the parts that sound ──
        let mut ears = [[0.0f32; C]; 2];
        let mut into = self.diffuser.chunk(&self.send, &turn, &mut ears);
        let quiet = loud < FLOOR;
        let mut round = 0.0f32;
        if self.tank.on {
            // One line a chunk: all of them are looked at many times over
            // before the unit may sleep, and a tail costs what the sound does.
            let listen = quiet.then_some(self.count % LINES);
            round = self.tank.chunk(&mut into, &turn, listen, &mut ears);
        }
        if self.coils.on {
            let into: [Row; 2] = std::array::from_fn(|e| {
                let old = row(self.send[e].win(turn.here.pre as usize));
                let mut x = turn.there.map_or(*old, |(p, w0)| {
                    self.waits_in[e].fade((old, 1.0), (row(self.send[e].win(p.pre as usize)), 1.0), w0)
                });
                for (t, x) in x.iter_mut().enumerate() {
                    *x *= turn.at(COILS_IN, t);
                }
                x
            });
            self.coils.chunk(&into, &turn, &mut ears);
            if quiet {
                round = round.max(self.coils.loud());
            }
        }

        // ── the way out: the top, the bottom, the width ──
        // On the sum and the difference of the ears. Under 300 Hz a shelf;
        // and low notes reach both ears alike, as they do in a room.
        for t in 0..C {
            let (l, r) = (ears[0][t], ears[1][t]);
            (ears[0][t], ears[1][t]) = (0.5 * (l + r), 0.5 * (l - r));
        }
        if moving {
            self.leave.run::<true>(&mut ears, &from.way_out, &self.live.way_out);
        } else {
            self.leave.run::<false>(&mut ears, &from.way_out, &self.live.way_out);
        }
        for t in 0..C {
            let (m, s) = (ears[0][t], ears[1][t] * turn.at(WIDTH, t));
            (out[0][t], out[1][t]) = (m + s, m - s);
        }

        // ── what is over ──
        self.send.iter_mut().for_each(Ring::step);
        let (now, glide) = (kind_of(self.want.kind), &self.live.glide);
        if self.tank.on && now > PLATE && glide[OUT_A] == 0.0 && glide[OUT_B] == 0.0 && glide[FEED] == 0.0 {
            self.tank.on = false;
            self.tank.clear();
        }
        if self.coils.on && now != SPRING && glide[COILS_OUT] == 0.0 {
            self.coils.on = false;
            self.coils.clear();
        }
        if self.fade > 0 {
            self.fade += 1;
            if self.fade > FADE {
                self.fade = 0;
                self.pause = PAUSE;
                std::mem::swap(&mut self.here, &mut self.there);
            }
        }
        // Judged on what is still inside, not on what is heard.
        if quiet && round < FLOOR {
            if self.still == 0 {
                self.longest = self.reach(&self.here);
                if self.fade > 0 {
                    self.longest = self.longest.max(self.reach(&self.there));
                }
                if self.waits {
                    self.longest = self.longest.max(self.reach(&self.waiting));
                }
            }
            self.still += 1;
            // A dial that has not been taken up yet may ask for longer.
            return self.still > self.longest && self.asked == self.want;
        }
        self.still = 0;
        false
    }
}

// ── the unit ────────────────────────────────────────────────────────────────

/// Half the rate and back: the engine works at 44.1 or 48 kHz whatever the
/// session. A linear phase half-band filter, whose every other tap is nothing.
struct Halver {
    h: Vec<f32>,
    even: [Vec<f32>; 2],
    odd: [Vec<f32>; 2],
    up: [Vec<f32>; 2],
    /// Frames at the lower rate.
    n: usize,
}

impl Halver {
    /// `k` is a quarter of the length plus one.
    fn new(k: usize, beta: f64, n: usize) -> Self {
        let len = 4 * k - 1;
        let mid = (len / 2) as f64;
        let tap = |j: usize| {
            let x = (2 * j) as f64 - mid;
            (PI * x / 2.0).sin() / (PI * x) * kaiser(2 * j, len, beta)
        };
        let whole: f64 = (0..2 * k).map(tap).sum();
        let z = || [vec![0.0; 2 * k + n], vec![0.0; 2 * k + n]];
        Self { h: (0..2 * k).map(|j| (tap(j) * 0.5 / whole) as f32).collect(), even: z(), odd: z(), up: z(), n }
    }

    fn clear(&mut self) {
        self.even.iter_mut().chain(&mut self.odd).chain(&mut self.up).for_each(|v| v.fill(0.0));
    }

    /// The taps are symmetric, so they are taken in pairs.
    #[inline(always)]
    fn fold(h: &[f32], b: &[f32], out: &mut [f32], g: f32) {
        let (k, n) = (h.len(), out.len());
        out.fill(0.0);
        for (j, h) in h[..k / 2].iter().enumerate() {
            let c = h * g;
            let (p, q) = (&b[k - j..k - j + n], &b[1 + j..1 + j + n]);
            for ((out, p), q) in out.iter_mut().zip(p).zip(q) {
                *out = mla(c, p + q, *out);
            }
        }
    }

    fn down(&mut self, e: usize, x: &[f32], out: &mut [f32]) {
        let (k, n) = (self.h.len(), self.n);
        let (even, odd) = (&mut self.even[e], &mut self.odd[e]);
        even.copy_within(n.., 0);
        odd.copy_within(n.., 0);
        for t in 0..n {
            even[k + t] = x[2 * t];
            odd[k + t] = x[2 * t + 1];
        }
        Self::fold(&self.h, even, out, 1.0);
        for (out, o) in out.iter_mut().zip(&odd[k - k / 2..]) {
            *out += 0.5 * o;
        }
    }

    fn up(&mut self, e: usize, x: &[f32], out: &mut [f32]) {
        let (k, n) = (self.h.len(), self.n);
        let up = &mut self.up[e];
        up.copy_within(n.., 0);
        up[k..].copy_from_slice(x);
        let mut y = [0.0f32; 2 * C];
        Self::fold(&self.h, up, &mut y[..n], 2.0);
        for t in 0..n {
            out[2 * t] = y[t];
            out[2 * t + 1] = up[k / 2 + 1 + t];
        }
    }
}

/// What a sound may need besides to get through it, seconds: down the wire of
/// a spring, or along the walls and round the tank once.
const REACHES_S: f32 = 0.5;

/// The unit: any block size, any rate, the dry straight through.
pub struct Verb {
    engine: Box<Engine>,
    /// The one between the lowest pair of rates first.
    halves: Vec<Halver>,
    /// Frames of the host's to one of the engine's.
    over: usize,
    /// What has come in of the next chunk, and is going out of the last.
    fill: usize,
    inp: [Vec<f32>; 2],
    wet: [Vec<f32>; 2],
    /// What the dry is multiplied by, from this chunk's start to its end.
    dry: (f32, f32),
    asleep: bool,
    /// Its delay lines have been fetched ([`Verb::warm`]).
    warm: bool,
    /// Asleep: the dials have moved since they were last worked out, and
    /// nothing has needed that yet.
    late: bool,
    /// Asleep: what MIX lets in of the sound that goes by, and for how many
    /// frames there has been none at all.
    lets: f32,
    hush: usize,
}

impl Verb {
    /// Everything it will ever need at this rate, and all of it there: the one
    /// call that allocates, made on the thread that loads. It stands on a
    /// fresh bay's settings.
    pub fn new(sample_rate: f32) -> Self {
        let mut unit = Self::resting(sample_rate);
        unit.warm();
        unit
    }

    /// **The delay lines' memory, fetched**, before the first sound into it.
    pub fn warm(&mut self) {
        if !std::mem::replace(&mut self.warm, true) {
            self.engine.rings().for_each(Ring::warm);
        }
    }

    /// Whether [`Verb::warm`] has been asked for.
    pub fn is_warm(&self) -> bool {
        self.warm
    }

    /// Whether there is nothing in it.
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// **One for a bay that is switched off**: the same unit in every way,
    /// its delay lines asked for and not touched, so that two megabytes are a
    /// few pages until somebody wants to hear it. Played as it is, it would
    /// fetch them as it went.
    pub fn resting(sample_rate: f32) -> Self {
        let rate = f64::from(sample_rate);
        let halves = match rate {
            r if r > 150_000.0 => vec![Halver::new(12, 7.0, C), Halver::new(4, 5.0, 2 * C)],
            r if r > 70_000.0 => vec![Halver::new(12, 7.0, C)],
            _ => vec![],
        };
        let over = 1 << halves.len();
        let engine = Box::new(Engine::new(Plan::new(rate / over as f64)));
        let z = || [vec![0.0; C * over], vec![0.0; C * over]];
        let (inp, wet, dry) = (z(), z(), (1.0, 1.0));
        let mut unit =
            Self { engine, halves, over, fill: 0, inp, wet, dry, asleep: true, warm: false, late: false, lets: 1.0, hush: 0 };
        unit.clear();
        unit
    }

    /// New settings. While it sounds, what can slide starts sliding within
    /// four chunks and what cannot is faded. Asleep, it stands on them when
    /// something wakes it, and until then they cost nothing: a curve may move
    /// a dial in every block of a silent track.
    pub fn set(&mut self, p: &VerbParams) {
        self.engine.asked = p.washed();
        self.late = self.asleep;
    }

    /// How long it can go on after the last sound into it, seconds, until a
    /// full-scale one is 80 dB down: whoever stops running it when nothing
    /// feeds it waits that long first.
    pub fn rings_s(&self) -> f32 {
        let p = &self.engine.asked;
        let kind = kind_of(p.kind);
        let falls = match kind {
            GATED | REVERSE => time_s(kind, p.time) + edge_s(p.edge),
            // TIME is 60 dB of the middle, and the bottom may last longer.
            _ => time_s(kind, p.time) * bass_at(p.bass).max(1.0) * 80.0 / 60.0,
        };
        predelay_s(p.predelay) + falls + REACHES_S
    }

    /// Every sound in it let go, and every setting landed.
    pub fn clear(&mut self) {
        self.engine.clear();
        self.halves.iter_mut().for_each(Halver::clear);
        self.inp.iter_mut().chain(&mut self.wet).for_each(|v| v.fill(0.0));
        self.fill = 0;
        let glide = &self.engine.live.glide;
        (self.dry, self.lets) = ((glide[DRY], glide[DRY]), glide[SEND]);
        self.asleep = true;
        self.late = false;
        self.hush = usize::MAX;
    }

    /// Nobody can hear the unit: what was ringing is let go, and when it is
    /// heard again everything stands where it was asked to. Called for every
    /// point of a curve on a bay that is switched off, so a unit that is empty
    /// already does nothing here.
    pub fn land(&mut self) {
        if self.asleep {
            self.hush = usize::MAX;
        } else {
            self.clear();
        }
    }

    /// Asleep, with dials that have moved. Only MIX matters to what goes by:
    /// it lands if nothing does, and if something does the unit gets up, to
    /// glide.
    fn stir(&mut self) {
        let (dry, lets) = mix_gains(self.engine.asked.mix);
        if dry != self.dry.1 && self.hush < 2 * C * self.over {
            self.wake();
            let e = &mut self.engine;
            (e.live.glide[DRY], e.live.glide[SEND]) = (self.dry.1, self.lets);
            e.moving = LANDING;
        } else {
            (self.dry, self.lets) = ((dry, dry), lets);
        }
    }

    fn wake(&mut self) {
        if std::mem::take(&mut self.late) {
            self.engine.settle();
        }
        self.asleep = false;
    }

    /// Two ears in place, any number of frames.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let whole = C * self.over;
        let mut at = 0;
        if self.late {
            self.stir();
        }
        while at < frames {
            if self.asleep {
                at += self.doze(&mut left[at..frames], &mut right[at..frames]);
                if at == frames {
                    return;
                }
                self.wake();
            }
            let f = self.fill;
            let n = (frames - at).min(whole - f);
            let step = (self.dry.1 - self.dry.0) / whole as f32;
            for (e, io) in [&mut left[at..at + n], &mut right[at..at + n]].into_iter().enumerate() {
                self.inp[e][f..f + n].copy_from_slice(io);
                let wet = &self.wet[e][f..f + n];
                if self.dry == (1.0, 1.0) {
                    for (io, wet) in io.iter_mut().zip(wet) {
                        *io += wet;
                    }
                } else {
                    for (t, (io, wet)) in io.iter_mut().zip(wet).enumerate() {
                        *io = *io * (self.dry.0 + step * (f + t) as f32) + wet;
                    }
                }
            }
            self.fill += n;
            at += n;
            if self.fill == whole {
                self.fill = 0;
                self.turn();
            }
        }
    }

    /// One channel in place: both ears get it, and half their sum comes out.
    pub fn process_mono(&mut self, x: &mut [f32]) {
        for x in x.chunks_mut(64) {
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            let (l, r) = (&mut l[..x.len()], &mut r[..x.len()]);
            l.copy_from_slice(x);
            r.copy_from_slice(x);
            self.process(l, r);
            for ((x, l), r) in x.iter_mut().zip(l).zip(r) {
                *x = 0.5 * (*l + *r);
            }
        }
    }

    /// The chunk that has just come in, worked on whole: every block of the
    /// host's that is a chunk or more costs the same.
    fn turn(&mut self) {
        let mut x = [[0.0f32; C]; 2];
        let mut y = [[0.0f32; C]; 2];
        let mut m = [0.0f32; 2 * C];
        for (e, x) in x.iter_mut().enumerate() {
            match &mut self.halves[..] {
                [] => x.copy_from_slice(&self.inp[e]),
                [low] => low.down(e, &self.inp[e], x),
                [low, high, ..] => {
                    high.down(e, &self.inp[e], &mut m);
                    low.down(e, &m, x);
                }
            }
        }
        let over = self.engine.chunk(&x, &mut y);
        self.dry = (self.dry.1, self.engine.live.glide[DRY]);
        for (e, y) in y.iter().enumerate() {
            match &mut self.halves[..] {
                [] => self.wet[e].copy_from_slice(y),
                [low] => low.up(e, y, &mut self.wet[e]),
                [low, high, ..] => {
                    low.up(e, y, &mut m);
                    high.up(e, &m, &mut self.wet[e]);
                }
            }
        }
        if over {
            self.clear();
        }
    }

    /// Nothing but the dry's gain until something arrives that is worth
    /// waking for: as loud, once MIX has let it in, as what the unit goes to
    /// sleep under. How many frames that took.
    fn doze(&mut self, l: &mut [f32], r: &mut [f32]) -> usize {
        /// Under this nothing goes by at all.
        const NOBODY: f32 = 1.0e-7;
        let peak = l.iter().chain(&*r).fold(0.0f32, |m, v| m.max(v.abs()));
        let loud = |v: f32| v * self.lets >= FLOOR;
        let arrives = || l.iter().zip(&*r).position(|(a, b)| loud(a.abs().max(b.abs())));
        let first = if loud(peak) { arrives().unwrap_or(l.len()) } else { l.len() };
        self.hush = if peak < NOBODY {
            self.hush.saturating_add(first)
        } else {
            let last = l[..first].iter().zip(&r[..first]).rposition(|(a, b)| a.abs().max(b.abs()) >= NOBODY);
            last.map_or(self.hush.saturating_add(first), |i| first - 1 - i)
        };
        if self.dry.1 != 1.0 {
            l[..first].iter_mut().chain(&mut r[..first]).for_each(|v| *v *= self.dry.1);
        }
        first
    }

    /// What it holds, bytes.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        let e = &self.engine;
        let two = |v: &[Vec<f32>; 2]| 4 * (v[0].len() + v[1].len());
        let rings = e.send.iter().chain(&e.diffuser.rings).chain(&e.tank.lines);
        size_of::<Self>()
            + size_of::<Engine>()
            + size_of::<Slides>()
            + 3 * size_of::<Places>()
            + rings.map(|r| size_of::<Ring>() + 4 * r.buf.len()).sum::<usize>()
            + size_of_val(&e.coils.waits[..])
            + size_of_val(&e.coils.chains[..])
            + 4 * e.coils.fir.len()
            + two(&e.coils.inp)
            + two(&e.coils.out)
            + self.halves.iter().map(|h| two(&h.even) + two(&h.odd) + two(&h.up)).sum::<usize>()
            + two(&self.inp)
            + two(&self.wet)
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

/// How long 4 kHz last where the middle lasts `t60`, with the losses a line of
/// middling length or a coil really has. TONE names the pitch that lasts half
/// as long and 700 Hz are held too, and between and past those one pole gives
/// what it gives.
fn top_lasts(k: usize, p: &VerbParams, t60: f64) -> f64 {
    let half = f64::from(tone_hz(k, p.tone));
    // What a pass takes at 700 Hz, at that pitch and at 4 kHz, seconds.
    let (fs, half, [mid, at_half, top]) = if k == SPRING {
        let fs = 9_600.0;
        let of = wire(f64::from(p.chirp), fs);
        let half = half.min(0.44 * fs);
        let plain = (trip_s(p.size) * fs - wire_waits(of, 0.0, fs)).max(1.0);
        (fs, half, [700.0, half, 4_000.0].map(|hz| 2.0 * (plain + wire_waits(of, hz, fs)) / fs))
    } else {
        let (lo, hi) = KINDS[k].lines;
        let grow = f64::from(size_at(k, p.size) / SIZE_NOON[k]).powf(KINDS[k].grow);
        (48_000.0, half, [(lo * hi).sqrt() * grow; 3])
    };
    let (open, ..) = Loss::new(t60, t60, half, pole(LOW_HZ, fs), fs).of(mid, at_half);
    let q = 1.0 - open;
    let leaves = |hz: f64| 1.0 - 2.0 * q * (TAU * hz / fs).cos() + q * q;
    let lost = 60.0 * mid / t60 + 10.0 * (leaves(4_000.0) / leaves(700.0)).log10();
    60.0 * top / lost
}

/// The tail as the settings make it, for the glass: `4 + 3 x 96 + 3 n`
/// numbers.
///
/// `[0]` is the span in seconds, `[1]` and `[2]` the wet's and the dry's
/// level from MIX in dB, -60 at the least, and `[3]` how long after PRE-DELAY
/// the first of the reverb is heard, seconds: the way to the nearest wall, or
/// down the spring. Then three lines of 96 columns in dB: the middle, 4 kHz and
/// 125 Hz, column `i` standing at `span x ((i + 0.5) / 96)^2`; they fall from
/// where PRE-DELAY ends, and until the first of it is heard they read -60. Then
/// `n` strokes, three numbers each: the time of the foot in seconds, the level
/// in dB, the time of the head. 0 dB is the dry sound; what lies under -60 or
/// over 0 is for the glass to cut.
#[cfg_attr(not(feature = "recorder"), allow(dead_code))]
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
        [(t60, 0.0), (top_lasts(k, p, t60), 0.0), (t60 * (0.35 + 0.65 * bottom), cut)]
    };
    let metres = f64::from(size_at(k, p.size) / SIZE_NOON[k]);
    let first = match k {
        ROOM | HALL | DOME => WALLS[k].left.iter().fold(f64::MAX, |m, b| m.min(b.t)) * metres,
        SPRING => trip_s(p.size),
        _ => 0.0,
    };
    let level = |t: f64, lower: f64, s: f64| -> f64 {
        let line = match k {
            DOME => {
                let power = |db: f64| 10f64.powf(db / 10.0);
                let both = |a: f64, b: f64| 10.0 * (power(a) + power(b)).max(1.0e-30).log10();
                // The space behind starts lower, and falls so that the two
                // together are 60 dB down at TIME.
                let behind = -10.0 * (1.0 - near);
                let falls = 60.0 + behind - both(0.0, behind);
                both(-60.0 * s / (0.60 * t), behind - falls * s / t)
            }
            GATED | REVERSE => {
                let shut = (s - t) / edge;
                if shut >= 1.0 {
                    return PICTURE_FLOOR;
                }
                // What rises has risen by TIME.
                let far = if shape > 0.0 { s.min(t) } else { s } / t;
                let lean = shape * (far - if k == GATED { 0.5 } else { 1.0 });
                lean + 2.0 * db((0.5 * PI * shut.max(0.0)).cos())
            }
            _ => -60.0 * s / t,
        };
        (top + line - lower).max(PICTURE_FLOOR)
    };
    let mut out = vec![PICTURE_SPAN[k], wet as f32, dry as f32, first as f32];
    for (t, lower) in lines {
        out.extend((0..PICTURE_COLUMNS).map(|i| {
            let s = span * ((i as f64 + 0.5) / PICTURE_COLUMNS as f64).powi(2) - pre;
            if s < first { -60.0 } else { level(t, lower, s) as f32 }
        }));
    }
    let mut stroke = |foot: f64, level: f64, head: f64| {
        out.extend([(pre + foot) as f32, level.max(PICTURE_FLOOR) as f32, (pre + head) as f32]);
    };
    match k {
        ROOM | HALL | DOME => {
            let walls = &WALLS[k].left;
            let loudest = walls.iter().fold(0.0, |m: f64, b| m.max(b.g));
            let near = 10.0 * ((1.0 - near).powf(1.3) + 0.03).log10();
            for b in walls {
                stroke(b.t * metres, top + db(b.g / loudest) + near, b.t * metres);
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
            // The head is 3 kHz, which every trip leaves that much further
            // behind.
            let (trip, of) = (trip_s(p.size), wire(f64::from(p.chirp), 9_600.0));
            let late = (wire_waits(of, 3_000.0, 9_600.0) - wire_waits(of, 0.0, 9_600.0)).max(0.0) / 9_600.0;
            for n in 0..6 {
                let n = f64::from(2 * n + 1);
                stroke(trip * n, top - 60.0 * trip * n / t60 + 3.0, (trip + late) * n);
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── the bench ──

    const FS: f64 = 48_000.0;
    type Ears = [Vec<f32>; 2];

    /// The ids, where a test sets a dial.
    const TIME: u32 = 1;
    const SIZE: u32 = 2;
    const TONE: u32 = 4;
    const BASS: u32 = 5;
    const DISTANCE: u32 = 7;
    const SHAPE: u32 = 10;
    const MOVES: u32 = 13;
    const MIX: u32 = 15;

    /// Only the reverb: MIX and WIDTH at their ends, no PRE-DELAY, no LOW CUT.
    fn wet(kind: usize, set: &[(u32, f32)]) -> VerbParams {
        let at = kind as f32 / 6.0;
        let mut p = VerbParams { kind: at, predelay: 0.0, low_cut: 0.0, width: 1.0, mix: 1.0, ..Default::default() };
        for (id, v) in set {
            *p.dial_mut(*id).expect("a dial") = *v;
        }
        p
    }

    fn unit(rate: f64, p: &VerbParams) -> Verb {
        let mut v = Verb::new(rate as f32);
        v.set(p);
        v
    }

    fn run(v: &mut Verb, x: &Ears, block: usize) -> Ears {
        let mut y = x.clone();
        let [l, r] = &mut y;
        for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            v.process(l, r);
        }
        y
    }

    /// What a click in both ears leaves behind.
    fn click(rate: f64, p: &VerbParams, seconds: f64, left: f32, right: f32) -> Ears {
        let n = (seconds * rate) as usize;
        let mut x = [vec![0.0; n], vec![0.0; n]];
        (x[0][0], x[1][0]) = (left, right);
        run(&mut unit(rate, p), &x, 256)
    }

    fn quiet(n: usize) -> Ears {
        [vec![0.0; n], vec![0.0; n]]
    }

    /// Pink noise at about -20 dB, the same for the same seed.
    fn pink(n: usize, seed: u64) -> Vec<f32> {
        let mut r = Rng(seed);
        let mut b = [0.0f64; 6];
        const POLES: [(f64, f64); 6] = [
            (0.99886, 0.0555179),
            (0.99332, 0.0750759),
            (0.969, 0.153852),
            (0.8665, 0.3104856),
            (0.55, 0.5329522),
            (-0.7616, -0.016898),
        ];
        (0..n)
            .map(|_| {
                let w = 3.0 * (r.unit() + r.unit() - 1.0);
                for (b, (a, g)) in b.iter_mut().zip(POLES) {
                    *b = a * *b + g * w;
                }
                (0.04 * (b.iter().sum::<f64>() + 0.5362 * w)) as f32
            })
            .collect()
    }

    fn db(power: f64) -> f64 {
        10.0 * power.max(1.0e-30).log10()
    }

    fn power(y: &[&[f32]]) -> f64 {
        y.iter().flat_map(|y| y.iter()).map(|v| f64::from(*v).powi(2)).sum()
    }

    /// Both ears over the same stretch.
    fn span(y: &Ears, from: usize, to: usize) -> [&[f32]; 2] {
        [&y[0][from..to], &y[1][from..to]]
    }

    /// Power in steps of `step` frames.
    fn steps(y: &Ears, step: usize) -> Vec<f64> {
        (0..y[0].len() / step).map(|i| power(&span(y, i * step, (i + 1) * step))).collect()
    }

    /// The slope and the middle of `y` against its own index.
    fn line(y: &[f64]) -> (f64, f64) {
        let n = y.len() as f64;
        let (mx, my) = ((n - 1.0) / 2.0, y.iter().sum::<f64>() / n);
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            let x = i as f64 - mx;
            (a, b) = (a + x * (v - my), b + x * x);
        }
        (a / b, my)
    }

    fn spread(y: &[f64]) -> f64 {
        let mean = y.iter().sum::<f64>() / y.len() as f64;
        (y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / y.len() as f64).sqrt()
    }

    fn fft(re: &mut [f64], im: &mut [f64]) {
        let n = re.len();
        assert!(n.is_power_of_two() && im.len() == n);
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let (wr, wi): (Vec<f64>, Vec<f64>) = (0..half).map(|k| (-PI * k as f64 / half as f64).sin_cos()).map(|(s, c)| (c, s)).unzip();
            for (re, im) in re.chunks_exact_mut(len).zip(im.chunks_exact_mut(len)) {
                let (ra, rb) = re.split_at_mut(half);
                let (ia, ib) = im.split_at_mut(half);
                for k in 0..half {
                    let (tr, ti) = (rb[k] * wr[k] - ib[k] * wi[k], rb[k] * wi[k] + ib[k] * wr[k]);
                    (rb[k], ib[k]) = (ra[k] - tr, ia[k] - ti);
                    (ra[k], ia[k]) = (ra[k] + tr, ia[k] + ti);
                }
            }
            len *= 2;
        }
    }

    /// The spectrum of both ears at once: the left is the real part of what
    /// went in, the right the imaginary.
    struct Spectrum {
        re: Vec<f64>,
        im: Vec<f64>,
        rate: f64,
        frames: usize,
    }

    impl Spectrum {
        fn of(y: &Ears, rate: f64) -> Self {
            let frames = y[0].len();
            let n = (frames + 4_800).next_power_of_two();
            let wide = |y: &[f32]| y.iter().map(|v| f64::from(*v)).chain(std::iter::repeat(0.0)).take(n).collect::<Vec<_>>();
            let (mut re, mut im) = (wide(&y[0]), wide(&y[1]));
            fft(&mut re, &mut im);
            Self { re, im, rate, frames }
        }

        fn bins(&self, lo: f64, hi: f64) -> std::ops::Range<usize> {
            let at = |hz: f64| (hz * self.re.len() as f64 / self.rate).ceil() as usize;
            at(lo).max(1)..at(hi).min(self.re.len() / 2)
        }

        /// One bin of the left ear and of the right.
        fn ears(&self, i: usize) -> [(f64, f64); 2] {
            let j = self.re.len() - i;
            let (a, b, c, d) = (self.re[i], self.im[i], self.re[j], self.im[j]);
            [(0.5 * (a + c), 0.5 * (b - d)), (0.5 * (b + d), 0.5 * (c - a))]
        }

        /// Power of the left and of the right, and what they share; pink:
        /// weighed as noise with the same in every octave would find it.
        fn power(&self, lo: f64, hi: f64, pink: bool) -> [f64; 3] {
            let mut sum = [0.0; 3];
            for i in self.bins(lo, hi) {
                let [l, r] = self.ears(i);
                let w = if pink { 1.0 / i as f64 } else { 1.0 };
                sum[0] += w * (l.0 * l.0 + l.1 * l.1);
                sum[1] += w * (r.0 * r.0 + r.1 * r.1);
                sum[2] += w * (l.0 * r.0 + l.1 * r.1);
            }
            sum
        }

        /// How much louder pink noise from 80 Hz to 10 kHz in both ears comes
        /// out, dB, if this is what a click of 1 left.
        fn gain(&self) -> f64 {
            let [l, r, _] = self.power(80.0, 10_000.0, true);
            db(0.5 * (l + r) / self.bins(80.0, 10_000.0).map(|i| 1.0 / i as f64).sum::<f64>())
        }

        /// Both ears of one band, its edges soft over a sixth of an octave.
        fn band(&self, lo: f64, hi: f64) -> [Vec<f64>; 2] {
            let n = self.re.len();
            let (mut re, mut im) = (self.re.clone(), self.im.clone());
            for i in 0..n {
                let hz = i.min(n - i) as f64 * self.rate / n as f64;
                let edge = |x: f64| (0.5 * PI * (x.log2() * 6.0 + 0.5).clamp(0.0, 1.0)).sin();
                let g = if hz > 0.0 { edge(hz / lo) * edge(hi / hz) / n as f64 } else { 0.0 };
                (re[i], im[i]) = (re[i] * g, im[i] * -g);
            }
            fft(&mut re, &mut im);
            re.truncate(self.frames);
            im.truncate(self.frames);
            im.iter_mut().for_each(|v| *v = -*v);
            [re, im]
        }

        /// The octave round `hz`.
        fn octave(&self, hz: f64) -> [Vec<f64>; 2] {
            self.band(hz / SQRT_2, hz * SQRT_2)
        }
    }

    /// How long 60 dB take, by backward integration, from the slope between
    /// -5 and -35 dB. What the recording's end cuts off is put back.
    fn t60(y: &[Vec<f64>; 2], rate: f64) -> f64 {
        t60_down_to(35.0, y, rate)
    }

    fn t60_down_to(low: f64, y: &[Vec<f64>; 2], rate: f64) -> f64 {
        let hop = (0.002 * rate) as usize;
        let e: Vec<f64> = (0..y[0].len() / hop)
            .map(|i| y.iter().flat_map(|y| &y[i * hop..(i + 1) * hop]).map(|v| v * v).sum())
            .collect();
        let mut t = 0.0;
        for _ in 0..3 {
            let last = e[e.len() * 9 / 10..].iter().sum::<f64>() / (e.len() - e.len() * 9 / 10) as f64;
            let mut sum = last * 0.95 * t / 13.8155 / 0.002;
            let mut fall: Vec<f64> = e.iter().rev().map(|v| { sum += v; db(sum) }).collect();
            fall.reverse();
            let at = |down: f64| fall.iter().position(|v| *v < fall[0] - down).expect("it falls that far");
            t = -60.0 * 0.002 / line(&fall[at(5.0)..at(low)]).0;
        }
        t
    }

    /// How long the tail of these settings has to be recorded for [`t60`].
    fn long_enough(p: &VerbParams) -> f64 {
        let kind = kind_of(p.kind);
        let t = f64::from(time_s(kind, p.time));
        if kind >= GATED {
            t + f64::from(edge_s(p.edge)) + 0.3
        } else {
            0.8 * t + 0.2
        }
    }

    /// Worst, and where: what a law over many settings keeps.
    #[derive(Debug)]
    struct Worst(f64, String);
    impl Worst {
        fn new() -> Self {
            Self(f64::MIN, String::new())
        }
        fn see(&mut self, v: f64, at: impl std::fmt::Display) {
            if v > self.0 || v.is_nan() {
                *self = Self(v, at.to_string());
            }
        }
        /// Says what it is, and holds it to `most`.
        fn under(&self, what: &str, most: f64) {
            println!("{what}: {:.3} ({}), {most} allowed", self.0, self.1);
            assert!(self.0 <= most, "{what}: {:.3} at {}, over {most}", self.0, self.1);
        }
    }

    // ── the maps ──

    #[test]
    fn every_reading_is_the_contracts() {
        let near = |a: f32, b: f32| assert!((a / b - 1.0).abs() < 0.02, "{a} is not {b}");
        assert_eq!(KIND_LABELS.len(), 7);
        for (k, name) in KIND_LABELS.iter().enumerate() {
            assert_eq!(kind_of(k as f32 / 6.0), k, "{name}");
        }
        for (k, ends) in [(ROOM, (0.175, 2.8)), (HALL, (0.5, 8.0)), (DOME, (1.25, 20.0)), (GATED, (0.0625, 1.0)), (REVERSE, (0.125, 2.0))] {
            near(time_s(k, 0.0), ends.0);
            near(time_s(k, 0.5), TIME_NOON[k]);
            near(time_s(k, 1.0), ends.1);
        }
        near(size_at(HALL, 1.0), 113.0);
        near(size_at(SPRING, 0.0), 12.4);
        near(tone_hz(ROOM, 0.0), 1_750.0);
        near(tone_hz(ROOM, 0.75), 11_832.0);
        near(tone_hz(PLATE, 1.0), 20_000.0);
        near(tone_hz(DOME, 1.0), 14_000.0);
        near(bass_at(1.0), 2.0);
        assert_eq!((bass_db(0.0), bass_db(1.0)), (-6.0, 6.0));
        assert_eq!(low_cut_hz(0.0), None);
        near(low_cut_hz(0.4).expect("a pitch"), 87.0);
        assert_eq!((shape_db(GATED, 0.0), shape_db(REVERSE, 0.0), shape_db(REVERSE, 1.0)), (-24.0, 6.0, 54.0));
        near(edge_s(0.4), 0.0182);
        near(predelay_s(0.2), 0.008);
        assert_eq!(mix_gains(0.25), (1.0, 0.25));
        near(mix_share(0.25), 0.2);
        assert_eq!((mix_share(0.0), mix_share(1.0)), (0.0, 1.0));
    }

    /// A list shorter than the table reads as a fresh bay from where it ends,
    /// and what is not a number is a dial at rest.
    /// Red with the dials clamped only.
    #[test]
    fn a_short_list_and_a_dial_that_is_no_number_are_a_fresh_bay() {
        let rest = VerbParams::default();
        assert_eq!(VerbParams::from_values(&[]), rest);
        assert_eq!(VerbParams::from_values(&[0.5, 0.1]), VerbParams { kind: 0.5, time: 0.1, ..rest });
        assert_eq!(VerbParams { size: f32::NAN, mix: 7.0, ..rest }.washed(), VerbParams { mix: 1.0, ..rest });
    }

    // ── the laws of docs/design/verb.md, by their numbers there ──
    //
    // Each was seen red once, by the change its last line names.

    /// Law 3. TIME is the 60 dB of the octave round 700 Hz, whatever SIZE is.
    /// Red with every line given the loss of the mean line: 21 % off.
    #[test]
    fn time_is_the_time_it_reads() {
        let (mut tanks, mut coils, mut last) = (Worst::new(), Worst::new(), Worst::new());
        for kind in ROOM..=SPRING {
            for time in [0.1, 0.5, 0.7] {
                for size in [0.0, 0.5, 1.0] {
                    let p = wet(kind, &[(TIME, time), (SIZE, size)]);
                    // Where a trip is a sixth of the whole tail it falls in
                    // stairs of 18 dB, and 30 dB would be two of them: there it
                    // is taken over 60.
                    let (long, low) = if kind == SPRING && time < 0.2 && size > 0.9 { (2.0, 65.0) } else { (1.0, 35.0) };
                    let y = Spectrum::of(&click(FS, &p, long * long_enough(&p), 1.0, 1.0), FS);
                    let off = 100.0 * (t60_down_to(low, &y.band(500.0, 1_000.0), FS) / f64::from(time_s(kind, time)) - 1.0);
                    let at = format!("{} at TIME {time}, SIZE {size}: {off:+.1}", KIND_LABELS[kind]);
                    match kind {
                        // A trip is a sixth of the whole tail.
                        SPRING if time < 0.2 && size > 0.9 => last.see(off.abs(), at),
                        SPRING => coils.see(off.abs(), at),
                        _ => tanks.see(off.abs(), at),
                    }
                }
            }
        }
        tanks.under("percent off TIME, tanks", 7.0);
        coils.under("percent off TIME, coils", 3.0);
        last.under("percent off TIME, coils with a long trip and a short tail", 25.0);
    }

    /// Law 4. TONE is where the tail lasts half as long, and BASS is how much
    /// longer the bottom lasts.
    /// Red with the top's pole left out of the sum at 700 Hz: TONE at 0.75 takes
    /// 18 % off the Spring's middle.
    #[test]
    fn tone_and_bass_are_where_they_say() {
        let (mut tone, mut noon, mut ends, mut middle) = (Worst::new(), Worst::new(), Worst::new(), Worst::new());
        for kind in ROOM..=SPRING {
            let at_noon = f64::from(time_s(kind, 0.5));
            for v in [0.25, 0.75] {
                let p = wet(kind, &[(TONE, v)]);
                let y = Spectrum::of(&click(FS, &p, long_enough(&p), 1.0, 1.0), FS);
                let [at_tone, at_700] = [f64::from(tone_hz(kind, v)), 700.0].map(|hz| t60(&y.octave(hz), FS) / at_noon);
                let at = format!("{} at TONE {v}: {at_tone:.2} and {at_700:.2}", KIND_LABELS[kind]);
                // Under noon in the Spring the two octaves are nearly one.
                if kind != SPRING || v > 0.5 {
                    tone.see((at_tone - 0.53).abs(), &at);
                }
                middle.see(100.0 * (at_700 - 1.0).abs(), at);
            }
            for bass in [0.5, 0.0, 1.0] {
                let p = wet(kind, &[(BASS, bass)]);
                let asked = at_noon * KINDS[kind].bass * f64::from(bass_at(bass));
                let y = Spectrum::of(&click(FS, &p, 0.8 * asked.max(at_noon) + 0.3, 1.0, 1.0), FS);
                let off = 100.0 * (t60(&y.octave(63.0), FS) / asked - 1.0);
                let at = format!("{} at BASS {bass}: {off:+.1}", KIND_LABELS[kind]);
                if bass == 0.5 {
                    noon.see(off.abs(), at);
                    let share = t60(&y.octave(f64::from(tone_hz(kind, 0.5))), FS) / at_noon;
                    tone.see((share - 0.53).abs(), format!("{}: {share:.2}", KIND_LABELS[kind]));
                } else {
                    ends.see(off.abs(), at);
                }
            }
        }
        tone.under("the octave at TONE against 0.53 of TIME", 0.06);
        middle.under("percent that TONE moves the middle", 6.0);
        noon.under("percent off at 63 Hz, BASS at noon", 9.0);
        ends.under("percent off at 63 Hz, BASS at its ends", 22.0);
    }

    /// Law 5. The gains are worked out, never measured, and they hold.
    /// Red with the tail's power taken as 1 instead of worked out: 1.5 dB at noon.
    #[test]
    fn it_is_as_loud_whatever_is_turned() {
        let level = |kind: usize, set: &[(u32, f32)]| {
            let p = wet(kind, set);
            Spectrum::of(&click(FS, &p, long_enough(&p), 1.0, 1.0), FS).gain()
        };
        let noon: Vec<f64> = (0..7).map(|k| level(k, &[])).collect();
        let mean = noon.iter().sum::<f64>() / 7.0;
        let mut worst = Worst::new();
        for (v, k) in noon.iter().zip(KIND_LABELS) {
            let at = format!("{k}: {:+.2}", v - mean);
            println!("{at}");
            worst.see((v - mean).abs(), at);
        }
        worst.under("dB between a category and their mean at noon", 0.3);
        for (id, name, most) in [(TIME, "TIME", 0.9), (SIZE, "SIZE", 0.9), (BASS, "BASS", 0.9), (DISTANCE, "DISTANCE", 1.4), (TONE, "TONE", 2.0)] {
            let mut worst = Worst::new();
            // In Gated and Reverse BASS is a shelf, and there to be heard.
            for (kind, noon) in noon.iter().enumerate().filter(|(k, _)| id != BASS || *k <= SPRING) {
                for v in [0.0, 0.25, 0.75, 1.0] {
                    let off = level(kind, &[(id, v)]) - noon;
                    worst.see(off.abs(), format!("{} at {v}: {off:+.2}", KIND_LABELS[kind]));
                }
            }
            worst.under(&format!("dB that {name} moves the loudness"), most);
        }
    }

    /// The spread in dB of a tail's spectrum from `from` on for `len`
    /// seconds, its decay undone octave by octave and its tone taken out by
    /// third octaves; the mean of both ears and five octaves. Noise that dies
    /// away reads 5.6.
    fn colour(y: &Spectrum, from: f64, len: f64) -> f64 {
        let a = (from * y.rate) as usize;
        let b = (a + (len * y.rate) as usize).min(y.frames);
        let hop = (0.02 * y.rate) as usize;
        let mut sum = 0.0;
        for hz in [250.0, 500.0, 1_000.0, 2_000.0, 4_000.0] {
            let z = y.octave(hz).map(|x| {
                let fall: Vec<f64> = x[a..b].chunks_exact(hop).map(|c| db(c.iter().map(|v| v * v).sum())).collect();
                let slope = line(&fall).0 / hop as f64;
                let whole = |i: usize| (0.5 - 0.5 * (TAU * i as f64 / (b - a) as f64).cos()) * ten_to(-slope * i as f64 / 20.0);
                (0..b - a).map(|i| (1.0e3 * x[a + i] * whole(i)) as f32).collect()
            });
            let q = Spectrum::of(&z, y.rate);
            // One bin for every line the length can tell apart.
            let step = (q.re.len() as f64 / (b - a) as f64).round().max(1.0) as usize;
            let at: Vec<usize> = q.bins(hz / 1.33, hz * 1.33).step_by(step).collect();
            for ear in 0..2 {
                let e: Vec<f64> = at.iter().map(|i| q.ears(*i)[ear]).map(|(a, b)| a * a + b * b).collect();
                let mut upto = vec![0.0];
                e.iter().for_each(|v| upto.push(upto[upto.len() - 1] + v));
                let sixth = 2f64.powf(1.0 / 6.0);
                let dbs: Vec<f64> = (0..e.len())
                    .map(|i| {
                        let near = |hz: f64| at.partition_point(|j| (*j as f64) < hz);
                        let (lo, hi) = (near(at[i] as f64 / sixth), near(at[i] as f64 * sixth));
                        db((e[i] * (hi - lo) as f64 / (upto[hi] - upto[lo])).max(1.0e-9))
                    })
                    .collect();
                sum += spread(&dbs) / 10.0;
            }
        }
        sum
    }

    fn colour_of(kind: usize, time: f32) -> f64 {
        let p = wet(kind, &[(TIME, time)]);
        let t = f64::from(time_s(kind, time));
        let y = Spectrum::of(&click(FS, &p, 1.0 * t + 0.4, 1.0, 1.0), FS);
        if kind >= GATED {
            colour(&y, 0.02, t - 0.03)
        } else {
            colour(&y, (0.15 * t).min(0.1), (0.9 * t).clamp(0.3, 3.0))
        }
    }

    /// Law 6. Where a tail is even across the pitches it is nobody's ringing
    /// pipe: long lines, and every line fed alike.
    /// Red with the shorter lines this began with (29 to 73 ms in the Room), and
    /// with the two halves of the tank not joined.
    #[test]
    fn it_has_no_colour_of_its_own() {
        for (kind, time, most) in [
            (ROOM, 0.5, 6.6),
            (HALL, 0.5, 7.0),
            (DOME, 0.5, 8.4),
            (PLATE, 0.5, 7.3),
            (GATED, 0.5, 6.3),
            (REVERSE, 0.5, 6.4),
            (ROOM, 0.8, 7.6),
            (HALL, 0.75, 8.2),
            (PLATE, 0.75, 8.6),
            (ROOM, 1.0, 10.4),
        ] {
            let got = colour_of(kind, time);
            println!("{} at TIME {time}: {got:.2} dB, {most} allowed", KIND_LABELS[kind]);
            assert!(got <= most, "{} at TIME {time}: {got:.2} dB, over {most}", KIND_LABELS[kind]);
        }
    }

    /// How dense a tail is at `at` seconds: the share of samples further out
    /// than one deviation, 1 being noise. Over 20 ms, both ears.
    fn density(y: &Ears, at: f64) -> f64 {
        let half = (0.0125 * FS) as usize;
        let win: Vec<f64> = (0..=2 * half).map(|i| 0.5 - 0.5 * (PI * i as f64 / half as f64).cos()).collect();
        let whole: f64 = win.iter().sum();
        let mut sum = 0.0;
        for y in y {
            for ms in 0..20 {
                let from = ((at + 0.001 * (f64::from(ms) - 10.0)) * FS) as usize - half;
                let s = &y[from..from + win.len()];
                let mean = s.iter().zip(&win).map(|(v, w)| f64::from(*v).powi(2) * w).sum::<f64>() / whole;
                let out: f64 = s.iter().zip(&win).filter(|(v, _)| f64::from(**v).powi(2) > mean).map(|(_, w)| w).sum();
                sum += out / whole / 0.3173 / 40.0;
            }
        }
        sum
    }

    /// Law 7. Thick soon, and no beat in it.
    /// Red without the diffuser's third stage: Gated has a quarter of noise's
    /// density at 50 ms; and with 160 taps whatever TIME is: 0.65 in a Reverse
    /// of 2 s.
    #[test]
    fn it_is_thick_and_does_not_flutter() {
        let (mut early, mut late, mut beats) = (Worst::new(), Worst::new(), Worst::new());
        for kind in 0..7 {
            if kind == SPRING {
                continue;
            }
            let (mut at_50, mut at_200) = (0.0, 0.0);
            // The Dome's returns are single arrivals and mean to be, and the
            // first is due about now; what is thick is the tail they stand in.
            for size in [0.44, 0.48, 0.52, 0.56] {
                let y = click(FS, &wet(kind, &[(SIZE, size), (8, 0.0)]), 0.3, 1.0, 1.0);
                at_50 += density(&y, 0.05) / 4.0;
                at_200 += density(&y, 0.2) / 4.0;
            }
            if matches!(kind, ROOM | PLATE | GATED) {
                early.see(1.0 - at_50, format!("{}: {at_50:.2}", KIND_LABELS[kind]));
            }
            late.see(1.0 - at_200, format!("{}: {at_200:.2}", KIND_LABELS[kind]));
            if kind > PLATE {
                continue;
            }
            // The envelope in milliseconds, straightened: does it repeat?
            let p = wet(kind, &[]);
            let y = Spectrum::of(&click(FS, &p, 1.2 * f64::from(time_s(kind, 0.5)), 1.0, 1.0), FS).band(500.0, 6_000.0);
            let t = f64::from(time_s(kind, 0.5));
            let (a, b) = ((0.1 * FS) as usize, ((0.1 + (0.9 * t).min(3.0)) * FS) as usize);
            for y in &y {
                let e: Vec<f64> = y[a..b].chunks_exact(48).map(|c| (c.iter().map(|v| v * v).sum::<f64>() + 1.0e-40).ln()).collect();
                let (slope, middle) = line(&e);
                let n = e.len() as f64;
                let e: Vec<f64> = e.iter().enumerate().map(|(i, v)| v - middle - slope * (i as f64 - (n - 1.0) / 2.0)).collect();
                let whole: f64 = e.iter().map(|v| v * v).sum();
                for lag in 8..250.min(e.len() / 2) {
                    let c: f64 = e[lag..].iter().zip(&e).map(|(a, b)| a * b).sum();
                    beats.see(c / whole * n / (n - lag as f64), format!("{} after {lag} ms", KIND_LABELS[kind]));
                }
            }
        }
        early.under("short of noise's density at 50 ms", 0.10);
        late.under("short of noise's density at 200 ms", 0.12);
        // A gate and a swell are as thick when they last long.
        let mut long = Worst::new();
        for (kind, time) in [(GATED, 0.75), (GATED, 1.0), (REVERSE, 0.75), (REVERSE, 0.89), (REVERSE, 1.0)] {
            let t = f64::from(time_s(kind, time));
            let y = click(FS, &wet(kind, &[(TIME, time)]), t + 0.2, 1.0, 1.0);
            let mut at: Vec<f64> = (0..15).map(|i| density(&y, t * (0.25 + 0.65 * f64::from(i) / 14.0))).collect();
            at.sort_by(f64::total_cmp);
            long.see(1.0 - at[7], format!("{} of {t:.2} s: {:.2}", KIND_LABELS[kind], at[7]));
        }
        long.under("short of noise's density in a long one", 0.12);
        beats.under("the envelope's likeness to itself later on", 0.25);
    }

    /// The power of a click in 10 ms steps, over nine SIZEs round noon.
    fn nine(kind: usize, set: &[(u32, f32)], seconds: f64) -> Vec<f64> {
        let mut sum = vec![0.0; (100.0 * seconds) as usize];
        for i in 0..9 {
            let mut p = wet(kind, set);
            p.size += 0.02 * (i as f32 - 4.0);
            let e = steps(&click(FS, &p, seconds, 1.0, 1.0), 480);
            sum.iter_mut().zip(e).for_each(|(s, e)| *s += e);
        }
        sum
    }

    /// Law 8. The sheet dies away from the blow on, without a second swell
    /// where its lines come round.
    /// Red with the first cluster alone at the same power: 1.9 dB.
    #[test]
    fn the_plate_has_no_hole() {
        let e = nine(PLATE, &[], 0.25);
        let mut worst = Worst::new();
        (3..20).for_each(|i| worst.see(db(e[i] / e[i - 1]), format!("{} ms", 10 * i)));
        worst.under("dB a step rises over the one before it", 0.6);
    }

    /// The Dome comes round: at rest its first return stands over the tail about
    /// it, for that is what the category is for.
    /// Red with ECHO at rest where it was, 0.35: 1.7 dB.
    #[test]
    fn the_dome_comes_round() {
        let y = click(FS, &wet(DOME, &[]), 0.6, 1.0, 1.0);
        let round = dome_round_s(1.0);
        let near = |t: f64, half: f64| power(&span(&y, ((t - half) * FS) as usize, ((t + half) * FS) as usize)) / half;
        let back = (0..40).map(|i| near(round - 0.010 + 0.001_2 * f64::from(i), 0.005)).fold(0.0, f64::max);
        let over = db(back / (0.5 * (near(round - 0.055, 0.03) + near(round + 0.085, 0.03))));
        println!("the first return stands {over:.1} dB over the tail");
        assert!(over >= 4.0, "only {over:.1} dB");
    }

    /// The Spring's CHIRP goes one way: the more of it, the later the high notes
    /// of a trip are behind the low ones, to the end of the dial, and as much in
    /// a session at 44.1 kHz, whose coils run at another rate.
    /// Red with one pole pushed on past noon: 3 kHz come 2.1 ms behind at the end
    /// and 4.7 at noon; and red at 44.1 kHz, where noon was 8 ms and not 16 at 4 kHz.
    #[test]
    fn more_chirp_is_later_every_time() {
        const HZ: [f64; 4] = [2_700.0, 3_000.0, 3_400.0, 4_000.0];
        let behind = |rate: f64, chirp: f32| {
            // SIZE nearly full, so that one trip is alone.
            let y = click(rate, &wet(SPRING, &[(9, chirp), (SIZE, 0.9), (TONE, 1.0)]), 0.21, 1.0, 1.0);
            let both = y[0].iter().zip(&y[1]).map(|(a, b)| a + b).collect::<Vec<f32>>();
            let y = Spectrum::of(&[both, vec![0.0; y[0].len()]], rate);
            let at = |hz: f64| {
                let e = &y.band(hz / 1.06, hz * 1.06)[0][(0.06 * rate) as usize..(0.19 * rate) as usize];
                let (sum, when) = e.iter().enumerate().fold((0.0, 0.0), |(s, w), (i, v)| (s + v * v, w + i as f64 * v * v));
                1_000.0 * when / sum / rate
            };
            HZ.map(|hz| at(hz) - at(1_000.0))
        };
        let mut apart = Worst::new();
        let mut last = [f64::MIN; 4];
        for chirp in [0.0, 0.25, 0.5, 0.65, 0.85, 1.0] {
            let (a, b) = (behind(FS, chirp), behind(44_100.0, chirp));
            println!("CHIRP {chirp}: {a:.1?} ms behind 1 kHz, {b:.1?} at 44.1 kHz");
            for i in 0..4 {
                assert!(a[i] > last[i] + 0.4, "{} Hz comes no later at CHIRP {chirp}: {:.1} ms after {:.1}", HZ[i], a[i], last[i]);
                apart.see((a[i] - b[i]).abs(), format!("{} Hz at CHIRP {chirp}", HZ[i]));
            }
            last = a;
        }
        apart.under("ms a trip's high notes are elsewhere at 44.1 kHz", 2.0);
    }

    /// A sound in the middle has its spring in the middle: neither ear hears it
    /// first.
    /// Red with the left coil the shortest: 4 to 8 dB to the left for 3 ms.
    #[test]
    fn a_spring_speaks_from_the_middle() {
        let mut worst = Worst::new();
        for (size, chirp) in [(0.5, 0.5), (0.62, 0.85), (0.75, 0.25), (0.9, 0.65)] {
            let p = wet(SPRING, &[(SIZE, size), (9, chirp)]);
            let from = (0.85 * trip_s(size) * FS) as usize;
            let mut ears = [0.0f64; 2];
            for seed in 1..9 {
                let mut x = quiet(from + 4_800);
                let hit = pink(96, 7_919 * seed);
                x.iter_mut().for_each(|x| x[..96].copy_from_slice(&hit));
                let y = run(&mut unit(FS, &p), &x, 256);
                let e = steps(&[y[0][from..].to_vec(), y[1][from..].to_vec()], 48);
                let top = e.iter().fold(0.0, |m: f64, v| m.max(*v));
                let first = from + 48 * e.iter().position(|v| *v > 0.03 * top).expect("a spring");
                (0..2).for_each(|e| ears[e] += power(&[&y[e][first..first + 144]]));
            }
            worst.see(db(ears[0] / ears[1]).abs(), format!("SIZE {size}, CHIRP {chirp}"));
        }
        worst.under("dB one ear is ahead in a spring's first 3 ms", 1.0);
    }

    /// The Spring's three coils are three, and SIZE is their trip, however short
    /// and however plain.
    /// Red with the allpasses let be: with SIZE and CHIRP at 0 every coil takes
    /// 15 ms, and one coil flutters.
    #[test]
    fn a_short_spring_is_still_three() {
        for rate in [44_100.0, 48_000.0] {
            let fs = rate / coil_every(rate) as f64;
            for (size, chirp) in [(0.0, 0.0), (0.0, 0.1), (0.08, 0.0), (0.0, 0.5), (0.2, 0.0)] {
                let (s, g) = Plan::new(rate).make(&wet(SPRING, &[(SIZE, size), (9, chirp)]));
                let of = (f64::from(g.wire[0]), f64::from(g.wire[1]));
                for (n, m) in s.trip.iter().zip(TRIPS) {
                    let (got, want) = ((f64::from(*n) + wire_waits(of, 0.0, fs)) / fs, trip_s(size) * m);
                    assert!((got / want - 1.0).abs() < 0.02, "SIZE {size}, CHIRP {chirp}: {got:.4} s and not {want:.4}");
                }
            }
        }
    }

    /// Law 9. A gate is a list of places that ends, and so is a reverse: no
    /// threshold, and nothing after the end.
    /// Red with the tank left fed behind them: 36 dB under the top.
    #[test]
    fn a_gate_shuts_and_a_reverse_breaks() {
        for (kind, lean, under) in [(GATED, 1.7, 52.0), (REVERSE, 3.2, 43.0)] {
            let t = f64::from(time_s(kind, 0.5));
            let end = t + f64::from(edge_s(0.4));
            for shape in [0.1, 0.5, 0.9] {
                let e = nine(kind, &[(SHAPE, shape)], end + 0.4);
                let at = |x: f64| {
                    let i = (x * t * 100.0) as usize;
                    db(e[i - 1..=i + 1].iter().sum())
                };
                let (rise, asked) = (at(0.85) - at(0.25), 0.6 * f64::from(shape_db(kind, shape)));
                let top = e.iter().fold(0.0f64, |m, v| m.max(*v));
                let after = db(top / e[((end + 0.06) * 100.0) as usize]);
                println!("{} at SHAPE {shape}: {rise:+.1} dB where {asked:+.1} is asked, {after:.0} dB under its top", KIND_LABELS[kind]);
                assert!((rise - asked).abs() <= lean, "it leans {rise:+.1} dB and not {asked:+.1}");
                assert!(after >= under, "only {after:.1} dB under its top");
                assert_eq!(e[((end + 0.2) * 100.0) as usize + 1..].iter().sum::<f64>(), 0.0, "something is left");
            }
            // A hit 40 dB quieter is the same tail 40 dB quieter.
            let whole = |level: f32| steps(&click(FS, &wet(kind, &[]), end + 0.1, level, level), 2_400);
            let open = (end / 0.05) as usize;
            for (i, (a, b)) in whole(1.0).iter().zip(whole(0.01)).enumerate() {
                let off = db(b / a) + 40.0;
                assert!(off.abs() <= if i < open { 0.05 } else { 0.5 }, "{off:+.2} dB at {} ms", 50 * i);
            }
        }
    }

    /// Law 9. A swell has come when TIME says so, however soft its EDGE is: what
    /// rises stops rising there, and the edge only falls.
    /// Red with the lean carried on through the edge: the top of a Reverse of a
    /// quarter of a second is 390 ms late.
    #[test]
    fn a_swell_is_over_at_time() {
        let mut late = Worst::new();
        let ends = [(REVERSE, 0.5), (REVERSE, 0.27), (REVERSE, 0.0), (GATED, 0.5)];
        for ((kind, time), edge) in ends.into_iter().flat_map(|k| [0.4, 0.8, 0.9, 1.0].map(|e| (k, e))) {
            let set = [(TIME, time), (SHAPE, if kind == GATED { 1.0 } else { 0.5 }), (11, edge)];
            let (t, shut) = (f64::from(time_s(kind, time)), f64::from(edge_s(edge)));
            let e = nine(kind, &set, t + shut + 0.3);
            // 40 ms at a time: the taps are few enough to tell apart in ten.
            let sums: Vec<f64> = e.windows(4).map(|w| w.iter().sum()).collect();
            let top = (0..sums.len()).max_by(|a, b| sums[*a].total_cmp(&sums[*b])).expect("a top");
            let off = 10.0 * top as f64 + 20.0 - 1_000.0 * t;
            // The edge has taken 1.4 dB by its first quarter: up to there it is
            // a flat top, and which of its taps is the loudest is chance.
            late.see(off / (20.0 + 250.0 * shut), format!("{} of {t:.2} s, EDGE {shut:.2} s: {off:+.0} ms", KIND_LABELS[kind]));
            // What the picture says of the same.
            let p = wet(kind, &set);
            let v = picture(&p);
            let line = &v[4..4 + PICTURE_COLUMNS];
            let i = (0..PICTURE_COLUMNS).max_by(|a, b| line[*a].total_cmp(&line[*b])).expect("a top");
            let at = |i: usize| f64::from(v[0]) * ((i as f64 + 0.5) / PICTURE_COLUMNS as f64).powi(2);
            assert!(at(i.max(1) - 1) <= t, "the top is drawn at {:.2} s and TIME is {t:.2}", at(i));
        }
        late.under("of 20 ms and a quarter of EDGE: how long after TIME the top comes", 1.0);
    }

    /// Law 10. MOTION at 0 is a wall, and a little of it is not a wobble.
    /// Red with a depth of 0.05 ms left at 0: 0.1 cents.
    #[test]
    fn still_means_still() {
        for (motion, most) in [(0.0, 0.02), (0.25, 0.3), (0.5, 1.5)] {
            let mut worst = Worst::new();
            for kind in ROOM..=SPRING {
                let from = 1.6 * f64::from(time_s(kind, 0.5));
                // A thousand Hz: 48 frames a turn.
                let turn = |i: usize| (TAU * (i % 48) as f64 / 48.0).sin_cos();
                let x: Vec<f32> = (0..((from + 2.0) * FS) as usize).map(|i| 0.2 * turn(i).0 as f32).collect();
                let y = run(&mut unit(FS, &wet(kind, &[(MOVES, motion)])), &[x.clone(), x], 512);
                // Its phase over 40 ms, every 5 ms.
                let phase: Vec<(f64, f64)> = (0..390)
                    .map(|j| {
                        let a = (from * FS) as usize / 48 * 48 + 240 * j;
                        let mut z = (0.0, 0.0);
                        for (i, v) in y[0][a..a + 1_920].iter().enumerate() {
                            let (s, c) = turn(a + i);
                            let w = f64::from(*v) * (0.5 - 0.5 * (TAU * i as f64 / 1_920.0).cos());
                            z = (z.0 + w * c, z.1 - w * s);
                        }
                        z
                    })
                    .collect();
                let bent = phase.windows(2).map(|w| {
                    let ((a, b), (c, d)) = (w[0], w[1]);
                    let by = (d * a - c * b).atan2(c * a + d * b) / TAU / 0.005;
                    (1_200.0 * (1.0 + by / 1_000.0).log2()).powi(2)
                });
                worst.see((bent.sum::<f64>() / 389.0).sqrt(), KIND_LABELS[kind]);
            }
            worst.under(&format!("cents of wobble at MOTION {motion}"), most);
        }
    }

    fn same(a: &Ears, b: &Ears) -> bool {
        a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| a.to_bits() == b.to_bits())
    }

    /// Law 11. The host's buffer cannot be heard, at rest or while everything
    /// changes.
    /// Red with the count of chunks moved on once a call: dials are taken up
    /// elsewhere.
    #[test]
    fn every_buffer_gives_the_same_bits() {
        let x = [pink(24_576, 1), pink(24_576, 2)];
        let half = |x: &Ears, from: usize, to: usize| [x[0][from..to].to_vec(), x[1][from..to].to_vec()];
        for kind in 0..7 {
            let p = wet(kind, &[(MOVES, 0.4), (12, 0.3), (MIX, 0.4)]);
            let whole = |block: usize| run(&mut unit(FS, &p), &x, block);
            let want = whole(512);
            for block in [1, 17, 64, 441, 4_096] {
                assert!(same(&whole(block), &want), "{} in blocks of {block}", KIND_LABELS[kind]);
            }
            let turned = |block: usize| {
                let mut v = unit(FS, &p);
                let a = run(&mut v, &half(&x, 0, 8_192), block);
                v.set(&wet((kind + 1) % 7, &[(MOVES, 0.4), (SIZE, 0.7), (MIX, 0.8)]));
                let b = run(&mut v, &half(&x, 8_192, 24_576), block);
                [[&a[0][..], &b[0]].concat(), [&a[1][..], &b[1]].concat()]
            };
            let want = turned(512);
            for block in [1, 64, 256, 4_096] {
                assert!(same(&turned(block), &want), "{} changed, in blocks of {block}", KIND_LABELS[kind]);
            }
        }
    }

    /// Law 12. Nor can the session's rate. A click carries less at a higher
    /// one, so it is made as much louder.
    /// Red without the half-band filter on the way down.
    #[test]
    fn every_rate_sounds_the_same() {
        const HZ: [f64; 5] = [125.0, 500.0, 2_000.0, 4_000.0, 8_000.0];
        let (mut loud, mut long, mut coils, mut ends) = (Worst::new(), Worst::new(), Worst::new(), Worst::new());
        for kind in 0..7 {
            let p = wet(kind, &[]);
            // An edge of 18 ms is a handful of taps in any one octave, and how
            // they fall there is chance: its slope is the mean of eight SIZEs.
            let sizes: &[f32] = if kind >= GATED { &[0.42, 0.44, 0.46, 0.48, 0.5, 0.52, 0.54, 0.56] } else { &[0.5] };
            let heard = |rate: f64| {
                let mut sum = [(0.0, 0.0); 5];
                for size in sizes {
                    let y = Spectrum::of(&click(rate, &VerbParams { size: *size, ..p }, long_enough(&p), 1.0, 1.0), rate);
                    for (sum, hz) in sum.iter_mut().zip(HZ) {
                        let b = y.octave(hz);
                        sum.0 += t60(&b, rate) / sizes.len() as f64;
                        sum.1 += db(b.iter().flatten().map(|v| v * v).sum::<f64>() * rate / FS) / sizes.len() as f64;
                    }
                }
                sum
            };
            let want = heard(FS);
            for rate in [44_100.0, 88_200.0, 96_000.0, 192_000.0] {
                for (((t, level), (t0, level0)), hz) in heard(rate).into_iter().zip(want).zip(HZ) {
                    let off = 100.0 * (t / t0 - 1.0);
                    let at = format!("{} at {rate}, {hz} Hz: {off:+.1} %, {:+.2} dB", KIND_LABELS[kind], level - level0);
                    loud.see((level - level0).abs(), &at);
                    match kind {
                        SPRING => &mut coils,
                        GATED | REVERSE => &mut ends,
                        _ => &mut long,
                    }
                    .see(off.abs(), at);
                }
            }
        }
        loud.under("dB between the rates", 0.6);
        long.under("percent of the decay between the rates, tanks", 3.0);
        coils.under("percent of the decay between the rates, coils", 8.0);
        ends.under("percent of the decay between the rates, Gated and Reverse", 10.0);
    }

    /// The loudest 5 ms over 5 kHz from frame `at` on, against the 0.3 s
    /// before it, dB.
    fn tick(y: &Ears, at: usize) -> f64 {
        let mut loudest = 0.0f64;
        for y in y {
            let mut y: Vec<f64> = y[at - 4_800..].iter().map(|v| f64::from(*v)).collect();
            for q in [0.518, 0.707, 1.932] {
                let (s, c) = (TAU * 5_000.0 / FS).sin_cos();
                let (al, a0) = (s / (2.0 * q), 1.0 + s / (2.0 * q));
                let (b, a1, a2) = ((1.0 + c) / 2.0 / a0, -2.0 * c / a0, (1.0 - al) / a0);
                let mut z = (0.0, 0.0);
                for v in &mut y {
                    let o = b * *v + z.0;
                    z = (-2.0 * b * *v - a1 * o + z.1, b * *v - a2 * o);
                    *v = o;
                }
            }
            loudest = y[4_800..].chunks_exact(240).fold(loudest, |m, c| m.max(c.iter().map(|v| v * v).sum::<f64>() / 240.0));
        }
        let before = power(&span(y, at - 14_400, at)) / 28_800.0;
        db(loudest / before)
    }

    /// `x` through settings that change at frame `at`.
    fn turned(x: &[f32], at: usize, from: &VerbParams, to: &VerbParams) -> Ears {
        let mut v = unit(FS, from);
        let mut y = run(&mut v, &[x[..at].to_vec(), x[..at].to_vec()], 128);
        v.set(to);
        let z = run(&mut v, &[x[at..].to_vec(), x[at..].to_vec()], 128);
        y.iter_mut().zip(z).for_each(|(y, z)| y.extend(z));
        y
    }

    /// Law 13. No key and no dial ticks under a held chord, and under noise no
    /// key leaves a hole.
    /// Red with the lines moved without the fade (-25 dB), with the Plate's chirp
    /// let in while the old place still sounds (-60 dB), with the old place let
    /// go at once on the way into the Spring (a dip of 38 dB), and with DRIVE's
    /// gain slid to 0 instead of its share (-32 dB from 0.05 to 0).
    #[test]
    fn nothing_ticks_and_nothing_drops_out() {
        const AT: usize = 57_600;
        let chord: Vec<f32> = (0..AT + 16_800)
            .map(|i| {
                let t = i as f64 / FS;
                let g = (4.0 * t).min(1.0);
                let note = |hz: f64| (TAU * hz * t).sin();
                (0.1 * g * g * (3.0 - 2.0 * g) * (note(196.0) + 0.6 * note(246.9) + 0.5 * note(392.0))) as f32
            })
            .collect();
        let noise = pink(AT + 12_000, 9);
        let (mut keys, mut dials, mut deep, mut long) = (Worst::new(), Worst::new(), Worst::new(), Worst::new());
        for a in 0..7 {
            for b in (0..7).filter(|b| *b != a) {
                let at = format!("{} to {}", KIND_LABELS[a], KIND_LABELS[b]);
                keys.see(tick(&turned(&chord, AT, &wet(a, &[]), &wet(b, &[])), AT), &at);
                let e = steps(&turned(&noise, AT, &wet(a, &[]), &wet(b, &[])), 480);
                let now = AT / 480;
                let before = e[now - 40..now].iter().sum::<f64>() / 40.0;
                let under: Vec<f64> = e[now..].iter().map(|v| db(v / before)).collect();
                deep.see(-under.iter().fold(0.0f64, |m, v| m.min(*v)), &at);
                long.see(10.0 * under.iter().filter(|v| **v < -6.0).count() as f64, &at);
            }
            for id in 1..16 {
                // From the ends too: what a dial takes out of circuit at 0
                // goes out by its own way. But DRIVE full on makes a top of
                // its own, and is meant to.
                let full = if id == 12 { 0.5 } else { 1.0 };
                for (from, to) in [(0.15, 0.85), (0.0, 0.05), (0.05, 0.0), (0.0, full), (full, 0.0)] {
                    let y = turned(&chord, AT, &wet(a, &[(id, from)]), &wet(a, &[(id, to)]));
                    // LOW CUT at 800 Hz has taken the chord away: a dial that
                    // makes it louder is held to what it makes.
                    let level = |a: usize, b: usize| db(power(&span(&y, a, b)) / (b - a) as f64);
                    let up = level(y[0].len() - 4_800, y[0].len()) - level(AT - 14_400, AT);
                    let ends = from == 0.0 || to == 0.0;
                    let loud = tick(&y, AT) - if ends { up.max(0.0) } else { 0.0 };
                    dials.see(loud, format!("dial {id} from {from} to {to} in {}", KIND_LABELS[a]));
                }
            }
        }
        keys.under("dB over 5 kHz when a key is pressed", -64.0);
        dials.under("dB over 5 kHz when a dial is thrown", -60.0);
        deep.under("dB a change dips", 11.0);
        long.under("ms a change is under 6 dB", 40.0);
    }

    /// Law 13: a dial that lets go of something takes nothing else with it. A hit
    /// just after DRIVE is turned off has its whole reverb.
    /// Red with DRIVE's gain slid to 0: 15 dB under for 60 ms.
    #[test]
    fn drive_let_go_leaves_no_hole() {
        const AT: usize = 24_000;
        let x = pink(AT + 9_600, 5);
        let mut worst = Worst::new();
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            let [on, off] = [0.1, 0.0].map(|v| wet(kind, &[(TIME, 0.1), (12, v)]));
            let [got, want] = [turned(&x, AT, &on, &off), turned(&x, AT, &off, &off)].map(|y| steps(&y, 480));
            for (i, (a, b)) in got[AT / 480..].iter().zip(&want[AT / 480..]).enumerate() {
                worst.see(db(a / b).abs(), format!("{name}, {} ms after", 10 * i));
            }
        }
        worst.under("dB the reverb is off by after DRIVE goes to 0", 0.8);
    }

    /// Law 13: a hand on a dial does not turn the reverb down. Under noise the
    /// level stays while SIZE, PRE-DELAY or a gate's TIME moves for two seconds,
    /// and a tail that is ringing is as loud afterwards as if nobody had.
    /// Red with every fade in a straight line: 1.2 dB under while they move, and
    /// 5.3 dB off a ringing tail.
    #[test]
    fn a_moving_dial_does_not_turn_it_down() {
        let n = (5.0 * FS) as usize;
        let x = [pink(n, 3), pink(n, 4)];
        let swept = |x: &Ears, at: &dyn Fn(f64) -> VerbParams| {
            let mut v = unit(FS, &at(0.0));
            let mut y = x.clone();
            let [l, r] = &mut y;
            for (i, (l, r)) in l.chunks_mut(128).zip(r.chunks_mut(128)).enumerate() {
                v.set(&at(i as f64 * 128.0 / FS));
                v.process(l, r);
            }
            y
        };
        let level = |y: &Ears, from: f64, to: f64| power(&span(y, (from * FS) as usize, (to * FS) as usize));
        let mut held = Worst::new();
        let moves = [ROOM, HALL, DOME, PLATE, SPRING].map(|k| (SIZE, k)).into_iter();
        let moves = moves.chain([ROOM, HALL, PLATE, GATED].map(|k| (3, k))).chain([GATED, REVERSE].map(|k| (TIME, k)));
        for (id, kind) in moves {
            let at = |v: f32| wet(kind, &[(id, v)]);
            let y = swept(&x, &|s| at(0.4 + 0.2 * ((s - 2.5) / 2.0).clamp(0.0, 1.0) as f32));
            let still = [0.4, 0.5, 0.6].map(|v| level(&run(&mut unit(FS, &at(v)), &x, 128), 2.7, 4.5));
            let off = db(level(&y, 2.7, 4.5) / (still.iter().sum::<f64>() / 3.0));
            held.see(off.abs(), format!("dial {id} in {}: {off:+.2}", KIND_LABELS[kind]));
        }
        held.under("dB the level is off while a dial moves", 0.6);
        // Half a second of noise, and SIZE turned in what rings after it.
        let hit = [&x[0], &x[1]].map(|x| x.iter().take(24_000).copied().chain(std::iter::repeat(0.0)).take(120_000).collect::<Vec<f32>>());
        let mut rings = Worst::new();
        for (kind, time) in [(HALL, 0.75), (PLATE, 0.75), (DOME, 0.85), (ROOM, 0.8), (SPRING, 0.75)] {
            let tail = |to: f32| {
                let y = swept(&hit, &|s| wet(kind, &[(TIME, time), (SIZE, 0.5 + to * ((s - 0.7) / 1.5).clamp(0.0, 1.0) as f32)]));
                level(&y, 2.2, 2.5)
            };
            for to in [0.1, 0.3] {
                let off = db(tail(to) / tail(0.0));
                rings.see(off.abs(), format!("{} to {to}: {off:+.2}", KIND_LABELS[kind]));
            }
        }
        rings.under("dB a ringing tail is off after SIZE has moved", 2.0);
    }

    /// Law 13: a sheet let go is no slide whistle. The Plate's CHIRP dropped at
    /// once bends a held note by what cannot be told from the note.
    /// Red with its corners slid at the pace of every other dial: -22 dB.
    #[test]
    fn a_chirp_let_go_does_not_zip() {
        const AT: usize = 57_600;
        let x: Vec<f32> = (0..AT + 36_000)
            .map(|i| {
                let t = i as f64 / FS;
                let g = (4.0 * t).min(1.0);
                (0.14 * g * g * (3.0 - 2.0 * g) * ((TAU * 98.0 * t).sin() + (TAU * 196.0 * t).sin())) as f32
            })
            .collect();
        let mut worst = Worst::new();
        for (from, to) in [(0.5, 0.0), (1.0, 0.0), (0.85, 0.5), (0.0, 1.0)] {
            let y = turned(&x, AT, &wet(PLATE, &[(9, from)]), &wet(PLATE, &[(9, to)]));
            let before = power(&span(&y, AT - 14_400, AT)) / 28_800.0;
            // From before the change on, so that the band does not hear a start.
            let from_here = [0, 1].map(|e| y[e][AT - 9_600..].to_vec());
            let up = Spectrum::of(&from_here, FS).band(280.0, 4_000.0);
            let loudest = up.iter().flat_map(|y| y[9_600..y.len() - 4_800].chunks_exact(240)).map(|c| c.iter().map(|v| v * v).sum::<f64>() / 240.0);
            worst.see(db(loudest.fold(0.0, f64::max) / before), format!("CHIRP {from} to {to}"));
        }
        worst.under("dB over 280 Hz from two notes under 200 when CHIRP is thrown", -40.0);
    }

    /// Law 13, the other way: nothing bursts either. A dial thrown from one end
    /// to the other, or a key, is never louder than the louder of the two
    /// settings is by itself, in its peaks and in its level.
    /// Red with the loudness gain behind the tank instead of ahead of it (3 dB
    /// when TIME is pulled down), and with one window for a line that drifts by
    /// more than its nodes in a chunk (peaks 2.9 times as high).
    #[test]
    fn nothing_bursts() {
        const AT: usize = 28_800;
        const LONG: usize = 9_600;
        let x = [pink(AT + LONG, 21), pink(AT + LONG, 22)];
        let part = |a: usize, b: usize| [x[0][a..b].to_vec(), x[1][a..b].to_vec()];
        let (first, then) = (part(0, AT), part(AT, AT + LONG));
        // The peak after the change, and the level in steps of 50 ms, over
        // 30 Hz: LOW CUT let go catches some of what lies under that.
        let cut = butter((PI * 30.0 / FS).tan(), true);
        let heard = |from: &VerbParams, to: &VerbParams| {
            let mut v = unit(FS, from);
            run(&mut v, &first, 256);
            v.set(to);
            let mut y = run(&mut v, &then, 256);
            for y in &mut y {
                let (mut a, mut b) = (0.0, 0.0);
                for v in y {
                    let x = f64::from(*v);
                    let o = cut[0] * x + a;
                    (a, b) = (cut[1] * x + cut[3] * o + b, cut[2] * x + cut[4] * o);
                    *v = o as f32;
                }
            }
            (y.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs())), steps(&y, 2_400))
        };
        let (mut peaks, mut level, mut pulled) = (Worst::new(), Worst::new(), Worst::new());
        type Heard = (f32, Vec<f64>);
        let mut see = |turned: &Heard, [a, b]: [&Heard; 2], at: String| {
            for ((t, a), b) in turned.1.iter().zip(&a.1).zip(&b.1) {
                // TIME pulled down: what is left of a long tail is no louder.
                let which = if at.starts_with("dial 1 down") { &mut pulled } else { &mut level };
                which.see(db(t / a.max(*b)), &at);
            }
            peaks.see(f64::from(turned.0 / a.0.max(b.0)), at);
        };
        for kind in 0..7 {
            for id in 1..15 {
                // Bright, so that what goes wrong between two samples shows.
                let [a, b] = [0.0, 1.0].map(|v| wet(kind, &[(TONE, 1.0), (id, v)]));
                let rest = [&heard(&a, &a), &heard(&b, &b)];
                see(&heard(&a, &b), rest, format!("dial {id} up in {}", KIND_LABELS[kind]));
                see(&heard(&b, &a), rest, format!("dial {id} down in {}", KIND_LABELS[kind]));
            }
        }
        let noon: Vec<VerbParams> = (0..7).map(|k| wet(k, &[])).collect();
        let rest: Vec<Heard> = noon.iter().map(|p| heard(p, p)).collect();
        for (a, b) in (0..49).map(|i| (i / 7, i % 7)).filter(|(a, b)| a != b) {
            see(&heard(&noon[a], &noon[b]), [&rest[a], &rest[b]], format!("{} to {}", KIND_LABELS[a], KIND_LABELS[b]));
        }
        pulled.under("dB over the louder of the two when TIME is pulled down", 1.0);
        level.under("dB over the louder setting's own level", 3.5);
        peaks.under("times the louder setting's own peak", 1.45);
    }

    /// A dial turned while it sounds lands where it would have stood from the
    /// start: whatever has to follow the dial does.
    /// Red with TIME left out of what moves the places: the Room is 13 dB off.
    #[test]
    fn a_dial_turned_lands_where_it_would_have_opened() {
        for kind in 0..7 {
            for (id, name) in [(TIME, "TIME"), (SIZE, "SIZE"), (TONE, "TONE"), (8, "ECHO"), (9, "CHIRP"), (SHAPE, "SHAPE"), (3, "PRE-DELAY")] {
                let to = wet(kind, &[(id, 0.8)]);
                let mut v = unit(FS, &wet(kind, &[(id, 0.3)]));
                // A sample just over the floor now and then keeps it awake.
                let mut hum = quiet(24_000);
                hum.iter_mut().for_each(|x| x.iter_mut().step_by(1_024).for_each(|v| *v = 2.0e-6));
                run(&mut v, &hum, 256);
                v.set(&to);
                run(&mut v, &hum, 256);
                assert!(!v.asleep);
                // The fresh one is as many frames into its chunk.
                let mut x = quiet(24_000);
                (x[0][0], x[1][0]) = (1.0, 0.5);
                let (y, want) = (run(&mut v, &x, 256), run(&mut unit(FS, &to), &x, 256));
                let off: f64 = y.iter().flatten().zip(want.iter().flatten()).map(|(a, b)| f64::from(a - b).powi(2)).sum();
                let off = db(off / power(&span(&want, 0, 24_000)));
                assert!(off < -70.0, "{name} in {}: {off:.0} dB off", KIND_LABELS[kind]);
            }
        }
    }

    /// Law 14. MIX pulled down after a word lets its tail ring out, and up to
    /// noon the dry is the dry.
    /// Red with the wet share on the way out.
    #[test]
    fn mix_cannot_cut_a_tail() {
        let x = [pink(24_000, 1), pink(24_000, 2)];
        for kind in 0..7 {
            let after = |mix: f32| {
                let mut v = unit(FS, &wet(kind, &[(MIX, 0.5)]));
                run(&mut v, &x, 128);
                v.set(&wet(kind, &[(MIX, mix)]));
                run(&mut v, &quiet(48_000), 128)
            };
            let (kept, pulled) = (after(0.5), after(0.0));
            for at in [0.1, 0.4, 0.8] {
                let i = (at * FS) as usize;
                let (a, b) = (power(&span(&kept, i, i + 4_800)), power(&span(&pulled, i, i + 4_800)));
                if a > 0.0 && at < f64::from(time_s(kind, 0.5)) {
                    let off = db(b / a);
                    assert!(off.abs() <= 0.05, "{} {at} s later: {off:+.2} dB", KIND_LABELS[kind]);
                }
            }
            assert!(same(&run(&mut unit(FS, &wet(kind, &[(MIX, 0.0)])), &x, 128), &x), "{} is no wire", KIND_LABELS[kind]);
            // What is over the dry in the first chunk is nothing: it is late.
            let y = run(&mut unit(FS, &wet(kind, &[(MIX, 0.5)])), &x, 128);
            assert!(y.iter().zip(&x).all(|(y, x)| y[..C] == x[..C]), "the dry is touched");
        }
    }

    /// Law 15. A tail ends, the unit rests, and what wakes it is heard as by a
    /// fresh one.
    /// Red with the end judged on what comes out instead of on the lines, and with
    /// no wait for what is under way.
    #[test]
    fn it_rests_and_it_wakes() {
        let x = [pink(24_000, 1), pink(24_000, 2)];
        let mut late = quiet(24_000);
        (late[0][7], late[1][7]) = (0.5, 0.5);
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            let t = f64::from(time_s(kind, 0.5));
            let mut v = unit(FS, &wet(kind, &[]));
            run(&mut v, &x, 128);
            let y = run(&mut v, &quiet(((2.2 * t + 0.6) * FS) as usize), 512);
            let last = y.iter().filter_map(|y| y.iter().rposition(|v| *v != 0.0)).max().expect("a tail") as f64 / FS;
            println!("{name}: the last sound {last:.2} s after");
            assert!(last <= 2.2 * t + 0.5, "{name}: {last:.2} s");
            assert!(last >= if kind >= GATED { t } else { 1.5 * t }, "{name} is cut off after {last:.2} s");
            assert!(v.asleep, "{name} does not rest");
            assert!(same(&run(&mut v, &late, 128), &run(&mut unit(FS, &wet(kind, &[])), &late, 128)), "{name} wakes otherwise");
        }
    }

    /// Law 15. What is on its way is heard, whatever is turned meanwhile: a unit
    /// that may rest leaves out nothing that one kept awake has.
    /// Red with the wait worked out once, when the sound stops, from the places
    /// as they were: a Reverse turned from 0.29 s to 1.5 is cut off at -20 dB.
    #[test]
    fn it_never_rests_on_a_tail_that_is_still_coming() {
        let mut lost = Worst::new();
        let hit: Ears = [3, 8].map(|seed| pink(960, seed).iter().map(|v| 4.0 * v).chain(std::iter::repeat(0.0)).take((3.2 * FS) as usize).collect());
        let mut see = |from: VerbParams, to: VerbParams, when: f64, at: String| {
            let heard = |awake: bool| {
                let mut v = unit(FS, &from);
                let mut y = hit.clone();
                let [l, r] = &mut y;
                let (turn, mut was) = ((when * FS) as usize / 128, false);
                for (i, (l, r)) in l.chunks_mut(128).zip(r.chunks_mut(128)).enumerate() {
                    if i == turn {
                        was = v.asleep;
                        v.set(&to);
                    }
                    if awake {
                        v.engine.still = 0;
                    }
                    v.process(l, r);
                }
                (y, was, v.asleep)
            };
            let ((a, was, rests), (b, ..)) = (heard(false), heard(true));
            // One that was over before the turn has nothing coming.
            if !was {
                let apart: Ears = [0, 1].map(|e| a[e].iter().zip(&b[e]).map(|(a, b)| a - b).collect());
                lost.see(db(steps(&apart, 480).into_iter().fold(0.0, f64::max) / 960.0), &at);
            }
            assert!(rests, "{at}: it never rests");
        };
        see(wet(REVERSE, &[(TIME, 0.3)]), wet(REVERSE, &[(TIME, 0.9)]), 0.1, "a Reverse made longer".into());
        see(wet(REVERSE, &[]), wet(REVERSE, &[(3, 1.0)]), 0.1, "a Reverse put off".into());
        see(wet(GATED, &[(TIME, 0.2)]), wet(GATED, &[(TIME, 1.0)]), 0.1, "a gate made longer".into());
        see(wet(GATED, &[(TIME, 1.0)]), wet(REVERSE, &[(TIME, 1.0)]), 0.3, "a gated hit and then REVERSE".into());
        let mut r = Rng(4_711);
        for i in 0..40 {
            let kind = GATED + i % 2;
            let [a, b, c, d, e, f] = [0; 6].map(|_| r.unit() as f32);
            let when = 0.03 + 0.3 * r.unit();
            let (from, to) = (wet(kind, &[(TIME, a), (3, c), (11, e)]), wet(kind, &[(TIME, b), (3, d), (11, f)]));
            see(from, to, when, format!("{}: TIME {a:.2} to {b:.2}, PRE-DELAY {c:.2} to {d:.2} after {when:.2} s", KIND_LABELS[kind]));
        }
        lost.under("dBFS, the loudest a rest has cut off", -80.0);
    }

    /// Law 15. It says how long it can be heard, and that is what it is: a
    /// desk that has stopped may stop running it then.
    /// Red with the bottom, which outlasts TIME, left out: a Dome at BASS 1 is
    /// still at -65 dBFS.
    #[test]
    fn it_says_how_long_it_rings() {
        let mut left = Worst::new();
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            for (time, size, bass, pre) in [(0.3, 0.5, 0.5, 0.0), (0.4, 1.0, 1.0, 1.0), (0.1, 1.0, 0.0, 0.5), (0.5, 0.2, 0.7, 0.2)] {
                let p = wet(kind, &[(TIME, time), (SIZE, size), (BASS, bass), (3, pre), (DISTANCE, 1.0)]);
                let mut v = unit(FS, &p);
                let says = f64::from(v.rings_s());
                run(&mut v, &[3, 8].map(|seed| pink(24_000, seed)), 128);
                run(&mut v, &quiet((says * FS) as usize), 512);
                let y = run(&mut v, &quiet(9_600), 512);
                left.see(db(power(&span(&y, 0, 9_600)) / 19_200.0), format!("{name} at TIME {time}, SIZE {size}, BASS {bass}, {says:.1} s"));
            }
        }
        left.under("dBFS, what is left when it says it is over", -80.0);
    }

    /// Law 15. It rests in every category, wherever the dials stand, and what
    /// has been left behind for another category is switched off.
    /// Red with the Plate's allpasses run at CHIRP 0 (a pole on the unit circle:
    /// the last bits go round for ever), and with the glides left where 1e-5 of
    /// them was still to go (the Dome's tank is on for good).
    #[test]
    fn nothing_goes_round_for_nothing() {
        let x = [pink(48_000, 1), pink(48_000, 2)];
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            for (id, v) in [(9, 0.0), (9, 1.0), (12, 1.0), (MOVES, 1.0), (DISTANCE, 1.0), (8, 1.0)] {
                let mut v0 = unit(FS, &wet(kind, &[(TIME, 0.1), (id, v)]));
                run(&mut v0, &x, 512);
                run(&mut v0, &quiet(4 * 48_000), 512);
                assert!(v0.asleep, "{name} with dial {id} at {v} does not rest");
            }
        }
        // Loud, so that rounding has something to leave behind.
        let mut v = unit(FS, &wet(PLATE, &[(TIME, 0.1), (9, 0.0), (TONE, 1.0)]));
        run(&mut v, &[3, 4].map(|seed| pink(10 * 48_000, seed).iter().map(|v| 60.0 * v).collect()), 512);
        run(&mut v, &quiet(4 * 48_000), 512);
        assert!(v.asleep, "the Plate at CHIRP 0 goes on and on");
        for (from, to) in (0..49).map(|i| (i / 7, i % 7)).filter(|(a, b)| a != b) {
            // DISTANCE at its end: the furthest a glide has to come down.
            let mut v = unit(FS, &wet(from, &[(DISTANCE, 1.0)]));
            run(&mut v, &x, 512);
            v.set(&wet(to, &[(DISTANCE, 1.0)]));
            run(&mut v, &x, 512);
            let (a, b) = (&KIND_LABELS[from], &KIND_LABELS[to]);
            assert_eq!(v.engine.tank.on, to <= PLATE, "{a} to {b}: the tank");
            assert_eq!(v.engine.coils.on, to == SPRING, "{a} to {b}: the coils");
        }
    }

    /// Law 15. Asleep it costs nothing to turn: no plan is made until something
    /// is heard, and then it sounds like a fresh one. What goes by under the
    /// floor, or where MIX lets nothing in, wakes nobody; and MIX turned up
    /// under a sound that goes by does it smoothly.
    /// Red with the plan made at every point of a curve, with hiss at -130 dB
    /// taken for a sound, and with MIX landing at once.
    #[test]
    fn asleep_it_is_left_alone() {
        const AT: usize = 24_000;
        let mut late = quiet(24_000);
        (late[0][7], late[1][7]) = (0.5, 0.5);
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            let mut v = unit(FS, &wet(kind, &[]));
            v.clear();
            let stood = v.engine.want;
            let curve = |i: u8| wet(kind, &[(TIME, 0.01 * f32::from(i)), (SIZE, 0.3)]);
            for i in 0..100 {
                v.set(&curve(i));
                if i % 2 == 0 {
                    v.land();
                }
                run(&mut v, &quiet(128), 128);
            }
            assert!(v.asleep && v.engine.want == stood, "{name} was worked out for nobody");
            // The fresh one is as many frames into its chunk.
            let mut fresh = unit(FS, &curve(99));
            run(&mut fresh, &quiet(12_800), 128);
            assert!(same(&run(&mut v, &late, 128), &run(&mut fresh, &late, 128)), "{name} wakes elsewhere");

            let hiss: Ears = [5, 6].map(|s| pink(9_600, s).iter().map(|v| 3.0e-6 * v).collect());
            let mut v = unit(FS, &wet(kind, &[(MIX, 0.25)]));
            run(&mut v, &hiss, 128);
            assert!(v.asleep, "{name} is up for hiss at -130 dB");
            let x = [pink(9_600, 5), pink(9_600, 6)];
            let mut v = unit(FS, &wet(kind, &[(MIX, 0.0)]));
            assert!(same(&run(&mut v, &x, 128), &x) && v.asleep, "{name} is up at MIX 0");
        }
        // Three notes go by, and MIX comes up under them.
        let chord: Vec<f32> = (0..AT + 9_600)
            .map(|i| {
                let t = i as f64 / FS;
                let g = (4.0 * t).min(1.0);
                (0.1 * g * g * (3.0 - 2.0 * g) * ((TAU * 196.0 * t).sin() + 0.6 * (TAU * 246.9 * t).sin())) as f32
            })
            .collect();
        let y = turned(&chord, AT, &wet(ROOM, &[(MIX, 0.0)]), &wet(ROOM, &[(MIX, 1.0)]));
        let loud = tick(&y, AT);
        assert!(loud < -64.0, "MIX comes up with a tick of {loud:.0} dB");
    }

    /// Law 16. 280 corners one after another, and then what is no number.
    /// Red without the guard on the way in.
    #[test]
    fn nothing_breaks_it() {
        let x = [pink(12_000, 1), pink(12_000, 2)].map(|x| x.iter().map(|v| 2.0 * v).collect::<Vec<f32>>());
        let peak = |y: &Ears| y.iter().flatten().fold(0.0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { f32::INFINITY });
        let mut r = Rng(4_242);
        let mut v = Verb::new(FS as f32);
        let mut worst = Worst::new();
        let mut p = wet(REVERSE, &[]);
        for i in 0..280 {
            for id in 1..15 {
                *p.dial_mut(id).unwrap() = (r.next() >> 63) as f32;
            }
            p.kind = (i % 7) as f32 / 6.0;
            v.set(&p);
            worst.see(f64::from(peak(&run(&mut v, &x, 128)) / peak(&x)), format!("{p:?}"));
        }
        worst.under("times the input's peak", 3.0);
        for kind in 0..7 {
            let mut v = unit(FS, &wet(kind, &[(12, 0.5)]));
            let mut bad = x.clone();
            for (i, wrong) in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e30, -1.0e30].into_iter().enumerate() {
                (bad[0][1_000 + 700 * i], bad[1][1_300 + 700 * i]) = (wrong, wrong);
            }
            // MIX is at its end, so the dry is multiplied by nothing; what is
            // no number still is none there, and that is the host's to stop.
            let y = run(&mut v, &bad, 128);
            assert!(y.iter().all(|y| y[4_200..].iter().all(|v| v.is_finite())), "{} goes on", KIND_LABELS[kind]);
            let y = run(&mut v, &quiet((8.0 * FS) as usize), 512);
            assert!(peak(&y) < 4.0 && y.iter().all(|y| y[y.len() - 4_800..].iter().all(|v| v.abs() < 1.0e-3)), "{}", KIND_LABELS[kind]);
        }
    }

    /// Law 17. The two ears differ and still fold into one.
    /// Red with lines 4 to 7 turned over in neither ear: a likeness of 0.8.
    #[test]
    fn it_folds_and_it_is_stereo() {
        let (mut fold, mut side, mut coil) = (Worst::new(), Worst::new(), Worst::new());
        for kind in 0..7 {
            let p = wet(kind, &[]);
            let y = Spectrum::of(&click(FS, &p, long_enough(&p), 1.0, 1.0), FS);
            for i in 0..20 {
                let hz = 100.0 * 2f64.powf(f64::from(i) / 3.0);
                let [l, r, both] = y.power(hz / 1.1225, hz * 1.1225, false);
                fold.see(-db((l + r + 2.0 * both) / (2.0 * (l + r))), format!("{} at {hz:.0} Hz", KIND_LABELS[kind]));
            }
            let y = Spectrum::of(&click(FS, &p, long_enough(&p), 1.0, 0.0), FS);
            let [l, r, both] = y.power(80.0, 10_000.0, true);
            let (off, like) = (db(r / l), both / (l * r).sqrt());
            let at = format!("{}: {off:+.1} dB, likeness {like:.2}", KIND_LABELS[kind]);
            println!("{at}");
            if kind == SPRING { &mut coil } else { &mut side }.see((off.abs() / 4.0).max(like / 0.6), at);
        }
        fold.under("dB a third octave loses in mono", 5.0);
        side.under("a sound on the left: of 4 dB and a likeness of 0.6", 1.0);
        coil.under("the same in the Spring: of 6 dB and 0.95", 1.55);
        let x = pink(24_000, 5);
        let mut one = x.clone();
        unit(FS, &VerbParams::default()).process_mono(&mut one);
        let y = run(&mut unit(FS, &VerbParams::default()), &[x.clone(), x], 256);
        assert!(one.iter().zip(y[0].iter().zip(&y[1])).all(|(m, (l, r))| *m == 0.5 * (l + r)));
    }

    /// Law 19. The glass draws what is heard.
    /// Red with PRE-DELAY left out; with the Dome's back drawn 60 dB down at 1.05
    /// of TIME by itself; and with a short Reverse drawn rising again after it
    /// broke.
    #[test]
    fn the_picture_is_the_sound() {
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            for (time, pre, near) in [(0.5, 0.2, 0.4), (0.3, 0.6, 1.0), (0.8, 0.0, 0.0)] {
                let set = [(TIME, time), (3, pre), (DISTANCE, near), (SHAPE, 0.9), (11, 0.5)];
                let p = VerbParams { mix: 0.25, ..wet(kind, &set) };
                let v = picture(&p);
                assert_eq!((v.len() - 4) % 3, 0);
                let span = f64::from(v[0]);
                let at = |i: usize| span * ((i as f64 + 0.5) / PICTURE_COLUMNS as f64).powi(2);
                let line = &v[4..4 + PICTURE_COLUMNS];
                let start = f64::from(predelay_s(pre));
                let end = start + f64::from(time_s(kind, time));
                let first = (0..PICTURE_COLUMNS).find(|i| at(*i) >= start).expect("a start");
                let last = (0..PICTURE_COLUMNS).find(|i| at(*i) >= end).expect("it is on the glass");
                assert!(line[..first].iter().all(|v| *v == -60.0), "{name} sounds before PRE-DELAY");
                let there = if kind >= GATED {
                    // The corner: up to there it follows SHAPE, then it shuts.
                    let i = (first..PICTURE_COLUMNS - 1).max_by(|a, b| line[*a].total_cmp(&line[*b])).expect("a top");
                    i + 1
                } else {
                    let top = f64::from(v[1]) - 4.0 + if kind == DOME { db(1.0 + ten_to(-1.0 + f64::from(near))) } else { 0.0 };
                    (first..PICTURE_COLUMNS).find(|i| f64::from(line[*i]) <= top - 60.0).expect("it falls")
                };
                assert!(there.abs_diff(last) <= 1, "{name} ends in column {there}, not {last}");
                let (dry, wet) = mix_gains(0.25);
                assert!((v[1] - 20.0 * wet.log10()).abs() + (v[2] - 20.0 * dry.log10()).abs() < 1.0e-3);
                // Every stroke is on the glass's own clock.
                assert!(v[4 + 3 * PICTURE_COLUMNS..].chunks(3).all(|s| s[0] >= start as f32 - 1.0e-6 && s[2] >= start as f32 - 1.0e-6));
            }
        }
    }

    /// Law 19, its other two lines: the top and the bottom of the tail fall on
    /// the glass as they do in the ear.
    /// Red with the top drawn as TIME over one and TONE's square, whatever the
    /// line: the Spring at rest is drawn half as long as it is heard.
    #[test]
    fn the_top_and_the_bottom_are_drawn_as_they_fall() {
        let mut high = Worst::new();
        let mut low = Worst::new();
        let more = [
            // The spring of a small amplifier, one in a big tin, the stairs,
            // the long hall, the deep dome.
            (SPRING, [0.48, 0.50, 0.50, 0.50, 0.50]),
            (SPRING, [0.18, 0.08, 0.30, 0.50, 0.35]),
            (SPRING, [0.68, 0.75, 0.35, 0.50, 0.25]),
            (SPRING, [0.75, 0.90, 0.60, 0.50, 0.65]),
            (HALL, [0.82, 0.80, 0.12, 0.60, 0.50]),
            (DOME, [0.60, 0.45, 0.20, 0.50, 0.50]),
        ];
        let plain = (ROOM..GATED).flat_map(|k| [0.25, 0.5, 0.8].map(|tone| (k, [0.5, 0.5, tone, 0.5, 0.5])));
        let bass = (ROOM..GATED).flat_map(|k| [0.2, 0.8].map(|bass| (k, [0.5, 0.5, 0.5, bass, 0.5])));
        for (kind, [time, size, tone, bass, chirp]) in plain.chain(bass).chain(more) {
            let p = wet(kind, &[(TIME, time), (SIZE, size), (TONE, tone), (BASS, bass), (9, chirp)]);
            let y = Spectrum::of(&click(FS, &p, 1.3 * long_enough(&p) + 0.5, 1.0, 1.0), FS);
            let v = picture(&p);
            let at = |i: usize| f64::from(v[0]) * ((i as f64 + 0.5) / PICTURE_COLUMNS as f64).powi(2);
            for (row, hz, worst) in [(1, 4_000.0, &mut high), (2, 125.0, &mut low)] {
                let line = &v[4 + row * PICTURE_COLUMNS..][..PICTURE_COLUMNS];
                let first = (0..PICTURE_COLUMNS).find(|i| line[*i] != -60.0).expect("it is drawn");
                let falls = |down: f64| {
                    let to = f64::from(line[first]) - down;
                    let i = (first..PICTURE_COLUMNS).find(|i| f64::from(line[*i]) <= to).expect("it falls");
                    let (a, b) = (f64::from(line[i - 1]), f64::from(line[i]));
                    at(i - 1) + (at(i) - at(i - 1)) * (a - to) / (a - b)
                };
                let (drawn, heard) = (2.0 * (falls(35.0) - falls(5.0)), t60(&y.octave(hz), FS));
                let said = format!("{}, TIME {time} SIZE {size} TONE {tone} BASS {bass} CHIRP {chirp}: {hz} Hz last {heard:.2} s, drawn {drawn:.2}", KIND_LABELS[kind]);
                println!("{said}");
                worst.see((heard / drawn).log2().abs(), said);
            }
        }
        high.under("octaves the top is drawn off", 0.35);
        low.under("octaves the bottom is drawn off", 0.35);
    }

    // ── the tables, the memory and the cost ──

    /// Every wait of every category at noon, 48 kHz. A generator, a power or a
    /// seed that changes moves them, and every tail with them.
    /// Red with one seed moved by 1.
    #[test]
    fn the_tables_are_pinned() {
        let plan = Plan::new(FS);
        let sum = |p: &Places| {
            let mut h = 0xCBF2_9CE4_8422_2325u64;
            let mut take = |v: u32| h = (h ^ u64::from(v)).wrapping_mul(0x100_0000_01B3);
            p.at[..p.fours].iter().flatten().for_each(|v| take(*v));
            p.ch[..p.fours].iter().for_each(|v| take(u32::from(*v)));
            p.side[..p.fours].iter().flatten().for_each(|v| take(u32::from(*v)));
            // Gains and pickups to a thousandth: their last bits are the
            // platform's.
            p.gain[..p.fours].iter().flatten().chain(&p.part).for_each(|v| take((v * 1.0e3).round() as i32 as u32));
            p.diff.iter().flatten().chain(&p.line).chain(&p.hear).chain(&p.trip).for_each(|v| take(*v));
            h
        };
        let got: Vec<([u32; LINES], u64)> = (0..7).map(|k| plan.make(&wet(k, &[])).0).map(|p| (p.line, sum(&p))).collect();
        // The lines in full, and everything else in one sum.
        const WANT: [([u32; LINES], u64); 7] = [
            ([2580, 3802, 4559, 5372, 3239, 3409, 3630, 5209, 2290, 4067, 2699, 3060, 4396, 2853, 2444, 4823], 0xF9FB_612D_A1E4_2C6B),
            ([6829, 8619, 5510, 7755, 4851, 8059, 4563, 5721, 6471, 7127, 6049, 4426, 5123, 9665, 9020, 4204], 0xD4F9_3580_1DB9_02DA),
            ([4558, 4935, 5233, 5765, 6719, 7181, 7716, 8648, 5678, 6002, 6583, 7395, 8013, 9274, 9700, 11238], 0x9140_47F7_31DD_D6CD),
            ([4414, 6506, 4175, 5393, 8795, 7786, 5655, 4947, 7281, 3615, 4826, 3996, 8396, 6035, 3510, 6922], 0x13F3_2520_F454_23C2),
            ([2000; LINES], 0x778A_AB85_8410_F413),
            ([2000; LINES], 0xF7ED_0C1A_3B0B_352E),
            ([2000; LINES], 0xAE7B_31D0_4E24_FE4B),
        ];
        for ((got, want), name) in got.iter().zip(&WANT).zip(KIND_LABELS) {
            assert_eq!(got.0, want.0, "{name}'s lines");
            assert_eq!(got.1, want.1, "{name}: 0x{:016X}", got.1);
        }
    }

    /// `docs/design/verb.md`: 2,200,000 bytes an instance at any rate, and all
    /// of it made in `new`.
    /// Red with a quarter of a second more in the ring.
    #[test]
    fn the_verb_holds_two_megabytes() {
        for rate in [44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0] {
            let held = Verb::new(rate).bytes();
            println!("{rate} Hz: {held} bytes");
            assert!((1_500_000..=2_200_000).contains(&held), "{held} bytes at {rate}");
        }
    }

    /// What `docs/design/verb.md` says it may cost, in instructions retired a
    /// stereo frame. It reads the whole process's count, so nothing else may
    /// run in it:
    ///
    /// ```text
    /// cargo test --release -p tangent --bin tangent -- the_verb_keeps_its_budget --ignored --nocapture --test-threads=1
    /// ```
    ///
    /// Red with what the tank is fed drawn through the matrix instead of
    /// sliding on the channels: 1,752 with every dial of the Plate moving.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "counts the process's instructions: run it alone, in release"]
    fn the_verb_keeps_its_budget() {
        unsafe extern "C" {
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
        }
        /// Instructions this process has retired: the fourth layout's word 31.
        fn retired() -> f64 {
            let mut b = [0u64; 64];
            // SAFETY: flavor 4 writes 37 words.
            let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 4, b.as_mut_ptr()) };
            assert_eq!(ok, 0);
            b[31] as f64
        }
        const BUDGET: [f64; 7] = [520.0, 520.0, 540.0, 620.0, 920.0, 540.0, 520.0];
        let x = [pink(24_000, 3), pink(24_000, 4)];
        // Instructions a frame of each block, with the unit's dials turned
        // before every one of them if `turn` says how.
        let spend = |v: &mut Verb, x: &Ears, block: usize, turn: &dyn Fn(usize) -> Option<VerbParams>| -> Vec<f64> {
            let mut io = [vec![0.0f32; block], vec![0.0f32; block]];
            (0..x[0].len() / block)
                .map(|b| {
                    let at = b * block..(b + 1) * block;
                    io[0].copy_from_slice(&x[0][at.clone()]);
                    io[1].copy_from_slice(&x[1][at]);
                    let p = turn(b);
                    let a = retired();
                    if let Some(p) = &p {
                        v.set(p);
                    }
                    let [l, r] = &mut io;
                    v.process(l, r);
                    (retired() - a) / block as f64
                })
                .collect()
        };
        let still = |_: usize| None;
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        // What asking costs, taken off everything after.
        let asking = (0..2_000).map(|_| -retired() + retired()).fold(f64::MAX, f64::min);
        let (mut kinds, mut rest, mut moves, mut sleeps, mut even) = (Worst::new(), Worst::new(), Worst::new(), Worst::new(), Worst::new());
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            let start = VerbParams { kind: kind as f32 / 6.0, ..Default::default() };
            let mut v = unit(FS, &start);
            spend(&mut v, &x, 128, &still);
            let sound = mean(&spend(&mut v, &x, 128, &still)) - asking / 128.0;
            let small = spend(&mut v, &x, 32, &still);
            let tail = mean(&spend(&mut v, &quiet(4_800), 128, &still)) - asking / 128.0;
            v.clear();
            let asleep = mean(&spend(&mut v, &quiet(24_000), 128, &still)) - asking / 128.0;
            let mut sorted: Vec<f64> = small.iter().map(|v| v - asking / 32.0).collect();
            sorted.sort_by(f64::total_cmp);
            let ninth = sorted[sorted.len() * 9 / 10] / sorted[sorted.len() / 2];
            // The dearest of the corners, and then every dial on the move.
            let mut r = Rng(77 + kind as u64);
            let mut dearest = (0.0, start);
            for _ in 0..16 {
                let mut p = VerbParams { mix: 0.5, ..start };
                (1..12).for_each(|id| *p.dial_mut(id).unwrap() = (r.next() >> 63) as f32);
                (p.chirp, p.drive, p.motion) = (1.0, 1.0, 1.0);
                let mut v = unit(FS, &p);
                spend(&mut v, &[x[0][..9_600].to_vec(), x[1][..9_600].to_vec()], 128, &still);
                let cost = mean(&spend(&mut v, &[x[0][..9_600].to_vec(), x[1][..9_600].to_vec()], 128, &still));
                if cost > dearest.0 {
                    dearest = (cost, p);
                }
            }
            let moving = |b: usize| {
                let mut p = dearest.1;
                for id in 1..16 {
                    let v = p.dial_mut(id).unwrap();
                    *v = 0.8 * *v + 0.1 + 0.001 * (b % 100) as f32;
                }
                Some(p)
            };
            let moved = mean(&spend(&mut unit(FS, &dearest.1), &x, 128, &moving));
            // A key pressed: the old place rings out beside the new one.
            let mut keyed = 0.0f64;
            for to in (0..7).filter(|to| *to != kind) {
                let mut v = unit(FS, &start);
                let short = [x[0][..9_600].to_vec(), x[1][..9_600].to_vec()];
                spend(&mut v, &short, 128, &still);
                v.set(&VerbParams { kind: to as f32 / 6.0, ..start });
                keyed = keyed.max(mean(&spend(&mut v, &short, 128, &still)[..37]));
            }
            println!(
                "{name:<8} sound {sound:.0}, tail {tail:.0} of {}; dearest at rest {:.0}; every dial moving {moved:.0}; 100 ms after a key {keyed:.0}; asleep {asleep:.1}; 90th block of 32 {ninth:.3}",
                BUDGET[kind], dearest.0
            );
            kinds.see(sound.max(tail) / BUDGET[kind], name);
            rest.see(dearest.0, name);
            moves.see(moved.max(keyed), name);
            sleeps.see(asleep, name);
            even.see(ninth, name);
        }
        kinds.under("of the category's budget", 1.0);
        rest.under("standing still, anything", 950.0);
        moves.under("every dial moving, or a key pressed", 1_600.0);
        sleeps.under("asleep", 25.0);
        even.under("the 90th block of 32 against the middle one", 1.1);
    }
}
