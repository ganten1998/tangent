//! Valves, solved once and played from tables: the small triodes, the
//! long-tailed pair and the push-pull beam tetrodes of the amp.
//!
//! # What is solved, and what is left running
//!
//! A valve on its load line is memoryless, so everything about it that is a
//! curve is solved here, before any audio, against the published plate
//! equations: the plate current against the grid's drive with the load
//! resistor in the loop, the grid's own current once it is driven positive,
//! the inverter's two outputs, the pair's combined current with the feedback
//! winding closed round it. What is NOT memoryless is what an amp breathes
//! with, and it stays running, one state each: the cathode capacitor's
//! charge, the coupling capacitor's charge, the supply. The curves are read
//! per sample and those states move the point they are read at.
//!
//! # The equations
//!
//! Plate currents are the published phenomenological model of N. Koren
//! ("Improved vacuum tube models for SPICE simulations", 1996), with the
//! parameter sets printed there: a high-mu twin triode for the gain stages, a
//! medium-mu one for the inverter, a 30 W beam tetrode for the pair. The grid
//! current is the smoothed power law of Dempwolf and Zoelzer ("A
//! physically-motivated triode model for circuit simulations", DAFx 2011).
//! Component values are read off published schematics of mid-1960s American
//! combos.
//!
//! # The tables
//!
//! Every curve is a run of cells, each holding its own cubic, laid so that
//! the resting point falls exactly on the edge of one and the curve is
//! exactly zero there: silence in is silence out, to the bit. A cubic rather
//! than a straight line because the straight line's corners are distortion of
//! their own: a quiet note crossing one corner makes high harmonics the valve
//! never made.

use std::sync::{Mutex, OnceLock, PoisonError};

/// A left and right pair, worked together: every filter in the amp runs both
/// channels through the same arithmetic in step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Two(pub(crate) [f64; 2]);

impl Two {
    pub(crate) const ZERO: Two = Two([0.0; 2]);

    #[inline(always)]
    pub(crate) fn both(v: f64) -> Self {
        Two([v, v])
    }

    #[inline(always)]
    pub(crate) fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Two([f(self.0[0]), f(self.0[1])])
    }

    /// The larger of the two magnitudes.
    #[inline(always)]
    pub(crate) fn peak(self) -> f64 {
        self.0[0].abs().max(self.0[1].abs())
    }

    /// A state worth nothing is nothing: a decay must reach an exact zero
    /// rather than crawl through the denormals.
    #[inline(always)]
    pub(crate) fn flush(&mut self) {
        for v in &mut self.0 {
            if v.abs() < 1.0e-30 {
                *v = 0.0;
            }
        }
    }
}

impl Two {
    /// `self * k + c`.
    #[inline(always)]
    pub(crate) fn mla(self, k: Two, c: Two) -> Two {
        Two([mla(self.0[0], k.0[0], c.0[0]), mla(self.0[1], k.0[1], c.0[1])])
    }
}

impl std::ops::Add for Two {
    type Output = Two;
    #[inline(always)]
    fn add(self, o: Two) -> Two {
        Two([self.0[0] + o.0[0], self.0[1] + o.0[1]])
    }
}

impl std::ops::Sub for Two {
    type Output = Two;
    #[inline(always)]
    fn sub(self, o: Two) -> Two {
        Two([self.0[0] - o.0[0], self.0[1] - o.0[1]])
    }
}

impl std::ops::Mul for Two {
    type Output = Two;
    #[inline(always)]
    fn mul(self, o: Two) -> Two {
        Two([self.0[0] * o.0[0], self.0[1] * o.0[1]])
    }
}

impl std::ops::Mul<f64> for Two {
    type Output = Two;
    #[inline(always)]
    fn mul(self, k: f64) -> Two {
        Two([self.0[0] * k, self.0[1] * k])
    }
}

impl std::ops::AddAssign for Two {
    #[inline(always)]
    fn add_assign(&mut self, o: Two) {
        *self = *self + o;
    }
}

// ── the plate equations ─────────────────────────────────────────────────────

/// `ln(1 + e^x)` without the overflow.
fn softplus(x: f64) -> f64 {
    if x > 40.0 {
        x
    } else {
        x.exp().ln_1p()
    }
}

/// One triode's published parameters.
#[derive(Clone, Copy)]
struct Triode {
    mu: f64,
    ex: f64,
    kg1: f64,
    kp: f64,
    kvb: f64,
}

/// The high-mu twin triode of every gain stage.
const HIGH_MU: Triode = Triode { mu: 100.0, ex: 1.4, kg1: 1060.0, kp: 600.0, kvb: 300.0 };

/// The medium-mu twin triode of the phase inverter.
const MEDIUM_MU: Triode = Triode { mu: 60.0, ex: 1.35, kg1: 460.0, kp: 300.0, kvb: 300.0 };

impl Triode {
    /// Plate current in amperes at a grid and a plate voltage, both from the
    /// cathode.
    fn plate(&self, vg: f64, vp: f64) -> f64 {
        if vp <= 0.0 {
            return 0.0;
        }
        let e = vp / self.kp * softplus(self.kp * (1.0 / self.mu + vg / (self.kvb + vp * vp).sqrt()));
        2.0 * e.powf(self.ex) / self.kg1
    }

    /// The plate current on a load line: `supply` volts above the cathode
    /// through `load` ohms. Bisected, because the current falls as the plate
    /// does and there is exactly one crossing.
    fn on_load(&self, vg: f64, supply: f64, load: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, supply / load);
        for _ in 0..44 {
            let mid = 0.5 * (lo + hi);
            if self.plate(vg, supply - mid * load) > mid {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }
}

/// The grid's own current, amperes, at a grid voltage from the cathode: the
/// published smoothed power law with the values of one measured high-mu
/// triode. Nothing below about -0.5 V, a couple of kilohms above zero.
fn grid_current(vg: f64) -> f64 {
    const G: f64 = 6.177e-4;
    const C: f64 = 9.901;
    const XI: f64 = 1.314;
    G * (softplus(C * vg) / C).powf(XI)
}

/// The beam tetrode of the output pair: plate current with the plate well
/// above its knee (the knee is [`KNEE_VOLTS`], applied to the pair's output
/// voltage instead), at a grid and a screen voltage.
fn beam_current(vg: f64, screen: f64) -> f64 {
    const MU: f64 = 8.7;
    const EX: f64 = 1.35;
    const KG1: f64 = 1460.0;
    const KP: f64 = 48.0;
    let e = screen / KP * softplus(KP * (1.0 / MU + vg / screen));
    // The model's `atan(vp / kvb)` is a quarter turn up here.
    std::f64::consts::PI * e.powf(EX) / KG1
}

/// How many grid volts one screen volt is worth in the tetrode: its published
/// screen amplification factor. It is what turns a sagging supply into a
/// colder bias.
const BEAM_SCREEN_MU: f64 = 8.7;

/// The tetrode's published knee constant, volts.
const KNEE_VOLTS: f64 = 12.0;

// ── a curve in cells ────────────────────────────────────────────────────────

/// `a * b + c`, as the one instruction it is where the machine has it. The
/// loops here wait on themselves, so what they cost is how long one step
/// takes from end to end, and this is most of a step.
#[inline(always)]
pub(crate) fn mla(a: f64, b: f64, c: f64) -> f64 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// [`mla`] in single precision.
#[inline(always)]
pub(crate) fn mla32(a: f32, b: f32, c: f32) -> f32 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// How far a place that is not negative is past its whole part, which is
/// given as well.
#[inline(always)]
fn past(pos: f64, whole: usize) -> f64 {
    if cfg!(target_arch = "aarch64") {
        pos - pos.trunc()
    } else {
        pos - whole as f64
    }
}

/// One cell of two curves over one axis, together because they are always
/// read together. The main one is a cubic, kept as its running integral: the
/// integral up to the cell's edge, then the cubic's own integral term by
/// term. The slow one is a straight line.
#[derive(Clone, Copy, Default)]
#[repr(align(64))]
struct Cell {
    area: [f64; 5],
    slow: [f64; 2],
}

impl Cell {
    /// The main curve, which is the integral's slope.
    #[inline(always)]
    fn at(&self, t: f64) -> f64 {
        let a = &self.area;
        mla(mla(4.0 * a[4], t, 3.0 * a[3]), t * t, mla(2.0 * a[2], t, a[1]))
    }

    /// The main curve's integral from the table's edge, in cells.
    #[inline(always)]
    fn area(&self, t: f64) -> f64 {
        let a = &self.area;
        mla(mla(mla(a[4], t, a[3]), t * t, mla(a[2], t, a[1])), t, a[0])
    }

    #[inline(always)]
    fn slow(&self, t: f64) -> f64 {
        mla(t, self.slow[1], self.slow[0])
    }
}

/// Two curves over one axis, evenly divided, with matching values and slopes
/// at every edge of the main one. The slow one feeds only an integrator.
pub(crate) struct Curves {
    /// Cells per unit of the axis, a power of two, and the cell zero is the
    /// lower edge of.
    per: f64,
    zero: f64,
    cells: Vec<Cell>,
}

/// Closer together than this, in cells, two readings are one place on the
/// curve and their mean is the curve's own value between them.
const SAME_PLACE: f64 = 1.0e-3;

/// A place among `len` cells: which one, and how far through it. Past either
/// end is the end.
#[inline(always)]
fn place(pos: f64, len: usize) -> (f64, usize, f64) {
    let pos = if pos >= 0.0 && pos < len as f64 { pos } else { pos.clamp(0.0, len as f64 - 1.0e-6) };
    let i = pos as usize;
    (pos, i, past(pos, i))
}

impl Curves {
    /// Tabulate `main` and `slow` from `lo` to `hi`, both lowered by what
    /// they are at zero so that they are exactly nothing there.
    fn new(lo: f64, hi: f64, per: f64, main: impl Fn(f64) -> f64, slow: impl Fn(f64) -> f64) -> Self {
        let n = ((hi - lo) * per).round() as usize;
        let at = |i: isize| lo + i as f64 / per;
        let (m0, s0) = (main(0.0), slow(0.0));
        let ys: Vec<f64> = (-2..=n as isize + 2).map(|i| main(at(i)) - m0).collect();
        let gs: Vec<f64> = (0..=n as isize).map(|i| slow(at(i)) - s0).collect();
        // The value at node `i` and the slope there per cell, by the
        // fourth-order central difference.
        let y = |i: usize| ys[i + 2];
        let d = |i: usize| (8.0 * (ys[i + 3] - ys[i + 1]) - (ys[i + 4] - ys[i])) / 12.0;
        let mut cells: Vec<Cell> = Vec::with_capacity(n);
        let mut area = 0.0;
        for i in 0..n {
            let (y0, y1, d0, d1) = (y(i), y(i + 1), d(i), d(i + 1));
            let (c2, c3) = (3.0 * (y1 - y0) - 2.0 * d0 - d1, 2.0 * (y0 - y1) + d0 + d1);
            let cell = Cell {
                area: [area, y0, d0 / 2.0, c2 / 3.0, c3 / 4.0],
                slow: [gs[i], gs[i + 1] - gs[i]],
            };
            area = cell.area(1.0);
            cells.push(cell);
        }
        Self { per, zero: -lo * per, cells }
    }

    /// The main curve's own value at `x`, and the slow one's.
    #[inline(always)]
    fn read(&self, x: f64) -> (f64, f64) {
        let (_, i, t) = place(mla(x, self.per, self.zero), self.cells.len());
        let c = &self.cells[i];
        (c.at(t), c.slow(t))
    }

    /// The main curve's MEAN over the stretch from the last reading to this
    /// one, in place of its value here, and the slow curve as ever: the
    /// first-order antiderivative form (Parker, Zavalishin and Le Bivic,
    /// "Reducing the aliasing of nonlinear waveshaping using continuous-time
    /// convolution", DAFx 2016). A stage driven to its rails makes harmonics
    /// past any rate worth running at, and this is what keeps them from
    /// folding down beside the note. It costs half a sample of delay.
    #[inline(always)]
    fn mean(&self, last: &mut Reading, x: f64) -> (f64, f64) {
        self.mean_at(last, mla(x, self.per, self.zero))
    }

    /// [`Curves::mean`] at a place already counted in cells.
    #[inline(always)]
    fn mean_at(&self, last: &mut Reading, pos: f64) -> (f64, f64) {
        let (pos, i, t) = place(pos, self.cells.len());
        let c = &self.cells[i];
        let now = Reading { pos, area: c.area(t) };
        let y = now.mean_since(last, |mid| {
            let (_, i, t) = place(mid, self.cells.len());
            self.cells[i].at(t)
        });
        *last = now;
        (y, c.slow(t))
    }

    /// Where a curve at rest was last read.
    fn rest(&self) -> Reading {
        let (pos, i, t) = place(self.zero, self.cells.len());
        Reading { pos, area: self.cells[i].area(t) }
    }
}

/// Where a curve was last read, in cells, and its integral up to there.
#[derive(Clone, Copy, Default)]
pub(crate) struct Reading {
    pos: f64,
    area: f64,
}

impl Reading {
    /// The curve's mean between the last reading and this one; `at` is the
    /// curve itself, for two readings too close to divide by.
    #[inline(always)]
    fn mean_since(&self, last: &Reading, at: impl Fn(f64) -> f64) -> f64 {
        let moved = self.pos - last.pos;
        if moved.abs() > SAME_PLACE {
            (self.area - last.area) / moved
        } else {
            at(self.pos - 0.5 * moved)
        }
    }
}

// ── a gain stage ────────────────────────────────────────────────────────────

/// The plate supply of the small triodes, volts, as the drawings mark it.
const PREAMP_SUPPLY: f64 = 270.0;
/// Plate load, cathode resistor and its bypass, and the grid leak, as drawn.
const PLATE_OHMS: f64 = 100.0e3;
const CATHODE_OHMS: f64 = 1.5e3;
const CATHODE_FARADS: f64 = 25.0e-6;
const LEAK_OHMS: f64 = 1.0e6;

/// One common-cathode stage's solved curves.
pub(crate) struct Stage {
    /// Drive in volts to output in volts at the input (so its slope at rest
    /// is exactly one), and to grid current in amperes.
    curves: Curves,
    /// The stage's voltage gain at rest, and the plate current one input
    /// volt is worth there.
    pub(crate) gain: f64,
    amps_per_volt: f64,
    source_ohms: f64,
    /// Where the cathode sits at rest, volts.
    pub(crate) bias: f64,
}

impl Stage {
    /// Solve a stage fed from `source_ohms`, over drives a player can reach.
    fn solve(source_ohms: f64) -> Self {
        // The resting point: the cathode where its resistor's drop is the
        // bias that makes that drop.
        let (mut lo, mut hi) = (0.0, 10.0);
        for _ in 0..60 {
            let vk = 0.5 * (lo + hi);
            let i = HIGH_MU.on_load(-vk, PREAMP_SUPPLY - vk, PLATE_OHMS) + grid_current(-vk);
            if i * CATHODE_OHMS > vk {
                lo = vk;
            } else {
                hi = vk;
            }
        }
        let bias = 0.5 * (lo + hi);
        // The grid's voltage behind its source: the source gives `x` more
        // than the rest, and what the grid draws is dropped on the way.
        let grid = |x: f64| {
            let open = x - bias;
            let (mut lo, mut hi) = (open.min(-20.0), open);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if mid + source_ohms * grid_current(mid) > open {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            0.5 * (lo + hi)
        };
        let plate = |x: f64| HIGH_MU.on_load(grid(x), PREAMP_SUPPLY - bias, PLATE_OHMS);
        let e = 1.0e-3;
        let amps_per_volt = (plate(e) - plate(-e)) / (2.0 * e);
        let curves = Curves::new(-8.0, 24.0, 32.0, |x| plate(x) / amps_per_volt, |x| grid_current(grid(x)));
        Self {
            curves,
            gain: amps_per_volt * PLATE_OHMS,
            amps_per_volt,
            source_ohms,
            bias,
        }
    }
}

/// A stage's two slow states per channel: what its cathode capacitor and its
/// coupling capacitor have moved from rest, volts. Both move over
/// milliseconds, so they are stepped once a session frame, on what the frame
/// gathered.
#[derive(Clone, Copy)]
pub(crate) struct StageState {
    pub(crate) cathode: Two,
    pub(crate) coupling: Two,
    last: [Reading; 2],
}

/// What one frame does to a stage's capacitors at one sample rate.
#[derive(Clone, Copy)]
pub(crate) struct StageTime {
    cathode: f64,
    cathode_leak: f64,
    coupling: f64,
    coupling_leak: f64,
}

impl StageTime {
    /// `steps` samples of the circuit are gathered into each of `frame_rate`
    /// frames a second.
    pub(crate) fn new(frame_rate: f64, steps: usize, coupling_farads: f64) -> Self {
        let n = steps as f64;
        Self {
            cathode: 1.0 / (frame_rate * CATHODE_FARADS * n),
            cathode_leak: 1.0 / (frame_rate * CATHODE_FARADS * CATHODE_OHMS),
            coupling: 1.0 / (frame_rate * coupling_farads * n),
            coupling_leak: 1.0 / (frame_rate * coupling_farads * LEAK_OHMS),
        }
    }
}

/// What a frame gathers for a stage's capacitors.
#[derive(Clone, Copy, Default)]
pub(crate) struct Gathered {
    drive: Two,
    out: Two,
    grid: Two,
}

impl StageState {
    pub(crate) fn rest(s: &Stage) -> Self {
        Self {
            cathode: Two::ZERO,
            coupling: Two::ZERO,
            last: [s.curves.rest(); 2],
        }
    }

    /// What the capacitors hold the grid down by, for the coming frame.
    #[inline(always)]
    pub(crate) fn held(&self) -> Two {
        self.cathode + self.coupling
    }

    /// One sample through the stage: input volts in, the plate's swing out,
    /// referred back to the input. With `SMOOTH` the curve is read by its
    /// mean ([`Curves::mean`]).
    #[inline(always)]
    pub(crate) fn step<const SMOOTH: bool>(&mut self, s: &Stage, held: Two, g: &mut Gathered, x: Two) -> Two {
        let mut out = Two::ZERO;
        let drive = x - held;
        let mut grid = Two::ZERO;
        for c in 0..2 {
            let (y, ig) = if SMOOTH {
                s.curves.mean(&mut self.last[c], drive.0[c])
            } else {
                s.curves.read(drive.0[c])
            };
            out.0[c] = y;
            grid.0[c] = ig;
        }
        g.drive += drive;
        g.out += out;
        g.grid += grid;
        out
    }

    /// The frame is over: the coupling capacitor has passed what the leak and
    /// the grid took, the cathode's what the plate and the grid brought. The
    /// drive is what the grid stands over its cathode, and the leak goes to
    /// ground, so it has the cathode's own shift across it as well.
    #[inline(always)]
    pub(crate) fn settle(&mut self, s: &Stage, t: &StageTime, g: &Gathered) {
        let leak = (g.drive - g.grid * s.source_ohms) * (1.0 / LEAK_OHMS);
        self.coupling += (leak + g.grid) * t.coupling + self.cathode * t.coupling_leak;
        self.cathode += (g.out * s.amps_per_volt + g.grid) * t.cathode - self.cathode * t.cathode_leak;
    }

    pub(crate) fn flush(&mut self) {
        self.cathode.flush();
        self.coupling.flush();
    }
}

// ── the inverter and the pair ───────────────────────────────────────────────

/// The inverter's supply, plate loads, bias resistor and tail, as drawn; the
/// loads are what the plates see with the pair's grid leaks across them.
const INVERTER_SUPPLY: f64 = 410.0;
const INVERTER_PLATES: [f64; 2] = [82.0e3, 100.0e3];
const INVERTER_BIAS_OHMS: f64 = 470.0;
const INVERTER_TAIL_OHMS: f64 = 22.0e3;
const POWER_LEAK_OHMS: f64 = 220.0e3;

/// The pair's plate and screen supply at rest, volts, and the current each
/// tube idles at, amperes: 25 W, about four fifths of its rated dissipation,
/// the warm end of where the drawing's bias control is set.
const POWER_SUPPLY: f64 = 450.0;
const POWER_IDLE_AMPS: f64 = 0.055;

/// What each half of the output transformer's primary shows its tube with the
/// rated load on the secondary: a quarter of 4.2 kilohms plate to plate.
pub(crate) const PRIMARY_OHMS: f64 = 1_050.0;

/// The rated load itself.
pub(crate) const RATED_OHMS: f64 = 8.0;

/// What the inverter's plates look like to the pair's grids once those draw
/// current: plate load and tube resistance together, and the grid stopper.
const POWER_GRID_SOURCE_OHMS: f64 = 32.0e3;

/// The coupling capacitors into the pair's grids, as drawn.
pub(crate) const POWER_COUPLING_FARADS: f64 = 0.1e-6;

/// How far cold the pair's curve is solved, in grid volts below the resting
/// bias, and the step between the solved curves.
const COLD_STEP: f64 = 3.0;
const COLD_ROWS: usize = 11;

/// The feedback round the inverter and the pair, as loop gain into the rated
/// load: 2 is about 9.5 dB, the light feedback of this family of amps.
pub(crate) const LOOP_GAIN: f64 = 2.0;

/// The inverter and the pair, solved without their feedback.
struct Pair {
    /// Inverter input volts at the table's edges and between its entries.
    span: f64,
    per: f64,
    /// Per row of cold bias, the pair's differential current over the input.
    amps: Vec<Vec<f64>>,
    /// Per row, the average grid current of the two tubes.
    grids: Vec<Vec<f64>>,
    /// Amperes of differential current per input volt, at rest.
    slope: f64,
}

impl Pair {
    fn solve() -> Self {
        // The inverter at rest: its cathodes sit where the tail puts them.
        let plate_ac = INVERTER_PLATES.map(|r| r * POWER_LEAK_OHMS / (r + POWER_LEAK_OHMS));
        let side = |k: usize, vg: f64, supply: f64| MEDIUM_MU.on_load(vg, supply, INVERTER_PLATES[k]);
        let (mut lo, mut hi) = (0.0, 300.0);
        for _ in 0..50 {
            let vk = 0.5 * (lo + hi);
            let total = vk / (INVERTER_BIAS_OHMS + INVERTER_TAIL_OHMS);
            let vg = -total * INVERTER_BIAS_OHMS;
            if side(0, vg, INVERTER_SUPPLY - vk) + side(1, vg, INVERTER_SUPPLY - vk) > total {
                lo = vk;
            } else {
                hi = vk;
            }
        }
        let vk0 = 0.5 * (lo + hi);
        let grid0 = vk0 * INVERTER_TAIL_OHMS / (INVERTER_BIAS_OHMS + INVERTER_TAIL_OHMS);
        let rest = [0, 1].map(|k| side(k, grid0 - vk0, INVERTER_SUPPLY - vk0));
        let plate0 = [0, 1].map(|k| INVERTER_SUPPLY - vk0 - rest[k] * INVERTER_PLATES[k]);
        // Moving: each plate swings from there along its AC load, the
        // capacitors holding everything else where it was.
        let swing = |k: usize, vg: f64, vk: f64| {
            let (mut lo, mut hi) = (0.0, 0.02);
            for _ in 0..34 {
                let mid = 0.5 * (lo + hi);
                let vp = plate0[k] - (mid - rest[k]) * plate_ac[k] - (vk - vk0);
                if MEDIUM_MU.plate(vg - vk, vp) > mid {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            0.5 * (lo + hi)
        };
        let inverter = |e: f64| {
            let (mut lo, mut hi) = (vk0 - 12.0, vk0 + 12.0);
            for _ in 0..26 {
                let vk = 0.5 * (lo + hi);
                let total = swing(0, grid0 + e, vk) + swing(1, grid0, vk);
                if total * (INVERTER_BIAS_OHMS + INVERTER_TAIL_OHMS) > vk {
                    lo = vk;
                } else {
                    hi = vk;
                }
            }
            let vk = 0.5 * (lo + hi);
            [
                -(swing(0, grid0 + e, vk) - rest[0]) * plate_ac[0],
                -(swing(1, grid0, vk) - rest[1]) * plate_ac[1],
            ]
        };
        // The bias control, set by the idle current it gives.
        let (mut lo, mut hi) = (-120.0, 0.0);
        for _ in 0..50 {
            let mid = 0.5 * (lo + hi);
            if beam_current(mid, POWER_SUPPLY) > POWER_IDLE_AMPS {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let bias = 0.5 * (lo + hi);
        // A power grid behind the inverter's plate, and what it draws.
        let grid = |open: f64| {
            if open < -2.0 {
                return (open, 0.0);
            }
            let (mut lo, mut hi) = (-4.0, open);
            for _ in 0..40 {
                let mid = 0.5 * (lo + hi);
                if mid + POWER_GRID_SOURCE_OHMS * grid_current(mid) > open {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let vg = 0.5 * (lo + hi);
            (vg, grid_current(vg))
        };
        let (span, per) = (6.0, 64.0);
        let n = (2.0 * span * per) as usize;
        let drives: Vec<[f64; 2]> = (0..=n).map(|i| inverter(i as f64 / per - span)).collect();
        let mut amps = Vec::new();
        let mut grids = Vec::new();
        for row in 0..COLD_ROWS {
            let cold = row as f64 * COLD_STEP;
            let mut a = Vec::with_capacity(n + 1);
            let mut g = Vec::with_capacity(n + 1);
            for d in &drives {
                // The second plate follows the input and the first opposes
                // it, so the second's tube pulls the output up.
                let (up, gu) = grid(bias - cold + d[1]);
                let (down, gd) = grid(bias - cold + d[0]);
                a.push(beam_current(up, POWER_SUPPLY) - beam_current(down, POWER_SUPPLY));
                g.push(0.5 * (gu + gd));
            }
            amps.push(a);
            grids.push(g);
        }
        let mid = n / 2;
        let slope = (amps[0][mid + 1] - amps[0][mid - 1]) * per / 2.0;
        Self { span, per, amps, grids, slope }
    }
}

/// The pair's voltage where its plates reach their knees: the voltage it
/// would make into a load that never stopped it, against the one it makes.
/// `v = u * (2/pi) * atan((supply - v) / knee)`, the published tetrode's own
/// plate factor, in units of the supply.
fn knee_curve() -> Curves {
    let knee = KNEE_VOLTS / POWER_SUPPLY;
    let at = |u: f64| {
        let a = u.abs();
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if a * std::f64::consts::FRAC_2_PI * ((1.0 - mid) / knee).atan() > mid {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi) * u.signum()
    };
    let e = 1.0e-3;
    let slope = at(e) / e;
    Curves::new(-8.0, 8.0, 32.0, move |u| at(u) / slope, |_| 0.0)
}

/// Everything the amp reads that no rate or knob moves, solved once for the
/// whole program the first time an amp is built. Every amp after that shares
/// it, and none ever frees it.
pub(crate) struct Valves {
    /// The input stage and the one after the volume.
    pub(crate) input: Stage,
    pub(crate) recovery: Stage,
    pair: Pair,
    knee: Curves,
}

/// The guitar's own resistance and the grid stoppers of the input jack.
const INPUT_SOURCE_OHMS: f64 = 68.0e3;
/// What the volume pot's wiper shows the second grid, about the middle of
/// its travel.
const WIPER_SOURCE_OHMS: f64 = 150.0e3;

pub(crate) fn valves() -> &'static Valves {
    static ONCE: OnceLock<Valves> = OnceLock::new();
    ONCE.get_or_init(|| Valves {
        input: Stage::solve(INPUT_SOURCE_OHMS),
        recovery: Stage::solve(WIPER_SOURCE_OHMS),
        pair: Pair::solve(),
        knee: knee_curve(),
    })
}

/// **The output stage closed round its feedback, for one instantaneous load.**
///
/// The pair drives a current into a load whose voltage is `z * i + h`: `z`
/// what the speaker's impedance does inside this sample and `h` what it
/// remembers. The feedback takes the output's voltage back to the inverter,
/// so the current is `i = f(w - k * z * i)` with `w` the drive less the
/// remembered part. That is one equation in one unknown and its answer is a
/// curve of `w` alone, so it is solved here for the whole axis and only read
/// per sample: the loop has no delay in it.
pub(crate) struct Closed {
    len: usize,
    /// `COLD_ROWS` runs of cells: the current's cubic, and the grids' slow
    /// average beside it.
    cells: Vec<Cell>,
}

/// How far the closed curve reaches, in output units of drive, and how finely
/// it is cut.
const DRIVE_SPAN: f64 = 6.0;
const DRIVE_CELLS_PER_UNIT: f64 = 64.0;

/// The scales between the amp's own units and the circuit's.
#[derive(Clone, Copy)]
pub(crate) struct PowerScale {
    /// Inverter volts per unit of drive.
    pub(crate) drive: f64,
    /// Inverter volts fed back per unit of output.
    pub(crate) feedback: f64,
    /// Output units of current-times-ohm per ampere of the pair.
    pub(crate) current: f64,
}

impl PowerScale {
    /// `ceiling` is the output, in the amp's units, that the supply rail is
    /// worth; the drive is scaled so that a quiet signal into the rated load
    /// comes out as large as it went in.
    pub(crate) fn new(ceiling: f64) -> Self {
        let slope = valves().pair.slope;
        let volts = POWER_SUPPLY / ceiling;
        // Output units per ohm of load per ampere.
        let current = PRIMARY_OHMS / RATED_OHMS / volts;
        // Loop gain into the rated load: slope * current * rated * feedback.
        let feedback = LOOP_GAIN / (slope * current * RATED_OHMS);
        let open = slope * current * RATED_OHMS;
        let drive = (1.0 + open * feedback) / open;
        Self { drive, feedback, current }
    }
}

impl Closed {
    /// The curve for a load that is `z` inside one sample, solved the first
    /// time it is asked for and then kept for the program, as [`valves`]
    /// are: `z` is the circuit rate's alone, so there are as many of these as
    /// there are rates a session has run at, and every amp shares them.
    pub(crate) fn shared(scale: &PowerScale, z: f64) -> &'static Closed {
        static SOLVED: Mutex<Vec<(u64, &'static Closed)>> = Mutex::new(Vec::new());
        let mut solved = SOLVED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, c)) = solved.iter().find(|(k, _)| *k == z.to_bits()) {
            return c;
        }
        let c: &'static Closed = Box::leak(Box::new(Closed::new(scale, z)));
        solved.push((z.to_bits(), c));
        c
    }

    fn new(scale: &PowerScale, z: f64) -> Self {
        let pair = &valves().pair;
        let len = (2.0 * DRIVE_SPAN * DRIVE_CELLS_PER_UNIT) as usize;
        let mut cells = Vec::with_capacity(len * COLD_ROWS);
        for row in 0..COLD_ROWS {
            let (amps, grids) = (&pair.amps[row], &pair.grids[row]);
            let read = |v: &[f64], x: f64| {
                let pos = ((x + pair.span) * pair.per).clamp(1.0, v.len() as f64 - 2.001);
                let i = pos as usize;
                let t = pos - i as f64;
                // Four points, a cubic through the middle two.
                let (a, b, c, d) = (v[i - 1], v[i], v[i + 1], v[(i + 2).min(v.len() - 1)]);
                b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
            };
            // The inverter's input for a drive `w`: the drive less what this
            // sample's own current feeds back.
            let input = |w: f64| {
                let (mut lo, mut hi) = (-pair.span, pair.span);
                let want = w * scale.drive;
                for _ in 0..40 {
                    let mid = 0.5 * (lo + hi);
                    if mid + scale.feedback * z * scale.current * read(amps, mid) > want {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                0.5 * (lo + hi)
            };
            let c = Curves::new(
                -DRIVE_SPAN,
                DRIVE_SPAN,
                DRIVE_CELLS_PER_UNIT,
                |w| scale.current * read(amps, input(w)),
                |w| read(grids, input(w)),
            );
            cells.extend_from_slice(&c.cells);
        }
        Self { len, cells }
    }

    /// Where a reading at `pos` stands on the curve `f` puts channel `c` on.
    /// The curve moves with the bias from frame to frame, and the integral up
    /// to a place moves with it.
    #[inline(always)]
    fn reading(&self, pos: f64, row: usize, between: f64) -> Reading {
        let (pos, i, t) = place(pos, self.len);
        let (a, b) = (&self.cells[row * self.len + i], &self.cells[(row + 1) * self.len + i]);
        let (a, b) = (a.area(t), b.area(t));
        Reading { pos, area: mla(between, b - a, a) }
    }

    /// The pair's current at a drive, as its mean since the last one (see
    /// [`Curves::mean`]), and its grids' average; `row` and `between` place
    /// the bias among the solved ones.
    #[inline(always)]
    fn mean(&self, last: &mut Reading, w: f64, row: usize, between: f64) -> (f64, f64) {
        let pos = mla(w, DRIVE_CELLS_PER_UNIT, DRIVE_SPAN * DRIVE_CELLS_PER_UNIT);
        let (pos, i, t) = place(pos, self.len);
        let (a, b) = (&self.cells[row * self.len + i], &self.cells[(row + 1) * self.len + i]);
        let (aa, ab) = (a.area(t), b.area(t));
        let now = Reading { pos, area: mla(between, ab - aa, aa) };
        let y = now.mean_since(last, |mid| {
            let (_, i, t) = place(mid, self.len);
            let (a, b) = (self.cells[row * self.len + i].at(t), self.cells[(row + 1) * self.len + i].at(t));
            mla(between, b - a, a)
        });
        *last = now;
        let (ga, gb) = (a.slow(t), b.slow(t));
        (y, mla(between, gb - ga, ga))
    }
}

// ── the supply and the output stage, running ────────────────────────────────

/// What the rectifier, the power transformer and the filter look like to the
/// pair: a resistance the current is drawn through and a capacitance that
/// holds the volts up, together about 34 ms either way.
pub(crate) const SUPPLY_OHMS: f64 = 450.0;
pub(crate) const SUPPLY_FARADS: f64 = 75.0e-6;

/// The output stage's slow states per channel: what the supply has lost, as a
/// fraction of itself, and how much colder than at rest the grids are held,
/// volts. Like the stages', stepped once a session frame.
#[derive(Clone, Copy)]
pub(crate) struct PowerState {
    pub(crate) sag: Two,
    pub(crate) blocked: Two,
    drive: [Reading; 2],
    knee: [Reading; 2],
}

/// The output stage's place for one frame: where the bias is among the solved
/// rows, the rail, and what turns volts into the knee curve's cells.
#[derive(Clone, Copy)]
pub(crate) struct PowerFrame {
    row: [usize; 2],
    between: [f64; 2],
    rail: Two,
    cells: Two,
    drawn: Two,
    grids: Two,
}

/// What one frame does to the output stage's slow states.
#[derive(Clone, Copy)]
pub(crate) struct PowerTime {
    supply: f64,
    drawn: f64,
    grid_charge: f64,
    grid_leak: f64,
}

impl PowerTime {
    /// `z` is the load inside one sample, `steps` the samples in a frame.
    pub(crate) fn new(scale: &PowerScale, z: f64, frame_rate: f64, steps: usize) -> Self {
        let n = steps as f64;
        Self {
            supply: 1.0 - (-1.0 / (frame_rate * SUPPLY_OHMS * SUPPLY_FARADS)).exp(),
            // From volts across the load's instant part to amperes, times
            // the supply's resistance, as a fraction of the supply.
            drawn: SUPPLY_OHMS / (z * scale.current * POWER_SUPPLY * n),
            grid_charge: 1.0 / (frame_rate * POWER_COUPLING_FARADS * n),
            grid_leak: 1.0 - (-1.0 / (frame_rate * POWER_COUPLING_FARADS * POWER_LEAK_OHMS)).exp(),
        }
    }
}

impl PowerState {
    pub(crate) fn rest() -> Self {
        Self {
            sag: Two::ZERO,
            blocked: Two::ZERO,
            drive: [Reading { pos: DRIVE_SPAN * DRIVE_CELLS_PER_UNIT, area: 0.0 }; 2],
            knee: [valves().knee.rest(); 2],
        }
    }

    /// Where the bias and the rail stand for the coming frame.
    #[inline(always)]
    pub(crate) fn place(&mut self, closed: &Closed, knee: &Curves, rail: f64) -> PowerFrame {
        let mut f = PowerFrame {
            row: [0; 2],
            between: [0.0; 2],
            rail: Two::ZERO,
            cells: Two::ZERO,
            drawn: Two::ZERO,
            grids: Two::ZERO,
        };
        for c in 0..2 {
            let cold = (self.blocked.0[c] + self.sag.0[c] * (POWER_SUPPLY / BEAM_SCREEN_MU)) * (1.0 / COLD_STEP);
            let cold = cold.clamp(0.0, COLD_ROWS as f64 - 1.001);
            f.row[c] = cold as usize;
            f.between[c] = cold - f.row[c] as f64;
            f.rail.0[c] = rail * (1.0 - self.sag.0[c]);
            f.cells.0[c] = knee.per / f.rail.0[c];
            self.drive[c] = closed.reading(self.drive[c].pos, f.row[c], f.between[c]);
        }
        f
    }

    /// One sample: the drive less the speaker's remembered part comes in as
    /// `w`, and the output's voltage goes out, with `h` the speaker's. With
    /// it goes what that voltage would be if the plates stopped dead at the
    /// rail instead of bending into it, which is known sooner.
    #[inline(always)]
    pub(crate) fn step(&mut self, closed: &Closed, knee: &Curves, f: &mut PowerFrame, w: Two, z: f64, h: Two) -> (Two, Two) {
        let (mut out, mut early) = (Two::ZERO, Two::ZERO);
        for c in 0..2 {
            let (i, g) = closed.mean(&mut self.drive[c], w.0[c], f.row[c], f.between[c]);
            let open = mla(i, z, h.0[c]);
            early.0[c] = open.min(f.rail.0[c]).max(-f.rail.0[c]);
            let (v, _) = knee.mean_at(&mut self.knee[c], mla(open, f.cells.0[c], knee.zero));
            let v = v * f.rail.0[c];
            f.drawn.0[c] += (v - h.0[c]).abs();
            f.grids.0[c] += g;
            out.0[c] = v;
        }
        (out, early)
    }

    /// The frame is over: the supply follows what was drawn, and the grids'
    /// coupling capacitors what they passed.
    #[inline(always)]
    pub(crate) fn settle(&mut self, t: &PowerTime, f: &PowerFrame) {
        self.sag += (f.drawn * t.drawn - self.sag) * t.supply;
        self.blocked += f.grids * t.grid_charge - self.blocked * t.grid_leak;
    }

    pub(crate) fn flush(&mut self) {
        self.sag.flush();
        self.blocked.flush();
    }
}

impl Valves {
    #[inline(always)]
    pub(crate) fn knee(&self) -> &Curves {
        &self.knee
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The gain stage is the one in the books**: a high-mu triode with
    /// 100 kohm above it and 1.5 kohm bypassed below amplifies about sixty
    /// times and biases itself near a volt and a third.
    #[test]
    fn the_gain_stage_is_the_textbooks() {
        let s = &valves().input;
        assert!((55.0..66.0).contains(&s.gain), "a gain of {:.1}", s.gain);
        assert!((1.2..1.6).contains(&s.bias), "a bias of {:.2} V", s.bias);
    }

    /// **Rest is exactly nothing and the tables are the curves.** Every curve
    /// is zero at zero to the bit, and between its nodes within a millionth
    /// of the curve it was solved from.
    #[test]
    fn the_tables_are_the_curves_and_rest_is_exactly_nothing() {
        let v = valves();
        for c in [&v.input.curves, &v.recovery.curves, &v.knee] {
            assert_eq!(c.read(0.0), (0.0, 0.0));
            let mut last = c.rest();
            assert_eq!(c.mean(&mut last, 0.0), (0.0, 0.0));
        }
        let f = |x: f64| x / (1.0 + x * x);
        let c = Curves::new(-4.0, 4.0, 32.0, f, |x| 2.0 * x);
        for k in -390..390 {
            let x = f64::from(k) * 0.0101;
            let (y, s) = c.read(x);
            assert!((y - f(x)).abs() < 1.0e-6 && (s - 2.0 * x).abs() < 1.0e-12, "{x}: {y} for {}", f(x));
        }
        // Past the ends is the ends.
        assert!((c.read(1.0e9).0 - f(4.0)).abs() < 1.0e-5 && (c.read(-1.0e9).0 - f(-4.0)).abs() < 1.0e-5);
    }

    /// **A curve read by its mean is the curve's mean**: over a long step the
    /// integral's own answer, over a short one the value half way.
    #[test]
    fn a_mean_is_the_mean() {
        let c = Curves::new(-4.0, 4.0, 32.0, |x| x / (1.0 + x * x), |_| 0.0);
        let area = |x: f64| 0.5 * (1.0 + x * x).ln();
        for (a, b) in [(-1.3, 2.1), (0.4, 0.41), (0.4, 0.400_001), (3.0, -3.0), (0.7, 0.7)] {
            let mut last = c.rest();
            c.mean(&mut last, a);
            let (y, _) = c.mean(&mut last, b);
            let want: f64 = if (b - a).abs() > 1.0e-4 { (area(b) - area(a)) / (b - a) } else { 0.5 * (a + b) / (1.0 + 0.25 * (a + b) * (a + b)) };
            assert!((y - want).abs() < 1.0e-5, "{a} to {b}: {y}, wanted {want}");
        }
    }

    /// **The closed loop is the loop, closed.** For any drive the current the
    /// table answers, put back through the feedback into the pair solved
    /// without it, makes that same current; and a quiet signal into the rated
    /// load comes out as it went in.
    #[test]
    fn the_closed_curve_satisfies_its_own_loop() {
        let scale = PowerScale::new(0.4);
        let z = 27.0;
        let closed = Closed::shared(&scale, z);
        let pair = &valves().pair;
        let row = &pair.amps[0];
        let open = |x: f64| {
            let pos = (x + pair.span) * pair.per;
            let i = pos as usize;
            row[i] + (pos - i as f64) * (row[i + 1] - row[i])
        };
        for k in -30..=30 {
            let w = f64::from(k) * 0.02 + 0.001;
            let pos = (w + DRIVE_SPAN) * DRIVE_CELLS_PER_UNIT;
            let i = closed.cells[pos as usize].at(pos.fract());
            let input = w * scale.drive - scale.feedback * z * i;
            let again = scale.current * (open(input) - open(0.0));
            assert!((again - i).abs() < 2.0e-3 * i.abs() + 1.0e-6, "drive {w}: {i} and round again {again}");
        }
        let k = scale.current * pair.slope;
        let gain = scale.drive * k * RATED_OHMS / (1.0 + scale.feedback * k * RATED_OHMS);
        assert!((gain - 1.0).abs() < 1.0e-9 && (scale.feedback * k * RATED_OHMS - LOOP_GAIN).abs() < 1.0e-9);
    }

    /// **The pair idles warm and gives out at its supply**: symmetric to a
    /// few per cent, most of its current by the time the grids conduct.
    #[test]
    fn the_pair_pushes_as_hard_as_it_pulls() {
        let p = &valves().pair;
        let (top, bottom) = (p.amps[0][p.amps[0].len() - 1], p.amps[0][0]);
        assert!(top > 0.3 && bottom < -0.3, "{top:.2} and {bottom:.2} A");
        assert!((top + bottom).abs() < 0.1 * top, "{top:.3} A one way and {bottom:.3} the other");
        // Colder is less gain, row after row.
        let slope = |r: &Vec<f64>| r[r.len() / 2 + 1] - r[r.len() / 2 - 1];
        assert!(p.amps.windows(2).all(|w| slope(&w[1]) < slope(&w[0])), "a colder bias amplified more");
    }
}
