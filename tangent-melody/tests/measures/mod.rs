//! **What more than one file of laws measures with**: the vowel, by fitting a
//! vocal tract to a voice's harmonics, and the material for it.

use std::f64::consts::TAU;

use tangent_melody::synth::{sing, Formants, SynthNote, Truth, VoiceSpec};

/// One harmonic at one moment: hertz, and dB over the glottis's own level.
pub type Point = (f64, f64);

/// **The singer's glottis, in dB at `turns` cycles a period**, straight
/// between the harmonics: that is all of it the voice ever sounds.
fn glottis(turns: f64) -> f64 {
    let below = turns.floor().max(1.0);
    let part = (turns - below).max(0.0);
    (1.0 - part) * pulse(below) + if part > 0.0 { part * pulse(below + 1.0) } else { 0.0 }
}

/// The transform of one pulse of the singer's flow derivative, `2u - 3u^2`
/// over an open phase of 0.6 (`synth`'s own account of itself), in dB.
fn pulse(turns: f64) -> f64 {
    const STEPS: usize = 400;
    let (mut re, mut im) = (0.0, 0.0);
    for i in 0..STEPS {
        let u = (i as f64 + 0.5) / STEPS as f64;
        let (s, c) = (TAU * turns * 0.6 * u).sin_cos();
        re += (2.0 * u - 3.0 * u * u) * c;
        im += (2.0 * u - 3.0 * u * u) * s;
    }
    10.0 * (re * re + im * im).log10()
}

/// The level the vocal tract gives every harmonic below 3.5 kHz, in the
/// notes' cores, every fourth hop. The pitch is known, so each is read by
/// projecting the sound on it; no transform and no cepstrum, so nothing the
/// renderer uses. The glottis is divided out where it was SUNG: an envelope
/// that was kept is the tract times the glottis of the source's pitch, at
/// whatever frequency a harmonic now stands.
pub fn harmonics(y: &[f32], t: &Truth, shift: f64) -> Vec<Point> {
    let rate = f64::from(t.rate);
    let mut points = Vec::new();
    for n in &t.notes {
        let (lo, hi) = (n.vowel as f64 / rate + 0.08, n.end as f64 / rate - 0.08);
        for h in ((lo / t.hop_s).ceil() as usize..(hi / t.hop_s) as usize).step_by(4) {
            let hz = tangent_melody::hz_of_cents(f64::from(t.f0_cents[h]) + shift);
            let centre = h as f64 * t.hop_s * rate;
            let half = (2.0 * rate / hz).round();
            let ratio = (shift / 1200.0).exp2();
            let mut k = 1.0;
            while k * hz < 3500.0 {
                let turn = TAU * k * hz / rate;
                let (mut re, mut im) = (0.0, 0.0);
                for i in (centre - half).ceil() as usize..=(centre + half) as usize {
                    let d = i as f64 - centre;
                    let w = 0.5 + 0.5 * (0.5 * TAU * d / half).cos();
                    let (s, c) = (turn * d).sin_cos();
                    re += w * f64::from(y[i]) * c;
                    im += w * f64::from(y[i]) * s;
                }
                points.push((k * hz, 10.0 * ((re * re + im * im) / (half * half)).max(1e-20).log10() - glottis(k * ratio)));
                k += 1.0;
            }
        }
    }
    points
}

/// Three resonators in a row under a gain, in dB at every point. `v` is the
/// logs of the three frequencies and the three bandwidths, then the gain.
fn tract(v: &[f64; 7], points: &[Point]) -> Vec<f64> {
    let poles: [(f64, f64); 3] = std::array::from_fn(|i| (v[i].exp(), (0.5 * v[3 + i].exp()).powi(2)));
    let still: f64 = poles.iter().map(|(hz, w)| hz * hz + w).product();
    points
        .iter()
        .map(|(f, _)| {
            let there: f64 = poles.iter().map(|(hz, w)| ((f - hz) * (f - hz) + w) * ((f + hz) * (f + hz) + w)).product();
            v[6] + 10.0 * (still * still / there).log10()
        })
        .collect()
}

/// **F1 and F2, by fitting a vocal tract to what was measured**: the
/// classic analysis by synthesis (Bell et al. 1961), least squares over
/// every harmonic of every note at once. The notes slide through an octave,
/// so between them the harmonics cover the band far more closely than those
/// of any one moment do. Nothing is told where the formants are: the fit
/// starts from every corner of the vowel space and the best end wins.
pub fn formants(points: &[Point]) -> [f64; 2] {
    let top = points.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p.1));
    let points: Vec<_> = points.iter().copied().filter(|p| p.1 > top - 50.0).collect();
    // Every start on a seventh of the points, then the best end on them all.
    let few: Vec<_> = points.iter().copied().step_by(7).collect();
    let mut best = (f64::INFINITY, [0.0f64; 7]);
    for f1 in [250.0f64, 450.0, 800.0] {
        for f2 in [900.0f64, 1500.0, 2300.0] {
            let end = descend([f1.ln(), f2.ln(), 2900f64.ln(), 90f64.ln(), 110f64.ln(), 150f64.ln(), top], &few);
            if end.0 < best.0 {
                best = end;
            }
        }
    }
    let (_, v) = descend(best.1, &points);
    let mut f = [v[0].exp(), v[1].exp(), v[2].exp()];
    f.sort_by(f64::total_cmp);
    [f[0], f[1]]
}

/// Levenberg and Marquardt, from `v` to the nearest best fit, and its error.
fn descend(mut v: [f64; 7], points: &[Point]) -> (f64, [f64; 7]) {
    let error = |v: &[f64; 7]| tract(v, points).iter().zip(points).map(|(at, p)| (at - p.1).powi(2)).sum::<f64>();
    let (mut e, mut damp) = (error(&v), 1.0);
    for _ in 0..60 {
        let mut m = [[0.0f64; 8]; 7];
        let at = tract(&v, points);
        let moved: [Vec<f64>; 7] = std::array::from_fn(|i| {
            let mut w = v;
            w[i] += 1e-4;
            tract(&w, points)
        });
        for (k, (at, p)) in at.iter().zip(points).enumerate() {
            let slope: [f64; 7] = std::array::from_fn(|i| (moved[i][k] - at) / 1e-4);
            for i in 0..7 {
                for j in 0..7 {
                    m[i][j] += slope[i] * slope[j];
                }
                m[i][7] += slope[i] * (p.1 - at);
            }
        }
        for (i, row) in m.iter_mut().enumerate() {
            row[i] *= 1.0 + damp;
            row[i] += 1e-9;
        }
        let step = solve(m);
        // A bandwidth stays one a throat can have: 30 to 400 Hz.
        let next: [f64; 7] = std::array::from_fn(|i| match i {
            0..3 => v[i] + step[i].clamp(-0.3, 0.3),
            3..6 => (v[i] + step[i].clamp(-0.3, 0.3)).clamp(30f64.ln(), 400f64.ln()),
            _ => v[i] + step[i],
        });
        let after = error(&next);
        if after < e {
            let done = e - after < 1e-6 * e;
            (v, e, damp) = (next, after, damp * 0.3);
            if done {
                break;
            }
        } else {
            damp *= 4.0;
        }
    }
    (e, v)
}

/// Gauss and Jordan with pivots, for a system this small.
fn solve(mut m: [[f64; 8]; 7]) -> [f64; 7] {
    for i in 0..7 {
        let p = (i..7).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap();
        m.swap(i, p);
        for r in (0..7).filter(|r| *r != i) {
            let f = m[r][i] / m[i][i];
            let pivot = m[i];
            for (x, p) in m[r].iter_mut().zip(pivot).skip(i) {
                *x -= f * p;
            }
        }
    }
    std::array::from_fn(|i| m[i][7] / m[i][i])
}

/// A chest voice on one vowel, sliding up through a whole octave from E2 in
/// eight notes, so that no pitch is asked twice and none is left out: how
/// close a harmonic comes to a formant is luck, and one pitch would measure
/// the luck. Low on purpose: seven semitones up, its first harmonic is still
/// under every F1 here. A formant below the voice's fundamental is one
/// nothing can measure, or hear.
pub fn vowel(rate: u32, sung: Formants, shift: f32) -> (Vec<f32>, Truth) {
    let mut spec = VoiceSpec::new(rate);
    spec.formants = sung;
    for k in 0..8u8 {
        spec = spec.note(SynthNote::new(4075.0 + 150.0 * f32::from(k) + shift, 0.45).drift(150.0)).rest(0.1);
    }
    sing(&spec)
}

pub const VOWELS: [Formants; 3] = [Formants::A, Formants::I, Formants::U];

/// How far apart two pairs of formants are at most, as a share.
pub fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a / b - 1.0).abs()).fold(0.0, f64::max)
}

pub fn percentile(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() { f64::NAN } else { v[((v.len() - 1) as f64 * p).round() as usize] }
}
