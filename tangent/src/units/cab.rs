//! What the amp plays through: the speaker as the output stage feels it, and
//! the cabinet as a microphone hears it.
//!
//! **The load.** A twelve-inch guitar speaker is 8 ohms on its label and
//! nowhere else. Its voice coil is about 6.5 ohms of wire; at the cone's
//! resonance the moving coil pushes back until it looks like fifty; and going
//! up, the coil's inductance takes over, softened by the currents it drives
//! in the iron. The amp's light feedback cannot hold the voltage flat across
//! that, so the resonance and the top come up a little, which is a good part
//! of why a valve amp into a speaker sounds larger than the same amp into a
//! resistor. The values are the ordinary published ones for the type: DC
//! resistance, resonance, mechanical and electrical Q, and voice coil
//! inductance off manufacturers' data sheets.
//!
//! **The cabinet and the microphone.** An open-backed box with one or two
//! twelves and a dynamic microphone near the cloth, as a run of minimum-phase
//! sections: the resonance, the dip where the wave from the back cancels the
//! one from the front, the cone's own break-up between 2 and 4 kHz, the steep
//! fall above 5. Nothing in it delays the note. Where the microphone stands
//! is geometry: the top narrows as it moves off the centre, the lift of the
//! bottom close up is the pressure gradient's own (`1 + f0/jf`, with `f0`
//! from the distance and the size of the cone), and what arrives late, the
//! floor and the second cone, arrives late by the difference of the paths.

use super::valve::Two;
use std::f64::consts::TAU;

// ── the load ────────────────────────────────────────────────────────────────

/// The speaker as a circuit: the wire, the cone's resonance, and the voice
/// coil's inductance with the iron's loss across it.
const COIL_OHMS: f64 = 6.5;
const CONE_HZ: f64 = 96.0;
const CONE_Q_MECHANICAL: f64 = 8.0;
const CONE_Q_ELECTRICAL: f64 = 1.3;
const COIL_HENRIES: f64 = 0.45e-3;
const IRON_OHMS: f64 = 24.0;

/// The speaker discretized by the trapezoid rule: inside one sample its
/// voltage is `z * i + h`, `h` made of what the cone and the coil remember.
#[derive(Clone, Copy)]
pub(crate) struct Load {
    pub(crate) z: f64,
    cone_r: f64,
    cone_c: f64,
    cone_l: f64,
    /// How much of what a sample's voltage adds is still there for the next
    /// one to push against, worked out ahead so the loop from one sample to
    /// the next is as short as it can be.
    carry: f64,
    cone_carry: f64,
    coil_carry: f64,
    per_z: f64,
    coil_a: f64,
}

/// What the cone and the coil remember, and what they make of it: the `h` of
/// the coming sample.
#[derive(Clone, Copy, Default)]
pub(crate) struct LoadState {
    c: Two,
    l: Two,
    coil: Two,
    pub(crate) h: Two,
}

impl Load {
    pub(crate) fn new(rate: f64) -> Self {
        let r = COIL_OHMS * CONE_Q_MECHANICAL / CONE_Q_ELECTRICAL;
        let w = TAU * CONE_HZ;
        let farads = CONE_Q_MECHANICAL / (w * r);
        let henries = r / (w * CONE_Q_MECHANICAL);
        let cone_c = 2.0 * rate * farads;
        let cone_l = 1.0 / (2.0 * rate * henries);
        let coil_l = 1.0 / (2.0 * rate * COIL_HENRIES);
        let cone_r = 1.0 / (1.0 / r + cone_c + cone_l);
        let coil_r = 1.0 / (1.0 / IRON_OHMS + coil_l);
        let z = COIL_OHMS + cone_r + coil_r;
        let cone_carry = 2.0 * (cone_c - cone_l) * cone_r * cone_r;
        Self {
            z,
            cone_r,
            cone_c,
            cone_l,
            carry: (cone_carry - 2.0 * coil_l * coil_r * coil_r) / z,
            cone_carry,
            coil_carry: coil_r * (1.0 - 2.0 * coil_l * coil_r),
            per_z: 1.0 / z,
            coil_a: 2.0 * coil_r * coil_l,
        }
    }

    /// The impedance in ohms at a frequency, off the drawing.
    #[cfg(test)]
    pub(crate) fn ohms(hz: f64) -> f64 {
        let w = TAU * hz;
        let r = COIL_OHMS * CONE_Q_MECHANICAL / CONE_Q_ELECTRICAL;
        let detune = CONE_Q_MECHANICAL * (hz / CONE_HZ - CONE_HZ / hz);
        let d = 1.0 + detune * detune;
        let (cone_re, cone_im) = (r / d, -r * detune / d);
        let x = w * COIL_HENRIES;
        let d = IRON_OHMS * IRON_OHMS + x * x;
        let (coil_re, coil_im) = (IRON_OHMS * x * x / d, IRON_OHMS * IRON_OHMS * x / d);
        (COIL_OHMS + cone_re + coil_re).hypot(cone_im + coil_im)
    }
}

impl LoadState {
    /// The sample is settled at voltage `v`; `h` becomes the next one's.
    ///
    /// What the next one feels of THIS sample is taken from `early`, the
    /// voltage as the output stage first has it ([`PowerState::step`]), so
    /// that the next sample need not wait for the knee. The two are the same
    /// until the plates are bending, a fifth of the difference is what gets
    /// through, and one sample on the cone and the coil have it from `v`.
    ///
    /// [`PowerState::step`]: super::valve::PowerState::step
    #[inline(always)]
    pub(crate) fn settle(&mut self, p: &Load, v: Two, early: Two) {
        let k = Two::both;
        let swing = self.c - self.l;
        let i = (v - self.h) * p.per_z;
        let rest = swing.mla(k(p.cone_carry), (self.c + self.l) * -p.cone_r);
        let rest = self.coil.mla(k(-p.coil_carry), rest);
        self.h = early.mla(k(p.carry), self.h.mla(k(-p.carry), rest));
        let cone = (i + swing) * p.cone_r;
        self.c = cone.mla(k(2.0 * p.cone_c), Two::ZERO - self.c);
        self.l = cone.mla(k(2.0 * p.cone_l), self.l);
        self.coil += (i - self.coil) * p.coil_a;
    }

    pub(crate) fn flush(&mut self) {
        self.c.flush();
        self.l.flush();
        self.coil.flush();
        self.h.flush();
    }
}

// ── the cabinet ─────────────────────────────────────────────────────────────

/// Sections in the cabinet's run.
const SECTIONS: usize = 8;
/// Late arrivals: the floor, and the other cone.
const TAPS: usize = 2;
/// Numbers a channel's cabinet is made of: five a section, three a tap.
pub(crate) const VALUES: usize = SECTIONS * 5 + TAPS * 3;

/// Metres a second, and the geometry in metres: how deep the cone sits
/// behind the cloth, how far the microphone's travel takes it, how much of
/// the cone a close microphone takes in, how high the speaker stands over
/// the floor, and one cone's centre from the other's.
const SOUND_MPS: f64 = 343.0;
const CLOTH_M: f64 = 0.04;
pub(crate) const MIC_TRAVEL_M: f64 = 0.30;
const CONE_M: f64 = 0.10;
const FLOOR_M: f64 = 0.34;
const CONES_APART_M: f64 = 0.33;

/// One section's five numbers, or a tap's three, for one channel.
type Numbers = [f64; VALUES];

fn identity() -> Numbers {
    let mut n = [0.0; VALUES];
    for s in 0..SECTIONS {
        n[s * 5] = 1.0;
    }
    n
}

fn put(n: &mut Numbers, at: usize, b: [f64; 3], a: [f64; 3]) {
    let k = 1.0 / a[0];
    n[at * 5..at * 5 + 5].copy_from_slice(&[b[0] * k, b[1] * k, b[2] * k, a[1] * k, a[2] * k]);
}

/// The usual second-order designs, by the bilinear transform with the centre
/// frequency held (R. Bristow-Johnson's published forms).
fn angle(hz: f64, q: f64, rate: f64) -> (f64, f64) {
    let w = TAU * (hz / rate).min(0.49);
    (w.cos(), w.sin() / (2.0 * q))
}

fn low_cut(hz: f64, q: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let (c, al) = angle(hz, q, rate);
    let b = 0.5 * (1.0 + c);
    ([b, -2.0 * b, b], [1.0 + al, -2.0 * c, 1.0 - al])
}

fn high_cut(hz: f64, q: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let (c, al) = angle(hz, q, rate);
    let b = 0.5 * (1.0 - c);
    ([b, 2.0 * b, b], [1.0 + al, -2.0 * c, 1.0 - al])
}

fn bell(hz: f64, q: f64, db: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let (c, al) = angle(hz, q, rate);
    let g = 10.0_f64.powf(db / 40.0);
    ([1.0 + al * g, -2.0 * c, 1.0 - al * g], [1.0 + al / g, -2.0 * c, 1.0 - al / g])
}

fn high_shelf(hz: f64, q: f64, db: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let (c, al) = angle(hz, q, rate);
    let g = 10.0_f64.powf(db / 40.0);
    let r = 2.0 * g.sqrt() * al;
    (
        [
            g * ((g + 1.0) + (g - 1.0) * c + r),
            -2.0 * g * ((g - 1.0) + (g + 1.0) * c),
            g * ((g + 1.0) + (g - 1.0) * c - r),
        ],
        [
            (g + 1.0) - (g - 1.0) * c + r,
            2.0 * ((g - 1.0) - (g + 1.0) * c),
            (g + 1.0) - (g - 1.0) * c - r,
        ],
    )
}

/// `(s + top) / (s + bottom)`: one at the top, `top / bottom` at the bottom.
fn low_lift(top: f64, bottom: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let k = 2.0 * rate;
    let (t, b) = (TAU * top, TAU * bottom);
    ([k + t, t - k, 0.0], [k + b, b - k, 0.0])
}

/// **The cabinet out of circuit.** An impulse that comes after the amp was
/// taken through somebody's own amp and speaker, so the lift the load gives
/// this one is already in it: most of it is taken back out here, and the
/// line reads as a resistor's would, near enough.
fn line_out(rate: f64) -> Numbers {
    let mut n = identity();
    let (b, a) = bell(CONE_HZ, 1.1, -1.7, rate);
    put(&mut n, 0, b, a);
    let (b, a) = high_shelf(2_300.0, 0.6, -1.5, rate);
    put(&mut n, 1, b, a);
    n
}

/// One or two twelves heard at a place: `position` from the centre of the
/// cone to its edge, `distance` from the cloth to [`MIC_TRAVEL_M`]. `side` is
/// the channel: with two cones each channel hears its own, and no two cones
/// are quite alike.
fn cabinet(cones: usize, position: f64, distance: f64, side: usize, rate: f64, band: &Band) -> Numbers {
    let mut n = identity();
    // Two cones in one box push together at the bottom and differ by a few
    // per cent everywhere, as any two of a batch do.
    let two = cones == 2;
    let (tolerance, brighter) = match (two, side) {
        (false, _) => (1.0, 0.0),
        (true, 0) => (0.965, 0.8),
        (true, _) => (1.035, -0.8),
    };
    let edge = position;
    let (b, a) = if two { low_cut(82.0 * tolerance, 1.05, rate) } else { low_cut(92.0, 1.15, rate) };
    put(&mut n, 0, b, a);
    // The back's wave comes round the side of the box: against the front's
    // half a wave later, so it cancels, about two octaves over the resonance.
    let (b, a) = bell(if two { 390.0 } else { 440.0 } * tolerance, 0.9, -4.5, rate);
    put(&mut n, 1, b, a);
    // The cone stops moving as one piece: a broad rise and a narrower peak
    // on it, strongest where the dust cap points.
    let (b, a) = bell(2_350.0 * tolerance, 0.9, 5.5 - 2.0 * edge, rate);
    put(&mut n, 2, b, a);
    let (b, a) = bell(3_700.0 / tolerance, 2.6, 4.0 - 3.0 * edge + brighter, rate);
    put(&mut n, 3, b, a);
    // Above that it hands nothing on.
    let (b, a) = high_cut(5_300.0 * tolerance, 1.0, rate);
    put(&mut n, 4, b, a);
    let (b, a) = high_cut(6_600.0 / tolerance, 0.75, rate);
    put(&mut n, 5, b, a);
    // Off the centre the top is a narrower and narrower beam that misses the
    // microphone.
    let (b, a) = high_shelf(2_400.0, 0.6, -11.0 * edge, rate);
    put(&mut n, 6, b, a);
    // Close up, a directional microphone hears the bottom more than it is.
    let path = CLOTH_M + MIC_TRAVEL_M * distance;
    let spread = path.hypot(CONE_M);
    let (b, a) = low_lift(0.5 * SOUND_MPS / (TAU * spread), 60.0, rate);
    put(&mut n, 7, b, a);
    // The same loudness wherever the microphone stands: the mean power over
    // the instrument's band, a third of an octave at a time, brought to one.
    let k = 1.0 / band.mean_gain(&n);
    for v in &mut n[..3] {
        *v *= k;
    }
    // What arrives late: off the floor, and from the other cone, each
    // weaker by the ratio of the paths and duller for coming from the side.
    let mut tap = |t: usize, far: f64, facing: f64, hz: f64| {
        let at = SECTIONS * 5 + t * 3;
        n[at] = (far - path) / SOUND_MPS * rate;
        n[at + 1] = path / far * facing;
        n[at + 2] = 1.0 - (-TAU * hz / rate).exp();
    };
    let floor = path.hypot(2.0 * FLOOR_M);
    tap(0, floor, 0.35 * (1.0 + path / floor), 2_600.0);
    if two {
        let other = path.hypot(CONES_APART_M);
        tap(1, other, 0.35 * (1.0 + path / other), 3_200.0);
    }
    n
}

/// Where the cabinet's loudness is measured, evenly by octaves from 100 Hz
/// to 5 kHz: the cosines of one and two samples' turn at each.
pub(crate) struct Band([[f64; 2]; 18]);

impl Band {
    pub(crate) fn new(rate: f64) -> Self {
        Self(std::array::from_fn(|p| {
            let c = (TAU * 100.0 * 50.0_f64.powf(p as f64 / 17.0) / rate).cos();
            [c, 2.0 * c * c - 1.0]
        }))
    }

    /// The root mean power of a run of sections.
    fn mean_gain(&self, n: &Numbers) -> f64 {
        // |b0 + b1 z + b2 z^2|^2 on the unit circle is a sum of cosines, so a
        // section is three numbers over three.
        let mut power = [1.0; 18];
        let mut under = [1.0; 18];
        for s in n[..SECTIONS * 5].as_chunks::<5>().0 {
            let sum = |a: f64, b: f64, c: f64| [a * a + b * b + c * c, 2.0 * b * (a + c), 2.0 * a * c];
            let (over, below) = (sum(s[0], s[1], s[2]), sum(1.0, s[3], s[4]));
            for ((p, u), c) in power.iter_mut().zip(&mut under).zip(&self.0) {
                *p *= over[0] + over[1] * c[0] + over[2] * c[1];
                *u *= below[0] + below[1] * c[0] + below[2] * c[1];
            }
        }
        let sum: f64 = power.iter().zip(&under).map(|(p, u)| p / u).sum();
        (sum / 18.0).sqrt()
    }
}

/// The whole cabinet's numbers for both channels, at a mix of the three
/// choices. Between two choices the numbers themselves are mixed, which is a
/// filter as sound as its ends: a second-order section is stable over a
/// convex region of its two poles' numbers.
pub(crate) fn numbers(one: f64, two: f64, position: f64, distance: f64, rate: f64, band: &Band) -> [Two; VALUES] {
    let mut out = [Two::ZERO; VALUES];
    let mut add = |share: f64, left: &Numbers, right: &Numbers| {
        for ((o, l), r) in out.iter_mut().zip(left).zip(right) {
            *o += Two([share * l, share * r]);
        }
    };
    let off = 1.0 - one - two;
    if off > 0.0 {
        let n = line_out(rate);
        add(off, &n, &n);
    }
    if one > 0.0 {
        let n = cabinet(1, position, distance, 0, rate, band);
        add(one, &n, &n);
    }
    if two > 0.0 {
        let side = |s| cabinet(2, position, distance, s, rate, band);
        add(two, &side(0), &side(1));
    }
    out
}

/// Longest late arrival: the floor's at the cloth, at the highest rate this
/// runs at.
const RING: usize = 1024;

pub(crate) struct Cabinet {
    s: [[Two; 2]; SECTIONS],
    ring: Vec<[f32; 2]>,
    head: usize,
    dull: [Two; TAPS],
}

impl Cabinet {
    pub(crate) fn new() -> Self {
        Self {
            s: [[Two::ZERO; 2]; SECTIONS],
            ring: vec![[0.0; 2]; RING],
            head: 0,
            dull: [Two::ZERO; TAPS],
        }
    }

    #[inline(always)]
    pub(crate) fn step(&mut self, n: &[Two; VALUES], x: Two) -> Two {
        let mut v = x;
        for (s, c) in self.s.iter_mut().zip(n[..SECTIONS * 5].as_chunks::<5>().0) {
            let y = v.mla(c[0], s[0]);
            s[0] = v.mla(c[1], s[1]) - y * c[3];
            s[1] = v * c[2] - y * c[4];
            v = y;
        }
        self.head = (self.head + 1) % RING;
        self.ring[self.head] = [v.0[0] as f32, v.0[1] as f32];
        for (t, dull) in self.dull.iter_mut().enumerate() {
            let c = &n[SECTIONS * 5 + t * 3..SECTIONS * 5 + t * 3 + 3];
            if c[1] == Two::ZERO {
                *dull = Two::ZERO;
                continue;
            }
            let mut late = Two::ZERO;
            for ch in 0..2 {
                let d = c[0].0[ch].clamp(0.0, (RING - 2) as f64);
                let i = d as usize;
                let f = d - i as f64;
                let a = f64::from(self.ring[(self.head + RING - i) % RING][ch]);
                let b = f64::from(self.ring[(self.head + RING - i - 1) % RING][ch]);
                late.0[ch] = a + f * (b - a);
            }
            *dull += (late - *dull) * c[2];
            v += *dull * c[1];
        }
        v
    }

    pub(crate) fn flush(&mut self) {
        for s in self.s.iter_mut().flatten() {
            s.flush();
        }
        for d in &mut self.dull {
            d.flush();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.s = [[Two::ZERO; 2]; SECTIONS];
        self.ring.fill([0.0; 2]);
        self.head = 0;
        self.dull = [Two::ZERO; TAPS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 96_000.0;

    fn db(x: f64) -> f64 {
        20.0 * x.max(1.0e-12).log10()
    }

    /// Both sides of the cabinet's answer to a click.
    fn click(one: f64, two: f64, position: f64, distance: f64) -> Vec<Two> {
        let n = numbers(one, two, position, distance, RATE, &Band::new(RATE));
        let mut cab = Cabinet::new();
        (0..32_768).map(|i| cab.step(&n, Two::both(if i == 0 { 1.0 } else { 0.0 }))).collect()
    }

    fn gain(y: &[Two], side: usize, hz: f64) -> f64 {
        let w = TAU * hz / RATE;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            let (s, c) = (w * i as f64).sin_cos();
            re += v.0[side] * c;
            im += v.0[side] * s;
        }
        db(re.hypot(im))
    }

    /// The mean gain, in dB, over a third of an octave round `hz`: what an
    /// ear hears of a response with a reflection's ripple on it.
    fn around(y: &[Two], side: usize, hz: f64) -> f64 {
        let p: f64 = (-4..=4).map(|k| 10.0_f64.powf(gain(y, side, hz * 2.0_f64.powf(f64::from(k) / 24.0)) / 10.0)).sum();
        10.0 * (p / 9.0).log10()
    }

    /// **The load runs as it is drawn**: played a current, its voltage is the
    /// drawing's impedance at every frequency that matters, to 2 %; and the
    /// drawing is a twelve-inch speaker's: about six and a half ohms at its
    /// least, over forty at the cone's resonance, over ten at the top.
    #[test]
    fn the_load_is_the_impedance_on_the_drawing() {
        let rate = 192_000.0;
        let load = Load::new(rate);
        for hz in [40.0, 96.0, 150.0, 400.0, 1_000.0, 4_000.0, 10_000.0] {
            let mut state = LoadState::default();
            let w = TAU * hz / rate;
            let (mut re, mut im) = (0.0, 0.0);
            let period = rate / hz;
            let (from, n) = (96_000, ((40.0 * period).round() as usize).max(9_600));
            for i in 0..from + n {
                let x = Two::both((w * i as f64).sin());
                let v = x * load.z + state.h;
                state.settle(&load, v, v);
                if i >= from {
                    let h = 1.0 - (TAU * (i - from) as f64 / n as f64).cos();
                    re += h * v.0[0] * (w * i as f64).cos();
                    im += h * v.0[0] * (w * i as f64).sin();
                }
            }
            let ran = 2.0 * re.hypot(im) / n as f64;
            let drawn = Load::ohms(hz);
            assert!((ran / drawn - 1.0).abs() < 0.02, "{hz} Hz: {ran:.2} ohm, drawn {drawn:.2}");
        }
        let (cone, least, top) = (Load::ohms(96.0), Load::ohms(400.0), Load::ohms(8_000.0));
        assert!(cone > 40.0 && (6.5..8.0).contains(&least) && top > 15.0, "{cone:.0}, {least:.1}, {top:.1} ohm");
    }

    /// **A guitar cabinet's curve**: up at the box's resonance, a dip where
    /// the back's wave cancels the front's, a presence peak between 2 and
    /// 4 kHz, and nothing much over 8.
    #[test]
    fn the_cabinet_has_a_guitar_cabinets_curve() {
        for (one, two) in [(1.0, 0.0), (0.0, 1.0)] {
            let y = click(one, two, 0.2, 0.15);
            let g = |hz| around(&y, 0, hz);
            let (bottom, dip, mid) = (g(110.0), g(420.0), g(1_000.0));
            let peak = [2_000.0, 2_500.0, 3_000.0, 3_500.0, 4_000.0].map(g).into_iter().fold(f64::MIN, f64::max);
            assert!(bottom > dip + 3.0, "{bottom:.1} dB at the resonance, {dip:.1} in the dip");
            assert!(mid > dip + 1.0, "{mid:.1} dB at 1 kHz, {dip:.1} in the dip");
            assert!(peak > mid + 3.0, "a peak of {peak:.1} dB over {mid:.1}");
            assert!(g(5_000.0) < peak - 2.0 && g(8_000.0) < peak - 13.0 && g(10_000.0) < peak - 20.0,
                "{:.1}, {:.1}, {:.1} dB at 5, 8 and 10 kHz under {peak:.1}", g(5_000.0), g(8_000.0), g(10_000.0));
            assert!(g(40.0) < bottom - 7.0, "{:.1} dB at 40 Hz", g(40.0));
        }
    }

    /// **Nothing in it delays the note.** Every section has its zeros inside
    /// the circle, which is what minimum phase means, and a click comes out
    /// on the sample it went in.
    #[test]
    fn the_cabinet_is_minimum_phase() {
        for (one, two, position, distance) in [(0.0, 0.0, 0.0, 0.0), (1.0, 0.0, 0.0, 0.0), (0.0, 1.0, 1.0, 1.0), (0.3, 0.4, 0.5, 0.5)] {
            let n = numbers(one, two, position, distance, RATE, &Band::new(RATE));
            for side in 0..2 {
                for s in n[..SECTIONS * 5].as_chunks::<5>().0 {
                    let b = [0, 1, 2].map(|k| s[k].0[side] / s[0].0[side]);
                    assert!(b[2].abs() <= 1.0 + 1.0e-9 && b[1].abs() <= 1.0 + b[2] + 1.0e-9, "zeros outside: {b:?}");
                }
            }
            let y = click(one, two, position, distance);
            assert!(y[0].0[0] > 0.0, "nothing on the first sample");
        }
    }

    /// **Off the centre the top comes off, a little more with every step**,
    /// and the rest of the note stays where it was.
    ///
    /// Verified: with the microphone held at the centre every place reads
    /// 10.7 dB and this fails.
    #[test]
    fn the_microphone_to_the_edge_takes_the_top_off_smoothly() {
        let tilt = [0.0, 0.25, 0.5, 0.75, 1.0].map(|p| {
            let y = click(0.0, 1.0, p, 0.15);
            around(&y, 0, 4_000.0) - around(&y, 0, 500.0)
        });
        assert!(tilt.windows(2).all(|w| w[1] < w[0] - 0.5 && w[1] > w[0] - 5.0), "4 kHz over 500 Hz: {tilt:.1?} dB");
        let taken = tilt[0] - tilt[4];
        assert!((8.0..16.0).contains(&taken), "the edge takes {taken:.1} dB off the top");
    }

    /// **Backing away loses the bottom's lift and gains the floor.** The
    /// proximity falls with every step, and the first reflection is late by
    /// the difference of the paths and louder the nearer they come to equal.
    #[test]
    fn backing_away_trades_proximity_for_the_floor() {
        let band = Band::new(RATE);
        let steps = [0.0, 0.25, 0.5, 1.0];
        let lift = steps.map(|d| {
            let y = click(1.0, 0.0, 0.35, d);
            around(&y, 0, 100.0) - around(&y, 0, 1_000.0)
        });
        assert!(lift.windows(2).all(|w| w[1] < w[0]), "100 Hz over 1 kHz: {lift:.1?} dB");
        assert!(lift[0] - lift[3] > 2.0, "{lift:.1?}");
        let floor = steps.map(|d| {
            let n = numbers(1.0, 0.0, 0.35, d, RATE, &band);
            [n[SECTIONS * 5].0[0] / RATE * 1_000.0, n[SECTIONS * 5 + 1].0[0]]
        });
        assert!(floor.windows(2).all(|w| w[1][0] < w[0][0] && w[1][1] > w[0][1]), "the floor: {floor:.2?} ms and gain");
        assert!((1.0..2.2).contains(&floor[3][0]) && (0.1..0.5).contains(&floor[3][1]), "{floor:.2?}");
    }

    /// **Two cones are two cones**: each side of the pair hears its own, and
    /// one cone is the same on both sides to the bit.
    #[test]
    fn a_pair_is_a_little_wider_than_one() {
        let one = click(1.0, 0.0, 0.35, 0.15);
        assert!(one.iter().all(|y| y.0[0].to_bits() == y.0[1].to_bits()), "one cone, two sides");
        let two = click(0.0, 1.0, 0.35, 0.15);
        let apart = [100.0, 400.0, 1_000.0, 2_500.0, 3_700.0, 5_000.0].map(|hz| (gain(&two, 0, hz) - gain(&two, 1, hz)).abs());
        let most = apart.into_iter().fold(0.0, f64::max);
        assert!((0.2..3.0).contains(&most), "the two sides differ by {apart:.2?} dB");
    }

    /// **As loud wherever the microphone stands**: the sections' mean power
    /// over the band is one at every place.
    ///
    /// Verified: without the normalising the first place is 1.69 and this
    /// fails.
    #[test]
    fn moving_the_microphone_does_not_move_the_loudness() {
        let band = Band::new(RATE);
        for cones in [1, 2] {
            for p in [0.0, 0.5, 1.0] {
                for d in [0.0, 0.5, 1.0] {
                    let g = band.mean_gain(&cabinet(cones, p, d, 1, RATE, &band));
                    assert!((g - 1.0).abs() < 1.0e-6, "{g} at {p}, {d}");
                }
            }
        }
    }
}
