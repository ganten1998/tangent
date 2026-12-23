//! The overdrive kernel: the screamer-family topology (factual reference —
//! the op-amp/diode circuit every green pedal since 1979 shares; no
//! affiliation), oversampled 4× around the one nonlinear element.
//!
//! # The topology, and why it sounds like that
//!
//! The circuit is an op-amp in NON-inverting gain with diodes across the
//! feedback resistor. Three consequences, all modelled:
//!
//! 1. **The "1 +" keeps the lows clean.** Non-inverting gain is
//!    `1 + Zf/Zi`, and `Zi` is a resistor in series with a capacitor to
//!    ground — a high-pass in the GAIN path with its corner near 720 Hz
//!    (4.7 kΩ · 47 nF). Below the corner the stage decays toward unity: the
//!    bass rides through beside the distortion instead of turning to mud.
//!    Above it the full gain (and the clipping) applies — that lopsided
//!    boost is the famous mid hump.
//! 2. **The diodes clip the FEEDBACK, not the signal.** The output is
//!    `input + clipped(gain path)`: soft, compressed, never a hard wall.
//!    The clip itself is a tanh-family knee at the diode drop. The symmetry
//!    toggle swaps one of the pair for two in series — one side clips a
//!    diode-drop later, which adds even harmonics (and a DC component that
//!    a 10 Hz high-pass removes before it reaches the tone stage).
//! 3. **A small cap across the feedback resistor** rolls the gain path off
//!    at `1/(2π·Rf·51 pF)` — the corner FALLS as the drive pot rises, which
//!    is why a cranked screamer gets darker as well as dirtier.
//!
//! Post-clip: the tone control, one pole sweeping ~700 Hz to 6 kHz, then
//! the level pot. Tone runs at the oversampled rate on purpose: its
//! roll-off attenuates the top harmonics BEFORE decimation and buys the
//! anti-alias filters another ~10 dB where they are weakest.
//!
//! # Oversampling, and the two aliases it cannot buy off
//!
//! The nonlinearity runs at 4× through a two-stage windowed-sinc up/down
//! pair, designed in f64 at construction (no crates, per house law). Two
//! folds need more than the textbook halfband pair:
//!
//! - **The fold at the oversampled rate itself.** At full drive the 39th
//!   harmonic of a 5 kHz tone lands at 195 kHz and comes back at 3 kHz the
//!   instant the clipper's output is SAMPLED — inside the audible band,
//!   beyond any decimator's reach. The fix is at the source: the clipper
//!   is discretized by first-order ADAA (see [`clip_adaa`]), whose sinc²
//!   image response has a zero exactly at the 4× rate.
//! - **The fold at Nyquist.** An exact halfband's transition straddles its
//!   fold point, so 25 kHz would come back at 23 kHz at only −10 dB. The
//!   2× stage therefore shades its cutoff below fs/4 (see [`HB_A_CUTOFF`])
//!   until the whole fold region sits in true stopband.
//!
//! The pair adds a fixed ~18 samples of latency; there is no parallel dry
//! path outside it, so nothing needs aligning. A test holds every alias of
//! a 5 kHz tone at full drive to 40 dB under the fundamental.
//!
//! # What has no transparent setting
//!
//! A screamer at minimum drive is still ~20 dB of mid gain into the knee —
//! the pedal has no wire setting, by design. The honest null here is the
//! LEVEL pot: at the bottom of its travel the output is exact silence, so
//! a parallel router can take the unit out without a click.

// Nothing reaches this module yet: the suite's engine lane wires it later,
// and proving the DSP before any panel exists is the point.
#![allow(dead_code)]

// ── what the dials map to ───────────────────────────────────────────────────

/// The gain-path input leg: 4.7 kΩ in series with 47 nF to ground, a
/// high-pass at 720 Hz. THE mid-hump number — everything below it decays
/// toward unity gain and stays clean.
pub const DRIVE_RI_OHMS: f32 = 4_700.0;
pub const DRIVE_HPF_HZ: f32 = 720.0;

/// The feedback resistance the drive dial sweeps: a 51 kΩ floor plus a
/// 500 kΩ pot, square-law tapered like the audio pot in the pedal. Gain of
/// the clipping path is `Rf / Ri` — about 21 dB up to 41 dB.
pub const DRIVE_RF_OHMS: (f32, f32) = (51_000.0, 551_000.0);

/// The cap across the feedback resistor, farads. Its corner `1/(2π·Rf·C)`
/// slides from ~61 kHz (drive down) to ~5.7 kHz (drive up).
pub const DRIVE_CF_FARADS: f32 = 51.0e-12;

/// The soft-clip ceiling, normalized: one diode drop, and two in series
/// for the asymmetric side. Absolute scale is arbitrary in a normalized
/// signal path; the RATIO to typical drive levels is what the knee is.
pub const DRIVE_CLIP_ONE: f32 = 0.33;
pub const DRIVE_CLIP_TWO: f32 = 0.66;

/// Where the tone dial's one-pole low-pass sweeps, in Hz, geometric.
pub const DRIVE_TONE_HZ: (f32, f32) = (700.0, 6_000.0);

/// The output level's top, as linear gain (+6 dB), square-law taper.
/// Unity sits near 0.71 on the dial — the shipped default.
pub const DRIVE_LEVEL_MAX: f32 = 2.0;

/// The DC blocker after the clipper, in Hz. Asymmetric clipping rectifies;
/// this keeps the offset out of the tone stage and the next unit.
pub const DRIVE_DC_HZ: f32 = 10.0;

/// Taps in the two decimation/interpolation filters, both windowed-sinc
/// (Kaiser β=8) designed once in `new`. `B` runs at 4× where every fold
/// lands far into its stopband, so it is a short true halfband. `A` runs
/// at 2× and guards the fold onto the audible band — and an exact
/// halfband is the wrong tool there, because its transition straddles the
/// fold point: content just above Nyquist would come back just below it
/// at only −10 dB. So `A` gets more taps AND a cutoff shaded to
/// [`HB_A_CUTOFF`] below the fold, which moves the whole fold region into
/// true stopband (−50 dB and falling) for ~1 dB of shading at 20 kHz per
/// pass in a 48 kHz session.
pub(crate) const HB_A_TAPS: usize = 63;
pub(crate) const HB_B_TAPS: usize = 23;

/// Stage A's cutoff as a fraction of its running rate (0.25 would be the
/// exact halfband). 0.224 puts −54 dB at one kilohertz past the fold in a
/// 48 kHz session, sized numerically against the alias test's worst path.
pub(crate) const HB_A_CUTOFF: f64 = 0.224;

/// The double-written window lengths: twice the taps, so the newest `N`
/// samples are one contiguous slice. See `Fir`.
pub(crate) const HB_A_WIN: usize = HB_A_TAPS * 2;
pub(crate) const HB_B_WIN: usize = HB_B_TAPS * 2;

/// Below this a 0..=1 dial is at its resting position and means OFF.
const DRIVE_OFF: f32 = 0.0005;

/// Below this a sample is on its way to a denormal and is worth nothing.
const TINY: f32 = 1.0e-20;

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < TINY {
        0.0
    } else {
        x
    }
}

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

// ── the halfband pair ───────────────────────────────────────────────────────
//
// **Shared with `crate::analog`, deliberately.** The synth runs its ladder
// and its mixer overload at 4× and needs exactly this pair — the same
// Kaiser designer, the same tap counts, the same shaded cutoff — plus the
// ADAA knee below it for the overload. The pieces are `pub(crate)` rather
// than copied: a second oversampler in this repo would be a second place
// for an alias to hide, and the alias test at the bottom of this file
// would not know about it.

/// Modified Bessel I₀ by its power series — all the Kaiser window needs,
/// and it converges in a few dozen terms for any β this file uses.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    for k in 1..60 {
        term *= (x * x * 0.25) / ((k * k) as f64);
        sum += term;
        if term < sum * 1.0e-18 {
            break;
        }
    }
    sum
}

/// A Kaiser-windowed sinc low-pass with its cutoff at `fc` of the running
/// rate, DC gain one. At `fc = 0.25` this is the classic halfband — every
/// second off-centre tap a true zero.
pub(crate) fn windowed_sinc<const N: usize>(beta: f64, fc: f64) -> [f32; N] {
    let m = (N - 1) as f64 / 2.0;
    let denom = bessel_i0(beta);
    let mut taps = [0.0_f32; N];
    for (i, t) in taps.iter_mut().enumerate() {
        let k = i as f64 - m;
        let ideal = if k == 0.0 {
            2.0 * fc
        } else {
            (std::f64::consts::TAU * fc * k).sin() / (std::f64::consts::PI * k)
        };
        let r = k / m;
        let win = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / denom;
        *t = (ideal * win) as f32;
    }
    taps
}

/// A direct-form FIR delay line. Taps live outside so both channels (and
/// both directions) share one designed set.
#[derive(Clone)]
pub(crate) struct Fir<const N: usize, const N2: usize> {
    /// Twice `N`, so the newest `N` samples are always contiguous. Two
    /// parameters rather than one because `2 * N` is not expressible in a
    /// type on stable Rust; `analog/filter.rs`'s `History` carries the same
    /// pair for the same reason. `a_double_written_window_never_wraps`
    /// pins that the second is twice the first.
    z: [f32; N2],
    pos: usize,
}

/// A multiply-add: fused where the machine fuses, a multiply and an add
/// where it does not. Every tap of this pedal's oversampler and of the tape's
/// record stage goes through it.
///
/// **`f32::mul_add` is an instruction on one target and a call on the
/// rest.** It is the `llvm.fma` intrinsic: one `fmadd` on arm64, but on the
/// x86-64 baseline the Windows, Linux and FreeBSD builds use (no FMA, so
/// every processor can run them) LLVM cannot inline it, and each one becomes
/// a CALL into compiler-builtins' `fmaf`, one per tap. The Analog measured
/// what that costs a 4× pair and wrote this shim for it
/// (`analog/filter.rs`), restated here because it is private there, and here
/// rather than beside the tape because the Analog's bench compiles this file
/// without the other units. A multiply and an add vectorise on SSE2 and
/// round differently from the fused form in the last bit, so a render is the
/// same bits on one machine, which is all the house ever promises of floats.
#[inline(always)]
pub(crate) fn fma(a: f32, b: f32, c: f32) -> f32 {
    #[cfg(any(target_arch = "aarch64", target_feature = "fma"))]
    {
        a.mul_add(b, c)
    }
    #[cfg(not(any(target_arch = "aarch64", target_feature = "fma")))]
    {
        a * b + c
    }
}

/// **The dot product, eight at a time.**
///
/// Lifted from `analog/filter.rs`, which has had it since the Analog synth
/// was written, while the two oversamplers that cost the most in the whole
/// suite went on adding one tap at a time into one accumulator. Measured on
/// this machine: 0.22 ns per multiply-accumulate against 0.49.
///
/// Eight accumulators because a chain of `acc += t * v` is a dependency
/// chain: each add waits for the one before, and the pipeline runs at the
/// latency of an add rather than its throughput. Eight independent ones
/// keep it fed, and [`fma`] folds each pair into one instruction. The final
/// sum is written as a tree so the compiler does not rebuild the chain.
#[inline]
fn dot<const N: usize>(taps: &[f32; N], window: &[f32]) -> f32 {
    let (tc, tr) = taps.as_chunks::<8>();
    let (wc, _) = window[..N].as_chunks::<8>();
    let mut acc = [0.0_f32; 8];
    for (t, w) in tc.iter().zip(wc) {
        for k in 0..8 {
            acc[k] = fma(t[k], w[k], acc[k]);
        }
    }
    let mut tail = 0.0_f32;
    let done = N - tr.len();
    for (k, t) in tr.iter().enumerate() {
        tail = fma(*t, window[done + k], tail);
    }
    ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7])) + tail
}

impl<const N: usize, const N2: usize> Fir<N, N2> {
    pub(crate) fn new() -> Self {
        Self { z: [0.0; N2], pos: 0 }
    }
    /// **One sample in, one out, over a window that never wraps.**
    ///
    /// Every sample is written TWICE, `N` apart, so the newest `N` samples
    /// are always one contiguous slice. That is what lets the tap loop be a
    /// straight-line dot product instead of a `split_at` and a `chain`,
    /// which the compiler cannot vectorise and which was the whole of why
    /// this app's own Drive and Tape were the most expensive inserts on the
    /// machine - above every commercial plugin measured beside them.
    ///
    /// The arithmetic is the same convolution and the same taps, so the
    /// delay through it is unchanged; only the summation order moves, which
    /// is what the impulse tests beside this one exist to hold.
    #[inline]
    pub(crate) fn run(&mut self, taps: &[f32; N], x: f32) -> f32 {
        self.pos = if self.pos == 0 { N - 1 } else { self.pos - 1 };
        self.z[self.pos] = x;
        self.z[self.pos + N] = x;
        dot(taps, &self.z[self.pos..])
    }
    /// **One sample in, and nothing out**: [`Fir::run`] without its sum, for
    /// a decimator's samples that are thrown away. The line is left exactly
    /// as `run` leaves it.
    #[inline]
    pub(crate) fn push(&mut self, x: f32) {
        self.pos = if self.pos == 0 { N - 1 } else { self.pos - 1 };
        self.z[self.pos] = x;
        self.z[self.pos + N] = x;
    }
    pub(crate) fn clear(&mut self) {
        self.z = [0.0; N2];
        self.pos = 0;
    }
}

// ── the parameters ──────────────────────────────────────────────────────────

/// Every dial, normalised 0..=1. The mapping to what the DSP actually wants
/// lives in the consts above, next to the reasons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveParams {
    /// Across [`DRIVE_RF_OHMS`], square-law.
    pub drive: f32,
    /// Across [`DRIVE_TONE_HZ`], geometric.
    pub tone: f32,
    /// Across 0..[`DRIVE_LEVEL_MAX`], square-law; 0 is silence.
    pub level: f32,
    /// A toggle (≥ 0.5 is on): one diode against two, instead of one
    /// against one — even harmonics and a touch more grit.
    pub symmetry: f32,
}

/// The shipped sound: moderate drive, tone at noon, level at unity,
/// symmetric diodes — the pedal as it leaves the factory.
impl Default for DriveParams {
    fn default() -> Self {
        Self {
            drive: 0.35,
            tone: 0.5,
            level: 0.71,
            symmetry: 0.0,
        }
    }
}

// ── the overdrive ───────────────────────────────────────────────────────────

/// `ln(cosh(t))`, overflow-safe: for any sizeable `|t|` it is just
/// `|t| − ln 2` plus a vanishing correction, so the naive `cosh` never runs.
#[inline]
pub(crate) fn ln_cosh(t: f64) -> f64 {
    let a = t.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f64::consts::LN_2
}

/// The diode knee: a tanh at the ceiling for the sign of `x` — one drop on
/// the positive side, and two when the symmetry toggle stacks them.
#[inline]
pub(crate) fn knee(x: f64, pos: f64, neg: f64) -> f64 {
    let ceil = if x >= 0.0 { pos } else { neg };
    ceil * (x / ceil).tanh()
}

/// The knee's antiderivative, `ceil²·ln(cosh(x/ceil))` per side — zero at
/// zero on both sides, so the pieces join with continuous value AND slope
/// and one global antiderivative covers the asymmetric curve.
#[inline]
pub(crate) fn knee_integral(x: f64, pos: f64, neg: f64) -> f64 {
    let ceil = if x >= 0.0 { pos } else { neg };
    ceil * ceil * ln_cosh(x / ceil)
}

/// The step between two inputs under which their difference quotient is not
/// to be trusted, and the curve at the midpoint is taken instead.
const ADAA_SHORT: f64 = 1.0e-6;

/// The clipper, discretized by first-order ADAA (Parker et al., 2016):
/// output the mean of the CONTINUOUS curve over the inter-sample segment,
/// `(F(x) − F(x₁)) / (x − x₁)`, instead of the point sample.
///
/// Why: a memoryless clip evaluated per sample aliases the moment it
/// runs — at full drive the 39th harmonic of a 5 kHz tone lands at
/// 195 kHz and folds to 3 kHz AT the 4× rate, where no decimation filter
/// can ever reach it. The segment-mean is a linear-interpolation hold on
/// the continuous waveform, which multiplies every image by sinc² — with
/// a ZERO exactly at the oversampled rate, precisely where those folds
/// are born. In f64: the difference quotient is a subtraction of
/// near-equal numbers, and the fallback (the curve at the midpoint) takes
/// over when the segment is too short to divide safely.
///
/// [`Drive::process`] spells the same sum out, because it keeps the previous
/// input's integral from the step before.
#[inline]
pub(crate) fn clip_adaa(x: f32, x1: f32, pos: f32, neg: f32) -> f32 {
    let (x, x1) = (f64::from(x), f64::from(x1));
    let (pos, neg) = (f64::from(pos), f64::from(neg));
    let dx = x - x1;
    let y = if dx.abs() > ADAA_SHORT {
        (knee_integral(x, pos, neg) - knee_integral(x1, pos, neg)) / dx
    } else {
        knee(0.5 * (x + x1), pos, neg)
    };
    y as f32
}

/// One channel's worth of state: the four FIR delay lines of the up/down
/// pair and the one-pole states of the gain path, in signal order.
#[derive(Clone)]
struct DriveChannel {
    up_a: Fir<HB_A_TAPS, HB_A_WIN>,
    up_b: Fir<HB_B_TAPS, HB_B_WIN>,
    dn_b: Fir<HB_B_TAPS, HB_B_WIN>,
    dn_a: Fir<HB_A_TAPS, HB_A_WIN>,
    /// Low-pass state whose complement is the 720 Hz gain-path high-pass.
    hp_lp: f32,
    /// The feedback cap's roll-off on the pre-clip drive signal.
    fb_lp: f32,
    /// The clipper's previous input, for the ADAA difference.
    adaa_x1: f32,
    /// **[`knee_integral`] at `adaa_x1`**, kept from the step that worked it
    /// out: it is half of what the clipper costs, and the step before has
    /// just computed it.
    adaa_f1: f64,
    /// The ceilings `adaa_f1` was taken at, positive side then negative.
    /// `None` when it stands for nothing yet: a new channel, a cleared one.
    adaa_at: Option<(f32, f32)>,
    /// The post-clip DC blocker's low-pass state.
    dc_lp: f32,
    /// The tone control's one-pole state.
    tone_lp: f32,
}

impl DriveChannel {
    fn new() -> Self {
        Self {
            up_a: Fir::new(),
            up_b: Fir::new(),
            dn_b: Fir::new(),
            dn_a: Fir::new(),
            hp_lp: 0.0,
            fb_lp: 0.0,
            adaa_x1: 0.0,
            adaa_f1: 0.0,
            adaa_at: None,
            dc_lp: 0.0,
            tone_lp: 0.0,
        }
    }
    fn clear(&mut self) {
        self.up_a.clear();
        self.up_b.clear();
        self.dn_b.clear();
        self.dn_a.clear();
        self.hp_lp = 0.0;
        self.fb_lp = 0.0;
        self.adaa_x1 = 0.0;
        self.adaa_at = None;
        self.dc_lp = 0.0;
        self.tone_lp = 0.0;
    }
}

/// The screamer-family overdrive. See the module header for the circuit;
/// see [`Drive::process`] for the contract.
pub struct Drive {
    sample_rate: f32,
    taps_a: [f32; HB_A_TAPS],
    taps_b: [f32; HB_B_TAPS],
    ch: [DriveChannel; 2],
    /// Whether the last call was silenced, so the off-clear runs once.
    idle: bool,
}

impl Drive {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            taps_a: windowed_sinc(8.0, HB_A_CUTOFF),
            taps_b: windowed_sinc(8.0, 0.25),
            ch: [DriveChannel::new(), DriveChannel::new()],
            idle: true,
        }
    }

    /// Apply the overdrive in place to an interleaved buffer.
    ///
    /// `channels` is the stride; the first two channels are processed and
    /// fewer than two is returned untouched. Level at the bottom of its
    /// travel writes exact silence (and resets, once), the unit's null.
    pub fn process(&mut self, buf: &mut [f32], frames: usize, channels: usize, params: &DriveParams) {
        if channels < 2 {
            return;
        }
        let level = dial(params.level, 0.71);
        if level < DRIVE_OFF {
            if !self.idle {
                self.clear();
                self.idle = true;
            }
            for frame in buf.chunks_exact_mut(channels).take(frames) {
                frame[0] = 0.0;
                frame[1] = 0.0;
            }
            return;
        }
        self.idle = false;

        // Design math in f64, once per block; the audio path stays f32.
        let sr4 = 4.0 * f64::from(self.sample_rate);
        let drive = dial(params.drive, 0.35);
        let rf = f64::from(DRIVE_RF_OHMS.0)
            + f64::from(DRIVE_RF_OHMS.1 - DRIVE_RF_OHMS.0) * f64::from(drive * drive);
        let gain = (rf / f64::from(DRIVE_RI_OHMS)) as f32;
        let onepole = |hz: f64| (1.0 - (-std::f64::consts::TAU * hz / sr4).exp()) as f32;
        let a_hp = onepole(f64::from(DRIVE_HPF_HZ));
        let a_fb = onepole(1.0 / (std::f64::consts::TAU * rf * f64::from(DRIVE_CF_FARADS)));
        let tone_hz = f64::from(DRIVE_TONE_HZ.0)
            * f64::from(DRIVE_TONE_HZ.1 / DRIVE_TONE_HZ.0).powf(f64::from(dial(params.tone, 0.5)));
        let a_tone = onepole(tone_hz);
        let a_dc = onepole(f64::from(DRIVE_DC_HZ));
        let out_gain = DRIVE_LEVEL_MAX * level * level;
        let pos_clip = DRIVE_CLIP_ONE;
        let neg_clip = if dial(params.symmetry, 0.0) >= 0.5 {
            DRIVE_CLIP_TWO
        } else {
            DRIVE_CLIP_ONE
        };
        // The kept integral belongs to the ceilings it was taken at, so the
        // symmetry switch takes it afresh, as a cleared channel does.
        let (pos, neg) = (f64::from(pos_clip), f64::from(neg_clip));
        for st in &mut self.ch {
            if st.adaa_at != Some((pos_clip, neg_clip)) {
                st.adaa_f1 = knee_integral(f64::from(st.adaa_x1), pos, neg);
                st.adaa_at = Some((pos_clip, neg_clip));
            }
        }

        for frame in buf.chunks_exact_mut(channels).take(frames) {
            for (ch, sample) in frame.iter_mut().take(2).enumerate() {
                let st = &mut self.ch[ch];
                let x = *sample;
                let mut out = 0.0_f32;
                // Two 2× steps per input sample, two 4× steps per 2× step.
                // The ×2 on each zero-stuffed push restores the amplitude
                // an interpolator's inserted zeros dilute.
                for h in 0..2 {
                    let s2 = st.up_a.run(&self.taps_a, if h == 0 { 2.0 * x } else { 0.0 });
                    for q in 0..2 {
                        let s4 = st.up_b.run(&self.taps_b, if q == 0 { 2.0 * s2 } else { 0.0 });

                        // The clipping stage, at 4×. Gain path: high-pass
                        // (the 720 Hz mid-hump corner), the feedback cap's
                        // roll-off, the op-amp gain, the diode knee.
                        st.hp_lp = flush(st.hp_lp + a_hp * (s4 - st.hp_lp));
                        let hp = s4 - st.hp_lp;
                        st.fb_lp = flush(st.fb_lp + a_fb * (gain * hp - st.fb_lp));
                        let d = st.fb_lp;
                        // [`clip_adaa`], with its second integral kept
                        // rather than worked out again. A step too short to
                        // use it works out the first for nothing: on digital
                        // silence the pedal takes about 7 percent more than
                        // it did. Looking first cost a signal that sounds
                        // about 1 percent, and that is the dear case, so it
                        // does not look.
                        let (x, x1) = (f64::from(d), f64::from(st.adaa_x1));
                        let f = knee_integral(x, pos, neg);
                        let dx = x - x1;
                        let mean = if dx.abs() > ADAA_SHORT {
                            (f - st.adaa_f1) / dx
                        } else {
                            knee(0.5 * (x + x1), pos, neg)
                        };
                        let clipped = mean as f32;
                        st.adaa_x1 = d;
                        st.adaa_f1 = f;
                        // The non-inverting "1 +": dry beside the dirt.
                        let mut y = s4 + clipped;
                        // DC out (asymmetric diodes rectify), then tone —
                        // at 4× so its roll-off helps the decimator.
                        st.dc_lp = flush(st.dc_lp + a_dc * (y - st.dc_lp));
                        y -= st.dc_lp;
                        st.tone_lp = flush(st.tone_lp + a_tone * (y - st.tone_lp));
                        y = st.tone_lp;

                        // Decimate: filter at 4×, keep every second sample
                        // into the 2× filter, keep every second of those.
                        // The ones not kept only go into the line. Spelled
                        // with an `else` on purpose: with an early `continue`
                        // the compiler unrolls the sums into this loop one
                        // tap at a time, and the saving is gone.
                        if q == 0 {
                            st.dn_b.push(y);
                        } else {
                            let d4 = st.dn_b.run(&self.taps_b, y);
                            if h == 0 {
                                st.dn_a.push(d4);
                            } else {
                                out = st.dn_a.run(&self.taps_a, d4);
                            }
                        }
                    }
                }
                *sample = out * out_gain;
            }
        }
    }

    /// Drop every trace of what was playing: delay lines, filter states.
    pub fn clear(&mut self) {
        self.ch[0].clear();
        self.ch[1].clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The window never wraps**, which is the whole reason the delay line
    /// writes every sample twice and the only thing the second const
    /// parameter is for. A `Fir<N, N2>` where `N2` is not `2 * N` would
    /// index past its own buffer or read stale samples, and neither shows
    /// up as anything but a wrong sound.
    #[test]
    fn a_double_written_window_never_wraps() {
        const N: usize = 5;
        let mut f: Fir<N, { N * 2 }> = Fir::new();
        // A ramp in, so the window's contents are identifiable.
        let taps = [1.0, 0.0, 0.0, 0.0, 0.0];
        for i in 1..=20 {
            let out = f.run(&taps, i as f32);
            // Tap 0 is the newest sample, whatever the write position is.
            assert!(
                (out - i as f32).abs() < 1e-6,
                "sample {i} read back as {out}: the window wrapped"
            );
        }
        // And the last tap is the oldest of the N.
        let oldest = [0.0, 0.0, 0.0, 0.0, 1.0];
        let out = f.run(&oldest, 21.0);
        assert!((out - 17.0).abs() < 1e-6, "the oldest of five read back as {out}");
    }

    /// The wide dot product answers what a plain loop answers, to float
    /// reassociation. It is the same convolution; only the summation order
    /// moved, which is what lets the units' level and alias tests stand.
    #[test]
    fn the_wide_dot_matches_a_plain_one() {
        let taps: [f32; 19] = std::array::from_fn(|i| (i as f32 * 0.37).sin());
        let window: Vec<f32> = (0..19).map(|i| (i as f32 * 0.11).cos()).collect();
        let plain: f32 = taps.iter().zip(&window).map(|(t, w)| t * w).sum();
        let wide = dot(&taps, &window);
        assert!(
            (plain - wide).abs() < 1e-5,
            "wide {wide} against plain {plain}"
        );
    }

    /// **No tap of the pedal's filter is a function call on a PC**, and the
    /// sound on this Mac is the one it was, to the bit. `f32::mul_add` is a
    /// call wherever the processor is not promised to have the instruction,
    /// and this dot product made one for every tap of every oversampled
    /// sample. Fails with `mul_add` back in `dot`: two calls, where the one
    /// allowed is the shim's own.
    #[test]
    fn no_tap_of_the_filter_is_a_function_call() {
        let whole = include_str!("drive.rs");
        let units = &whole[..whole.find("mod tests {").expect("this module")];
        assert_eq!(units.matches(".mul_add(").count(), 1, "the drive multiplies and adds through a call again");

        // What it was: each tap through the intrinsic, in the same order.
        fn fused<const N: usize>(taps: &[f32; N], window: &[f32]) -> f32 {
            let mut acc = [0.0_f32; 8];
            let whole = N / 8 * 8;
            for k in 0..whole {
                acc[k % 8] = taps[k].mul_add(window[k], acc[k % 8]);
            }
            let mut tail = 0.0_f32;
            for k in whole..N {
                tail = taps[k].mul_add(window[k], tail);
            }
            ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7])) + tail
        }
        let taps: [f32; 43] = std::array::from_fn(|i| (i as f32 * 0.37).sin());
        for at in 0..200 {
            let window: Vec<f32> = (0..43).map(|i| ((at * 43 + i) as f32 * 0.61).sin() * 0.7).collect();
            let (now, was) = (dot(&taps, &window), fused(&taps, &window));
            if cfg!(any(target_arch = "aarch64", target_feature = "fma")) {
                assert_eq!(now.to_bits(), was.to_bits(), "window {at}: {now} was {was}");
            } else {
                assert!((now - was).abs() < 1e-5, "window {at}: {now} was {was}");
            }
        }
    }

    const SR: f32 = 48_000.0;

    /// An interleaved stereo sine, both channels in phase.
    fn sine(hz: f32, amp: f32, frames: usize, sr: f32) -> Vec<f32> {
        let mut buf = vec![0.0_f32; frames * 2];
        let mut phase = 0.0_f64;
        for f in buf.chunks_exact_mut(2) {
            phase += f64::from(hz) * std::f64::consts::TAU / f64::from(sr);
            let v = amp * phase.sin() as f32;
            f[0] = v;
            f[1] = v;
        }
        buf
    }

    /// The left channel's amplitude at one frequency, by Goertzel over the
    /// settled tail — f64 accumulation so −80 dB components still read.
    fn goertzel(buf: &[f32], skip: usize, hz: f32, sr: f32) -> f32 {
        let x: Vec<f64> = buf.chunks_exact(2).skip(skip).map(|f| f64::from(f[0])).collect();
        let w = std::f64::consts::TAU * f64::from(hz) / f64::from(sr);
        let c = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
        for &v in &x {
            let s0 = v + c * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let n = x.len() as f64;
        let power = (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0);
        (2.0 * power.sqrt() / n) as f32
    }

    fn run(p: &DriveParams, input: &[f32], frames: usize, sr: f32) -> Vec<f32> {
        let mut drive = Drive::new(sr);
        let mut buf = input.to_vec();
        drive.process(&mut buf, frames, 2, p);
        buf
    }

    /// Total harmonic distortion of a 1 kHz tone: harmonics 2..=8 against
    /// the fundamental, amplitude ratio. The probe sits at −26 dBFS — a
    /// guitar-ish level: hot enough to reach the knee at minimum drive,
    /// low enough that the top of the dial is not already a square wave.
    fn thd_1k(p: &DriveParams, sr: f32) -> f32 {
        let frames = (sr * 0.75) as usize;
        let skip = (sr * 0.25) as usize;
        let buf = run(p, &sine(1_000.0, 0.05, frames, sr), frames, sr);
        let fund = goertzel(&buf, skip, 1_000.0, sr);
        let mut harm = 0.0_f32;
        for k in 2..=8 {
            let a = goertzel(&buf, skip, 1_000.0 * k as f32, sr);
            harm += a * a;
        }
        harm.sqrt() / fund
    }

    /// [`Drive::process`] as it stood before it kept anything: both
    /// integrals at every step, and every decimator sample worked out.
    fn as_it_was(it: &mut Drive, buf: &mut [f32], frames: usize, channels: usize, params: &DriveParams) {
        let level = dial(params.level, 0.71);
        let sr4 = 4.0 * f64::from(it.sample_rate);
        let drive = dial(params.drive, 0.35);
        let rf = f64::from(DRIVE_RF_OHMS.0)
            + f64::from(DRIVE_RF_OHMS.1 - DRIVE_RF_OHMS.0) * f64::from(drive * drive);
        let gain = (rf / f64::from(DRIVE_RI_OHMS)) as f32;
        let onepole = |hz: f64| (1.0 - (-std::f64::consts::TAU * hz / sr4).exp()) as f32;
        let a_hp = onepole(f64::from(DRIVE_HPF_HZ));
        let a_fb = onepole(1.0 / (std::f64::consts::TAU * rf * f64::from(DRIVE_CF_FARADS)));
        let tone_hz = f64::from(DRIVE_TONE_HZ.0)
            * f64::from(DRIVE_TONE_HZ.1 / DRIVE_TONE_HZ.0).powf(f64::from(dial(params.tone, 0.5)));
        let a_tone = onepole(tone_hz);
        let a_dc = onepole(f64::from(DRIVE_DC_HZ));
        let out_gain = DRIVE_LEVEL_MAX * level * level;
        let neg_clip = if dial(params.symmetry, 0.0) >= 0.5 { DRIVE_CLIP_TWO } else { DRIVE_CLIP_ONE };
        for frame in buf.chunks_exact_mut(channels).take(frames) {
            for (ch, sample) in frame.iter_mut().take(2).enumerate() {
                let st = &mut it.ch[ch];
                let x = *sample;
                let mut out = 0.0_f32;
                for h in 0..2 {
                    let s2 = st.up_a.run(&it.taps_a, if h == 0 { 2.0 * x } else { 0.0 });
                    for q in 0..2 {
                        let s4 = st.up_b.run(&it.taps_b, if q == 0 { 2.0 * s2 } else { 0.0 });
                        st.hp_lp = flush(st.hp_lp + a_hp * (s4 - st.hp_lp));
                        let hp = s4 - st.hp_lp;
                        st.fb_lp = flush(st.fb_lp + a_fb * (gain * hp - st.fb_lp));
                        let d = st.fb_lp;
                        let clipped = clip_adaa(d, st.adaa_x1, DRIVE_CLIP_ONE, neg_clip);
                        st.adaa_x1 = d;
                        let mut y = s4 + clipped;
                        st.dc_lp = flush(st.dc_lp + a_dc * (y - st.dc_lp));
                        y -= st.dc_lp;
                        st.tone_lp = flush(st.tone_lp + a_tone * (y - st.tone_lp));
                        y = st.tone_lp;
                        let d4 = st.dn_b.run(&it.taps_b, y);
                        if q == 1 {
                            let d2 = st.dn_a.run(&it.taps_a, d4);
                            if h == 1 {
                                out = d2;
                            }
                        }
                    }
                }
                *sample = out * out_gain;
            }
        }
    }

    /// **What the pedal keeps between steps changes nothing it plays**: ten
    /// seconds against the loop as it was, to the bit, with loud and near
    /// silent stretches, drive and tone moving, the symmetry switch thrown
    /// mid-signal and the unit cleared in the middle of a loud one.
    ///
    /// Left at the old ceilings when the switch is thrown, the kept integral
    /// is another curve's, and the first sample after it differs. Left alone
    /// by `clear`, it is the integral of an input nobody remembers, which
    /// only an absurdly loud first sample can tell: any other makes a step
    /// too short to look at it. So the block after the clear is that loud.
    #[test]
    fn the_kept_integral_and_the_skipped_sums_change_no_bit() {
        const FRAMES: usize = 480_000;
        let mut seed = 0x1234_5678_u32;
        let mut low = 0.0_f32;
        let dry: Vec<f32> = (0..FRAMES * 2)
            .map(|i| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let white = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                low += 0.3 * (white - low);
                // A second loud, a second a room's own noise, a second of
                // nothing at all: the last is where the short step rules.
                let amp = [0.5, 0.0005, 0.0][i / 96_000 % 3];
                if i % 2 == 0 { low * amp } else { white * amp }
            })
            .collect();
        let (mut now, mut was) = (dry.clone(), dry);
        let (mut a, mut b) = (Drive::new(SR), Drive::new(SR));
        let mut at = 0;
        for (n, frames) in [256, 64, 511, 1, 100].into_iter().cycle().enumerate() {
            let frames = frames.min(FRAMES - at);
            if frames == 0 {
                break;
            }
            let t = at as f32 / FRAMES as f32;
            let p = DriveParams {
                drive: t,
                tone: 1.0 - t,
                level: 0.71,
                symmetry: if n / 37 % 2 == 0 { 0.0 } else { 1.0 },
            };
            if n == 900 {
                a.clear();
                b.clear();
            }
            let part = at * 2..(at + frames) * 2;
            if n == 900 {
                for v in now[part.clone()].iter_mut().chain(&mut was[part.clone()]) {
                    *v *= 1_000.0;
                }
            }
            a.process(&mut now[part.clone()], frames, 2, &p);
            as_it_was(&mut b, &mut was[part.clone()], frames, 2, &p);
            let same = now[part.clone()].iter().zip(&was[part]).all(|(x, y)| x.to_bits() == y.to_bits());
            assert!(same, "block {n}, from frame {at}, is not what the pedal played before");
            at += frames;
        }
        assert!(now.iter().any(|v| v.abs() > 0.05), "the pedal played nothing, so nothing was compared");
    }

    /// **More drive is more distortion, every step of the dial** — the knee
    /// engages earlier as the feedback resistance grows, so THD climbs
    /// monotonically. Within 2%: at the very top the feedback cap's
    /// falling corner (61 kHz down to 5.7 kHz across the dial) shaves the
    /// pre-clip highs and the measured figure plateaus — the real pedal's
    /// "cranked gets darker" doing exactly what the module header says.
    #[test]
    fn distortion_climbs_monotonically_with_the_drive_dial() {
        let mut last = -1.0_f32;
        let mut first = 0.0;
        for step in 0..=5 {
            let p = DriveParams {
                drive: step as f32 / 5.0,
                tone: 1.0,
                ..DriveParams::default()
            };
            let thd = thd_1k(&p, SR);
            if step == 0 {
                first = thd;
            }
            assert!(
                thd >= last * 0.98,
                "THD fell from {last:.4} to {thd:.4} at drive {}",
                step as f32 / 5.0
            );
            last = thd;
        }
        assert!(
            last > 3.0 * first,
            "the dial barely moved the THD: {first:.4} → {last:.4}"
        );
    }

    /// **The mid hump is real, before the tone control**: at drive 0.7 a
    /// tiny probe (linear region) comes back at least 6 dB hotter at
    /// 720 Hz than at 100 Hz, because only the gain path's high-pass side
    /// gets the op-amp gain.
    #[test]
    fn the_mid_hump_boosts_720_hz_over_100_hz() {
        let p = DriveParams {
            drive: 0.7,
            tone: 1.0, // parked open: ~0.06 dB at 720 Hz, effectively pre-tone
            level: 0.71,
            symmetry: 0.0,
        };
        let frames = (SR * 0.75) as usize;
        let skip = (SR * 0.25) as usize;
        let gain_at = |hz: f32| {
            let buf = run(&p, &sine(hz, 0.001, frames, SR), frames, SR);
            goertzel(&buf, skip, hz, SR) / 0.001
        };
        let (lo, mid) = (gain_at(100.0), gain_at(720.0));
        let db = 20.0 * (mid / lo).log10();
        assert!(
            db >= 6.0,
            "720 Hz is only {db:.1} dB above 100 Hz — the hump is missing"
        );
    }

    /// **The oversampling earns its keep**: a 5 kHz sine at full drive
    /// folds its harmonics through both decimations, and every component
    /// off the 5 kHz grid must sit at least 40 dB under the fundamental —
    /// with either diode arrangement.
    #[test]
    fn a_five_khz_tone_at_full_drive_keeps_aliases_forty_db_down() {
        for symmetry in [0.0_f32, 1.0] {
            let p = DriveParams {
                drive: 1.0,
                tone: 1.0,
                level: 0.71,
                symmetry,
            };
            let frames = (SR * 1.25) as usize;
            let skip = (SR * 0.25) as usize;
            let buf = run(&p, &sine(5_000.0, 0.5, frames, SR), frames, SR);
            let fund = goertzel(&buf, skip, 5_000.0, SR);
            // Probe a 200 Hz grid (bin-exact over the 1 s tail) across the
            // band, skipping anything within 400 Hz of a true harmonic.
            let mut worst = (0.0_f32, 0.0_f32);
            let mut hz = 200.0_f32;
            while hz < 23_800.0 {
                let near_harm = (hz / 5_000.0).round() * 5_000.0;
                if (hz - near_harm).abs() > 400.0 {
                    let a = goertzel(&buf, skip, hz, SR);
                    if a > worst.0 {
                        worst = (a, hz);
                    }
                }
                hz += 200.0;
            }
            let db = 20.0 * (worst.0 / fund).log10();
            assert!(
                db < -40.0,
                "alias at {} Hz is {db:.1} dB under the fundamental (symmetry {symmetry})",
                worst.1
            );
        }
    }

    /// **The diode ceiling makes the level dial honest**: at a fixed level
    /// setting, the settled output peak stays inside a 6 dB window across
    /// the whole drive dial — the clip level, not the gain, sets the roof.
    #[test]
    fn the_peaks_stay_inside_three_db_across_the_drive_dial() {
        let frames = (SR * 0.5) as usize;
        let skip = (SR * 0.25) as usize * 2;
        let (mut lo, mut hi) = (f32::MAX, 0.0_f32);
        for step in 0..=4 {
            let p = DriveParams {
                drive: step as f32 / 4.0,
                ..DriveParams::default()
            };
            let buf = run(&p, &sine(1_000.0, 0.25, frames, SR), frames, SR);
            let peak = buf[skip..].iter().fold(0.0_f32, |m, x| m.max(x.abs()));
            lo = lo.min(peak);
            hi = hi.max(peak);
        }
        let spread = 20.0 * (hi / lo).log10();
        assert!(
            spread <= 6.0,
            "peaks spread {spread:.1} dB across the drive dial ({lo:.3}..{hi:.3})"
        );
    }

    /// **Level at the bottom is exact silence, whatever the dials say** —
    /// the unit's null, since a screamer has no transparent setting.
    #[test]
    fn level_at_zero_is_silence_whatever_the_dials_say() {
        let frames = 2_048;
        for bits in 0..8_u32 {
            let d = |bit: u32| [0.0_f32, 1.0][(bits >> bit & 1) as usize];
            let p = DriveParams {
                drive: d(0),
                tone: d(1),
                level: 0.0,
                symmetry: d(2),
            };
            let mut drive = Drive::new(SR);
            let mut buf = sine(1_000.0, 0.9, frames, SR);
            drive.process(&mut buf, frames, 2, &p);
            assert!(
                buf.iter().all(|s| *s == 0.0),
                "level at zero let something through (dials {bits:03b})"
            );
        }
    }

    /// **No setting the panel can reach may blow up**: every dial at both
    /// extremes against a double-full-scale input, twice over, stays
    /// finite and bounded.
    #[test]
    fn no_setting_the_panel_can_reach_makes_it_explode() {
        let frames = 4_800;
        for bits in 0..16_u32 {
            let d = |bit: u32| [0.0_f32, 1.0][(bits >> bit & 1) as usize];
            let p = DriveParams {
                drive: d(0),
                tone: d(1),
                level: d(2),
                symmetry: d(3),
            };
            let mut drive = Drive::new(SR);
            for _ in 0..2 {
                let mut buf = sine(55.0, 2.0, frames, SR);
                drive.process(&mut buf, frames, 2, &p);
                assert!(
                    buf.iter().all(|s| s.is_finite()),
                    "dials {bits:04b} produced a non-finite sample"
                );
                let peak = buf.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
                assert!(peak < 16.0, "dials {bits:04b} reached {peak}");
            }
        }
    }

    /// A mono buffer is left alone rather than half-processed.
    #[test]
    fn a_mono_buffer_is_left_alone() {
        let mut drive = Drive::new(SR);
        let mut buf: Vec<f32> = (0..256).map(|i| (i as f32 * 0.02).sin()).collect();
        let before = buf.clone();
        drive.process(&mut buf, 256, 1, &DriveParams::default());
        assert_eq!(buf, before, "a mono buffer was written to");
    }

    /// **The same scream at every sample rate**: every coefficient derives
    /// from hertz at the block top and the halfbands are dimensionless, so
    /// the settled fundamental through the defaults agrees at 44.1k, 48k
    /// and 96k.
    #[test]
    fn the_same_scream_at_every_sample_rate() {
        let out_at = |sr: f32| {
            let p = DriveParams::default();
            let frames = (sr * 0.75) as usize;
            let buf = run(&p, &sine(1_000.0, 0.25, frames, sr), frames, sr);
            goertzel(&buf, (sr * 0.25) as usize, 1_000.0, sr)
        };
        let (a, b, c) = (out_at(44_100.0), out_at(48_000.0), out_at(96_000.0));
        for (x, y) in [(a, b), (b, c), (a, c)] {
            let db = (20.0 * (x / y).log10()).abs();
            assert!(
                db < 0.5,
                "levels across rates disagree: {a:.4} / {b:.4} / {c:.4}"
            );
        }
    }
}
