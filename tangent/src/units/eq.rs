//! The DSP for Tangent EQ: up to eight second-order sections, designed so
//! that the curve the display will draw is the curve the audio gets.
//!
//! # Natural phase
//!
//! Every section is minimum-phase and causal: no lookahead, no latency, no
//! pre-ring. The phase a bell adds is the phase an analog bell adds, which is
//! what "natural" means here as opposed to "linear" — a linear-phase EQ buys
//! its flat phase with latency, and the built-in chain has no way to report
//! latency into the desk's compensation (docs/FX-DSP-HANDOFF.md; the PDC
//! plumbing serves plugins only). Minimum phase is the honest choice before
//! it is the cheap one.
//!
//! # Cramping, and the matched fix
//!
//! The bilinear transform folds the ENTIRE analog frequency axis into the
//! span below Nyquist. Near DC the fold is invisible; near Nyquist it
//! presses everything against the wall. A +12 dB, Q=4 bell at 10 kHz in a
//! 44.1 kHz stream keeps its peak — the corner is prewarped — but its upper
//! skirt is squeezed: the analog prototype says +1.7 dB at 14 kHz and an RBJ
//! section delivers +0.6. On a visual EQ that is the handle promising one
//! curve and the section shipping another.
//!
//! Bell and both shelves are therefore MATCHED, after Vicanek, "Matched
//! Second Order Digital Filters" (2016). Two ideas:
//!
//! 1. **Poles by the matched z-transform.** `z = e^{sT}` maps the analog
//!    pole pair without warping — an exponential has no wall to press
//!    against — so the section's resonance sits where the prototype put it
//!    at every sample rate, and stability is free (`|e^{-σT}| < 1` always).
//! 2. **Numerator solved against the analog magnitude.** A biquad's squared
//!    magnitude is a ratio of quadratics in `φ = sin²(ω/2)`; the analog
//!    prototype's is a ratio of quadratics in `Ω²`. Two curves of the same
//!    algebraic shape that agree at three points track each other in
//!    between, so the three numerator coefficients are solved to make the
//!    digital magnitude EQUAL the analog one at three anchors: DC, the node
//!    frequency, and Nyquist. The identity doing the work, verifiable by
//!    expanding `|b₀ + b₁e^{-jω} + b₂e^{-j2ω}|²`:
//!
//!    `|B(ω)|² = (b₀+b₁+b₂)² − 4(b₀b₁ + 4b₀b₂ + b₁b₂)φ + 16b₀b₂φ²`
//!
//!    which turns "match a magnitude at three frequencies" into one linear
//!    solve and a quadratic root, all in f64.
//!
//! High-pass, low-pass and notch stay RBJ (bilinear, Butterworth-shaped at
//! the default Q): prewarping pins their corner exactly, and their cramping
//! bends the stopband TOWARD more rejection — a low-pass that reaches the
//! wall a shade early is not a curve anybody has ever filed a bug about,
//! where a bell's folded skirt is.
//!
//! # The display contract
//!
//! [`response_db`] evaluates the exact digital `|H|` of the same
//! coefficients the audio runs — same design code, same anchors, evaluated
//! on whatever grid the curve painter asks for. The audio path quantizes
//! those coefficients to f32 (house law: f64 to design, f32 to play), which
//! bites hardest where poles crowd `z = 1` — the lowest corners at the
//! highest rates — and a test holds the drawn curve and a measured sine to
//! within a fifth of a decibel of each other across the band.

use std::f64::consts::{PI, TAU};

/// How many bands the kernel carries. Eight, because that is what the panel
/// will offer: enough for a corrective pass and a tone pass at once, few
/// enough that every handle stays reachable on a laptop-width display.
pub const MAX_NODES: usize = 8;

/// Where a node's frequency knob sweeps, in Hz. Geometric, because the ear
/// walks in ratios rather than in hertz: every octave gets the same width of
/// knob, as it gets the same width of keyboard.
pub const EQ_FREQ_HZ: (f32, f32) = (20.0, 20_000.0);

/// How far the gain knob reaches either way, in dB. ±24 covers repair work
/// with room to spare; the knob's centre is exactly 0 dB so a handle at rest
/// is a handle doing nothing.
pub const EQ_GAIN_DB: f32 = 24.0;

/// What the Q knob spans, geometrically. 0.1 is a tone control wider than
/// the band it lives in; 24 is a surgical notch-width bell for chasing one
/// resonance.
pub const EQ_Q: (f32, f32) = (0.1, 24.0);

/// The knob position that lands [`EQ_Q`]'s geometric sweep on Butterworth's
/// 1/√2 — `ln(0.7071/0.1) / ln(24.0/0.1)`. The default, because a bell at
/// this width neither rings nor smears, and a test pins the arithmetic.
pub const EQ_Q_BUTTERWORTH: f32 = 0.356_92;

/// Below this, a sample is on its way to a denormal and is worth nothing —
/// same guard, same reasoning as the effects chain: a float 400 dB down
/// costs a hundred times a normal one on some hardware, and a filter tail
/// decays toward zero forever without ever arriving.
const TINY: f32 = 1.0e-20;

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < TINY {
        0.0
    } else {
        x
    }
}

// ── what a node is ──────────────────────────────────────────────────────────

/// What shape a band takes. Stepped, so the panel offers it as a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeKind {
    #[default]
    Bell,
    LowShelf,
    HighShelf,
    HighPass,
    LowPass,
    Notch,
}

impl NodeKind {
    /// Every value, in the order a menu should offer them: the gain-carrying
    /// shapes first, because they are what an EQ is for. Append-only forever,
    /// as with every stepped enum that reaches a settings file.
    pub const ALL: [NodeKind; 6] = [
        NodeKind::Bell,
        NodeKind::LowShelf,
        NodeKind::HighShelf,
        NodeKind::HighPass,
        NodeKind::LowPass,
        NodeKind::Notch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NodeKind::Bell => "bell",
            NodeKind::LowShelf => "low shelf",
            NodeKind::HighShelf => "high shelf",
            NodeKind::HighPass => "high-pass",
            NodeKind::LowPass => "low-pass",
            NodeKind::Notch => "notch",
        }
    }

    /// How it will be written to a settings file, and read back.
    pub fn key(self) -> &'static str {
        match self {
            NodeKind::Bell => "bell",
            NodeKind::LowShelf => "low-shelf",
            NodeKind::HighShelf => "high-shelf",
            NodeKind::HighPass => "high-pass",
            NodeKind::LowPass => "low-pass",
            NodeKind::Notch => "notch",
        }
    }

    pub fn from_key(key: &str) -> Option<NodeKind> {
        NodeKind::ALL.into_iter().find(|k| k.key() == key)
    }

    /// Whether the gain knob means anything to this shape. A high-pass at
    /// +6 dB is not a thing; the panel greys the knob rather than lying.
    pub fn has_gain(self) -> bool {
        matches!(
            self,
            NodeKind::Bell | NodeKind::LowShelf | NodeKind::HighShelf
        )
    }
}

/// One band, in physical units — what the designer and the curve display
/// speak. The knob-space twin is [`NodeParams`]; the mapping between them is
/// the consts at the top of this file and nothing else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    pub kind: NodeKind,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

// ── the coefficient designer ────────────────────────────────────────────────

/// One second-order section's coefficients, in f64 because they are DESIGN,
/// not audio: the matched solve subtracts near-equal quantities for
/// low-frequency nodes, and f32 there moves the pole by whole percent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl BiquadCoeffs {
    /// A wire: `H(z) = 1`. What a gain shape at 0 dB collapses to, so a
    /// parked handle costs its multiply-adds and changes nothing else.
    pub const IDENTITY: BiquadCoeffs = BiquadCoeffs {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// The exact digital squared magnitude at radian frequency `w` — the
    /// audio path's transfer function evaluated on the unit circle, no
    /// approximation. This is the arithmetic the curve display draws.
    pub fn mag2(&self, w: f64) -> f64 {
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = self.b1 * s1 + self.b2 * s2;
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = self.a1 * s1 + self.a2 * s2;
        (nr * nr + ni * ni) / (dr * dr + di * di).max(1.0e-300)
    }
}

impl Node {
    /// Design this node against a sample rate.
    ///
    /// Inputs are clamped here, not trusted: a hand-edited settings file or
    /// a NaN that slipped a mapping must produce a stable section, never a
    /// pole outside the circle. The frequency ceiling is 0.46·sr — close
    /// enough to keep 20 kHz honest in a 44.1 kHz stream, far enough from π
    /// that the matched solve's `φ(1−φ)` pivot stays conditioned and the
    /// bilinear `tan` stays finite.
    pub fn coeffs(&self, sample_rate: f64) -> BiquadCoeffs {
        let sr = if sample_rate.is_finite() {
            sample_rate.max(8_000.0)
        } else {
            44_100.0
        };
        let sane = |v: f32, lo: f64, hi: f64, or: f64| {
            let v = f64::from(v);
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                or
            }
        };
        let hz = sane(self.freq_hz, 5.0, 0.46 * sr, 1_000.0);
        let q = sane(self.q, 0.05, 40.0, 0.707);
        let gain_db = sane(self.gain_db, -30.0, 30.0, 0.0);
        let w0 = TAU * hz / sr;
        match self.kind {
            NodeKind::Bell | NodeKind::LowShelf | NodeKind::HighShelf => {
                matched(self.kind, w0, gain_db, q)
            }
            NodeKind::HighPass | NodeKind::LowPass | NodeKind::Notch => {
                rbj(self.kind, w0, q)
            }
        }
    }
}

/// The analog prototype's squared magnitude, `omega` in units of the node
/// frequency, `a = √G` per the RBJ convention (so a bell peaks at `a²`, a
/// shelf lands there). One function feeds both the matched designer's three
/// anchors and the test that holds the finished filter against it — if they
/// ever disagreed about what "the analog prototype" is, the match would be
/// to nothing.
fn analog_mag2(kind: NodeKind, omega: f64, a: f64, q: f64) -> f64 {
    let o2 = omega * omega;
    match kind {
        // H(s) = (s² + (a/q)s + 1) / (s² + s/(a·q) + 1)
        NodeKind::Bell => {
            let base = (1.0 - o2) * (1.0 - o2);
            (base + o2 * (a / q) * (a / q)) / (base + o2 / ((a * q) * (a * q)))
        }
        // H(s) = a·(s² + (√a/q)s + a) / (a·s² + (√a/q)s + 1)
        NodeKind::LowShelf => {
            let t = a * o2 / (q * q);
            a * a * ((a - o2) * (a - o2) + t) / ((1.0 - a * o2) * (1.0 - a * o2) + t)
        }
        // H(s) = a·(a·s² + (√a/q)s + 1) / (s² + (√a/q)s + a)
        NodeKind::HighShelf => {
            let t = a * o2 / (q * q);
            a * a * ((1.0 - a * o2) * (1.0 - a * o2) + t) / ((a - o2) * (a - o2) + t)
        }
        _ => 1.0,
    }
}

/// `|1 + a₁e^{-jω} + a₂e^{-j2ω}|²` as a quadratic in `φ = sin²(ω/2)` — the
/// identity from the module header, applied to a denominator.
fn den_mag2_phi(a1: f64, a2: f64, phi: f64) -> f64 {
    let c0 = (1.0 + a1 + a2) * (1.0 + a1 + a2);
    let c1 = -4.0 * (a1 + 4.0 * a2 + a1 * a2);
    let c2 = 16.0 * a2;
    c0 + c1 * phi + c2 * phi * phi
}

/// The matched z-transform of one analog pole pair: natural frequency `w`
/// (radians/sample), `qn = 1/(2Q)` the damping. Unconditionally stable —
/// `a₂ = e^{-2·qn·w}` cannot leave the unit circle.
fn mzt_pair(w: f64, qn: f64) -> (f64, f64) {
    let a2 = (-2.0 * qn * w).exp();
    let a1 = if qn <= 1.0 {
        -2.0 * (-qn * w).exp() * ((1.0 - qn * qn).sqrt() * w).cos()
    } else {
        // Overdamped: the pair has split onto the real axis and the cosine
        // becomes its hyperbolic twin. The cosh grows like e^{qn·w} and the
        // front factor shrinks like e^{-qn·w}, so the product stays near
        // unity; at the range's far corner the cosh alone reaches ~1e74,
        // still two hundred decades inside f64.
        -2.0 * (-qn * w).exp() * ((qn * qn - 1.0).sqrt() * w).cosh()
    };
    (a1, a2)
}

/// The Vicanek-matched bell and shelves. See the module header for the two
/// ideas; here is only the arithmetic.
fn matched(kind: NodeKind, w0: f64, gain_db: f64, q: f64) -> BiquadCoeffs {
    // 0 dB collapses to a wire exactly, which keeps "a handle at rest does
    // nothing" a bit-for-bit truth rather than an epsilon one.
    if gain_db.abs() < 1.0e-4 {
        return BiquadCoeffs::IDENTITY;
    }
    let a = 10.0_f64.powf(gain_db / 40.0);

    // The prototype's pole pair, per shape. The RBJ split puts a bell's
    // poles AT the node frequency with quality a·q (boost lowers their
    // damping, cut raises it); a shelf's poles sit a half-gain off the
    // corner — at ω₀/√a below it for the low shelf, ω₀·√a above for the
    // high — with the node's own Q. At an extreme of gain times frequency
    // the shelf pole can walk past Nyquist; it is pinned just inside, and
    // the numerator anchors below absorb the difference.
    let (wp, qp) = match kind {
        NodeKind::Bell => (w0, a * q),
        NodeKind::LowShelf => (w0 / a.sqrt(), q),
        NodeKind::HighShelf => (w0 * a.sqrt(), q),
        _ => unreachable!("only the gain shapes are matched"),
    };
    let (a1, a2) = mzt_pair(wp.min(0.98 * PI), 1.0 / (2.0 * qp));

    // The three anchors: what |B|² must be so that |B|²/|D|² equals the
    // analog magnitude at DC, at the node frequency, and at Nyquist. The
    // analog frequency corresponding to digital ω is Ω = ω/ω₀ — same hertz,
    // two rulers.
    let phi0 = (0.5 * w0).sin() * (0.5 * w0).sin();
    let r_dc = analog_mag2(kind, 0.0, a, q) * (1.0 + a1 + a2) * (1.0 + a1 + a2);
    let r_ny = analog_mag2(kind, PI / w0, a, q) * (1.0 - a1 + a2) * (1.0 - a1 + a2);
    let r_w0 = analog_mag2(kind, 1.0, a, q) * den_mag2_phi(a1, a2, phi0);

    // |B|² = B₀ + B₁φ + B₂φ²: B₀ is the DC anchor outright (φ=0), and the
    // other two anchors are two linear equations in B₁, B₂.
    let b_0 = r_dc;
    let b_1 = ((r_w0 - r_dc) - (r_ny - r_dc) * phi0 * phi0) / (phi0 * (1.0 - phi0));
    let b_2 = (r_ny - r_dc) - b_1;

    // Back from the φ-basis to coefficients. √B₀ = b₀+b₁+b₂ and
    // √(B₀+B₁+B₂) = b₀−b₁+b₂ (both positive: these shapes never invert),
    // which yields b₁ and the sum b₀+b₂; with the product b₀b₂ = B₂/16 the
    // last two are the roots of a quadratic. b₀ takes the larger root so
    // |b₂| < |b₀|, which puts the zeros inside the circle: minimum phase,
    // which for an EQ means the phase is exactly what the magnitude implies
    // and nothing extra. The radicand is clamped: at the far corners of the
    // range it can graze zero from below by rounding, and a NaN coefficient
    // is an infinite one by the time it reaches a feedback path.
    let sum = b_0.max(0.0).sqrt();
    let dif = r_ny.max(0.0).sqrt();
    let b1 = 0.5 * (sum - dif);
    let p = 0.5 * (sum + dif);
    let b0 = 0.5 * p + (0.25 * p * p - b_2 / 16.0).max(0.0).sqrt();
    let b2 = p - b0;
    BiquadCoeffs { b0, b1, b2, a1, a2 }
}

/// RBJ cookbook high-pass, low-pass and notch, at the node's Q. Bilinear,
/// so the corner is prewarped exact and the stopband cramps toward MORE
/// rejection — the direction nobody minds. See the module header for why
/// these three are not matched.
fn rbj(kind: NodeKind, w0: f64, q: f64) -> BiquadCoeffs {
    let (sn, cs) = w0.sin_cos();
    let alpha = sn / (2.0 * q);
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = match kind {
        NodeKind::HighPass => {
            let c = (1.0 + cs) / 2.0;
            (c, -2.0 * c, c)
        }
        NodeKind::LowPass => {
            let c = (1.0 - cs) / 2.0;
            (c, 2.0 * c, c)
        }
        NodeKind::Notch => (1.0, -2.0 * cs, 1.0),
        _ => unreachable!("the gain shapes go through the matched designer"),
    };
    BiquadCoeffs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: (-2.0 * cs) / a0,
        a2: (1.0 - alpha) / a0,
    }
}

// ── the curve for the display ───────────────────────────────────────────────

/// The exact digital magnitude of the whole cascade, in dB, at each asked
/// frequency — THE curve the display draws, produced by the same designer
/// the audio path runs so the two cannot drift apart. Notches genuinely
/// reach −∞ at centre; the floor at −120 dB keeps the painter out of
/// infinities without drawing anything a screen could distinguish.
pub fn response_db(nodes: &[Node], freqs_hz: &[f32], sample_rate: f32) -> Vec<f32> {
    let sr = if sample_rate.is_finite() && sample_rate >= 8_000.0 {
        f64::from(sample_rate)
    } else {
        44_100.0
    };
    let coeffs: Vec<BiquadCoeffs> = nodes.iter().map(|n| n.coeffs(sr)).collect();
    freqs_hz
        .iter()
        .map(|&f| {
            let w = (TAU * f64::from(f) / sr).clamp(0.0, PI);
            let mut db = 0.0;
            for c in &coeffs {
                db += 10.0 * c.mag2(w).max(1.0e-12).log10();
            }
            db as f32
        })
        .collect()
}

// ── knob space ──────────────────────────────────────────────────────────────

/// One band as the panel will hold it: everything 0..=1, mapped by the
/// consts at the top of this file. `on` is a switch rather than a knob
/// because a band out of circuit must cost nothing and ring nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeParams {
    pub on: bool,
    pub kind: NodeKind,
    /// Corner/centre across [`EQ_FREQ_HZ`], geometric.
    pub freq: f32,
    /// Cut to boost across ±[`EQ_GAIN_DB`]; 0.5 is exactly 0 dB.
    pub gain: f32,
    /// Width across [`EQ_Q`], geometric; [`EQ_Q_BUTTERWORTH`] is 1/√2.
    pub q: f32,
}

impl Default for NodeParams {
    fn default() -> Self {
        NodeParams {
            on: false,
            kind: NodeKind::Bell,
            freq: 0.5,
            gain: 0.5,
            q: EQ_Q_BUTTERWORTH,
        }
    }
}

impl NodeParams {
    /// Knob space to physical units. NaN lands on the neutral middle, same
    /// policy as `Params::sane` in the effects chain: a corrupt settings
    /// file must never reach a feedback path.
    pub fn node(&self) -> Node {
        let norm = |t: f32| if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.5 };
        let sweep = |range: (f32, f32), t: f32| range.0 * (range.1 / range.0).powf(norm(t));
        Node {
            kind: self.kind,
            freq_hz: sweep(EQ_FREQ_HZ, self.freq),
            gain_db: (norm(self.gain) * 2.0 - 1.0) * EQ_GAIN_DB,
            q: sweep(EQ_Q, self.q),
        }
    }
}

/// The whole panel. Default is the shipped sound: FLAT — every band off,
/// handles parked log-evenly across the width so the display opens looking
/// like the ruler it is, gains centred, widths at Butterworth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqParams {
    pub nodes: [NodeParams; MAX_NODES],
}

impl Default for EqParams {
    fn default() -> Self {
        let mut nodes = [NodeParams::default(); MAX_NODES];
        for (i, n) in nodes.iter_mut().enumerate() {
            n.freq = i as f32 / (MAX_NODES - 1) as f32;
        }
        EqParams { nodes }
    }
}

impl EqParams {
    /// The live bands in physical units, for the curve display. Allocates,
    /// so this is for the UI thread; the audio path maps slots in place.
    pub fn nodes(&self) -> Vec<Node> {
        self.nodes
            .iter()
            .filter(|n| n.on)
            .map(NodeParams::node)
            .collect()
    }
}

// ── the kernel ──────────────────────────────────────────────────────────────

/// One section's audio-rate coefficients. f32, per the house split: the
/// design math above is where precision buys accuracy; here it would buy
/// nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coef {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coef {
    const WIRE: Coef = Coef {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn from(c: &BiquadCoeffs) -> Coef {
        Coef {
            b0: c.b0 as f32,
            b1: c.b1 as f32,
            b2: c.b2 as f32,
            a1: c.a1 as f32,
            a2: c.a2 as f32,
        }
    }
}

/// One channel of one section: transposed direct form II, the form that
/// behaves when coefficients move under it, which here is what happens in a
/// band that is turned while it runs.
#[derive(Debug, Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

impl State {
    #[inline]
    fn run(&mut self, c: &Coef, x: f32) -> f32 {
        let y = c.b0 * x + self.z1;
        self.z1 = flush(c.b1 * x - c.a1 * y + self.z2);
        self.z2 = flush(c.b2 * x - c.a2 * y);
        y
    }
}

/// How many frames the EQ takes to go over to what it was asked for: ten
/// milliseconds at 48 kHz, what a pedal's knob takes (`builtin_fx::Knobs`).
const TRAVEL_FRAMES: u32 = 480;

/// How far a dial may have gone in one crossing for the band to be the same
/// one still: half an octave, or two and a half decibels.
const NEAR: f32 = 0.05;

/// Up to [`MAX_NODES`] sections in series, two channels of state each, at one
/// setting of the panel.
#[derive(Clone)]
struct Sections {
    /// A band out of circuit is a wire with nothing in it.
    coef: [Coef; MAX_NODES],
    state: [[State; 2]; MAX_NODES],
    /// In circuit, or on its way out of it.
    live: [bool; MAX_NODES],
}

impl Sections {
    const FLAT: Sections = Sections {
        coef: [Coef::WIRE; MAX_NODES],
        state: [[State { z1: 0.0, z2: 0.0 }; 2]; MAX_NODES],
        live: [false; MAX_NODES],
    };

    #[inline]
    fn run(&mut self, ch: usize, mut x: f32) -> f32 {
        for i in 0..MAX_NODES {
            if self.live[i] {
                x = self.state[i][ch].run(&self.coef[i], x);
            }
        }
        x
    }
}

/// The EQ: what is heard, and for as long as a band is on its way somewhere,
/// what it is going to.
///
/// # A band that moves
///
/// **The whole EQ goes over to another, both of them running**, in
/// [`TRAVEL_FRAMES`]. Coefficients put in whole were a step in the middle of a
/// wave, and a preset turns every band at once: a tick at each press of an
/// arrow under a held note. And a line from one set of coefficients to the
/// other is no way across either: a high-pass on its way to a wire has let
/// most of the bottom back in after one hundredth of the line, because what
/// holds it back is a thousandth part of a coefficient. Two filters that
/// each stand still, one fading into the other, have none of that, and neither
/// can ring up.
///
/// One crossing is finished before the next sets out, to wherever the panel is
/// by then. So a curve that moves a band at every block is followed at one
/// pace whatever the block's length, never more than two crossings behind.
pub struct EqKernel {
    sample_rate: f32,
    heard: Sections,
    next: Sections,
    /// How many frames are left of the crossing to `next`.
    left: u32,
    /// What the last sections were designed from, so an unmoved panel costs
    /// zero design work per block.
    cached: [NodeParams; MAX_NODES],
    designed: bool,
}

impl EqKernel {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = if sample_rate.is_finite() {
            sample_rate.max(8_000.0)
        } else {
            44_100.0
        };
        EqKernel {
            sample_rate,
            heard: Sections::FLAT,
            next: Sections::FLAT,
            left: 0,
            cached: [NodeParams::default(); MAX_NODES],
            designed: false,
        }
    }

    /// In place on an interleaved buffer; `channels` is the stride. Stereo
    /// only, same contract as `Effects::process`: the first two channels are
    /// filtered, anything past them is untouched, and fewer than two is not
    /// a thing to guess about.
    pub fn process(
        &mut self,
        buf: &mut [f32],
        frames: usize,
        channels: usize,
        params: &EqParams,
    ) {
        if channels < 2 {
            return;
        }
        if !self.designed {
            // The first block there is: nothing has been heard to go over from.
            self.designed = true;
            if self.design(params) {
                self.arrive();
            }
        }
        let mut sound = buf.chunks_exact_mut(channels).take(frames);
        loop {
            if self.left == 0 && self.design(params) {
                self.left = TRAVEL_FRAMES;
            }
            if self.left == 0 {
                // Nothing moves until the next block.
                for frame in sound {
                    for ch in 0..2 {
                        frame[ch] = self.heard.run(ch, frame[ch]);
                    }
                }
                return;
            }
            let Some(frame) = sound.next() else { return };
            self.left -= 1;
            // Slow at both ends, so that neither of them is a corner.
            let t = 1.0 - self.left as f32 / TRAVEL_FRAMES as f32;
            let w = t * t * (3.0 - 2.0 * t);
            for ch in 0..2 {
                let (was, is) = (self.heard.run(ch, frame[ch]), self.next.run(ch, frame[ch]));
                frame[ch] = was + (is - was) * w;
            }
            if self.left == 0 {
                self.arrive();
            }
        }
    }

    /// `next`, from what is heard and with every band that has moved designed
    /// anew. Answers whether one has.
    ///
    /// A band that a curve or a hand turns keeps what is in its registers, or
    /// a narrow one would never have the time to ring up while it moves. One
    /// that has jumped ([`NEAR`]), or was out, starts with nothing in them:
    /// what one filter has in there can be hundreds of times too much for
    /// another.
    fn design(&mut self, params: &EqParams) -> bool {
        if params.nodes == self.cached {
            return false;
        }
        let mut moved = false;
        for i in 0..MAX_NODES {
            let (want, had) = (params.nodes[i], self.cached[i]);
            self.cached[i] = want;
            // A band that is off and stays off is a handle somebody parks.
            if want == had || !(want.on || had.on) {
                continue;
            }
            if !moved {
                self.next = self.heard.clone();
                moved = true;
            }
            self.next.live[i] = want.on;
            self.next.coef[i] = if want.on {
                Coef::from(&want.node().coeffs(f64::from(self.sample_rate)))
            } else {
                Coef::WIRE
            };
            let near = |a: f32, b: f32| (a - b).abs() < NEAR;
            let turned = want.on
                && had.on
                && want.kind == had.kind
                && near(want.freq, had.freq)
                && near(want.gain, had.gain)
                && near(want.q, had.q);
            if !turned {
                // Nor may the tail of one that is out sit in there, waiting
                // for the band to be switched back on half an hour later.
                self.next.state[i] = [State::default(); 2];
            }
        }
        moved
    }

    fn arrive(&mut self) {
        self.left = 0;
        self.heard = self.next.clone();
    }

    /// Empty every section's delay registers. Coefficients stay, wherever the
    /// bands were going: a cleared EQ is silent, not flat.
    pub fn clear(&mut self) {
        if self.left > 0 {
            self.arrive();
        }
        self.heard.state = Sections::FLAT.state;
    }
}

// ── proof ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// The RBJ cookbook peaking EQ, bilinear — built here ONLY to hold up
    /// next to the matched section and show the cramping the module header
    /// claims. It must derive from the same analog prototype
    /// (`analog_mag2(Bell, ..)`) or the comparison compares nothing.
    fn rbj_bell(w0: f64, gain_db: f64, q: f64) -> BiquadCoeffs {
        let a = 10.0_f64.powf(gain_db / 40.0);
        let (sn, cs) = w0.sin_cos();
        let alpha = sn / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        BiquadCoeffs {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cs) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cs) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    /// **A band goes to where it was put, and is there to the bit**: the
    /// coefficients are the ones a fresh EQ is given, also when the handle was
    /// sent somewhere else on the way; and one that was switched off is out of
    /// circuit with nothing left in it, so that what goes in comes out.
    ///
    /// Undone (`arrive` at once in `process`), it is there at once; with the
    /// registers of a band that goes out left as they are, they are not empty.
    #[test]
    fn a_band_arrives_where_it_was_put_and_leaves_nothing_behind() {
        let mut to = EqParams::default();
        to.nodes[1] = band(NodeKind::Bell, 300.0, -9.0, 4.0);
        to.nodes[4] = band(NodeKind::HighPass, 90.0, 0.0, 0.7);
        let tone = |n: usize| -> Vec<f32> {
            (0..n).flat_map(|i| [0.3 * (i as f32 * 0.05).sin(), 0.3 * (i as f32 * 0.03).cos()]).collect()
        };
        let mut kernel = EqKernel::new(48_000.0);
        let mut buf = tone(256);
        kernel.process(&mut buf, 256, 2, &EqParams::default());
        assert_eq!(buf, tone(256), "a flat EQ is not a wire");
        // Halfway there it is sent somewhere else.
        let mut far = to;
        far.nodes[1].gain = 1.0;
        far.nodes[2] = band(NodeKind::Notch, 1_000.0, 0.0, 9.0);
        kernel.process(&mut tone(240), 240, 2, &far);
        assert!(kernel.left > 0, "it was there at once");
        kernel.process(&mut tone(2 * TRAVEL_FRAMES as usize), 2 * TRAVEL_FRAMES as usize, 2, &to);
        let mut fresh = EqKernel::new(48_000.0);
        fresh.process(&mut tone(1), 1, 2, &to);
        assert_eq!((kernel.heard.coef, kernel.heard.live, kernel.left), (fresh.heard.coef, fresh.heard.live, 0));
        // And out again.
        kernel.process(&mut tone(1_000), 1_000, 2, &EqParams::default());
        assert!(kernel.heard.state.iter().flatten().all(|s| s.z1 == 0.0 && s.z2 == 0.0));
        assert_eq!(kernel.heard.live, [false; MAX_NODES]);
        let mut buf = tone(256);
        kernel.process(&mut buf, 256, 2, &EqParams::default());
        assert_eq!(buf, tone(256), "a band that is out is still heard");
    }

    /// **However a hand or a curve throws the handles about, it does not run
    /// away**: one band sent every 64 frames from one end of every dial to
    /// another, all six shapes, never louder than twice the most that any
    /// setting of the last thirty milliseconds lifts a tone. Some lift one a
    /// great deal: a shelf of 24 dB at the narrowest rings 51 dB over.
    ///
    /// Measured: 1.02 times. Undone (a band that jumped keeping its registers),
    /// 11 times.
    #[test]
    fn handles_thrown_about_do_not_run_away() {
        let mut dice = 0x51_u32;
        let mut roll = move |n: u32| {
            dice ^= dice << 13;
            dice ^= dice >> 17;
            dice ^= dice << 5;
            dice % n
        };
        let tones: Vec<f32> = (0..400).map(|k| 20.0 * 1_000.0_f32.powf(k as f32 / 399.0)).collect();
        let mut worst = 0.0_f32;
        for _ in 0..12 {
            let mut kernel = EqKernel::new(48_000.0);
            // What each of the last settings lifts at most: two crossings of
            // them, and the one that was there before.
            let mut lifts = vec![1.0_f32; 24];
            for block in 0..400 {
                let ends = [0.0, 0.5, 1.0];
                let mut params = EqParams::default();
                params.nodes[0] = NodeParams {
                    on: roll(4) > 0,
                    kind: NodeKind::ALL[roll(6) as usize],
                    freq: roll(1_000) as f32 / 999.0,
                    gain: ends[roll(3) as usize],
                    q: ends[roll(3) as usize],
                };
                let on = params.nodes();
                let mut near = tones.clone();
                near.extend(on.iter().flat_map(|n| [0.25, 0.5, 0.97, 1.0, 1.03, 2.0, 4.0].map(|by| (n.freq_hz * by).min(22_000.0))));
                let most = response_db(&on, &near, 48_000.0).into_iter().fold(0.0_f32, f32::max);
                lifts.remove(0);
                lifts.push(10.0_f32.powf(most / 20.0));
                let mut buf: Vec<f32> = (0..64)
                    .flat_map(|i| {
                        let v = 0.1 * ((block * 64 + i) as f32 * 0.03).sin();
                        [v, -v]
                    })
                    .collect();
                kernel.process(&mut buf, 64, 2, &params);
                let loud = buf.iter().fold(0.0_f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { f32::INFINITY });
                worst = worst.max(loud / (0.1 * lifts.iter().fold(1.0_f32, |m, v| m.max(*v))));
            }
        }
        println!("thrown about, {worst:.2} times what the settings lift");
        assert!(worst < 2.0, "it came to {worst:.1} times what the settings lift");
    }

    /// **A curve that moves a narrow band does not take its lift away**: 60 Hz
    /// under a bell of 12 dB there whose Gain is nudged at every block comes
    /// out as loud as under one that stands still, at every block length.
    ///
    /// Undone (every band that moves starting with empty registers), 3.5 dB are
    /// left of the 12 at 32 frames a block.
    #[test]
    fn a_narrow_band_on_a_curve_keeps_its_lift() {
        let lift = |frames: usize, nudge: f32| {
            let mut kernel = EqKernel::new(48_000.0);
            let mut heard: Vec<f32> = Vec::new();
            for block in 0..96_000 / frames {
                let mut params = EqParams::default();
                params.nodes[0] = band(NodeKind::Bell, 60.0, 12.0, 6.0);
                params.nodes[0].gain += nudge * (block % 2) as f32;
                let mut buf: Vec<f32> = (0..frames)
                    .flat_map(|i| {
                        let v = 0.1 * (std::f32::consts::TAU * 60.0 * ((block * frames + i) % 800) as f32 / 48_000.0).sin();
                        [v, v]
                    })
                    .collect();
                kernel.process(&mut buf, frames, 2, &params);
                heard.extend(buf.iter().step_by(2));
            }
            20.0 * (heard[48_000..].iter().fold(0.0_f32, |m, v| m.max(v.abs())) / 0.1).log10()
        };
        for frames in [32, 480, 1_024] {
            let (stands, moves) = (lift(frames, 0.0), lift(frames, 0.002));
            println!("{frames} frames a block: {stands:.2} dB standing, {moves:.2} on a curve");
            assert!((stands - 12.0).abs() < 0.1 && (moves - stands).abs() < 0.3, "{frames}: {stands:.2} and {moves:.2}");
        }
    }

    /// Knob position that lands the geometric sweep on a wanted physical
    /// value — the tests speak hertz and dB, the kernel speaks 0..=1.
    fn t_of(range: (f32, f32), v: f32) -> f32 {
        (v / range.0).ln() / (range.1 / range.0).ln()
    }

    fn band(kind: NodeKind, hz: f32, gain_db: f32, q: f32) -> NodeParams {
        NodeParams {
            on: true,
            kind,
            freq: t_of(EQ_FREQ_HZ, hz),
            gain: gain_db / (2.0 * EQ_GAIN_DB) + 0.5,
            q: t_of(EQ_Q, q),
        }
    }

    /// A log-spaced frequency grid, endpoints included.
    fn grid(lo: f64, hi: f64, n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| lo * (hi / lo).powf(i as f64 / (n - 1) as f64))
            .collect()
    }

    /// The house noise source: xorshift, uniform in ±amp.
    fn noise(seed: &mut u32, amp: f32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed as f32 / u32::MAX as f32 - 0.5) * 2.0 * amp
    }

    #[test]
    fn a_matched_bell_tracks_the_analog_curve_where_rbj_visibly_cramps() {
        // The hostile case from the module header: +12 dB, Q=4, 10 kHz,
        // 44.1 kHz — high enough that the top of the skirt lives against
        // Nyquist, narrow enough that the fold is not hidden by width.
        let sr = 44_100.0_f64;
        let f0 = 10_000.0_f64;
        let (gain_db, q) = (12.0_f64, 4.0_f64);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let node = Node {
            kind: NodeKind::Bell,
            freq_hz: f0 as f32,
            gain_db: gain_db as f32,
            q: q as f32,
        };
        let matched = node.coeffs(sr);
        let rbj = rbj_bell(TAU * f0 / sr, gain_db, q);

        let mut worst_matched = 0.0_f64;
        let mut worst_rbj = 0.0_f64;
        for f in grid(200.0, 0.45 * sr, 400) {
            let w = TAU * f / sr;
            let analog = 10.0 * analog_mag2(NodeKind::Bell, f / f0, a, q).log10();
            let m = 10.0 * matched.mag2(w).log10() - analog;
            let r = 10.0 * rbj.mag2(w).log10() - analog;
            worst_matched = worst_matched.max(m.abs());
            worst_rbj = worst_rbj.max(r.abs());
        }
        assert!(
            worst_matched <= 0.35,
            "matched bell strays {worst_matched:.3} dB from the analog prototype"
        );
        assert!(
            worst_rbj > 1.0,
            "RBJ only strayed {worst_rbj:.3} dB — the hostile case is not hostile"
        );
    }

    #[test]
    fn the_default_settings_pass_audio_bit_for_bit() {
        let mut k = EqKernel::new(48_000.0);
        let mut seed = 0x1234_5678_u32;
        let frames = 2_048;
        let mut buf: Vec<f32> = (0..frames * 2).map(|_| noise(&mut seed, 0.5)).collect();
        let before = buf.clone();

        // Flat two ways: every band off (the shipped default), and every
        // band ON at 0 dB — the gain shapes collapse to a wire exactly, so
        // both must be the identity down to the bit. HP/LP/notch have no
        // 0 dB to collapse to and are deliberately absent from the second
        // half.
        k.process(&mut buf, frames, 2, &EqParams::default());
        assert_eq!(buf, before, "all-off is not a bit-exact null");

        let mut p = EqParams::default();
        for (i, n) in p.nodes.iter_mut().enumerate() {
            n.on = true;
            n.kind = [NodeKind::Bell, NodeKind::LowShelf, NodeKind::HighShelf][i % 3];
            n.gain = 0.5;
        }
        k.process(&mut buf, frames, 2, &p);
        assert_eq!(buf, before, "eight live bands at 0 dB are not a wire");
    }

    #[test]
    fn no_setting_the_panel_can_reach_makes_it_explode() {
        // Every shape at every corner of every knob, including both band
        // edges, Q from 0.1 to 24 and the full ±24 dB — plus a NaN, which a
        // hand-edited settings file can always supply. Amplitude in is
        // 0.05; the largest honest single-band gain is a Q=24 SHELF at full
        // boost, whose pole-pair resonance rides on top of the shelf's own
        // step — +52.8 dB by direct evaluation of |H| — so the cap sits at
        // +62 dB over the input. Past that is not equalization, it is a
        // pole outside the circle; a genuinely unstable section blows
        // through the finite check within a block anyway.
        for sr in [44_100.0_f32, 96_000.0] {
            for kind in NodeKind::ALL {
                for freq in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
                    for gain in [0.0_f32, 0.5, 1.0] {
                        for q in [0.0_f32, 0.5, 1.0] {
                            let mut p = EqParams::default();
                            p.nodes[0] = NodeParams {
                                on: true,
                                kind,
                                freq,
                                gain,
                                q,
                            };
                            let mut k = EqKernel::new(sr);
                            let mut seed = 0x9E37_79B9_u32;
                            for _ in 0..2 {
                                let frames = 512;
                                let mut buf: Vec<f32> =
                                    (0..frames * 2).map(|_| noise(&mut seed, 0.05)).collect();
                                k.process(&mut buf, frames, 2, &p);
                                for v in &buf {
                                    assert!(
                                        v.is_finite() && v.abs() <= 64.0,
                                        "{kind:?} f={freq} g={gain} q={q} at {sr} Hz \
                                         produced {v}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // The corrupt-file case: NaN in every knob must design to something
        // stable, per the sane() policy in NodeParams::node.
        let mut p = EqParams::default();
        p.nodes[0] = NodeParams {
            on: true,
            kind: NodeKind::Bell,
            freq: f32::NAN,
            gain: f32::NAN,
            q: f32::NAN,
        };
        let mut k = EqKernel::new(48_000.0);
        let mut buf = vec![0.25_f32; 1_024];
        k.process(&mut buf, 512, 2, &p);
        assert!(buf.iter().all(|v| v.is_finite()), "NaN knobs reached the audio");

        // All eight bands at once, boosts and cuts alternating at full
        // reach and full Q. This is not a sound anybody should make; the
        // assertion is stability, not taste — bounded output from a bounded
        // input, forever finite.
        let mut p = EqParams::default();
        let kinds = [
            NodeKind::HighPass,
            NodeKind::Bell,
            NodeKind::Bell,
            NodeKind::Notch,
            NodeKind::Bell,
            NodeKind::Bell,
            NodeKind::LowShelf,
            NodeKind::HighShelf,
        ];
        for (i, n) in p.nodes.iter_mut().enumerate() {
            n.on = true;
            n.kind = kinds[i];
            n.gain = if i % 2 == 0 { 1.0 } else { 0.0 };
            n.q = 1.0;
        }
        let mut k = EqKernel::new(48_000.0);
        let mut seed = 0x0BAD_CAFE_u32;
        for _ in 0..8 {
            let frames = 512;
            let mut buf: Vec<f32> = (0..frames * 2).map(|_| noise(&mut seed, 0.05)).collect();
            k.process(&mut buf, frames, 2, &p);
            for v in &buf {
                assert!(v.is_finite() && v.abs() < 256.0, "the stacked panel diverged: {v}");
            }
        }
    }

    #[test]
    fn the_curve_reads_the_same_at_every_sample_rate() {
        // The matched shapes' whole promise: the drawn curve belongs to the
        // node, not to the stream it happens to run in. RBJ high/low-pass
        // keep their bilinear stopband cramping BY DESIGN, so they appear
        // here only where the audible band leaves them identical: a
        // high-pass at the bottom of the band and a notch in the middle.
        let sets: [&[Node]; 3] = [
            &[
                Node { kind: NodeKind::Bell, freq_hz: 10_000.0, gain_db: 12.0, q: 4.0 },
                Node { kind: NodeKind::Bell, freq_hz: 200.0, gain_db: 6.0, q: 1.0 },
            ],
            &[
                Node { kind: NodeKind::LowShelf, freq_hz: 120.0, gain_db: 9.0, q: 0.9 },
                Node { kind: NodeKind::HighShelf, freq_hz: 8_000.0, gain_db: -6.0, q: 0.8 },
            ],
            &[
                Node { kind: NodeKind::HighPass, freq_hz: 60.0, gain_db: 0.0, q: 0.707 },
                Node { kind: NodeKind::Notch, freq_hz: 1_000.0, gain_db: 0.0, q: 8.0 },
                Node { kind: NodeKind::Bell, freq_hz: 3_000.0, gain_db: -9.0, q: 2.5 },
            ],
        ];
        let freqs: Vec<f32> = grid(40.0, 15_000.0, 160).iter().map(|&f| f as f32).collect();
        for (si, set) in sets.iter().enumerate() {
            let r44 = response_db(set, &freqs, 44_100.0);
            let r48 = response_db(set, &freqs, 48_000.0);
            let r96 = response_db(set, &freqs, 96_000.0);
            for i in 0..freqs.len() {
                for (other, name) in [(r48[i], "48k"), (r96[i], "96k")] {
                    let d = (r44[i] - other).abs();
                    assert!(
                        d <= 0.25,
                        "set {si} at {:.0} Hz: 44.1k and {name} disagree by {d:.3} dB",
                        freqs[i]
                    );
                }
            }
        }
    }

    /// Push a steady sine through the kernel and read its gain by
    /// projection onto the quadrature pair at the same frequency — with the
    /// frequency snapped to a whole number of cycles per window, the
    /// projection is an exact single-bin DFT and there is no leakage to
    /// argue with. Returns (frequency actually used, measured dB).
    fn sine_through(np: NodeParams, hz: f64, sr: f32) -> (f32, f64) {
        let n = 16_384_usize;
        let srf = f64::from(sr);
        let f = (hz * n as f64 / srf).round().max(1.0) * srf / n as f64;
        let step = TAU * f / srf;
        let amp = 0.25_f64;

        let mut k = EqKernel::new(sr);
        let mut p = EqParams::default();
        p.nodes[0] = np;
        // Two windows of warm-up: the narrowest band under test settles in
        // milliseconds, this is hundreds of them.
        let total = n * 3;
        let mut buf = vec![0.0_f32; total * 2];
        for i in 0..total {
            let s = ((step * i as f64).sin() * amp) as f32;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
        }
        k.process(&mut buf, total, 2, &p);

        let (mut re, mut im) = (0.0_f64, 0.0_f64);
        for i in total - n..total {
            let ph = step * i as f64;
            let v = f64::from(buf[i * 2]);
            re += v * ph.cos();
            im += v * ph.sin();
        }
        let out = 2.0 * (re * re + im * im).sqrt() / n as f64;
        (f as f32, 20.0 * (out / amp).log10())
    }

    #[test]
    fn the_curve_the_display_draws_is_the_gain_the_audio_gets() {
        // Several (band, probe frequency) pairs, spread across shapes and
        // across the band: the drawn curve and a measured sine must agree.
        // This is the whole point of sharing one designer between the two
        // paths, and it also bounds what the f32 cast of the coefficients
        // costs where it is priced.
        let cases: [(NodeParams, f64); 6] = [
            (band(NodeKind::Bell, 1_000.0, 6.0, 1.0), 1_000.0),
            (band(NodeKind::Bell, 3_000.0, -12.0, 4.0), 3_000.0),
            (band(NodeKind::LowShelf, 150.0, 9.0, 0.707), 90.0),
            (band(NodeKind::HighShelf, 8_000.0, -6.0, 0.707), 12_000.0),
            (band(NodeKind::LowPass, 2_000.0, 0.0, 0.707), 4_000.0),
            (band(NodeKind::HighPass, 100.0, 0.0, 2.0), 100.0),
        ];
        for (np, hz) in cases {
            let sr = 48_000.0_f32;
            let (f, measured) = sine_through(np, hz, sr);
            let drawn = f64::from(response_db(&[np.node()], &[f], sr)[0]);
            let d = (measured - drawn).abs();
            assert!(
                d <= 0.2,
                "{:?} probed at {f:.0} Hz: display says {drawn:.3} dB, audio measures \
                 {measured:.3} dB",
                np.kind
            );
        }
    }

    #[test]
    fn clear_leaves_no_tail_behind() {
        // Ring a resonant band hard, clear, and the very next silent block
        // must come back all zeros — not decaying, GONE.
        let mut k = EqKernel::new(48_000.0);
        let mut p = EqParams::default();
        p.nodes[0] = band(NodeKind::Bell, 1_000.0, 24.0, 24.0);
        let mut seed = 0xDEAD_BEEF_u32;
        let frames = 1_024;
        let mut buf: Vec<f32> = (0..frames * 2).map(|_| noise(&mut seed, 0.25)).collect();
        k.process(&mut buf, frames, 2, &p);
        k.clear();
        let mut silent = vec![0.0_f32; frames * 2];
        k.process(&mut silent, frames, 2, &p);
        assert!(silent.iter().all(|&v| v == 0.0), "a cleared EQ still rang");
    }

    /// The frames in one turn of a 1 kHz tone, exactly.
    const PERIOD: usize = 48;

    /// A 1 kHz tone through one band that `at` moves every 800 frames, from 0
    /// to 1 in 128 steps: what comes out, left side, from the first step on.
    /// With `at_once` each setting is there from one sample to the next.
    fn swept(at_once: bool, at: impl Fn(f32) -> NodeParams) -> Vec<f32> {
        let mut k = EqKernel::new(48_000.0);
        let mut p = EqParams::default();
        let (mut out, mut n) = (Vec::new(), 0usize);
        for tick in 0..8 + 128 + 8usize {
            p.nodes[0] = at(tick.saturating_sub(8).min(127) as f32 / 127.0);
            // As the desk calls it: blocks, and not a tick at once.
            for frames in [512, 288] {
                let mut buf: Vec<f32> = (0..frames)
                    .flat_map(|_| {
                        n += 1;
                        [0.5 * (TAU as f32 * (n % PERIOD) as f32 / PERIOD as f32).sin(); 2]
                    })
                    .collect();
                if at_once && k.design(&p) {
                    k.arrive();
                }
                k.process(&mut buf, frames, 2, &p);
                if tick >= 8 {
                    out.extend(buf.chunks_exact(2).map(|f| f[0]));
                }
            }
        }
        out
    }

    /// **The kinks in a sound that should have none.** What each period adds
    /// to the one before, which is nothing for a tone and little for a tone
    /// that swells, and the largest fourth difference of that, which a slow
    /// curve all but vanishes in and a corner does not.
    fn kinks(x: &[f32]) -> f64 {
        let mut d: Vec<f64> = x.iter().zip(&x[PERIOD..]).map(|(a, b)| f64::from(*b) - f64::from(*a)).collect();
        for _ in 0..4 {
            d = d.windows(2).map(|w| w[1] - w[0]).collect();
        }
        d.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    /// **A band swept by the 128 steps of a MIDI knob bends the sound and
    /// does not nick it**: its gain, its frequency, and a filter's corner.
    ///
    /// Bites: with the new setting taken at once the gain nicked 2.9e-3 and not 8.6e-6, and with a straight fade 4.7e-4.
    #[test]
    fn a_swept_band_does_not_nick_the_sound() {
        type Knob = fn(f32) -> NodeParams;
        let knobs: [(&str, Knob); 3] = [
            ("gain", |t| band(NodeKind::Bell, 1_000.0, t * 36.0 - 18.0, 2.0)),
            ("frequency", |t| band(NodeKind::Bell, 300.0 * 10.0f32.powf(t), 12.0, 4.0)),
            ("corner", |t| band(NodeKind::LowPass, 8_000.0 * 0.05f32.powf(t), 0.0, 0.707)),
        ];
        for (what, knob) in knobs {
            let (was, is) = (kinks(&swept(true, knob)), kinks(&swept(false, knob)));
            println!("{what}: {was:.2e} jumped, {is:.2e} faded");
            assert!(is * 20.0 < was, "{what}: a nick of {is}, where it was {was}");
        }
    }

    /// **A band that was moved is afterwards the band it was moved to**, bit
    /// for bit, and one that was taken out is a wire. Of the settings that
    /// came during a fade only the last is taken up.
    ///
    /// Bites: with a setting let into a running fade, 700 Hz was taken up in the middle.
    #[test]
    fn a_band_comes_to_rest_exactly_where_it_was_moved() {
        let mut seed = 0x0BAD_CAFE_u32;
        let mut input = |frames: usize| -> Vec<f32> { (0..frames * 2).map(|_| noise(&mut seed, 0.3)).collect() };
        let at = |hz: f32| {
            let mut p = EqParams::default();
            p.nodes[2] = band(NodeKind::Bell, hz, 9.0, 1.0);
            p
        };
        let mut k = EqKernel::new(48_000.0);
        for p in [at(300.0), at(500.0), at(700.0), at(900.0)] {
            k.process(&mut input(128), 128, 2, &p);
        }
        assert_eq!(k.cached[2], at(500.0).nodes[2], "a setting broke into a running fade");
        for _ in 0..12 {
            k.process(&mut input(128), 128, 2, &at(900.0));
        }
        assert!(k.left == 0, "it is still fading");
        // The registers of the two have different pasts, so both start anew.
        k.clear();
        let mut fresh = EqKernel::new(48_000.0);
        let dry = input(512);
        let (mut a, mut b) = (dry.clone(), dry.clone());
        k.process(&mut a, 512, 2, &at(900.0));
        fresh.process(&mut b, 512, 2, &at(900.0));
        assert_eq!(a, b, "what is left of the move is in the sound");

        for _ in 0..4 {
            k.process(&mut input(128), 128, 2, &EqParams::default());
        }
        assert!(!k.heard.live[2], "a band out of circuit still runs");
        let mut wire = dry.clone();
        k.process(&mut wire, 512, 2, &EqParams::default());
        assert_eq!(wire, dry);
    }

    #[test]
    fn the_q_knobs_resting_place_is_butterworth() {
        let q = NodeParams { q: EQ_Q_BUTTERWORTH, ..NodeParams::default() }.node().q;
        assert!(
            (q - std::f32::consts::FRAC_1_SQRT_2).abs() < 1.0e-3,
            "the documented default position maps to Q = {q}, not 1/√2"
        );
    }

    #[test]
    fn every_kind_survives_the_settings_round_trip() {
        for kind in NodeKind::ALL {
            assert_eq!(NodeKind::from_key(kind.key()), Some(kind));
        }
    }

    #[test]
    fn a_third_channel_is_left_alone() {
        // Same contract as Effects::process: stride past the stereo pair
        // belongs to somebody else.
        let mut k = EqKernel::new(48_000.0);
        let mut p = EqParams::default();
        p.nodes[0] = band(NodeKind::Bell, 1_000.0, 12.0, 2.0);
        let frames = 256;
        let mut buf = vec![0.0_f32; frames * 3];
        for f in 0..frames {
            buf[f * 3] = 0.5;
            buf[f * 3 + 1] = 0.5;
            buf[f * 3 + 2] = 0.5;
        }
        k.process(&mut buf, frames, 3, &p);
        assert!(
            (0..frames).all(|f| buf[f * 3 + 2] == 0.5),
            "the third channel was touched"
        );
    }
}
