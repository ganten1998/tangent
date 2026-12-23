//! **Tangent Phaser**: the recorder band's phaser as a unit of its own, with
//! its own dials and a second sweep for the right side.
//!
//! # What is shared
//!
//! The effect is `effects::Phaser`. The wave of its sweep, the corner the wave
//! lands on, the coefficient of a stage and the chain with its feedback into
//! the second stage are functions beside it in `effects.rs` that the two call,
//! and nothing of them is written a second time here.
//!
//! # What is not
//!
//! The band works a tangent, a cosine and a power out for every sample,
//! because it is one phaser across one bus. This is a unit people put on many
//! tracks, so it works them out every [`CHUNK`] frames and draws a straight
//! line between. The sweep takes at least an eighth of a second and a chunk is
//! a third of a millisecond: `it_is_the_bands_own_phaser` holds the two
//! together. The band goes on as it was, to the bit.
//!
//! Three things the band has no need of are here. **Every dial glides**, the
//! number of stages with them, because a pedal's knobs are turned under a held
//! chord. **It stays as loud as what went in**: half dry and half moved takes
//! up to three decibels off a guitar and feedback puts them back and more, so
//! [`level`] gives back what the settings take. And **it sleeps** when nothing
//! goes in and nothing is left.
//!
//! Buffer size changes nothing, to the bit: the chunks are counted by the unit
//! and not by the call.

use crate::effects::{
    phaser_chain, phaser_coefficient, phaser_corner_hz, phaser_wave, Stages, PHASER_FEEDBACK_TOP, PHASER_RATE_HZ,
};
use crate::units::valve::mla32;

/// Frames between two workings-out of the sweep, and the length of the line
/// drawn between them.
const CHUNK: usize = 16;

/// How long each of a dial's two smoothers takes, in seconds, in the order of
/// [`Phaser`]'s `at`. Two in a row, so that a dial neither starts nor arrives
/// with a corner. Five milliseconds is all but there in 25. DEPTH and STEREO
/// take three times that: they carry the notches with them, and notches
/// thrown across the band are a chirp of their own.
const GLIDE_S: [f32; GLIDES] = [0.015, 0.005, 0.015, 0.005, 0.005, 0.005, 0.005, 0.005];

/// A dial this near its place is at it.
const THERE: f32 = 1.0e-6;

/// Under this in every part of it there is nothing left to hear: 140 dB down.
const REST: f32 = 1.0e-7;

/// The two sides of a stereo pair, which is all this runs.
pub const PHASER_CHANNELS: usize = 2;

// ── the parameters ──────────────────────────────────────────────────────────

/// Every dial, 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaserParams {
    /// How fast it sweeps, over `effects::PHASER_RATE_HZ`.
    pub rate: f32,
    /// How far up the sweep goes: the band's Range.
    pub depth: f32,
    /// How much of the last stage comes back to the second.
    pub feedback: f32,
    /// Four steps, [`Stages::ALL`]. Each pair of stages is one notch.
    pub stages: f32,
    /// How far behind the left side the right one sweeps: 0 together, 1 half
    /// a turn, so that one is at the top when the other is at the bottom.
    pub stereo: f32,
    /// How much of the pedal is heard. The top is equal parts dry and moved,
    /// which is as deep as a notch goes. It stops there, because more of the
    /// moved sound would fill the notches in again.
    pub mix: f32,
}

/// A slow sweep of two notches with a little feedback, both sides together.
impl Default for PhaserParams {
    fn default() -> Self {
        Self { rate: 0.34, depth: 0.45, feedback: 0.30, stages: 1.0 / 3.0, stereo: 0.0, mix: 1.0 }
    }
}

/// The stages dial's position.
pub fn stages_at(v: f32) -> Stages {
    let last = Stages::ALL.len() - 1;
    Stages::ALL[((v.clamp(0.0, 1.0) * last as f32).round() as usize).min(last)]
}

/// The speed of the sweep in hertz: the band's own scale.
pub fn rate_hz(v: f32) -> f32 {
    PHASER_RATE_HZ.0 * (PHASER_RATE_HZ.1 / PHASER_RATE_HZ.0).powf(v)
}

/// The top of the sweep in hertz, which is what the depth dial says.
pub fn top_hz(depth: f32) -> f32 {
    phaser_corner_hz(depth, 1.0)
}

/// How much of the last stage comes back at the top of the feedback dial, at
/// 2, 4, 6 and 8 stages: the band's, and less of it with two.
///
/// Two stages have a loop round one of them, and one has no peak for a loop to
/// ring at: what it adds is all at the bottom of the spectrum. At the band's
/// figure a real guitar played low came out seven decibels louder against its
/// dry sound than strummed open strings did, and no blend holds both.
pub const LOOP: [f32; TAPS] = [0.60, PHASER_FEEDBACK_TOP, PHASER_FEEDBACK_TOP, PHASER_FEEDBACK_TOP];

// ── how loud it is ──────────────────────────────────────────────────────────

/// **How loud the moved sound is over a whole sweep, and how much of it is
/// still the dry one**: `(along, own)` for a guitar whose power is one, at 2,
/// 4, 6 and 8 stages, with the depth dial and the feedback dial each at 0, at
/// the middle and at 1.
///
/// Averages over five spectra, weighted the way an ear weights loudness: a
/// plain electric guitar straight in on a verse and on open strings, a real
/// one played low, one after a drive and one after an amp. `along` is what the
/// dry sound and the moved one have in common, `own` the moved one's power.
const LOUD: [[[(f32, f32); 3]; 3]; TAPS] = [
    [
        [(-0.07, 1.00), (-0.11, 0.84), (-0.14, 0.75)],
        [(-0.03, 1.00), (-0.04, 1.20), (-0.11, 1.76)],
        [(0.15, 1.00), (0.17, 1.39), (0.17, 2.47)],
    ],
    [
        [(-0.10, 1.00), (-0.07, 1.09), (-0.03, 2.21)],
        [(-0.12, 1.00), (-0.16, 1.12), (-0.23, 1.99)],
        [(-0.01, 1.00), (-0.04, 1.25), (-0.19, 2.34)],
    ],
    [
        [(-0.06, 1.00), (-0.06, 1.21), (-0.06, 2.92)],
        [(-0.11, 1.00), (-0.13, 1.12), (-0.15, 2.29)],
        [(-0.06, 1.00), (-0.10, 1.13), (-0.19, 2.00)],
    ],
    [
        [(-0.01, 1.00), (0.01, 1.26), (0.02, 3.09)],
        [(-0.09, 1.00), (-0.09, 1.12), (-0.10, 2.42)],
        [(-0.07, 1.00), (-0.10, 1.11), (-0.16, 2.14)],
    ],
];

/// What dry and moved are multiplied by, so that the loudness does not follow
/// the dials: the pedal's own blend, brought back to the power of the dry
/// sound alone. A guitar decides the figures in [`LOUD`], so another sound is
/// held less closely, and a single low note, which no phaser cuts, comes out a
/// little louder than it went in.
fn level(depth: f32, feedback: f32, mix: f32, taps: &[f32; TAPS]) -> (f32, f32) {
    // The parabola through three known places, at 0, at `mid` and at 1.
    let through = |x: f32, mid: f32| {
        let (a, b) = (x - mid, x - 1.0);
        [a * b / mid, x * b / (mid * (mid - 1.0)), x * a / (1.0 - mid)]
    };
    // What a loop adds to the power of a noise, which is how `own` grows.
    let adds = |feedback: f32| {
        let g = feedback * PHASER_FEEDBACK_TOP;
        g * g / (1.0 - g * g)
    };
    let by_depth = through(depth, 0.5);
    let by_loop = through(feedback, 0.5);
    let by_adds = through(adds(feedback) / adds(1.0), adds(0.5) / adds(1.0));
    let (mut along, mut own) = (0.0, 0.0);
    for (tap, table) in taps.iter().zip(&LOUD) {
        for (d, row) in by_depth.iter().zip(table) {
            for (k, (a, o)) in row.iter().enumerate() {
                along += tap * d * by_loop[k] * a;
                own += tap * d * by_adds[k] * o;
            }
        }
    }
    let wet = 0.5 * mix;
    let dry = 1.0 - wet;
    let power = dry * dry + 2.0 * dry * wet * along + wet * wet * own;
    let up = 1.0 / power.sqrt();
    (dry * up, wet * up)
}

// ── the unit ────────────────────────────────────────────────────────────────

/// The dials that glide, in the order they stand in [`Phaser`]'s `at`: depth,
/// feedback, stereo and mix, then how much of the sound is taken after the
/// second, fourth, sixth and eighth stage. A change of stages is a crossfade
/// between those four, and their sum is always one.
const GLIDES: usize = MIX + 1 + TAPS;
const MIX: usize = 3;
const TAPS: usize = Stages::ALL.len();

/// Both sides at once: the two do the same work, and side by side they are one
/// piece of it to the machine.
#[derive(Clone, Copy, PartialEq, Default)]
struct Sides([f32; PHASER_CHANNELS]);

impl Sides {
    #[inline(always)]
    fn of(f: impl Fn(usize) -> f32) -> Self {
        Self(std::array::from_fn(f))
    }

    /// `self` times `k` and `more` to it.
    #[inline(always)]
    fn times(self, k: Self, more: Self) -> Self {
        Self::of(|ch| mla32(self.0[ch], k.0[ch], more.0[ch]))
    }

    #[inline(always)]
    fn by(self, k: f32) -> Self {
        Self::of(|ch| self.0[ch] * k)
    }

    fn all(self, f: impl Fn(f32) -> bool) -> bool {
        self.0.into_iter().all(f)
    }
}

impl std::ops::Add for Sides {
    type Output = Self;
    #[inline(always)]
    fn add(self, more: Self) -> Self {
        Self::of(|ch| self.0[ch] + more.0[ch])
    }
}

/// One stage of both sides, holding what `effects::AllPass` holds.
#[derive(Clone, Copy, Default)]
struct Pair {
    x1: Sides,
    y1: Sides,
}

impl Pair {
    /// The sum `AllPass::process` makes, added up the other way round.
    ///
    /// A stage waits for the one before it and the loop waits for the last, so
    /// a chain is as slow as what stands between a stage's input and its
    /// output. Everything the stage remembers is put together first, which
    /// leaves one fused step in the way instead of three.
    #[inline(always)]
    fn pass(&mut self, x: Sides, a: Sides) -> Sides {
        let held = Sides::of(|ch| mla32(-a.0[ch], self.y1.0[ch], self.x1.0[ch]));
        let y = x.times(a, held);
        *self = Pair { x1: x, y1: y };
        y
    }
}

/// Everything the inner loop reads, and what each of them moves in a frame.
#[derive(Clone, Copy)]
struct Line {
    a: [Sides; Stages::MAX],
    back: f32,
    dry: f32,
    wet: f32,
    taps: [f32; TAPS],
}

impl Line {
    const ZERO: Line = Line { a: [Sides([0.0; PHASER_CHANNELS]); Stages::MAX], back: 0.0, dry: 0.0, wet: 0.0, taps: [0.0; TAPS] };

    /// The step a frame that takes `self` to `to` in one chunk.
    fn toward(&self, to: &Line) -> Line {
        let each = |now: f32, to: f32| (to - now) * (1.0 / CHUNK as f32);
        Line {
            a: std::array::from_fn(|i| Sides::of(|ch| each(self.a[i].0[ch], to.a[i].0[ch]))),
            back: each(self.back, to.back),
            dry: each(self.dry, to.dry),
            wet: each(self.wet, to.wet),
            taps: std::array::from_fn(|k| each(self.taps[k], to.taps[k])),
        }
    }

    /// One frame on, for the first `N` stages.
    #[inline(always)]
    fn step<const N: usize>(&mut self, by: &Line) {
        for (a, d) in self.a[..N].iter_mut().zip(&by.a[..N]) {
            *a = *a + *d;
        }
        self.back += by.back;
        self.dry += by.dry;
        self.wet += by.wet;
    }
}

/// What the unit is doing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Nothing goes in and nothing is left. Its dials land where they are put,
    /// and it wakes on the first frame that is not silence.
    Asleep,
    /// The mix is at nothing: a wire, and empty.
    Wire,
    Running,
}

pub struct Phaser {
    sample_rate: f32,
    /// The stages, and what the last of them said: the loop.
    line: [Pair; Stages::MAX],
    last: Sides,
    /// Where the sweep is, in turns.
    phase: f64,
    /// The dials as they were last handed over.
    asked: PhaserParams,
    /// Turns of the sweep in a chunk.
    turn: f64,
    /// Where the sweep stood when this chunk began.
    from: f64,
    /// The gliding dials: where each is, the smoother between, and where it is
    /// going.
    at: [f32; GLIDES],
    mid: [f32; GLIDES],
    to: [f32; GLIDES],
    gliding: bool,
    /// The share of its way each smoother goes in a chunk.
    glide: [f32; GLIDES],
    /// What dry and moved are multiplied by with the dials where they are.
    blend: (f32, f32),
    now: Line,
    by: Line,
    goal: Line,
    /// Whether the stages dial is on its way in this chunk.
    crossing: bool,
    state: State,
    /// Frames of this chunk still to come.
    left: usize,
    /// Whether what was left in it when the last chunk ended was too little to
    /// hear, and whether anything has gone in since.
    faint: bool,
    heard: bool,
}

impl Phaser {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = sample_rate.max(8_000.0);
        let glide = GLIDE_S.map(|s| 1.0 - (-(CHUNK as f32) / (s * sample_rate)).exp());
        let asked = PhaserParams::default();
        let mut unit = Self {
            sample_rate,
            line: Default::default(),
            last: Sides::default(),
            phase: 0.0,
            asked,
            turn: 0.0,
            from: 0.0,
            at: [0.0; GLIDES],
            mid: [0.0; GLIDES],
            to: [0.0; GLIDES],
            gliding: false,
            glide,
            blend: (1.0, 0.0),
            now: Line::ZERO,
            by: Line::ZERO,
            goal: Line::ZERO,
            crossing: false,
            state: State::Asleep,
            left: 0,
            faint: true,
            heard: false,
        };
        unit.ask(&asked);
        unit
    }

    /// The dials as numbers, wherever they came from: clamped, and one that is
    /// not a number is at rest.
    fn ask(&mut self, p: &PhaserParams) {
        self.asked = *p;
        let rest = PhaserParams::default();
        let dial = |v: f32, rest: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { rest };
        let hz = rate_hz(dial(p.rate, rest.rate));
        self.turn = f64::from(hz / self.sample_rate) * CHUNK as f64;
        let stages = stages_at(dial(p.stages, rest.stages));
        let tap = |s: Stages| f32::from(u8::from(s == stages));
        self.to = [
            dial(p.depth, rest.depth),
            dial(p.feedback, rest.feedback),
            dial(p.stereo, rest.stereo),
            dial(p.mix, rest.mix),
            tap(Stages::Two),
            tap(Stages::Four),
            tap(Stages::Six),
            tap(Stages::Eight),
        ];
        self.gliding = self.at != self.to || self.mid != self.to;
    }

    /// Every dial where it was put.
    fn land(&mut self) {
        self.at = self.to;
        self.mid = self.to;
        self.gliding = false;
        self.weigh();
    }

    fn weigh(&mut self) {
        let [depth, feedback, _, mix, taps @ ..] = self.at;
        self.blend = level(depth, feedback, mix, &taps);
    }

    /// Work the unit in place on one channel or two, `frames` of each. Any
    /// past the second is left as it is.
    pub fn process_planar(&mut self, chans: &mut [Vec<f32>], frames: usize, params: &PhaserParams) {
        if *params != self.asked {
            self.ask(params);
        }
        let n = chans.iter().take(PHASER_CHANNELS).fold(frames, |n, c| n.min(c.len()));
        match chans {
            [] => {}
            [only] => self.work([&mut only[..n]]),
            [left, right, ..] => self.work([&mut left[..n], &mut right[..n]]),
        }
    }

    fn work<const CH: usize>(&mut self, mut chans: [&mut [f32]; CH]) {
        let frames = chans.first().map_or(0, |c| c.len());
        let mut at = 0;
        while at < frames {
            if self.left == 0 {
                self.begin();
            }
            let n = self.left.min(frames - at);
            let mut part = chans.each_mut().map(|c| &mut c[at..at + n]);
            // Looked at only when what is left is too little to hear, so a
            // unit with a signal in it never pays for the question.
            if !self.heard && self.state != State::Wire {
                self.heard = part.iter().any(|c| c.iter().fold(0, |any, x| any | (x.to_bits() << 1)) != 0);
                if self.heard && self.state == State::Asleep {
                    self.wake();
                }
            }
            if self.state == State::Running {
                self.run(&mut part);
            }
            self.left -= n;
            at += n;
            if self.left == 0 && self.state == State::Running {
                self.end();
            }
        }
    }

    /// A chunk begins: the sweep and the dials go on, and the lines to where
    /// they will be at its end are drawn.
    fn begin(&mut self) {
        self.left = CHUNK;
        self.heard = !self.faint;
        self.from = self.phase;
        self.phase += self.turn;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
        }
        if self.state == State::Wire && self.to[MIX] > 0.0 {
            // Back in circuit: the all-passes are empty, every other dial is
            // where it was put, and the mix sets out from its end.
            let mix = std::mem::replace(&mut self.to[MIX], 0.0);
            self.land();
            self.to[MIX] = mix;
            self.gliding = true;
            self.goal = self.aim(self.from);
            self.state = State::Running;
        }
        if self.state != State::Running {
            return;
        }
        if self.gliding {
            for (i, c) in self.glide.into_iter().enumerate() {
                self.mid[i] += (self.to[i] - self.mid[i]) * c;
                self.at[i] += (self.mid[i] - self.at[i]) * c;
            }
            let near = |v: &[f32; GLIDES]| v.iter().zip(self.to).all(|(v, to)| (v - to).abs() < THERE);
            if near(&self.at) && near(&self.mid) {
                self.land();
            } else {
                self.weigh();
            }
        }
        self.now = self.goal;
        self.draw();
    }

    /// Something has gone in, `CHUNK - left` frames into a chunk: the lines as
    /// they would have been there.
    fn wake(&mut self) {
        self.land();
        self.now = self.aim(self.from);
        self.draw();
        for _ in self.left..CHUNK {
            self.now.step::<{ Stages::MAX }>(&self.by);
        }
        self.state = State::Running;
    }

    /// The lines of this chunk, from where they are to where it ends.
    fn draw(&mut self) {
        self.goal = self.aim(self.phase);
        self.by = self.now.toward(&self.goal);
        let crossing = self.now.taps != self.goal.taps || !self.goal.taps.contains(&1.0);
        if self.crossing && !crossing {
            // A shorter chain leaves its last stages as they were, and a longer
            // one begun later would open with them.
            let n = self.stages();
            self.line[n..].fill(Pair::default());
        }
        self.crossing = crossing;
    }

    /// How many stages it runs when the dial is at rest.
    fn stages(&self) -> usize {
        2 + 2 * self.goal.taps.iter().rposition(|t| *t > 0.0).unwrap_or(0)
    }

    /// Where the lines should be with the sweep at `turn` and the dials as
    /// they stand.
    fn aim(&self, turn: f64) -> Line {
        let [depth, feedback, stereo, _, taps @ ..] = self.at;
        let side = |turn: f64| -> [f32; Stages::MAX] {
            let hz = phaser_corner_hz(depth, phaser_wave(turn as f32));
            let d = (std::f32::consts::PI * hz / self.sample_rate).tan();
            std::array::from_fn(|i| phaser_coefficient(d, i))
        };
        let left = side(turn);
        let right = if stereo > 0.0 {
            let behind = turn - 0.5 * f64::from(stereo);
            side(behind - behind.floor())
        } else {
            left
        };
        let (dry, wet) = self.blend;
        let a = std::array::from_fn(|i| Sides([left[i], right[i]]));
        let top: f32 = taps.iter().zip(LOOP).map(|(tap, top)| tap * top).sum();
        Line { a, back: feedback * top, dry, wet, taps }
    }

    /// The part along the lines, by the cheapest road that is right for it.
    fn run<const CH: usize>(&mut self, part: &mut [&mut [f32]; CH]) {
        match (self.crossing, self.stages()) {
            (true, _) => self.cross(part),
            (_, 2) => self.steady::<CH, 2>(part),
            (_, 4) => self.steady::<CH, 4>(part),
            (_, 6) => self.steady::<CH, 6>(part),
            _ => self.steady::<CH, 8>(part),
        }
    }

    /// `N` stages, and the stages dial at rest.
    fn steady<const CH: usize, const N: usize>(&mut self, part: &mut [&mut [f32]; CH]) {
        let (mut now, by) = (self.now, self.by);
        let mut line: [Pair; N] = std::array::from_fn(|i| self.line[i]);
        for f in 0..part[0].len() {
            now.step::<N>(&by);
            let x = heard(part, f);
            // What the last stage said is what it still holds.
            let back = line[N - 1].y1.by(now.back);
            let v = phaser_chain(&mut line, x, back, |stage, i, v| stage.pass(v, now.a[i]));
            say(part, f, x.by(now.dry) + v.by(now.wet));
        }
        self.line[..N].copy_from_slice(&line);
        self.last = line[N - 1].y1;
        self.now = now;
    }

    /// All eight stages, heard at more than one place: the stages dial on its
    /// way from one number to another.
    fn cross<const CH: usize>(&mut self, part: &mut [&mut [f32]; CH]) {
        for f in 0..part[0].len() {
            self.now.step::<{ Stages::MAX }>(&self.by);
            let x = heard(part, f);
            let mut back = self.last.by(self.now.back);
            let (mut v, mut out) = (x, Sides::default());
            for (k, two) in self.line.chunks_exact_mut(2).enumerate() {
                self.now.taps[k] += self.by.taps[k];
                v = phaser_chain(two, v, back, |stage, i, v| stage.pass(v, self.now.a[2 * k + i]));
                out = out + v.by(self.now.taps[k]);
                back = Sides::default();
            }
            self.last = out;
            say(part, f, x.by(self.now.dry) + out.by(self.now.wet));
        }
    }

    /// A chunk ends: whether the unit is still in circuit, and whether there
    /// is anything left in it.
    fn end(&mut self) {
        let small = |v: f32| v.abs() < REST;
        let faint = self.last.all(small) && self.line.iter().all(|s| s.x1.all(small) && s.y1.all(small));
        if !self.gliding && self.at[MIX] <= 0.0 {
            self.empty();
            self.state = State::Wire;
        } else if self.faint && faint && !self.heard {
            self.empty();
            self.state = State::Asleep;
        } else if !self.last.all(f32::is_finite) {
            // Nothing that is not a number is let live in the loop.
            self.empty();
        } else {
            self.faint = faint;
        }
    }

    fn empty(&mut self) {
        self.line = Default::default();
        self.last = Sides::default();
        self.faint = true;
    }

    /// Where the left side's sweep stands, in turns, or nothing while the unit
    /// is not sweeping: what the picture on its face follows.
    pub fn sweep(&self) -> Option<f32> {
        (self.state == State::Running).then_some(self.phase as f32)
    }

    /// Drop everything it remembers of the sound, and begin the sweep again.
    /// Called when the unit leaves the circuit.
    pub fn clear(&mut self) {
        self.empty();
        self.phase = 0.0;
        self.left = 0;
        self.crossing = false;
        self.state = State::Asleep;
    }
}

/// Frame `f` of what came in: a channel alone is both sides.
#[inline(always)]
fn heard<const CH: usize>(part: &[&mut [f32]; CH], f: usize) -> Sides {
    Sides::of(|side| part[side.min(CH - 1)][f])
}

#[inline(always)]
fn say<const CH: usize>(part: &mut [&mut [f32]; CH], f: usize, v: Sides) {
    for (c, v) in part.iter_mut().zip(v.0) {
        c[f] = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audition::{guitar, loudness, low_guitar, Phrase, Pickup};

    const SR: f32 = 48_000.0;
    const ALL_UP: PhaserParams =
        PhaserParams { rate: 1.0, depth: 1.0, feedback: 1.0, stages: 1.0, stereo: 1.0, mix: 1.0 };

    fn noise(n: usize, loud: f32) -> Vec<f32> {
        let mut s = 0x51ed_u64;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                ((s >> 40) as f32 / 8_388_608.0 - 1.0) * loud
            })
            .collect()
    }

    /// Five notes held: an A chord with nothing in it over 330 Hz.
    fn chord(n: usize) -> Vec<f32> {
        let note = |f: f64, i: usize| (std::f64::consts::TAU * f * i as f64 / f64::from(SR)).sin() * 0.12;
        (0..n).map(|i| [110.0, 164.8, 220.0, 277.2, 329.6].iter().map(|f| note(*f, i)).sum::<f64>() as f32).collect()
    }

    /// `x` on both sides through `unit`, `block` frames at a time, with the
    /// dials `at` gives for the frame each block starts on.
    fn through(unit: &mut Phaser, x: &[f32], block: usize, at: impl Fn(usize) -> PhaserParams) -> [Vec<f32>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        for (k, part) in x.chunks(block).enumerate() {
            let mut both = [part.to_vec(), part.to_vec()];
            unit.process_planar(&mut both, part.len(), &at(k * block));
            for (out, part) in out.iter_mut().zip(both) {
                out.extend(part);
            }
        }
        out
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    fn db(x: f32) -> f32 {
        20.0 * x.max(1.0e-9).log10()
    }

    /// What of `x` is over 3 kHz, eight poles steep.
    fn over_the_notes(x: &[f32]) -> Vec<f32> {
        let mut y: Vec<f64> = x.iter().map(|v| f64::from(*v)).collect();
        for q in [0.5098, 0.6013, 0.9, 2.5629] {
            let w = std::f64::consts::TAU * 3_000.0 / f64::from(SR);
            let (cos, alpha) = (w.cos(), w.sin() / (2.0 * q));
            let a0 = 1.0 + alpha;
            let (b0, b1) = ((1.0 + cos) / 2.0 / a0, -(1.0 + cos) / a0);
            let (a1, a2) = (-2.0 * cos / a0, (1.0 - alpha) / a0);
            let (mut z1, mut z2) = (0.0, 0.0);
            for v in &mut y {
                let (x, o) = (*v, b0 * *v + z1);
                z1 = b1 * x - a1 * o + z2;
                z2 = b0 * x - a2 * o;
                *v = o;
            }
        }
        y.into_iter().map(|v| v as f32).collect()
    }

    /// **It is the band's own phaser**, and not another one with its name: the
    /// same blend out of the two, but for the loudness the unit gives back.
    /// The unit works the sweep out every sixteen frames and the band every
    /// frame, and this is how far apart that puts them: over 100 dB under the
    /// sound on a sweep a hand would set, and over 60 with every dial at its
    /// end, where the sweep turns round eight times a second.
    ///
    /// Undone (one stage's trim left out of the unit), 47 dB.
    #[test]
    fn it_is_the_bands_own_phaser() {
        for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
            for (rate, depth, feedback, k, under) in [
                (0.34, 0.45, 0.30, 1, 100.0),
                (0.0, 1.0, 1.0, 2, 90.0),
                (0.6, 0.8, 0.5, 0, 90.0),
                (1.0, 1.0, 1.0, 3, 60.0),
            ] {
                let chain = crate::effects::Params {
                    phaser_rate: rate,
                    phaser_range: depth,
                    // With two stages the unit's loop is a gentler one.
                    phaser_feedback: feedback * LOOP[k] / PHASER_FEEDBACK_TOP,
                    phaser_stages: Stages::ALL[k],
                    ..crate::effects::Params::default()
                };
                let mut band = crate::effects::Phaser::new(sr);
                let x = noise(sr as usize * 2, 0.3);
                let blend: Vec<f64> = x
                    .iter()
                    .map(|v| {
                        let d = band.step(&chain);
                        0.5 * f64::from(*v + band.run([*v; 2], d, &chain)[0])
                    })
                    .collect();
                let dials = PhaserParams { rate, depth, feedback, stages: k as f32 / 3.0, stereo: 0.0, mix: 1.0 };
                let [out, _] = through(&mut Phaser::new(sr), &x, 512, |_| dials);
                let up = f64::from(level(depth, feedback, 1.0, &std::array::from_fn(|i| f32::from(u8::from(i == k)))).0 * 2.0);
                let power = |v: &mut dyn Iterator<Item = f64>| v.map(|v| v * v).sum::<f64>();
                let apart = power(&mut blend.iter().zip(&out).map(|(a, b)| a * up - f64::from(*b)));
                let whole = power(&mut out.iter().map(|v| f64::from(*v)));
                let under_it = 10.0 * (whole / apart).log10();
                assert!(under_it > under, "{} stages at {sr}: {under_it:.0} dB under the sound", Stages::ALL[k].count());
            }
        }
    }

    /// **The size of the buffer changes nothing, to the bit**: not over a
    /// dial that moves, not in and out of circuit, and not into sleep and out
    /// of it, which the silences here are long enough for.
    ///
    /// Undone (chunks counted from the start of each call), the first size
    /// that is not a whole number of them differs.
    #[test]
    fn the_buffer_size_changes_nothing() {
        let mut x = noise(60_000, 0.3);
        for (i, v) in x.iter_mut().enumerate() {
            if (i / 7_013) % 3 == 1 {
                *v = 0.0;
            }
        }
        for dials in [PhaserParams::default(), PhaserParams { stereo: 0.7, ..ALL_UP }] {
            let run = |block: usize| {
                let mut unit = Phaser::new(SR);
                let mut out = [Vec::new(), Vec::new()];
                let parts = [
                    dials,
                    PhaserParams { stages: 0.0, mix: 0.0, ..dials },
                    PhaserParams { depth: 0.2, stages: 1.0, ..dials },
                ];
                for (part, dials) in x.chunks(20_000).zip(parts) {
                    for (all, more) in out.iter_mut().zip(through(&mut unit, part, block, |_| dials)) {
                        all.extend(more);
                    }
                }
                out
            };
            let whole = run(20_000);
            for block in [1, 7, 16, 32, 33, 128, 1_024] {
                assert!(run(block) == whole, "{block} frames at a time is another sound");
            }
        }
    }

    /// **No dial ticks, and neither does the turn of the sweep.** A chord with
    /// nothing in it over 330 Hz is held, and whatever is heard over 3 kHz the
    /// unit has made: 65 dB down at the least while any dial is thrown from
    /// one end to the other, and while the sweep turns at its fastest.
    ///
    /// Undone (dials that land where they are put), DEPTH alone makes 54 dB
    /// down; undone (a coefficient that waits for its next chunk and jumps),
    /// the sweep itself makes 68.
    #[test]
    fn no_dial_and_no_turn_of_the_sweep_ticks() {
        let x = chord(48_000);
        for dials in [PhaserParams { depth: 1.0, rate: 1.0, ..PhaserParams::default() }, ALL_UP] {
            let [out, _] = through(&mut Phaser::new(SR), &x, 512, |_| dials);
            let made = db(peak(&over_the_notes(&out)[12_000..]));
            assert!(made < -75.0, "the sweep itself makes {made:.0} dB over the notes");
        }
        let set = |dial: usize, v: f32, mut p: PhaserParams| {
            *[&mut p.rate, &mut p.depth, &mut p.feedback, &mut p.stages, &mut p.stereo, &mut p.mix][dial] = v;
            p
        };
        for dial in 0..6 {
            for (from, to) in [(0.0, 1.0), (1.0, 0.0), (0.33, 0.67)] {
                for rest in [PhaserParams::default(), PhaserParams { rate: 0.7, ..ALL_UP }] {
                    let at = 24_064;
                    let sides = through(&mut Phaser::new(SR), &x, 256, |f| set(dial, if f < at { from } else { to }, rest));
                    for side in sides {
                        let made = db(peak(&over_the_notes(&side)[at - 100..at + 9_600]));
                        assert!(made < -65.0, "dial {dial} from {from} to {to} makes {made:.0} dB over the notes");
                    }
                }
            }
        }
    }

    /// **It is as loud as what goes into it**: within a decibel as it opens
    /// and within three wherever its dials are, on a plain guitar's verse and
    /// on one tuned low and played hard.
    ///
    /// Undone (the pedal's bare blend), a fresh one is 3.2 dB down; undone (two
    /// stages with the band's own loop), they are 3.2 dB up at its top.
    #[test]
    fn it_is_as_loud_as_what_goes_in() {
        for x in [guitar(Phrase::Verse, Pickup::Neck), low_guitar()] {
            let dry = loudness(&x);
            let one: Vec<f32> = x.chunks_exact(2).map(|f| f[0]).collect();
            let louder = |dials: PhaserParams| {
                let [l, r] = through(&mut Phaser::new(SR), &one, 512, |_| dials);
                loudness(&l.iter().zip(&r).flat_map(|(l, r)| [*l, *r]).collect::<Vec<f32>>()) - dry
            };
            let fresh = louder(PhaserParams::default());
            assert!(fresh.abs() < 1.0, "a fresh one is {fresh:+.1} dB");
            for i in 0..36 {
                let half = |n: usize| (n % 3) as f32 / 2.0;
                let dials = PhaserParams {
                    rate: 0.6,
                    depth: half(i),
                    feedback: half(i / 3),
                    stages: (i / 9) as f32 / 3.0,
                    stereo: half(i / 2),
                    mix: 1.0,
                };
                let by = louder(dials);
                assert!(by.abs() < 3.0, "{by:+.1} dB with {dials:?}");
            }
        }
    }

    /// **The loop never runs away, and then there is nothing.** Noise at full
    /// scale with the feedback at its top, at the slowest sweep, a middling
    /// one and the fastest, going all the way up and hardly anywhere; and
    /// within a second of its end what leaves is exactly zero and the unit is
    /// asleep, which is what an export waits for. The longest is eight stages
    /// at the bottom of a slow sweep: 80 dB down in 0.39 s, nothing in 0.86.
    ///
    /// Undone (a loop of 1.0), it is not quiet by the end; undone (`end` never
    /// lets it sleep), what is left goes on under the last bit.
    #[test]
    fn the_loop_never_runs_away_and_dies_to_nothing() {
        for (rate, depth) in [(0.0, 1.0), (0.6, 1.0), (1.0, 1.0), (0.0, 0.0), (1.0, 0.0)] {
            for k in 0..TAPS {
                let dials = PhaserParams { rate, depth, stages: k as f32 / 3.0, ..ALL_UP };
                let mut x = noise(96_000, 1.0);
                x.extend(vec![0.0; 60_000]);
                let mut unit = Phaser::new(SR);
                for side in through(&mut unit, &x, 512, |_| dials) {
                    assert!(peak(&side) < 5.0, "{dials:?} reached {}", peak(&side));
                    assert_eq!(peak(&side[96_000 + 48_000..]), 0.0, "{dials:?} is not done");
                }
                assert!(unit.state == State::Asleep);
            }
        }
    }

    /// **A bay's knobs land unheard.** Asleep, a dial is where it was put when
    /// the next sound comes, and does not glide there through its first notes.
    ///
    /// Undone (`wake` leaves the glides be), the two differ.
    #[test]
    fn a_dial_turned_while_it_sleeps_does_not_travel() {
        let x = noise(4_800, 0.3);
        let there = PhaserParams { depth: 1.0, stages: 1.0, mix: 0.4, ..PhaserParams::default() };
        let mut turned = Phaser::new(SR);
        through(&mut turned, &[0.0; 512], 512, |_| PhaserParams::default());
        let mut fresh = Phaser::new(SR);
        through(&mut fresh, &[0.0; 512], 512, |_| PhaserParams::default());
        fresh.ask(&there);
        fresh.land();
        assert!(through(&mut turned, &x, 512, |_| there) == through(&mut fresh, &x, 512, |_| there));
    }

    /// **A mono guitar stays one, spreads when it is asked to, and is still
    /// phased when it is summed again**, and a channel by itself gets what the
    /// left side of a pair does.
    ///
    /// Undone (STEREO not carried to the right side), the two sides stay one.
    #[test]
    fn a_mono_guitar_on_one_channel_or_two() {
        let x = noise(48_000, 0.3);
        let [l, r] = through(&mut Phaser::new(SR), &x, 512, |_| PhaserParams::default());
        assert!(l == r, "both sides together are two");
        let mut one = [x.clone()];
        Phaser::new(SR).process_planar(&mut one, x.len(), &PhaserParams::default());
        assert!(one[0] == l, "a channel alone is another sound");

        let wide = PhaserParams { rate: 0.6, stereo: 1.0, ..PhaserParams::default() };
        let tone: Vec<f32> = (0..96_000).map(|i| (i as f32 * std::f32::consts::TAU * 400.0 / SR).sin() * 0.3).collect();
        let [l, r] = through(&mut Phaser::new(SR), &tone, 512, |_| wide);
        let mono: Vec<f32> = l.iter().zip(&r).map(|(l, r)| 0.5 * (l + r)).collect();
        let levels: Vec<f32> = mono[4_800..].chunks_exact(480).map(peak).collect();
        let moves = db(peak(&levels)) - db(levels.iter().fold(9.0, |m: f32, v| m.min(*v)));
        assert!(l != r && moves > 12.0, "summed to mono, a tone moves by {moves:.1} dB");
    }

    /// **At the bottom of MIX it is a wire, and at any level it is the same
    /// sound**: eight times the signal, as a drive in front of it may send, is
    /// eight times the output and nothing else.
    ///
    /// Undone (the band's own guard at 4.0 in the loop), the loud one is bent.
    #[test]
    fn it_is_a_wire_at_nothing_and_never_bends_a_loud_signal() {
        let x = noise(24_000, 0.4);
        let off = PhaserParams { mix: 0.0, ..ALL_UP };
        assert!(through(&mut Phaser::new(SR), &x, 512, |_| off) == [x.clone(), x.clone()]);
        let hot: Vec<f32> = x.iter().map(|v| v * 8.0).collect();
        let [plain, _] = through(&mut Phaser::new(SR), &x, 512, |_| ALL_UP);
        let [loud, _] = through(&mut Phaser::new(SR), &hot, 512, |_| ALL_UP);
        assert!(loud.iter().zip(&plain).all(|(l, p)| *l == p * 8.0));
    }

    /// Numbers out of a file somebody edited, and a signal that is not one.
    #[test]
    fn nothing_that_is_not_a_number_stays() {
        let dirt = PhaserParams { rate: f32::NAN, depth: f32::INFINITY, feedback: 9.0, stages: f32::NAN, stereo: -3.0, mix: f32::NAN };
        let mut x = noise(9_600, 0.3);
        x[100] = f32::NAN;
        let [out, _] = through(&mut Phaser::new(SR), &x, 512, |_| dirt);
        assert!(out[200..].iter().all(|v| v.is_finite()), "it lives on in the loop");
        assert!(peak(&out[4_800..]) > 0.1);
    }
}
