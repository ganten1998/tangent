//! **A synthetic singer with an answer key.**
//!
//! The owner's corpus has no ground truth and no tempo grid, and the public
//! datasets are offline-only, so every CI test of this crate sings its own
//! material: a glottal source shaped by three vowel formants, sung along a
//! pitch curve this module wrote down before it sang it. [`sing`] returns
//! the audio and a [`Truth`] that says, per 5 ms hop, what the f0 was and
//! whether it was voiced, where each note started, where its vowel began,
//! where it ended and what pitch it was sung at, and where every glottal
//! closure fell.
//!
//! **The voice.** A KLGLOTT88-style glottal flow derivative (`2u - 3u^2`
//! over the open phase, `u` the phase within it, zero while closed) with an
//! adjustable open quotient, its closure step band-limited with a
//! two-sample polyBLEP, so a high note does not alias back onto the
//! harmonics a tracker is trying to read; an optional one-pole tilt (the
//! softer closure of falsetto); per-cycle period jitter (creak); then a
//! cascade of three Klatt resonators (F1 to F3). Consonants and breaths are
//! shaped noise, outside the voicing. An optional Schroeder reverb, a noise
//! floor and a polarity flip go on last, so the answer key describes the
//! DRY voice, which is what F4 measures against.
//!
//! **The pitch.** Per note, in cents: the nominal pitch, plus a drift that
//! runs linearly from `-drift/2` at the vowel to `+drift/2` at the end (so
//! it averages to nothing), a scoop from below that settles over 60 ms, an
//! overshoot bump after it, and a vibrato. The [`TrueNote::centre_c`] is
//! the NOMINAL pitch: the note the singer meant, around which everything
//! else is an excursion. Legato notes cross-fade their pitch curves over a
//! glide with no gap in the voicing.
//!
//! **Deterministic**: a seeded LCG and plain arithmetic, so the same spec
//! sings the same bits on every machine, which is what lets a test compare
//! renders bit for bit.
//!
//! Under `cfg(test)` always, and behind the `synth` feature for the other
//! crates' test builds (their `[dev-dependencies]` lines) and the offline
//! harnesses. Ownership: the contract's. A lane that needs a new kind of
//! material (bleed, a second voice) mixes two [`sing`] outputs in its own
//! test, or asks for a contract change.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use crate::analysis::{content_hash, hop_count, Analysis, Detected};
use crate::{hz_of_cents, HOP_S};

/// The fade into a note that does not start legato, seconds.
pub const ATTACK_S: f64 = 0.020;
/// The fade out of a note that does not end legato, seconds.
pub const RELEASE_S: f64 = 0.030;
/// The level cross-fade across a legato boundary, seconds.
pub const LEGATO_XF_S: f64 = 0.020;
/// How long a scoop takes to settle, seconds.
pub const SCOOP_S: f64 = 0.060;
/// Where the overshoot bump starts after the vowel, seconds.
pub const OVERSHOOT_AT_S: f64 = 0.040;
/// How long the overshoot bump lasts, seconds.
pub const OVERSHOOT_S: f64 = 0.080;
/// A plosive burst's length, seconds.
pub const PLOSIVE_S: f64 = 0.012;
/// The silence between a plosive burst and the voicing (voice onset time).
pub const VOT_S: f64 = 0.020;
/// A plosive onset's burst level, dBFS RMS.
pub const PLOSIVE_DB: f32 = -24.0;
/// A sibilant onset's level, dBFS RMS.
pub const SIBILANT_DB: f32 = -30.0;

/// **A seeded linear congruential generator** (Knuth's MMIX constants, the
/// high half of the state as output). Public so a lane's test can make
/// deterministic noise of its own without a `rand` dependency.
#[derive(Debug, Clone)]
pub struct Lcg(u64);

impl Lcg {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    pub fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }

    /// Uniform in `[-1, 1)`, 24 bits of it.
    pub fn uniform(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

/// **A vibrato**: `extent_c * sin(TAU * rate_hz * (u - delay_s) + phase)`
/// from `delay_s` after the vowel onset, faded in over `ramp_s`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vibrato {
    pub rate_hz: f64,
    /// Peak deviation, cents.
    pub extent_c: f64,
    pub delay_s: f64,
    pub ramp_s: f64,
    /// Radians at `u = delay_s`.
    pub phase: f64,
}

impl Vibrato {
    /// No vibrato.
    pub const NONE: Vibrato = Vibrato { rate_hz: 0.0, extent_c: 0.0, delay_s: 0.0, ramp_s: 0.0, phase: 0.0 };

    /// A vibrato from the vowel onset, at full extent at once.
    #[must_use]
    pub fn new(rate_hz: f64, extent_c: f64) -> Self {
        Self { rate_hz, extent_c, ..Self::NONE }
    }
}

/// **A vowel**: three formant frequencies and bandwidths, hertz.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Formants {
    pub hz: [f64; 3],
    pub bw: [f64; 3],
}

impl Formants {
    /// /a/ as in "father" (adult male averages, Peterson and Barney 1952).
    pub const A: Formants = Formants { hz: [730.0, 1090.0, 2440.0], bw: [80.0, 100.0, 120.0] };
    /// /i/ as in "beet".
    pub const I: Formants = Formants { hz: [270.0, 2290.0, 3010.0], bw: [60.0, 100.0, 120.0] };
    /// /u/ as in "boot".
    pub const U: Formants = Formants { hz: [300.0, 870.0, 2240.0], bw: [60.0, 90.0, 120.0] };
}

/// **A simple room**: a Schroeder reverberator (four combs, two allpasses)
/// with this decay, mixed in at `mix` (0 dry, 1 wet).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reverb {
    pub t60_s: f64,
    pub mix: f32,
}

/// **Three ways of phonating**, as presets for [`VoiceSpec::phonation`]
/// (R9 asks for the epoch detector to survive all three).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phonation {
    /// Modal chest voice: open quotient 0.5, a sharp closure.
    Chest,
    /// Falsetto: open quotient 0.8 and a soft (tilted) closure.
    Falsetto,
    /// Creak: open quotient 0.3 and 30 cents of per-cycle jitter.
    Creaky,
}

/// **How a note begins.**
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Onset {
    /// A soft vowel attack: `start == vowel`.
    Soft,
    /// A plosive: a [`PLOSIVE_S`] burst, a [`VOT_S`] gap, then the vowel.
    Plosive,
    /// A sibilant of this many seconds straight into the vowel.
    Sibilant(f64),
    /// Legato from the previous note (which must end where this starts):
    /// the pitch glides over this many seconds centred on the boundary and
    /// the voicing never stops. After anything but a note it is [`Soft`].
    ///
    /// [`Soft`]: Onset::Soft
    Legato(f64),
}

/// **One sung note.**
#[derive(Debug, Clone, PartialEq)]
pub struct SynthNote {
    /// The pitch the singer means, cents of MIDI: the truth's centre.
    pub pitch_c: f32,
    /// From the vowel onset to the end, seconds.
    pub dur_s: f64,
    pub onset: Onset,
    /// Starts this many cents BELOW (negative: above) and settles over
    /// [`SCOOP_S`].
    pub scoop_c: f64,
    /// A bump of this many cents after the scoop.
    pub overshoot_c: f64,
    /// A linear drift, `-drift/2` at the vowel to `+drift/2` at the end.
    pub drift_c: f64,
    /// This note's vibrato, or the spec's when `None`.
    pub vibrato: Option<Vibrato>,
    /// Level relative to the voice, dB.
    pub level_db: f32,
}

impl SynthNote {
    /// A plain note: soft onset, no excursions, the spec's vibrato.
    #[must_use]
    pub fn new(pitch_c: f32, dur_s: f64) -> Self {
        Self {
            pitch_c,
            dur_s,
            onset: Onset::Soft,
            scoop_c: 0.0,
            overshoot_c: 0.0,
            drift_c: 0.0,
            vibrato: None,
            level_db: 0.0,
        }
    }

    #[must_use]
    pub fn onset(mut self, onset: Onset) -> Self {
        self.onset = onset;
        self
    }

    #[must_use]
    pub fn scoop(mut self, cents: f64) -> Self {
        self.scoop_c = cents;
        self
    }

    #[must_use]
    pub fn overshoot(mut self, cents: f64) -> Self {
        self.overshoot_c = cents;
        self
    }

    #[must_use]
    pub fn drift(mut self, cents: f64) -> Self {
        self.drift_c = cents;
        self
    }

    #[must_use]
    pub fn vibrato(mut self, v: Vibrato) -> Self {
        self.vibrato = Some(v);
        self
    }

    #[must_use]
    pub fn level(mut self, db: f32) -> Self {
        self.level_db = db;
        self
    }
}

/// **One thing that happens**, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Note(SynthNote),
    /// Silence, seconds.
    Rest(f64),
    /// An audible breath (band-limited noise), never voiced.
    Breath { dur_s: f64, level_db: f32 },
    /// A free-standing sibilant ("s"), never voiced.
    Sibilant { dur_s: f64, level_db: f32 },
}

/// **What to sing, and how.**
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSpec {
    pub rate: u32,
    /// Seeds every noise source and the jitter.
    pub seed: u64,
    /// Silence before the first event, seconds.
    pub lead_in_s: f64,
    /// Silence after the last, seconds (room for a release and a reverb).
    pub tail_s: f64,
    pub events: Vec<Event>,
    /// Every note's vibrato unless the note has its own.
    pub vibrato: Vibrato,
    pub formants: Formants,
    /// The glottis's open quotient, 0.2 to 0.95.
    pub open_quotient: f64,
    /// One-pole low-pass coefficient on the source, 0 (none) to below 1.
    pub tilt: f64,
    /// Per-cycle period jitter, cents (uniform, plus or minus).
    pub jitter_c: f64,
    /// The voice's peak level, dBFS.
    pub level_db: f32,
    pub reverb: Option<Reverb>,
    /// Flip the polarity of the whole output (F7).
    pub invert: bool,
    /// A white noise floor at this RMS level, dBFS.
    pub noise_db: Option<f32>,
}

impl VoiceSpec {
    /// A modal voice singing /a/ at `rate`, nothing scheduled yet.
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            seed: 1,
            lead_in_s: 0.2,
            tail_s: 0.3,
            events: Vec::new(),
            vibrato: Vibrato::NONE,
            formants: Formants::A,
            open_quotient: 0.6,
            tilt: 0.0,
            jitter_c: 0.0,
            level_db: -6.0,
            reverb: None,
            invert: false,
            noise_db: None,
        }
    }

    #[must_use]
    pub fn note(mut self, note: SynthNote) -> Self {
        self.events.push(Event::Note(note));
        self
    }

    #[must_use]
    pub fn rest(mut self, s: f64) -> Self {
        self.events.push(Event::Rest(s));
        self
    }

    #[must_use]
    pub fn event(mut self, e: Event) -> Self {
        self.events.push(e);
        self
    }

    /// Plain notes `(pitch_c, dur_s)`, each followed by `gap_s` of silence.
    #[must_use]
    pub fn notes(mut self, notes: &[(f32, f64)], gap_s: f64) -> Self {
        for &(c, d) in notes {
            self = self.note(SynthNote::new(c, d)).rest(gap_s);
        }
        self
    }

    /// Set the glottal source to one of the presets.
    #[must_use]
    pub fn phonation(mut self, p: Phonation) -> Self {
        (self.open_quotient, self.tilt, self.jitter_c) = match p {
            Phonation::Chest => (0.5, 0.0, 0.0),
            Phonation::Falsetto => (0.8, 0.55, 0.0),
            Phonation::Creaky => (0.3, 0.0, 30.0),
        };
        self
    }
}

/// **One note as it was sung.** Source frames at [`Truth::rate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrueNote {
    pub start: u64,
    pub vowel: u64,
    pub end: u64,
    /// The nominal pitch, cents of MIDI.
    pub centre_c: f32,
}

/// **The answer key.**
#[derive(Debug, Clone, PartialEq)]
pub struct Truth {
    pub rate: u32,
    pub frames: u64,
    pub hop_s: f64,
    /// The f0 the voice was sung at, per hop (sampled at the hop's centre
    /// frame); `NaN` where unvoiced.
    pub f0_cents: Vec<f32>,
    /// Whether the hop's centre is inside a note's `[vowel, end)`.
    pub voiced: Vec<bool>,
    /// The output's RMS per hop over a 20 ms window, dBFS, `i8::MIN` for
    /// digital silence (the [`Analysis::energy_db`] convention).
    pub energy_db: Vec<i8>,
    pub notes: Vec<TrueNote>,
    /// Every glottal closure inside a note's voicing, fractional source
    /// frames: where the source's closure step fell (the formant filter
    /// rings from there; a polarity flip does not move it).
    pub epochs: Vec<f64>,
    /// [`content_hash`] of the MONO output (`channels` 1). A test that
    /// renders the stereo copy and needs the host's key recomputes it.
    pub content: u64,
}

impl Truth {
    /// **An [`Analysis`] that IS the truth**, so the model and render lanes
    /// can test before the analyser exists: the curves as written, every
    /// note detected exactly with confidence 1, done. At a `rate` other
    /// than the truth's, the frames are rescaled (the hops are in seconds
    /// and stay).
    #[must_use]
    pub fn to_analysis(&self, rate: u32) -> Analysis {
        let src = f64::from(self.rate.max(1));
        let scale = |f: u64| {
            if rate == self.rate { f } else { (f as f64 * f64::from(rate) / src).round() as u64 }
        };
        let frames = scale(self.frames);
        let n = hop_count(frames, rate, self.hop_s);
        let f0: Vec<f32> = (0..n).map(|h| self.f0_cents.get(h).copied().unwrap_or(f32::NAN)).collect();
        let voiced: Vec<u8> = (0..n).map(|h| if self.voiced.get(h) == Some(&true) { 255 } else { 0 }).collect();
        let energy: Vec<i8> = (0..n).map(|h| self.energy_db.get(h).copied().unwrap_or(i8::MIN)).collect();
        let notes: Vec<Detected> = self
            .notes
            .iter()
            .map(|t| Detected {
                start: scale(t.start),
                vowel: scale(t.vowel),
                end: scale(t.end),
                centre_c: t.centre_c,
                confidence: 1.0,
            })
            .collect();
        Analysis {
            rate,
            frames,
            content: self.content,
            hop_s: self.hop_s,
            f0_cents: Arc::from(f0),
            voiced: Arc::from(voiced),
            energy_db: Arc::from(energy),
            alt_cents: None,
            notes: Arc::from(notes),
            analysed_to_s: if rate == 0 { 0.0 } else { frames as f64 / f64::from(rate) },
            done: true,
        }
    }
}

/// **How far the mean pitch of a voice is above `hz`**, cents: how fast its
/// fundamental turns against it. `x` is one channel, and the voice in it
/// within a couple of semitones of `hz` all the way.
#[must_use]
pub fn above(x: &[f32], rate: u32, hz: f64) -> f64 {
    let w = TAU * hz / f64::from(rate);
    let (long, step) = ((4.0 * f64::from(rate) / hz) as usize, rate as usize / 400);
    let phase = |from: usize| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in x.iter().enumerate().skip(from).take(long) {
            let hann = 0.5 - 0.5 * (TAU * (i - from) as f64 / long as f64).cos();
            let (sin, cos) = (w * i as f64).sin_cos();
            re += f64::from(*s) * cos * hann;
            im -= f64::from(*s) * sin * hann;
        }
        im.atan2(re)
    };
    let phases: Vec<f64> = (0..x.len().saturating_sub(long)).step_by(step).map(phase).collect();
    let turned: f64 = phases.windows(2).map(|p| (p[1] - p[0] + 1.5 * TAU).rem_euclid(TAU) - 0.5 * TAU).sum();
    let frames = phases.len().saturating_sub(1).max(1) * step;
    1200.0 * (1.0 + turned / frames as f64 / w).log2()
}

/// **Two identical channels, interleaved**: a mono voice as the decode
/// road delivers it (interleaved stereo at the engine rate).
#[must_use]
pub fn to_interleaved_stereo(mono: &[f32]) -> Vec<f32> {
    mono.iter().flat_map(|s| [*s, *s]).collect()
}

/// `0` below 0, `1` above 1, a raised cosine between.
fn rc01(x: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else if x >= 1.0 {
        1.0
    } else {
        0.5 - 0.5 * (PI * x).cos()
    }
}

fn db(level_db: f32) -> f64 {
    10f64.powf(f64::from(level_db) / 20.0)
}

/// A note with its times worked out.
struct Placed<'a> {
    note: &'a SynthNote,
    start_s: f64,
    vowel_s: f64,
    end_s: f64,
    legato_in: bool,
    legato_out: bool,
    glide_s: f64,
}

#[derive(Clone, Copy)]
enum Noise {
    Breath,
    Sibilant,
    Plosive,
}

struct Burst {
    kind: Noise,
    t0: f64,
    t1: f64,
    level_db: f32,
}

/// The pitch curve of one note at `t`, cents (`u` clamped at the vowel, so
/// the curve holds its first value before it and keeps going after).
fn curve(p: &Placed<'_>, spec_vib: &Vibrato, t: f64) -> f64 {
    let n = p.note;
    let u = (t - p.vowel_s).max(0.0);
    let mut c = f64::from(n.pitch_c);
    c += n.drift_c * ((u / n.dur_s.max(1e-9)).min(1.0) - 0.5);
    if n.scoop_c != 0.0 {
        c -= n.scoop_c * 0.5 * (1.0 + (PI * (u / SCOOP_S).min(1.0)).cos());
    }
    if n.overshoot_c != 0.0 {
        let x = (u - OVERSHOOT_AT_S) / OVERSHOOT_S;
        if (0.0..1.0).contains(&x) {
            c += n.overshoot_c * (PI * x).sin().powi(2);
        }
    }
    let v = n.vibrato.as_ref().unwrap_or(spec_vib);
    if v.extent_c != 0.0 && u >= v.delay_s {
        let since = u - v.delay_s;
        let w = if v.ramp_s > 0.0 { (since / v.ramp_s).min(1.0) } else { 1.0 };
        c += w * v.extent_c * (TAU * v.rate_hz * since + v.phase).sin();
    }
    c
}

/// One Klatt resonator over `x`, in place: unity gain at DC.
fn resonate(x: &mut [f64], rate: f64, hz: f64, bw: f64) {
    if hz <= 0.0 || hz >= 0.45 * rate {
        return;
    }
    let r = (-PI * bw / rate).exp();
    let b = 2.0 * r * (TAU * hz / rate).cos();
    let c = -r * r;
    let a = 1.0 - b - c;
    let (mut y1, mut y2) = (0.0, 0.0);
    for s in x.iter_mut() {
        let y = a * *s + b * y1 + c * y2;
        y2 = y1;
        y1 = y;
        *s = y;
    }
}

/// A one-pole low-pass at `hz`, in place.
fn low_pass(x: &mut [f64], rate: f64, hz: f64) {
    let a = (-TAU * hz / rate).exp();
    let mut y = 0.0;
    for s in x.iter_mut() {
        y = (1.0 - a) * *s + a * y;
        *s = y;
    }
}

/// `x - low_pass(x)`: a one-pole high-pass, in place.
fn high_pass(x: &mut [f64], rate: f64, hz: f64) {
    let mut lp = x.to_vec();
    low_pass(&mut lp, rate, hz);
    for (s, l) in x.iter_mut().zip(lp) {
        *s -= l;
    }
}

/// One noise burst, shaped and scaled to its RMS level.
fn burst(b: &Burst, rate: f64, rng: &mut Lcg) -> Vec<f64> {
    let n = ((b.t1 - b.t0) * rate).round().max(0.0) as usize;
    let mut x: Vec<f64> = (0..n).map(|_| f64::from(rng.uniform())).collect();
    let fade = match b.kind {
        Noise::Breath => {
            low_pass(&mut x, rate, 2500.0);
            low_pass(&mut x, rate, 2500.0);
            high_pass(&mut x, rate, 300.0);
            0.040
        }
        Noise::Sibilant => {
            high_pass(&mut x, rate, 4000.0);
            high_pass(&mut x, rate, 4000.0);
            0.010
        }
        Noise::Plosive => {
            for (i, s) in x.iter_mut().enumerate() {
                *s *= (-(i as f64 / rate) / 0.004).exp();
            }
            0.001
        }
    };
    let f = ((fade * rate) as usize).min(n / 2).max(1);
    for i in 0..n {
        let w = rc01(i as f64 / f as f64) * rc01((n - i) as f64 / f as f64);
        x[i] *= w;
    }
    let rms = (x.iter().map(|s| s * s).sum::<f64>() / n.max(1) as f64).sqrt();
    if rms > 0.0 {
        let g = db(b.level_db) / rms;
        for s in &mut x {
            *s *= g;
        }
    }
    x
}

/// A Schroeder reverberator over `x`, in place.
fn reverb(x: &mut [f64], rate: f64, r: &Reverb) {
    let mut wet = vec![0.0; x.len()];
    for ms in [29.7, 37.1, 41.1, 43.7] {
        let d = ((ms / 1000.0) * rate).round().max(1.0) as usize;
        let g = 10f64.powf(-3.0 * d as f64 / (rate * r.t60_s.max(1e-3)));
        let mut buf = vec![0.0; d];
        let mut at = 0;
        for (i, s) in x.iter().enumerate() {
            let y = s + g * buf[at];
            buf[at] = y;
            at = (at + 1) % d;
            wet[i] += 0.25 * y;
        }
    }
    for (ms, g) in [(5.0, 0.7), (1.7, 0.7)] {
        let d = ((ms / 1000.0) * rate).round().max(1.0) as usize;
        let mut xb = vec![0.0; d];
        let mut yb = vec![0.0; d];
        let mut at = 0;
        for s in &mut wet {
            let y = -g * *s + xb[at] + g * yb[at];
            xb[at] = *s;
            yb[at] = y;
            at = (at + 1) % d;
            *s = y;
        }
    }
    let mix = f64::from(r.mix.clamp(0.0, 1.0));
    for (s, w) in x.iter_mut().zip(wet) {
        *s = (1.0 - mix) * *s + mix * w;
    }
}

/// **Sing it**: the mono output and its answer key.
#[must_use]
pub fn sing(spec: &VoiceSpec) -> (Vec<f32>, Truth) {
    let rate = f64::from(spec.rate.max(1));
    let frame = |t: f64| (t * rate).round().max(0.0) as u64;

    // The schedule.
    let mut placed: Vec<Placed<'_>> = Vec::new();
    let mut bursts: Vec<Burst> = Vec::new();
    let mut t = spec.lead_in_s.max(0.0);
    let mut after_note = false;
    for ev in &spec.events {
        match ev {
            Event::Rest(d) => {
                t += d.max(0.0);
                after_note = false;
            }
            Event::Breath { dur_s, level_db } | Event::Sibilant { dur_s, level_db } => {
                let kind = if matches!(ev, Event::Breath { .. }) { Noise::Breath } else { Noise::Sibilant };
                bursts.push(Burst { kind, t0: t, t1: t + dur_s.max(0.0), level_db: *level_db });
                t += dur_s.max(0.0);
                after_note = false;
            }
            Event::Note(n) => {
                let (vowel, legato_in, glide) = match n.onset {
                    Onset::Soft => (t, false, 0.0),
                    Onset::Plosive => {
                        bursts.push(Burst { kind: Noise::Plosive, t0: t, t1: t + PLOSIVE_S, level_db: PLOSIVE_DB });
                        (t + PLOSIVE_S + VOT_S, false, 0.0)
                    }
                    Onset::Sibilant(d) => {
                        bursts.push(Burst { kind: Noise::Sibilant, t0: t, t1: t + d.max(0.0), level_db: SIBILANT_DB });
                        (t + d.max(0.0), false, 0.0)
                    }
                    Onset::Legato(g) if after_note => {
                        let prev = placed.last().map_or(0.0, |p| p.note.dur_s);
                        (t, true, g.max(0.0).min(prev).min(n.dur_s))
                    }
                    Onset::Legato(_) => (t, false, 0.0),
                };
                if legato_in {
                    if let Some(p) = placed.last_mut() {
                        p.legato_out = true;
                    }
                }
                let end = vowel + n.dur_s.max(0.0);
                placed.push(Placed { note: n, start_s: t, vowel_s: vowel, end_s: end, legato_in, legato_out: false, glide_s: glide });
                t = end;
                after_note = true;
            }
        }
    }
    let frames = frame(t + spec.tail_s.max(0.0)) as usize;

    // The pitch, per sample, and the voice's level.
    let mut pitch = vec![6000.0f64; frames];
    if !placed.is_empty() {
        let mut k = 0;
        for (i, out) in pitch.iter_mut().enumerate() {
            let t = i as f64 / rate;
            while k + 1 < placed.len() && placed[k + 1].vowel_s <= t {
                k += 1;
            }
            let cur = &placed[k];
            let mut p = curve(cur, &spec.vibrato, t);
            if let Some(nx) = placed.get(k + 1) {
                if nx.legato_in && nx.glide_s > 0.0 && t >= nx.vowel_s - nx.glide_s / 2.0 {
                    let w = rc01((t - (nx.vowel_s - nx.glide_s / 2.0)) / nx.glide_s);
                    p = (1.0 - w) * p + w * curve(nx, &spec.vibrato, t);
                }
            }
            if cur.legato_in && cur.glide_s > 0.0 && k > 0 && t < cur.vowel_s + cur.glide_s / 2.0 {
                let w = rc01((t - (cur.vowel_s - cur.glide_s / 2.0)) / cur.glide_s);
                p = (1.0 - w) * curve(&placed[k - 1], &spec.vibrato, t) + w * p;
            }
            *out = p;
        }
    }
    let mut amp = vec![0.0f64; frames];
    for p in &placed {
        let gain = db(p.note.level_db);
        let lo = if p.legato_in { p.vowel_s - LEGATO_XF_S / 2.0 } else { p.vowel_s };
        let hi = if p.legato_out { p.end_s + LEGATO_XF_S / 2.0 } else { p.end_s };
        for (i, a) in amp.iter_mut().enumerate().take((frame(hi) as usize).min(frames)).skip(frame(lo) as usize) {
            let t = i as f64 / rate;
            let fade_in = if p.legato_in {
                rc01((t - (p.vowel_s - LEGATO_XF_S / 2.0)) / LEGATO_XF_S)
            } else {
                rc01((t - p.vowel_s) / ATTACK_S)
            };
            let fade_out = if p.legato_out {
                1.0 - rc01((t - (p.end_s - LEGATO_XF_S / 2.0)) / LEGATO_XF_S)
            } else {
                1.0 - rc01((t - (p.end_s - RELEASE_S)) / RELEASE_S)
            };
            *a += gain * fade_in * fade_out;
        }
    }
    let voiced_at = |t: f64| placed.iter().any(|p| t >= p.vowel_s && t < p.end_s);

    // The glottis.
    let mut rng = Lcg::new(spec.seed);
    let oq = spec.open_quotient.clamp(0.2, 0.95);
    let mut phase = 0.0f64;
    let mut jitter = 0.0f64;
    let mut sung = vec![0.0f32; frames];
    let mut source = vec![0.0f64; frames];
    let mut epochs = Vec::new();
    for i in 0..frames {
        let c = pitch[i] + jitter;
        sung[i] = c as f32;
        let dp = (hz_of_cents(c) / rate).min(0.45);
        let mut d = if phase < oq {
            let u = phase / oq;
            2.0 * u - 3.0 * u * u
        } else {
            0.0
        };
        // The closure is a step from -1 to 0: a two-sample polyBLEP rounds
        // it off so it does not alias.
        let psi = (phase - oq).rem_euclid(1.0);
        if psi < dp {
            let x = psi / dp;
            d += 0.5 * (2.0 * x - x * x - 1.0);
        } else if psi > 1.0 - dp {
            let x = (psi - 1.0) / dp;
            d += 0.5 * (x * x + 2.0 * x + 1.0);
        }
        source[i] = d;
        let next = phase + dp;
        if phase < oq && next >= oq {
            let at = i as f64 + (oq - phase) / dp;
            if voiced_at(at / rate) {
                epochs.push(at);
            }
        }
        phase = next;
        if phase >= 1.0 {
            phase -= 1.0;
            if spec.jitter_c != 0.0 {
                jitter = spec.jitter_c * f64::from(rng.uniform());
            }
        }
    }
    if spec.tilt > 0.0 {
        let a = spec.tilt.min(0.99);
        let mut y = 0.0;
        for s in &mut source {
            y = (1.0 - a) * *s + a * y;
            *s = y;
        }
    }
    for (s, a) in source.iter_mut().zip(&amp) {
        *s *= a;
    }
    for f in 0..3 {
        resonate(&mut source, rate, spec.formants.hz[f], spec.formants.bw[f]);
    }
    let peak = source.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let g = db(spec.level_db) / peak;
        for s in &mut source {
            *s *= g;
        }
    }

    // The consonants and breaths, then the room, the floor, the polarity.
    let mut mix = source;
    for b in &bursts {
        let noise = burst(b, rate, &mut rng);
        let at = frame(b.t0) as usize;
        for (j, s) in noise.into_iter().enumerate() {
            if let Some(m) = mix.get_mut(at + j) {
                *m += s;
            }
        }
    }
    if let Some(r) = &spec.reverb {
        reverb(&mut mix, rate, r);
    }
    if let Some(floor) = spec.noise_db {
        // Uniform noise has an RMS of 1/sqrt(3).
        let g = db(floor) * 3f64.sqrt();
        for s in &mut mix {
            *s += g * f64::from(rng.uniform());
        }
    }
    let sign = if spec.invert { -1.0 } else { 1.0 };
    let mono: Vec<f32> = mix.iter().map(|s| (sign * s) as f32).collect();

    // The answer key.
    let n_hops = hop_count(frames as u64, spec.rate, HOP_S);
    let half = (0.010 * rate) as usize;
    let mut f0_cents = Vec::with_capacity(n_hops);
    let mut voiced = Vec::with_capacity(n_hops);
    let mut energy_db = Vec::with_capacity(n_hops);
    for h in 0..n_hops {
        let t = h as f64 * HOP_S;
        let i = (frame(t) as usize).min(frames.saturating_sub(1));
        let v = voiced_at(t);
        voiced.push(v);
        f0_cents.push(if v { sung[i] } else { f32::NAN });
        let (a, b) = (i.saturating_sub(half), (i + half).min(frames));
        let ms = mono[a..b].iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>() / (b - a).max(1) as f64;
        energy_db.push(if ms > 0.0 { (10.0 * ms.log10()).round().clamp(-127.0, 127.0) as i8 } else { i8::MIN });
    }
    let notes = placed
        .iter()
        .map(|p| TrueNote { start: frame(p.start_s), vowel: frame(p.vowel_s), end: frame(p.end_s), centre_c: p.note.pitch_c })
        .collect();
    let truth = Truth {
        rate: spec.rate,
        frames: frames as u64,
        hop_s: HOP_S,
        f0_cents,
        voiced,
        energy_db,
        notes,
        epochs,
        content: content_hash(&mono, 1),
    };
    (mono, truth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cents_of_hz;

    /// **The period near `expect` frames**, measured from the signal alone:
    /// the normalised autocorrelation over `win` frames from `at`, searched
    /// within 20 % of the `k`-th multiple of the expected period (`k` chosen
    /// so the lag is at least 400 frames, which keeps the parabolic
    /// interpolation's error under a cent), divided back by `k`.
    fn period_near(x: &[f32], at: usize, win: usize, expect: f64) -> f64 {
        let k = (400.0 / expect).ceil().max(1.0);
        let target = expect * k;
        let lo = (target * 0.9).floor() as usize;
        let hi = (target * 1.1).ceil() as usize;
        let r = |lag: usize| {
            let (mut xy, mut xx, mut yy) = (0.0f64, 0.0f64, 0.0f64);
            for i in at..at + win {
                let (a, b) = (f64::from(x[i]), f64::from(x[i + lag]));
                xy += a * b;
                xx += a * a;
                yy += b * b;
            }
            xy / (xx * yy).sqrt().max(1e-30)
        };
        let scores: Vec<f64> = (lo - 1..=hi + 1).map(r).collect();
        let mut best = 1;
        for j in 1..scores.len() - 1 {
            if scores[j] > scores[best] {
                best = j;
            }
        }
        let (a, b, c) = (scores[best - 1], scores[best], scores[best + 1]);
        let off = 0.5 * (a - c) / (a - 2.0 * b + c);
        ((lo - 1 + best) as f64 + off) / k
    }

    #[test]
    fn a_steady_note_has_the_period_the_truth_says() {
        let rate = 48_000;
        let spec = VoiceSpec::new(rate).notes(&[(4500.0, 0.6), (6000.0, 0.6), (7600.0, 0.6)], 0.2);
        let (x, truth) = sing(&spec);
        assert_eq!(truth.notes.len(), 3);
        for note in &truth.notes {
            let span = note.end - note.vowel;
            let (a, b) = (note.vowel + span / 4, note.end - span / 4);
            let mut checked = 0;
            for h in 0..truth.f0_cents.len() {
                let at = (h as f64 * HOP_S * f64::from(rate)).round() as u64;
                if at < a || at >= b || h % 4 != 0 {
                    continue;
                }
                let want = f64::from(truth.f0_cents[h]);
                let period = period_near(&x, at as usize, 2048, f64::from(rate) / hz_of_cents(want));
                let got = cents_of_hz(f64::from(rate) / period);
                assert!((got - want).abs() < 1.5, "note {}: hop {h} measured {got:.2} c, truth {want:.2} c", note.centre_c);
                checked += 1;
            }
            assert!(checked >= 5, "{checked} hops checked");
        }
    }

    #[test]
    fn the_closures_follow_the_truth_through_a_vibrato() {
        let rate = 48_000;
        let spec = VoiceSpec::new(rate).note(SynthNote::new(6200.0, 1.0).vibrato(Vibrato::new(5.5, 60.0)));
        let (_, truth) = sing(&spec);
        let hop_frames = HOP_S * f64::from(rate);
        let at = |t_frames: f64| {
            let h = t_frames / hop_frames;
            let (i, f) = (h.floor() as usize, h - h.floor());
            f64::from(truth.f0_cents[i]) * (1.0 - f) + f64::from(truth.f0_cents[i + 1]) * f
        };
        let note = truth.notes[0];
        let mut swing = (f64::INFINITY, f64::NEG_INFINITY);
        for w in truth.epochs.windows(2) {
            let mid = 0.5 * (w[0] + w[1]);
            if mid < (note.vowel as f64 + 2.0 * hop_frames) || mid > (note.end as f64 - 2.0 * hop_frames) {
                continue;
            }
            let got = cents_of_hz(f64::from(rate) / (w[1] - w[0]));
            let want = at(mid);
            assert!((got - want).abs() < 2.0, "closure interval {got:.2} c, truth {want:.2} c at frame {mid:.0}");
            swing = (swing.0.min(got), swing.1.max(got));
        }
        assert!(swing.1 - swing.0 > 110.0, "the vibrato is really there: {swing:?}");
    }

    #[test]
    fn breaths_and_sibilants_are_audible_and_never_voiced() {
        let spec = VoiceSpec::new(48_000)
            .event(Event::Breath { dur_s: 0.4, level_db: -36.0 })
            .rest(0.2)
            .event(Event::Sibilant { dur_s: 0.2, level_db: -30.0 });
        let (x, truth) = sing(&spec);
        assert!(truth.notes.is_empty() && truth.epochs.is_empty());
        assert!(truth.voiced.iter().all(|v| !v) && truth.f0_cents.iter().all(|f| f.is_nan()));
        let loud = truth.energy_db.iter().filter(|e| **e > -50).count();
        assert!(loud >= 80, "the bursts are there: {loud} hops above -50 dB");
        assert!(x.iter().any(|s| *s != 0.0));
    }

    #[test]
    fn a_consonant_comes_before_its_vowel_and_is_not_voiced() {
        let spec = VoiceSpec::new(48_000)
            .note(SynthNote::new(5700.0, 0.4).onset(Onset::Plosive))
            .rest(0.2)
            .note(SynthNote::new(5900.0, 0.4).onset(Onset::Sibilant(0.12)));
        let (_, truth) = sing(&spec);
        let rate = 48_000.0;
        for (n, gap) in truth.notes.iter().zip([PLOSIVE_S + VOT_S, 0.12]) {
            assert_eq!(n.vowel - n.start, (gap * rate).round() as u64);
            let h = ((n.start as f64 / rate + 0.004) / HOP_S).round() as usize;
            assert!(!truth.voiced[h], "the consonant is unvoiced");
            assert!(truth.energy_db[h] > -60, "and audible: {}", truth.energy_db[h]);
        }
    }

    #[test]
    fn legato_notes_share_a_boundary_and_never_stop_voicing() {
        let spec = VoiceSpec::new(48_000)
            .note(SynthNote::new(5200.0, 0.5))
            .note(SynthNote::new(5100.0, 0.5).onset(Onset::Legato(0.06)));
        let (_, truth) = sing(&spec);
        let (a, b) = (truth.notes[0], truth.notes[1]);
        assert_eq!(a.end, b.start);
        assert_eq!(b.start, b.vowel);
        let first = (a.vowel as f64 / 240.0).ceil() as usize;
        let last = (b.end as f64 / 240.0).ceil() as usize;
        assert!(truth.voiced[first..last].iter().all(|v| *v), "no voicing gap");
        let boundary = (b.vowel as f64 / 240.0).round() as usize;
        assert!(truth.energy_db[boundary] > truth.energy_db[boundary - 40] - 3, "no dip at the boundary");
        let glide: Vec<f32> = truth.f0_cents[boundary - 6..=boundary + 6].to_vec();
        assert!(glide.windows(2).all(|w| w[1] <= w[0] + 1e-3), "the glide falls monotonically: {glide:?}");
        assert!(glide[0] > 5190.0 && glide[12] < 5110.0, "{glide:?}");
    }

    #[test]
    fn the_same_spec_sings_the_same_bits_and_inverted_is_the_negative() {
        let spec = VoiceSpec::new(44_100)
            .note(SynthNote::new(6500.0, 0.3).scoop(80.0).overshoot(20.0).drift(30.0))
            .event(Event::Breath { dur_s: 0.2, level_db: -40.0 })
            .phonation(Phonation::Creaky);
        let spec = VoiceSpec { noise_db: Some(-70.0), reverb: Some(Reverb { t60_s: 0.3, mix: 0.2 }), ..spec };
        let (x, t) = sing(&spec);
        let (y, u) = sing(&spec);
        assert!(x.iter().zip(&y).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert_eq!(t.content, u.content);
        let (z, v) = sing(&VoiceSpec { invert: true, ..spec });
        assert!(x.iter().zip(&z).all(|(a, b)| a.to_bits() == (-*b).to_bits()), "exactly the negative");
        assert_eq!(t.epochs, v.epochs, "a polarity flip does not move a closure");
    }

    #[test]
    fn the_voice_peaks_where_the_spec_says_and_the_floor_sits_where_asked() {
        let (x, _) = sing(&VoiceSpec::new(48_000).note(SynthNote::new(6000.0, 0.5)));
        let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((20.0 * peak.log10() + 6.0).abs() < 0.01, "{peak}");
        let quiet = VoiceSpec { noise_db: Some(-60.0), lead_in_s: 1.0, ..VoiceSpec::new(48_000) };
        let (x, _) = sing(&quiet.note(SynthNote::new(6000.0, 0.1)));
        let lead = &x[..40_000];
        let rms = (lead.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / lead.len() as f64).sqrt();
        assert!((20.0 * rms.log10() + 60.0).abs() < 0.5, "{}", 20.0 * rms.log10());
    }

    #[test]
    fn a_room_keeps_ringing_after_the_voice_stops() {
        let dry = VoiceSpec::new(48_000).note(SynthNote::new(6000.0, 0.4));
        let wet = VoiceSpec { reverb: Some(Reverb { t60_s: 0.3, mix: 0.3 }), ..dry.clone() };
        let ((_, d), (_, w)) = (sing(&dry), sing(&wet));
        let after = ((d.notes[0].end as f64 / 48_000.0 + 0.08) / HOP_S).round() as usize;
        assert!(w.energy_db[after] > d.energy_db[after].saturating_add(20), "{} vs {}", w.energy_db[after], d.energy_db[after]);
        assert_eq!(d.voiced, w.voiced, "the answer key describes the dry voice");
    }

    #[test]
    fn creak_jitters_the_periods_and_the_truth_carries_it() {
        let spec = VoiceSpec::new(48_000).phonation(Phonation::Creaky).note(SynthNote::new(4300.0, 0.8));
        let (_, truth) = sing(&spec);
        let sung: Vec<f32> = truth.f0_cents.iter().copied().filter(|f| f.is_finite()).collect();
        let spread = sung.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), f| (a.min(*f), b.max(*f)));
        assert!(spread.1 - spread.0 > 20.0 && spread.1 - spread.0 <= 60.0, "{spread:?}");
        assert!(sung.iter().all(|f| (f - 4300.0).abs() <= 30.0));
    }

    #[test]
    fn the_truth_becomes_an_analysis_and_centres_where_the_note_was_sung() {
        let spec = VoiceSpec::new(48_000).note(SynthNote::new(6100.0, 0.5).scoop(120.0).drift(20.0)).rest(0.1);
        let (_, truth) = sing(&spec);
        let a = truth.to_analysis(48_000);
        assert!(a.done && a.fits(48_000, truth.frames));
        assert_eq!(a.hops(), hop_count(truth.frames, 48_000, HOP_S));
        assert_eq!(a.notes.len(), 1);
        let n = a.notes[0];
        assert_eq!((n.start, n.vowel, n.end), (truth.notes[0].start, truth.notes[0].vowel, truth.notes[0].end));
        for h in 0..a.hops() {
            assert_eq!(a.f0_cents[h].is_nan(), a.voiced[h] == 0, "hop {h}");
        }
        let c = crate::shape::centre(&a, n.start, n.end);
        assert!((c - 6100.0).abs() < 1.0, "the scoop is outside the core and the drift averages out: {c}");
        let half = truth.to_analysis(24_000);
        assert_eq!(half.frames, truth.frames / 2);
        assert_eq!(half.notes[0].vowel, truth.notes[0].vowel / 2);
    }

    #[test]
    fn the_stereo_copy_is_two_equal_channels() {
        let (x, _) = sing(&VoiceSpec::new(48_000).note(SynthNote::new(6000.0, 0.1)));
        let st = to_interleaved_stereo(&x);
        assert_eq!(st.len(), 2 * x.len());
        assert!(st.chunks(2).zip(&x).all(|(p, s)| p[0] == *s && p[1] == *s));
    }
}
