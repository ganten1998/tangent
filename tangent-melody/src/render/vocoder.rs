//! **Phase vocoder pitch shift with formant preservation.**
//!
//! After Laroche and Dolson (1999): the analysis and the synthesis share one
//! hop, and the shift is made in the spectrum, by picking up the bins around
//! each peak as one rigid piece, moving them to the new frequency and
//! turning them by the phase that frequency has gained since the run began.
//! Nothing is resampled, so nothing changes length and frame `t` of the
//! render is always over frame `t` of the source.
//!
//! The melody is known here, which removes the two weak points of the
//! general method. The peaks need no picking: the pieces are the harmonics'
//! own bands, half a fundamental to each side. And the phases need no
//! tracking from frame to frame: harmonic `h` turns by `h * theta`, one
//! curve for the whole run ([`super::bend`]), so the harmonics keep their
//! places against each other (the pulse stays a pulse) and no frame depends
//! on the one before.
//!
//! The window follows the pitch, four periods long, which is just enough to
//! hold each harmonic's main lobe inside its own band and no longer than it
//! has to be. Every band is scaled by the ratio of the true envelope
//! ([`super::envelope`]) where it lands to where it was, so a vowel keeps
//! its formants (R5), and by the square root of the shift, so that fewer or
//! more harmonics under the same envelope carry the same power.
//!
//! One envelope, one curve and one set of bands serve every channel, so what
//! the channels are to each other does not change.

use super::bend::Bend;
use super::envelope::{over_peaks, read, Envelope};
use super::spectrum::RealFft;
use super::Segment;
use crate::detmath;

/// The window, in hops: overlapped four times, a Hann in and a Hann out.
const OVERLAP: usize = 4;
/// Hops come in steps of a twelfth of an octave, so windows can be kept.
const STEPS_PER_OCTAVE: f64 = 12.0;
/// The shortest hop, seconds. A high voice does not need frames closer than
/// this, and a longer window hears it better.
const MIN_HOP_S: f64 = 0.0025;
/// The transform is at least this much longer than the window: the bins are
/// then close enough together to read between them.
const PADDING: f64 = 1.6;
/// The most a band is turned up or down, nepers of amplitude (52 dB). A
/// stop for damaged input and not a limit on the shift: a band lands on the
/// envelope that was measured there, never above it, and a voice that falls
/// steeply needs 35 dB at seven semitones down.
const MAX_GAIN: f32 = 6.0;
/// Extra bins at both ends of a spectrum, so reading between bins never
/// checks a bound.
const PAD: usize = 4;

/// One channel's scratch.
#[derive(Debug, Default)]
struct Channel {
    re: Vec<f32>,
    im: Vec<f32>,
}

/// A window, the hop it belongs to and the transform it is seen through.
#[derive(Debug)]
struct Window {
    hop: usize,
    n: usize,
    /// The right half of a Hann, the centre first.
    half: Vec<f32>,
}

impl Window {
    fn new(hop: usize) -> Self {
        let len = OVERLAP * hop;
        let n = ((len as f64 * PADDING).ceil() as usize).next_power_of_two();
        let turn = std::f64::consts::TAU;
        let half: Vec<f32> = (0..len / 2).map(|i| (0.5 + 0.5 * detmath::cos(turn * i as f64 / len as f64)) as f32).collect();
        Self { hop, n, half }
    }
}

/// **The backend and what it keeps between runs**: transforms and windows by
/// size. What it renders depends on none of it.
#[derive(Debug)]
pub struct Vocoder {
    rate: u32,
    transforms: Vec<Option<RealFft>>,
    envelopes: Vec<Option<Envelope>>,
    windows: Vec<Option<Window>>,
    channels: Vec<Channel>,
    out_re: Vec<f32>,
    out_im: Vec<f32>,
    frame: Vec<f32>,
    power: Vec<f32>,
    drawn: Vec<f32>,
    peaks: Vec<(f32, f32)>,
    gains: Vec<f32>,
}

fn slot<T>(slots: &mut Vec<Option<T>>, at: usize, make: impl FnOnce() -> Option<T>) -> Option<&mut T> {
    if slots.len() <= at {
        slots.resize_with(at + 1, || None);
    }
    if slots[at].is_none() {
        slots[at] = make();
    }
    slots[at].as_mut()
}

impl Vocoder {
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            transforms: Vec::new(),
            envelopes: Vec::new(),
            windows: Vec::new(),
            channels: Vec::new(),
            out_re: Vec::new(),
            out_im: Vec::new(),
            frame: Vec::new(),
            power: Vec::new(),
            drawn: Vec::new(),
            peaks: Vec::new(),
            gains: Vec::new(),
        }
    }

    /// Which window a fundamental of `omega` radians a frame is seen
    /// through, as its place in the ladder of hops.
    fn step(&self, omega: f64) -> usize {
        let hop = (std::f64::consts::TAU / omega).max(MIN_HOP_S * f64::from(self.rate)).max(4.0);
        (STEPS_PER_OCTAVE * detmath::ln(hop) / std::f64::consts::LN_2).ceil() as usize
    }

    fn window(slots: &mut Vec<Option<Window>>, step: usize) -> Option<&mut Window> {
        slot(slots, step, || {
            Some(Window::new(detmath::exp(step as f64 / STEPS_PER_OCTAVE * std::f64::consts::LN_2).ceil() as usize))
        })
    }

    /// **Render one run**: every channel of `src` over `bend`'s frames.
    pub fn shift(&mut self, src: &Segment, bend: &Bend) -> Vec<Vec<f32>> {
        let len = bend.end - bend.start;
        let mut out = vec![vec![0.0f32; len]; src.channels.len()];
        let mut norm = vec![0.0f32; len];
        self.channels.resize_with(src.channels.len(), Channel::default);
        let first = self.step(bend.at(bend.start as f64).omega);
        let Some(w) = Self::window(&mut self.windows, first) else { return out };
        let mut t = bend.start as i64 - w.hop as i64;
        loop {
            let step = self.step(bend.at(t as f64).omega);
            let Some(hop) = self.frame(src, bend, t, step, &mut out, &mut norm) else { return out };
            if t >= (bend.end + hop) as i64 {
                break;
            }
            t += hop as i64;
        }
        for chan in &mut out {
            for (y, n) in chan.iter_mut().zip(&norm) {
                *y /= n.max(1e-6);
            }
        }
        out
    }

    /// One frame centred on source frame `t`, added into `out`. Answers the
    /// hop to the next.
    fn frame(&mut self, src: &Segment, bend: &Bend, t: i64, step: usize, out: &mut [Vec<f32>], norm: &mut [f32]) -> Option<usize> {
        let at = bend.at(t as f64);
        let window = Self::window(&mut self.windows, step)?;
        let half = window.half.len();
        let n = window.n;
        let fft = slot(&mut self.transforms, n.trailing_zeros() as usize, || RealFft::new(n))?;
        let bins = n / 2;
        let per_bin = std::f64::consts::TAU / n as f64;

        // In: each channel, windowed, its centre at time zero.
        self.frame.resize(n, 0.0);
        self.power.clear();
        self.power.resize(bins + 1, 0.0);
        for (chan, x) in self.channels.iter_mut().zip(&src.channels) {
            self.frame.fill(0.0);
            let (right, left) = self.frame.split_at_mut(half);
            let left = &mut left[n - 2 * half..];
            let centre = (t - src.base) as usize;
            for ((r, x), w) in right.iter_mut().zip(&x[centre..centre + half]).zip(&window.half) {
                *r = x * w;
            }
            // left[half - i] is time -i.
            for ((l, x), w) in left[1..].iter_mut().zip(&x[centre + 1 - half..centre]).zip(window.half[1..].iter().rev()) {
                *l = x * w;
            }
            chan.re.resize(bins + 1 + 2 * PAD, 0.0);
            chan.im.resize(bins + 1 + 2 * PAD, 0.0);
            fft.forward(&self.frame, &mut chan.re[PAD..=PAD + bins], &mut chan.im[PAD..=PAD + bins]);
            for i in 1..=PAD {
                (chan.re[PAD - i], chan.im[PAD - i]) = (chan.re[PAD + i], -chan.im[PAD + i]);
                (chan.re[PAD + bins + i], chan.im[PAD + bins + i]) = (chan.re[PAD + bins - i], -chan.im[PAD + bins - i]);
            }
            for ((p, re), im) in self.power.iter_mut().zip(&chan.re[PAD..]).zip(&chan.im[PAD..]) {
                *p += re * re + im * im;
            }
        }

        // The harmonics' bands, their levels, and the envelope over them.
        let f0 = at.omega / per_bin;
        let harmonics = ((bins as f64 / f0 + 0.5).ceil() as usize).saturating_sub(1).max(1);
        // The harmonics are 1 / f0 apart and say nothing finer than half of
        // that: the order the paper gives. The curve handed over has no
        // valleys for a higher one to fall into, and half as much again
        // follows the peaks closer.
        let order = (1.5 * std::f64::consts::PI / at.omega) as usize;
        let grid = (3 * order).next_power_of_two().clamp(64, n);
        let envelope = slot(&mut self.envelopes, grid.trailing_zeros() as usize, || Envelope::new(grid))?;
        let to_grid = grid as f32 / n as f32;
        let floor = self.power.iter().fold(0.0f32, |a, b| a.max(*b)) * 1e-10 + 1e-30;
        self.peaks.clear();
        for h in 1..=harmonics {
            // A quarter of a band to each side of where the harmonic is: far
            // enough to find it, not so far as to find its neighbour.
            let lo = ((h as f64 - 0.25) * f0) as usize;
            let hi = (((h as f64 + 0.25) * f0).ceil() as usize).min(bins);
            let Some(top) = self.power.get(lo..=hi) else { break };
            let (mut k, mut p) = (0, 0.0f32);
            for (i, v) in top.iter().enumerate() {
                if *v > p {
                    (k, p) = (i, *v);
                }
            }
            let k = if p > 0.0 { lo + k } else { (lo + hi) / 2 };
            self.peaks.push((k as f32 * to_grid, detmath::ln_f32(p.max(floor))));
        }
        self.drawn.resize(envelope.points(), 0.0);
        over_peaks(&self.peaks, &mut self.drawn);
        let env = envelope.fit(&self.drawn, order);
        let shift = at.slope / per_bin;
        // From nepers of power to amplitude: the halves.
        let level = 0.5 * detmath::ln_f32(at.ratio as f32);
        self.gains.clear();
        for (i, (x, _)) in self.peaks.iter().enumerate() {
            let to = x + ((i + 1) as f64 * shift) as f32 * to_grid;
            let g = 0.5 * (read(env, to) - read(env, *x));
            self.gains.push(detmath::exp_f32(g.clamp(-MAX_GAIN, MAX_GAIN) + level));
        }

        // Out: each band moved, turned and scaled, for each channel alike.
        let (turn_re, turn_im) = (detmath::cos(at.theta), detmath::sin(at.theta));
        for (chan, y) in self.channels.iter().zip(out.iter_mut()) {
            self.out_re.clear();
            self.out_re.resize(bins + 1, 0.0);
            self.out_im.clear();
            self.out_im.resize(bins + 1, 0.0);
            // Below half the fundamental there is no voice: rumble and the
            // room stay where they are.
            let bass = ((0.5 * f0).ceil() as usize).min(bins + 1);
            self.out_re[..bass].copy_from_slice(&chan.re[PAD..PAD + bass]);
            self.out_im[..bass].copy_from_slice(&chan.im[PAD..PAD + bass]);
            let (mut zr, mut zi) = (1.0f64, 0.0f64);
            let mut above = bass;
            for (i, gain) in self.gains.iter().enumerate() {
                let h = (i + 1) as f64;
                (zr, zi) = (zr * turn_re - zi * turn_im, zr * turn_im + zi * turn_re);
                let d = h * shift;
                let lo = ((h - 0.5) * f0 + d).ceil().max(1.0);
                // Neither past the top where it lands nor where it is from.
                let hi = ((h + 0.5) * f0 + d).ceil().min((bins + 1) as f64 + d.floor().min(0.0));
                above = above.max(hi.max(0.0) as usize);
                if hi <= lo {
                    continue;
                }
                let (lo, hi) = (lo as usize, hi as usize);
                // Bin j comes from j - d = (j - whole) - part.
                let whole = d.floor();
                let from = (lo as i64 - whole as i64 + PAD as i64) as usize;
                let part = (d - whole) as f32;
                let (gr, gi) = (zr as f32 * gain, zi as f32 * gain);
                move_band(
                    (&chan.re[from - 2..], &chan.im[from - 2..]),
                    part,
                    (gr, gi),
                    (&mut self.out_re[lo..hi], &mut self.out_im[lo..hi]),
                );
            }
            // A shift down leaves the top of the spectrum empty. What was
            // sung there is breath, not pitch, and it stays.
            for j in above..=bins {
                self.out_re[j] = chan.re[PAD + j];
                self.out_im[j] = chan.im[PAD + j];
            }
            fft.inverse(&mut self.out_re, &mut self.out_im, &mut self.frame);
            let t = t - bend.start as i64;
            for (i, w) in window.half.iter().enumerate() {
                let i = i as i64;
                if let Some(o) = usize::try_from(t + i).ok().and_then(|k| y.get_mut(k)) {
                    *o += w * self.frame[i as usize];
                }
                if i > 0 {
                    if let Some(o) = usize::try_from(t - i).ok().and_then(|k| y.get_mut(k)) {
                        *o += w * self.frame[n - i as usize];
                    }
                }
            }
        }
        let t = t - bend.start as i64;
        for (i, w) in window.half.iter().enumerate() {
            let i = i as i64;
            if let Some(o) = usize::try_from(t + i).ok().and_then(|k| norm.get_mut(k)) {
                *o += w * w;
            }
            if i > 0 {
                if let Some(o) = usize::try_from(t - i).ok().and_then(|k| norm.get_mut(k)) {
                    *o += w * w;
                }
            }
        }
        Some(window.hop)
    }

    /// How far outside a run its frames read, in source frames.
    #[must_use]
    pub fn margin(&mut self, bend: &Bend) -> usize {
        // The lowest pitch a bend holds sets the longest window; the frames
        // stand up to a hop outside the run.
        let step = self.step(bend.lowest_omega());
        Self::window(&mut self.windows, step).map_or(0, |w| 2 * w.hop + w.half.len() + 1)
    }
}

/// The cubic through the bins at -2, -1, 0 and 1, read at `-part`.
fn between(part: f32) -> [f32; 4] {
    let a = -part;
    [
        -(a + 1.0) * a * (a - 1.0) / 6.0,
        (a + 2.0) * a * (a - 1.0) / 2.0,
        -(a + 2.0) * (a + 1.0) * (a - 1.0) / 2.0,
        (a + 2.0) * (a + 1.0) * a / 6.0,
    ]
}

/// **Add one band, moved by a whole number of bins and `part` of one more**,
/// turned and scaled by the complex gain. `re` and `im` begin two bins below
/// the first one wanted: a cubic through four bins reads between them, which
/// for a frame that fills just over half of its transform is close to exact
/// where the window has its weight.
fn move_band((re, im): (&[f32], &[f32]), part: f32, (gr, gi): (f32, f32), (out_re, out_im): (&mut [f32], &mut [f32])) {
    let c = between(part);
    let len = out_re.len();
    let (re, im) = (&re[..len + 3], &im[..len + 3]);
    let out_im = &mut out_im[..len];
    for i in 0..len {
        let x = c[0] * re[i] + c[1] * re[i + 1] + c[2] * re[i + 2] + c[3] * re[i + 3];
        let y = c[0] * im[i] + c[1] * im[i + 1] + c[2] * im[i + 2] + c[3] * im[i + 3];
        out_re[i] += x * gr - y * gi;
        out_im[i] += x * gi + y * gr;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Analysis;
    use crate::plan::PitchRegion;
    use crate::render::bend::runs;
    use std::f64::consts::TAU;

    /// **Against the arithmetic.** A voice made of cosines under an envelope
    /// that is a straight line in decibels (which any envelope estimate can
    /// get right) has an exact render: the same cosines turned by theta and
    /// scaled by the line. The vocoder's is that render to within 35 dB, on a
    /// steady voice and through a vibrato, up and down. Read straight between
    /// bins and not through the cubic, it is 32; with a shift down allowed to
    /// read past the top of the spectrum, it is a panic.
    #[test]
    fn a_voice_of_cosines_renders_to_the_cosines_it_should() {
        const RATE: f64 = 48_000.0;
        let n = 36_000usize;
        for (f0, vibrato) in [(110.0, 0.0), (203.7, 40.0), (310.0, 25.0)] {
            let hz = |t: f64| f0 * (vibrato / 1200.0 * (TAU * 5.5 * t).sin()).exp2();
            let level = |f: f64| 0.05 * (-f / 1500.0).exp();
            let mut phases = Vec::with_capacity(n);
            let mut phase = 0.0;
            for i in 0..n {
                phases.push(phase);
                phase += TAU * hz((i as f64 + 0.5) / RATE) / RATE;
            }
            // A phase per harmonic, as a throat gives them.
            let sum = |f: f64, at: f64, r: f64| -> f64 {
                (1..=(0.45 * RATE / f / r.max(1.0)) as usize)
                    .map(|h| h as f64)
                    .map(|h| r.sqrt() * level(h * f * r) * (h * at + 0.4 * h * h).cos())
                    .sum()
            };
            let x: Vec<f32> = phases.iter().enumerate().map(|(i, p)| sum(hz(i as f64 / RATE), *p, 1.0) as f32).collect();
            let mut a = Analysis::empty(48_000, n as u64, 0);
            a.f0_cents = (0..150).map(|h| crate::cents_of_hz(hz(f64::from(h) * 0.005)) as f32).collect::<Vec<_>>().into();
            for cents in [-300.0f32, -100.0, 40.0, 100.0, 300.0] {
                let r = PitchRegion { start: 0, end: n as u64, hop0: 0, delta_c: vec![cents; 150].into() };
                let b = &runs(&a, &r, n as u64)[0];
                let mut v = Vocoder::new(48_000);
                let margin = v.margin(b);
                let y = &v.shift(&Segment::cut(&x, 1, b, margin), b)[0];
                let ratio = f64::from(cents / 1200.0).exp2();
                let (mut off, mut whole) = (0.0, 0.0);
                for i in (6000..30_000).step_by(3) {
                    let want = sum(hz(i as f64 / RATE), phases[i] + b.at(i as f64).theta, ratio);
                    off += (f64::from(y[i]) - want).powi(2);
                    whole += want * want;
                }
                let db = 10.0 * (whole / off).log10();
                assert!(db > 35.0, "{f0} Hz, {cents} cents: only {db:.1} dB over the error");
            }
        }
    }
}
