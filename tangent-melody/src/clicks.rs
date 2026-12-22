//! **A click detector that is honest on voices**, for the tests of anything
//! that cuts a voice and puts it together again.
//!
//! A voice is a row of clicks: every closure of the glottis is one. So a jump
//! between two samples proves nothing, and neither does the second difference
//! alone. What a splice leaves is something the voice's own recent past does
//! not predict and that is LARGER than the closures around it. So:
//!
//! 1. the sound is predicted from its own past (linear prediction, a frame of
//!    25 ms every 10), and what is left is kept: the closures, the noise of a
//!    consonant, and any step;
//! 2. the largest of it in every millisecond is held against the fourth
//!    largest of the sixty milliseconds around it, which is a closure's own
//!    height down to a voice of 82 Hz (with forty it was not at 110, and half
//!    of a chest voice's closures stood out), and stays so with two clicks in
//!    reach of each other;
//! 3. what stands far enough out is a click, unless it is too quiet to hear.
//!
//! A take has some of its own: a consonant after a silence, a voice that
//! starts at once, a mouth. So a render is never asked for none of them. It is
//! asked for none that the take does not have in the same place
//! ([`added`]).
//!
//! Beside [`crate::synth`] and behind the same feature: no shipped build
//! holds it.

use std::f64::consts::TAU;

/// How far over its neighbourhood a click stands. The synthetic singer's own
/// closures reach 3.5, at 96 kHz. A real take passes it about once in two
/// seconds, at a consonant or a breath.
pub const STANDS_OUT: f64 = 4.0;
/// How far under the loudest residual of the whole sound a click may lie and
/// still count, as a share of it (46 dB).
const HEARD: f64 = 0.005;
/// The neighbourhood's half width, in milliseconds.
const AROUND: usize = 30;
/// Which of the neighbourhood's milliseconds is the measure of it.
const RANK: usize = 3;

/// One click: the frame it is on, how many times over its neighbourhood it
/// stands, and how high it is by itself, in the sound's own units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    pub at: usize,
    pub by: f64,
    pub high: f64,
}

/// **What each millisecond holds that its past did not predict**: the frame
/// of its largest residual, and how far that stands out.
#[must_use]
pub fn profile(x: &[f32], rate: u32) -> Vec<Click> {
    let left = residual(x, f64::from(rate));
    let ms = (rate as usize / 1000).max(1);
    let tops: Vec<(usize, f64)> = left
        .chunks(ms)
        .enumerate()
        .map(|(i, c)| {
            let (k, v) = c.iter().enumerate().fold((0, 0.0f32), |m, (k, v)| if v.abs() > m.1 { (k, v.abs()) } else { m });
            (i * ms + k, f64::from(v))
        })
        .collect();
    let floor = HEARD * tops.iter().fold(0.0f64, |m, t| m.max(t.1));
    (0..tops.len())
        .map(|i| {
            let near = i.saturating_sub(AROUND)..(i + AROUND + 1).min(tops.len());
            // The millisecond itself and its two neighbours are the click.
            let mut around: Vec<f64> = near.filter(|k| k.abs_diff(i) > 1).map(|k| tops[k].1).collect();
            around.sort_by(|a, b| b.total_cmp(a));
            let own = around.get(RANK).or(around.last()).copied().unwrap_or(0.0);
            Click { at: tops[i].0, by: if tops[i].1 > floor { tops[i].1 / own.max(floor) } else { 0.0 }, high: tops[i].1 }
        })
        .collect()
}

/// **The clicks of a sound**, one for a cluster closer than 3 ms.
#[must_use]
pub fn find(x: &[f32], rate: u32) -> Vec<Click> {
    pick(&profile(x, rate), rate)
}

fn pick(profile: &[Click], rate: u32) -> Vec<Click> {
    let apart = rate as usize * 3 / 1000;
    let mut out: Vec<Click> = Vec::new();
    for c in profile.iter().filter(|c| c.by >= STANDS_OUT) {
        match out.last_mut() {
            Some(l) if c.at - l.at < apart => {
                if c.by > l.by {
                    *l = *c;
                }
            }
            _ => out.push(*c),
        }
    }
    out
}

/// **The clicks a render has and its take does not**: `from` answers for
/// each frame of the render which frame of the take it plays, and a click
/// counts when nothing the take has within 15 ms of there is at least three
/// quarters as HIGH. How far that stood out in the take is not asked: a
/// consonant with a breath cut short beside it stands further out than it did,
/// and four such on two real takes were in verbatim copies of them.
#[must_use]
pub fn added(take: &[f32], render: &[f32], rate: u32, from: &dyn Fn(usize) -> f64) -> Vec<Click> {
    let sung = profile(take, rate);
    let ms = f64::from(rate) / 1000.0;
    let mut out = pick(&profile(render, rate), rate);
    out.retain(|c| {
        let at = from(c.at) / ms;
        let near = (at - 15.0).max(0.0) as usize..((at + 16.0).max(0.0) as usize).min(sung.len());
        let own = sung.get(near).unwrap_or_default().iter().fold(0.0f64, |m, s| m.max(s.high));
        own < 0.75 * c.high
    });
    out
}

/// What is left of `x` when its own recent past has predicted it: frames of
/// 25 ms every 10, faded from one frame's predictor into the next's.
fn residual(x: &[f32], rate: f64) -> Vec<f32> {
    let hop = (0.010 * rate).round().max(1.0) as usize;
    let half = (0.0125 * rate).round().max(1.0) as usize;
    // Enough for the formants below 10 kHz. More would only model the top of
    // the band, which is empty in most voices.
    let order = ((rate / 1000.0).round() as usize + 2).min(32);
    let window: Vec<f64> = (0..2 * half).map(|i| 0.5 - 0.5 * (TAU * (i as f64 + 0.5) / (2 * half) as f64).cos()).collect();
    let mut out = vec![0.0f32; x.len()];
    let mut frame = vec![0.0f64; 2 * half];
    let mut lags = vec![0.0f64; order + 1];
    for centre in (0..x.len() + hop).step_by(hop) {
        for (i, (f, w)) in frame.iter_mut().zip(&window).enumerate() {
            *f = (centre + i).checked_sub(half).and_then(|k| x.get(k)).map_or(0.0, |v| f64::from(*v)) * w;
        }
        for (l, r) in lags.iter_mut().enumerate() {
            *r = frame[l..].iter().zip(&frame).map(|(a, b)| a * b).sum();
        }
        if lags[0] <= 0.0 {
            continue;
        }
        // Noise 80 dB down, so that a voice with nothing above 16 kHz is not
        // predicted from that nothing.
        lags[0] *= 1.0 + 1e-8;
        let a = predictor(&lags);
        for k in centre.saturating_sub(hop)..(centre + hop).min(x.len()) {
            let fade = 1.0 - k.abs_diff(centre) as f64 / hop as f64;
            let guess: f64 = a.iter().zip(1..=k).map(|(a, i)| a * f64::from(x[k - i])).sum();
            out[k] += (fade * (f64::from(x[k]) - guess)) as f32;
        }
    }
    out
}

/// Levinson and Durbin: `x[n]` is near the sum of `a[i] * x[n - 1 - i]`.
fn predictor(lags: &[f64]) -> Vec<f64> {
    let order = lags.len() - 1;
    let mut a = vec![0.0; order];
    let mut before = a.clone();
    let mut error = lags[0];
    for i in 0..order {
        let k = (lags[i + 1] - (0..i).map(|j| a[j] * lags[i - j]).sum::<f64>()) / error;
        before[..i].copy_from_slice(&a[..i]);
        for j in 0..i {
            a[j] = before[j] - k * before[i - 1 - j];
        }
        a[i] = k;
        error *= 1.0 - k * k;
        if error <= 0.0 {
            break;
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{sing, SynthNote, Vibrato, VoiceSpec};

    /// **It hears a step and not a voice.** A held vowel with vibrato has no
    /// click in it, chest or head, at any rate (its first and last 40 ms are
    /// left out: a closure coming out of digital silence does stand out, and
    /// 45 dB down). The same vowel with a tenth
    /// of a period cut out of the middle has one, there; so has one whose
    /// level steps by a tenth of its peak.
    #[test]
    fn it_hears_a_splice_and_not_a_glottis() {
        for rate in [44_100u32, 48_000, 96_000] {
            for cents in [4500.0f32, 5700.0, 7000.0] {
                let v = Vibrato::new(5.5, 40.0);
                let (x, t) = sing(&VoiceSpec::new(rate).note(SynthNote::new(cents, 1.0).vibrato(v)));
                let edge = rate as usize / 25;
                let body = t.notes[0].vowel as usize + edge..t.notes[0].end as usize - edge;
                let find = |x: &[f32], rate: u32| -> Vec<Click> { find(x, rate).into_iter().filter(|c| body.contains(&c.at)).collect() };
                assert_eq!(find(&x, rate), [], "{rate} {cents}: a voice is not a click");
                let at = t.epochs[t.epochs.len() / 2] as usize + rate as usize / 1500;
                let gone = (f64::from(rate) / crate::hz_of_cents(f64::from(cents)) * 0.1) as usize;
                let cut = [&x[..at], &x[at + gone..]].concat();
                let found = find(&cut, rate);
                assert!(found.len() == 1 && found[0].at.abs_diff(at) < rate as usize / 500, "{rate} {cents}: a cut at {at} gives {found:?}");
                let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let step: Vec<f32> = x.iter().enumerate().map(|(i, v)| if i < at { *v } else { v + 0.1 * peak }).collect();
                let found = find(&step, rate);
                assert!(found.len() == 1 && found[0].at.abs_diff(at) < rate as usize / 500, "{rate} {cents}: a step at {at} gives {found:?}");
                // And the take's own clicks are the take's.
                assert_eq!(added(&cut, &cut, rate, &|n| n as f64), []);
                assert_eq!(added(&x, &cut, rate, &|n| n as f64).len(), 1);
            }
        }
    }
}
