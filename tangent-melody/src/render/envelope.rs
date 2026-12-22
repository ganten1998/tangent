//! **The true spectral envelope** (Robel and Rodet 2005): the cepstrally
//! smoothed log spectrum, iterated so the envelope rests on the harmonic
//! peaks instead of averaging through the valleys between them. What lets
//! the vocoder move the harmonics and leave the formants where they were.
//!
//! The iteration is slow when it has to climb out of the valleys, and the
//! pitch is known here, so the vocoder hands over a curve already drawn from
//! peak to peak ([`over_peaks`]). That is most of the answer; the rounds
//! that are left take the corners off it.

use super::spectrum::RealFft;

/// The iteration stops when no peak stands further out than this, in nepers
/// of power (a tenth of a neper is 0.43 dB)...
const CLOSE: f32 = 0.1;
/// ...or after this many rounds.
const ROUNDS: usize = 20;

/// **An envelope fitter for one grid**: `n / 2 + 1` points from zero to
/// half the sample rate.
#[derive(Debug, Clone)]
pub struct Envelope {
    fft: RealFft,
    /// The target the envelope has to cover, mirrored to `n` points.
    top: Vec<f32>,
    env: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Envelope {
    /// `None` for a size that is not a power of two from 4 up.
    #[must_use]
    pub fn new(n: usize) -> Option<Self> {
        let fft = RealFft::new(n)?;
        Some(Self { fft, top: vec![0.0; n], env: vec![0.0; n], re: vec![0.0; n / 2 + 1], im: vec![0.0; n / 2 + 1] })
    }

    /// The number of points a spectrum handed to [`Self::fit`] has.
    #[must_use]
    pub fn points(&self) -> usize {
        self.fft.size() / 2 + 1
    }

    /// **The true envelope of `log_mag`** (natural log, of magnitude or of
    /// power, [`Self::points`] long) with cepstral `order` (about
    /// `rate / (2 * f0)`), the same length and in the same unit.
    pub fn fit(&mut self, log_mag: &[f32], order: usize) -> &[f32] {
        let n = self.fft.size();
        let half = n / 2;
        self.top[..=half].copy_from_slice(&log_mag[..=half]);
        let order = order.clamp(1, half - 1);
        for round in 0..ROUNDS {
            for k in 1..half {
                self.top[n - k] = self.top[k];
            }
            // The log spectrum is even, so its transform is real: the
            // cepstrum, cut off at the order.
            self.fft.forward(&self.top, &mut self.re, &mut self.im);
            self.im.fill(0.0);
            self.re[order + 1..].fill(0.0);
            self.fft.inverse(&mut self.re, &mut self.im, &mut self.env);
            let mut out = 0.0f32;
            for (t, e) in self.top[..=half].iter_mut().zip(&self.env) {
                out = out.max(*t - e);
                *t = t.max(*e);
            }
            if out <= CLOSE || round + 1 == ROUNDS {
                break;
            }
        }
        &self.env[..=half]
    }
}

/// **A smooth curve through the peaks**, level before the first and after
/// the last, on a grid of `out.len()` points. `peaks` are `(position in grid
/// points, level)`, ascending.
///
/// A cubic from each peak to the next, sloping at each as the parabola
/// through it and its neighbours does. A formant's top usually falls between
/// two harmonics, and a straight line there cuts it off and fills the valley
/// beside it: against a voice that really sings the shifted pitch, the
/// harmonics of a straight-line envelope were 2.0 dB off (root mean square,
/// three vowels, 87 to 340 Hz, shifts to seven semitones) and those of this
/// one 1.75.
pub fn over_peaks(peaks: &[(f32, f32)], out: &mut [f32]) {
    let (Some(first), Some(last)) = (peaks.first(), peaks.last()) else {
        out.fill(0.0);
        return;
    };
    let gap = |i: usize| (peaks[i + 1].0 - peaks[i].0).max(1e-6);
    let rise = |i: usize| (peaks[i + 1].1 - peaks[i].1) / gap(i);
    let slope = |i: usize| {
        if i == 0 || i + 1 == peaks.len() {
            0.0
        } else {
            (rise(i - 1) * gap(i) + rise(i) * gap(i - 1)) / (gap(i - 1) + gap(i))
        }
    };
    // The next peak, and the cubic that leads to it.
    let mut next = 0;
    let mut cubic = [0.0f32; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let x = i as f32;
        while next < peaks.len() && peaks[next].0 <= x {
            next += 1;
            if next < peaks.len() {
                let (y0, y1) = (peaks[next - 1].1, peaks[next].1);
                let (d0, d1) = (slope(next - 1) * gap(next - 1), slope(next) * gap(next - 1));
                cubic = [y0, d0, 3.0 * (y1 - y0) - 2.0 * d0 - d1, 2.0 * (y0 - y1) + d0 + d1];
            }
        }
        *o = if next == 0 {
            first.1
        } else if next == peaks.len() {
            last.1
        } else {
            let u = (x - peaks[next - 1].0) / gap(next - 1);
            cubic[0] + u * (cubic[1] + u * (cubic[2] + u * cubic[3]))
        };
    }
}

/// A curve read between its points, held past its ends.
#[must_use]
pub fn read(env: &[f32], x: f32) -> f32 {
    let last = env.len() - 1;
    let x = x.clamp(0.0, last as f32);
    let k = (x as usize).min(last.saturating_sub(1));
    let next = env[(k + 1).min(last)];
    env[k] + (next - env[k]) * (x - k as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A comb of harmonics under a two-formant curve: the envelope finds the
    /// curve on the peaks to about a decibel, which a plain cepstral
    /// smoothing (its first round) misses by many.
    #[test]
    fn the_envelope_rests_on_the_peaks() {
        let n = 512usize;
        let mut e = Envelope::new(n).unwrap();
        let curve = |k: f32| 4.0 * (-((k - 40.0) / 25.0).powi(2)).exp() + 3.0 * (-((k - 120.0) / 40.0).powi(2)).exp() - 0.01 * k;
        let spacing = 8.0f32;
        let comb: Vec<f32> = (0..=n / 2)
            .map(|k| {
                let k = k as f32;
                let d = (k / spacing - (k / spacing).round()).abs() * 2.0;
                curve(k) - 6.0 * d * d
            })
            .collect();
        let order = (n as f32 / (2.0 * spacing)) as usize;
        let got = e.fit(&comb, order).to_vec();
        for h in 2..30 {
            let k = h as f32 * spacing;
            let off = read(&got, k) - curve(k);
            assert!((-0.15..0.5).contains(&off), "harmonic {h}: {off} nepers off the curve");
        }
        let peaks: Vec<(f32, f32)> = (1..32).map(|h| (h as f32 * spacing, curve(h as f32 * spacing))).collect();
        let mut drawn = vec![0.0; n / 2 + 1];
        over_peaks(&peaks, &mut drawn);
        assert_eq!(drawn[8], peaks[0].1);
        assert_eq!(drawn[0], peaks[0].1);
        let got = e.fit(&drawn, order);
        for h in 2..30 {
            let k = h as f32 * spacing;
            let off = read(got, k) - curve(k);
            assert!((-0.15..0.3).contains(&off), "harmonic {h} from the drawn curve: {off} nepers off");
        }
    }
}
