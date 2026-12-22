//! The spring tank: three springs, driven at one end and heard at the other.
//!
//! # What a spring does that a delay does not
//!
//! A wave travelling a coiled wire does not keep its shape. Low notes get to
//! the far end first and high ones later and later, until near a few
//! kilohertz they hardly arrive at all, so a click goes in and a falling
//! chirp comes out; and what reaches the end turns round, so the next chirp
//! has made the trip three times and is three times as smeared, and so on for
//! two or three seconds. That is the whole sound, and it is what the
//! literature on spring reverberators models as a delay line inside a long
//! chain of allpass filters (Abel, Berners, Costello and Smith, "Spring
//! reverb emulation using dispersive allpass filters in a waveguide
//! structure", 2006; Valimaki, Parker and Abel, "Parametric spring
//! reverberation effect", 2010; Parker, "Efficient dispersion generation
//! structures for spring reverb emulation", 2011).
//!
//! # What runs
//!
//! Each spring is a loop of two trips, out and back, each a plain delay and a
//! chain of first-order allpasses; the pickup hears the far end, so its first
//! arrival has made one trip and each later one two more. An allpass chain
//! bends time most at half its own rate, so running the tank at about
//! 9 kHz puts the spring's highest note where the physics has it with no
//! stretching, and costs a fifth of running it at the session's rate. The
//! chain is designed from the two delays it must have (at the bottom and at
//! [`CHIRP_HZ`]), so the tank is the same tank whatever the session's rate
//! divides down to.

use super::valve::{mla32, Two};

/// Springs in the tank, and how long each takes end to end, seconds: the
/// long tank of a full-size combo.
const SPRINGS: usize = 3;
const TRIP_S: [f64; SPRINGS] = [0.033, 0.0365, 0.041];

/// How late the highest note a trip carries is: the chain's own delay at
/// [`CHIRP_HZ`], against its delay at the bottom. The published measurements
/// put a tank's transition near 4 to 5 kHz with the top arriving 20 to 30 ms
/// behind the bottom.
const CHIRP_HZ: f64 = 3_600.0;
const CHAIN_LOW_S: f64 = 2.1e-3;
const CHAIN_HIGH_S: f64 = 11.0e-3;

/// How long the tank rings: seconds to fall 60 dB, in the middle and at
/// [`CHIRP_HZ`].
pub(crate) const DECAY_S: f64 = 2.6;
const DECAY_TOP_S: f64 = 1.5;

/// The band the tank works in. The driver is fed through 500 pF into 1 M ohm,
/// which is the bottom; the coils and the wire are the top.
const SEND_HPF_HZ: f64 = 318.0;
const TANK_TOP_HZ: f64 = 4_000.0;

/// About the rate the springs run at.
const TANK_RATE_HZ: f64 = 9_600.0;

/// Where the driver stops being linear, in the amp's units at the send, and
/// the top its own capacitance leaves it. The springs hand on nothing over
/// [`TANK_TOP_HZ`], so what a hard high note makes of the driver is only what
/// falls back under that, and this keeps it from being made.
const DRIVER_LIMIT: f64 = 0.7;
const DRIVER_TOP_HZ: f64 = 3_500.0;

/// Each chain is cut in four, a sample's wait between one part and the next,
/// so that all the parts of all the chains run side by side. Each part may
/// have this many sections.
const PARTS: usize = 4;
const PART_MAX: usize = 24;
/// Lanes: springs, by parts, by out and back.
const TRIP_LANES: usize = SPRINGS * PARTS;
const LANES: usize = TRIP_LANES * 2;
const LINE: usize = 512;

/// Four biquads of eighth-order Chebyshev, half a decibel of ripple: what
/// keeps the tank's own rate from being heard, on the way in and out.
const LP_SECTIONS: usize = 4;

/// What goes through the filters side by side: the send on its way in, and
/// the two sides of the return on their way out.
const SEND: usize = 0;
const LEFT: usize = 1;
const RIGHT: usize = 2;

#[derive(Clone, Copy, Default)]
struct Section {
    b: [f32; 3],
    a: [f32; 2],
}

fn chebyshev(hz: f64, rate: f64) -> [Section; LP_SECTIONS] {
    use std::f64::consts::PI;
    let n = (2 * LP_SECTIONS) as f64;
    let ripple = (10.0_f64.powf(0.05) - 1.0).sqrt();
    let mu = (1.0 / ripple).asinh() / n;
    let warp = (PI * hz / rate).tan();
    std::array::from_fn(|k| {
        let theta = (2 * k + 1) as f64 * PI / (2.0 * n);
        let (re, im) = (mu.sinh() * theta.sin(), mu.cosh() * theta.cos());
        // s^2 + 2 re s + (re^2 + im^2), scaled by the warped corner.
        let (d1, d0) = (2.0 * re * warp, (re * re + im * im) * warp * warp);
        let norm = 1.0 / (1.0 + d1 + d0);
        let g = d0 * norm;
        Section {
            b: [g as f32, (2.0 * g) as f32, g as f32],
            a: [(2.0 * (d0 - 1.0) * norm) as f32, ((1.0 - d1 + d0) * norm) as f32],
        }
    })
}

#[derive(Clone, Copy, Default)]
struct LowPass {
    s: [[[f32; 4]; 2]; LP_SECTIONS],
}

impl LowPass {
    #[inline(always)]
    fn run(&mut self, c: &[Section; LP_SECTIONS], x: [f32; 4]) -> [f32; 4] {
        let mut v = x;
        for (s, c) in self.s.iter_mut().zip(c) {
            let mut y = [0.0f32; 4];
            for l in 0..4 {
                y[l] = v[l] * c.b[0] + s[0][l];
                s[0][l] = v[l] * c.b[1] - y[l] * c.a[0] + s[1][l];
                s[1][l] = v[l] * c.b[2] - y[l] * c.a[1];
            }
            v = y;
        }
        v
    }
}

pub(crate) struct Tank {
    lp: [Section; LP_SECTIONS],
    filters: LowPass,
    hp_a: f64,
    hp: f64,
    top_a: f64,
    top: f64,
    /// The driver's last input over its limit, and the root it was divided
    /// by.
    driver: (f64, f64),
    /// What the pickup heard, waiting for the next tank sample to be let
    /// out: nothing on the way to the ear then waits for the springs.
    heard: [f32; 2],
    /// Session frames per tank sample, and how far through one we are.
    every: usize,
    at: usize,
    /// Sections in a part of a chain, and their coefficient.
    part: usize,
    a: f32,
    joints: Vec<[f32; LANES]>,
    /// What the parts last handed over, waiting to enter the next ones.
    between: [f32; LANES],
    lines: Vec<[f32; LINE]>,
    head: usize,
    trips: [usize; SPRINGS * 2],
    /// What a round trip keeps, and the one-pole that takes the top down
    /// faster.
    keep: [f32; SPRINGS],
    damp: f32,
    damped: [f32; SPRINGS],
}

/// How much of each spring reaches the left and the right: one tank, heard a
/// little to both sides.
const PAN: [[f32; SPRINGS]; 2] = [[0.95, 0.45, -0.70], [0.45, 0.95, -0.70]];

impl Tank {
    pub(crate) fn new(rate: f64) -> Self {
        let every = (rate / TANK_RATE_HZ).round().max(1.0) as usize;
        let tank_rate = rate / every as f64;
        // The coefficient whose ratio of late to early is the spring's, then
        // as many sections as make the early delay.
        let w = std::f64::consts::TAU * CHIRP_HZ / tank_rate;
        let late = |a: f64| (1.0 + a).powi(2) / (1.0 + 2.0 * a * w.cos() + a * a);
        let (mut lo, mut hi) = (0.0, 0.95);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if late(mid) < CHAIN_HIGH_S / CHAIN_LOW_S {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let a = 0.5 * (lo + hi);
        let sections = CHAIN_LOW_S * tank_rate * (1.0 + a) / (1.0 - a);
        let part = ((sections / PARTS as f64).round() as usize).clamp(1, PART_MAX);
        // Each trip's delay less what its chain and the hand-overs between
        // its parts already take.
        let chain = (PARTS * part) as f64 * (1.0 - a) / (1.0 + a) + (PARTS - 1) as f64;
        let trip = |k: usize| ((TRIP_S[k] * tank_rate - chain).round() as usize).clamp(1, LINE - 1);
        let trips: [usize; SPRINGS * 2] = std::array::from_fn(|i| trip(i % SPRINGS));
        let keep_at = |k: usize, t60: f64| 10.0_f64.powf(-3.0 * 2.0 * TRIP_S[k] / t60);
        // One pole for the extra loss at the top, set on the middle spring:
        // its gain at the chirp's note against its gain at the bottom.
        let extra = keep_at(1, DECAY_TOP_S) / keep_at(1, DECAY_S);
        let (mut lo, mut hi) = (0.0, 0.99);
        for _ in 0..60 {
            let p: f64 = 0.5 * (lo + hi);
            let g = (1.0 - p) / (1.0 - 2.0 * p * w.cos() + p * p).sqrt();
            if g > extra {
                lo = p;
            } else {
                hi = p;
            }
        }
        Self {
            lp: chebyshev(TANK_TOP_HZ, rate),
            filters: LowPass::default(),
            hp_a: 1.0 - (-std::f64::consts::TAU * SEND_HPF_HZ / rate).exp(),
            hp: 0.0,
            top_a: 1.0 - (-std::f64::consts::TAU * DRIVER_TOP_HZ / rate).exp(),
            top: 0.0,
            driver: (0.0, 1.0),
            heard: [0.0; 2],
            every,
            at: 0,
            part,
            a: a as f32,
            joints: vec![[0.0; LANES]; part + 1],
            between: [0.0; LANES],
            lines: vec![[0.0; LINE]; SPRINGS * 2],
            head: 0,
            trips,
            keep: std::array::from_fn(|k| keep_at(k, DECAY_S) as f32),
            damp: (0.5 * (lo + hi)) as f32,
            damped: [0.0; SPRINGS],
        }
    }

    /// One session frame: the send in, both sides of the return out.
    #[inline]
    pub(crate) fn frame(&mut self, send: f64) -> Two {
        // The driver: its coupling, then a tube that runs out of swing,
        // `u / sqrt(1 + u^2)`. It is taken as that curve's mean over the
        // frame (see `Curves::mean` in the valves), which for this one curve
        // is no harder than the curve and never divides by nothing.
        self.top += self.top_a * (send - self.top);
        self.hp += self.hp_a * (self.top - self.hp);
        let u = (self.top - self.hp) * (1.0 / DRIVER_LIMIT);
        let root = (1.0 + u * u).sqrt();
        let x = DRIVER_LIMIT * (u + self.driver.0) / (root + self.driver.1);
        self.driver = (u, root);
        let mut v = [x as f32, 0.0, 0.0, 0.0];
        if self.at == 0 {
            [v[LEFT], v[RIGHT]] = self.heard.map(|h| h * self.every as f32);
        }
        let y = self.filters.run(&self.lp, v);
        if self.at == 0 {
            self.heard = self.springs(y[SEND]);
        }
        self.at += 1;
        if self.at == self.every {
            self.at = 0;
        }
        Two([f64::from(y[LEFT]), f64::from(y[RIGHT])])
    }

    /// One tank sample: every spring's two trips.
    fn springs(&mut self, x: f32) -> [f32; 2] {
        self.head = (self.head + 1) % LINE;
        // Every part of every loop, side by side.
        let mut v = [0.0f32; LANES];
        for way in 0..2 {
            let at = way * TRIP_LANES;
            for k in 0..SPRINGS {
                let line = way * SPRINGS + k;
                v[at + k] = self.lines[line][(self.head + LINE - self.trips[line]) % LINE];
            }
            v[at + SPRINGS..at + TRIP_LANES].copy_from_slice(&self.between[at..at + TRIP_LANES - SPRINGS]);
        }
        // A section's output is the next one's input, so what stood at each
        // joint one sample ago is all the memory there is.
        let (first, rest) = self.joints.split_first_mut().expect("a chain has sections");
        let mut z = first;
        for next in rest {
            let mut y = [0.0f32; LANES];
            for l in 0..LANES {
                y[l] = mla32(self.a, v[l] - next[l], z[l]);
            }
            *z = v;
            v = y;
            z = next;
        }
        *z = v;
        self.between = v;
        let mut out = [0.0f32; 2];
        for k in 0..SPRINGS {
            let far = v[TRIP_LANES - SPRINGS + k];
            let near = v[LANES - SPRINGS + k];
            self.damped[k] += (1.0 - self.damp) * (near - self.damped[k]);
            // Both ends turn the wave over; the loss of the whole loop is
            // taken here.
            self.lines[k][self.head] = x - self.keep[k] * self.damped[k];
            self.lines[SPRINGS + k][self.head] = far;
            for (o, pan) in out.iter_mut().zip(&PAN) {
                *o += pan[k] * far;
            }
        }
        out
    }

    /// Values worth nothing become nothing, so a tail ends.
    pub(crate) fn flush(&mut self) {
        let filters = self.filters.s.iter_mut().flatten().flatten();
        for v in self.joints.iter_mut().flatten().chain(filters) {
            if v.abs() < 1.0e-20 {
                *v = 0.0;
            }
        }
        for v in [&mut self.hp, &mut self.top] {
            if v.abs() < 1.0e-30 {
                *v = 0.0;
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.filters = LowPass::default();
        self.hp = 0.0;
        self.top = 0.0;
        self.driver = (0.0, 1.0);
        self.heard = [0.0; 2];
        self.at = 0;
        self.joints.fill([0.0; LANES]);
        self.between = [0.0; LANES];
        self.lines.fill([0.0; LINE]);
        self.head = 0;
        self.damped = [0.0; SPRINGS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a click makes of the tank, left and right, for `seconds`.
    fn click(rate: f64, seconds: f64) -> Vec<[f64; 2]> {
        let mut tank = Tank::new(rate);
        (0..(rate * seconds) as usize)
            .map(|i| tank.frame(if i == 0 { 0.1 * rate / 48_000.0 } else { 0.0 }).0)
            .collect()
    }

    /// The power near `hz` in windows of `ms`, one a millisecond.
    fn power_near(y: &[[f64; 2]], rate: f64, hz: f64, ms: f64, count: usize) -> Vec<f64> {
        let n = (rate * ms / 1_000.0) as usize;
        let w = std::f64::consts::TAU * hz / rate;
        (0..count)
            .map(|k| {
                let from = (k as f64 * rate / 1_000.0) as usize;
                let (mut re, mut im) = (0.0, 0.0);
                for i in 0..n {
                    let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
                    let (s, c) = (w * i as f64).sin_cos();
                    re += h * y[from + i][0] * c;
                    im += h * y[from + i][0] * s;
                }
                re * re + im * im
            })
            .collect()
    }

    /// Seconds to fall 60 dB, off the tail's own energy between 5 and 35 dB
    /// down (Schroeder's integral).
    fn rings_for(y: &[[f64; 2]], rate: f64) -> f64 {
        let mut left: Vec<f64> = y.iter().rev().scan(0.0, |s, v| {
            *s += v[0] * v[0] + v[1] * v[1];
            Some(*s)
        }).collect();
        left.reverse();
        let at = |down: f64| left.iter().position(|e| *e < left[0] * 10.0_f64.powf(-down / 10.0)).unwrap() as f64;
        2.0 * (at(35.0) - at(5.0)) / rate
    }

    /// **The tank rings for two to three seconds**, at every rate the same.
    #[test]
    fn the_tank_rings_two_to_three_seconds() {
        let secs = [44_100.0, 48_000.0, 96_000.0, 192_000.0].map(|r| rings_for(&click(r, 4.0), r));
        for s in secs {
            assert!((2.0..3.0).contains(&s), "{secs:.2?} s to fall 60 dB");
            assert!((s - secs[0]).abs() < 0.1, "{secs:.2?} s at the four rates");
        }
    }

    /// When the first trip's energy near `hz` arrives, milliseconds.
    fn arrives(y: &[[f64; 2]], rate: f64, hz: f64) -> f64 {
        // The next arrival has made three trips, so before 95 ms there is
        // only the first.
        let p = power_near(y, rate, hz, 6.0, 86);
        let all: f64 = p.iter().sum();
        3.0 + p.iter().enumerate().map(|(k, p)| k as f64 * p).sum::<f64>() / all
    }

    /// **A click comes out as a chirp**: the first arrival's low notes about
    /// 36 ms after it and every higher note later than the one below, until
    /// the top is eight to twelve milliseconds behind.
    ///
    /// Verified: with the chains' coefficient at nothing every note arrives
    /// together and this fails.
    #[test]
    fn a_click_comes_out_as_a_chirp() {
        let y = click(48_000.0, 0.5);
        let at = [500.0, 1_000.0, 2_000.0, 3_000.0, 3_600.0].map(|hz| arrives(&y, 48_000.0, hz));
        assert!((33.0..41.0).contains(&at[0]), "the low notes arrive at {:.1} ms", at[0]);
        assert!(at.windows(2).all(|w| w[1] > w[0]), "not a chirp: {at:.1?} ms");
        let late = at[4] - at[0];
        assert!((6.0..13.0).contains(&late), "the top is {late:.1} ms behind the bottom: {at:.1?}");
        assert!(y[..1_440].iter().all(|v| v[0].abs() < 1.0e-5), "something was heard before the springs could carry it");
    }

    /// What the tests above hold, printed.
    #[test]
    #[ignore = "a scorecard: run it by hand in release with --ignored --nocapture"]
    fn the_springs_scorecard() {
        let hz = [250.0, 500.0, 1_000.0, 2_000.0, 3_000.0, 3_600.0];
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let y = click(rate, 4.0);
            println!(
                "tank at {rate} Hz: {:.2} s to fall 60 dB, first arrivals {:.1?} ms at {hz:?} Hz",
                rings_for(&y, rate),
                hz.map(|f| arrives(&y, rate, f))
            );
        }
    }

    /// **One tank, heard a little to both sides**: as loud on the left as on
    /// the right, and neither the same nor strangers.
    #[test]
    fn the_return_is_gently_wide() {
        let y = click(48_000.0, 2.0);
        let sum = |f: &dyn Fn(&[f64; 2]) -> f64| y.iter().map(f).sum::<f64>();
        let (l, r) = (sum(&|v| v[0] * v[0]), sum(&|v| v[1] * v[1]));
        let alike = sum(&|v| v[0] * v[1]) / (l * r).sqrt();
        assert!((10.0 * (l / r).log10()).abs() < 1.0, "{:.2} dB to one side", 10.0 * (l / r).log10());
        assert!((0.3..0.95).contains(&alike), "the sides are {alike:.2} alike");
    }

    /// **The driver runs out of swing** instead of handing the springs
    /// whatever it is given.
    #[test]
    fn the_driver_runs_out_of_swing() {
        let peak = |amp: f64| {
            let mut tank = Tank::new(48_000.0);
            (0..24_000)
                .map(|i| tank.frame(amp * (std::f64::consts::TAU * 800.0 * f64::from(i) / 48_000.0).sin()).peak())
                .fold(0.0, f64::max)
        };
        let (soft, loud) = (peak(0.05), peak(8.0));
        assert!(loud / soft > 5.0 && loud / soft < 25.0, "160 times the send came back {:.0} times", loud / soft);
    }
}
