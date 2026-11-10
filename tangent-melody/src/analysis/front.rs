//! **Stages 1 to 3: the mono signal in, a level and a set of pitch
//! candidates out, per hop.**
//!
//! Fed in pieces of any size, it computes each output exactly once, the
//! moment every input it reads is known, and with the same arithmetic in the
//! same order whatever the pieces were. That is what makes a stream end on
//! the bits of a whole analysis: a value is a function of the samples it
//! reads, never of when they arrived. Inputs past the end of the decode are
//! read as zero, and only [`Front::finish`] is allowed to read them.
//!
//! - **Decimation** (stage 2): a windowed-sinc FIR (Blackman window) to
//!   `rate / round(rate / 16 kHz)`, 16 kHz from 48 and 96 kHz, 14.7 kHz from
//!   44.1. The band below 6 kHz (or 0.375 of the new rate) is kept free of
//!   aliases, which is all the difference function reads.
//! - **The YIN difference** (de Cheveigne and Kawahara 2002) over a 20 ms
//!   integration window centred on the hop, summed directly rather than by
//!   FFT (see [`difference`] for why), and its cumulative mean normalised
//!   form.
//! - **pYIN's candidates** (Mauch and Dixon 2014, stage 1): a hundred
//!   thresholds weighted by a Beta(2, 11 1/3) prior, each nominating the
//!   first trough of the normalised difference under it (YIN's rule), the
//!   global minimum taking `P_A` of the mass of a threshold no trough is
//!   under. The paper prints alpha = 1, a typo: only alpha = 2 gives the
//!   means it states (dsp-lit.verify C6).
//! - **The level** per hop: RMS over 20 ms of the mono source, dBFS, the
//!   answer key's own measure.

use super::Options;
use crate::detmath;
use crate::HOP_S;

/// The rate the analysis decimates to, roughly.
const TARGET_RATE: f64 = 16_000.0;
/// The integration window, seconds (DESIGN-INPUTS 3.1, stage 3).
const WINDOW_S: f64 = 0.020;
/// The window the level is measured over, seconds either side of the hop.
const LEVEL_HALF_S: f64 = 0.010;
/// The Beta prior on the YIN threshold: alpha 2, beta 11 1/3 (mean 0.15).
const BETA_ALPHA2_BETA: f64 = 11.0 + 1.0 / 3.0;
/// How many thresholds the prior is spread over, evenly in (0, 1].
const THRESHOLDS: usize = 100;
/// The share of a threshold's mass the global minimum takes when no trough
/// is under it (pYIN's `p_a`).
const P_A: f64 = 0.01;
/// Below this mean square (about -75 dBFS) a YIN frame is not looked at:
/// digital silence has no difference function worth the name, and the
/// corpus has a file of floor noise at -373 dBFS that must stay unvoiced.
const FLOOR_MS: f64 = 3.2e-8;
/// Most candidates kept per hop. A hundred thresholds nominate at most one
/// trough per new record low of the normalised difference, rarely more
/// than five; the rest of any excess is dropped least probable first.
pub(super) const MAX_CANDS: usize = 16;

/// One pitch candidate of one hop.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Cand {
    /// The interpolated period as a pitch, cents of MIDI.
    pub cents: f32,
    /// Its probability under the threshold prior.
    pub p: f32,
}

/// What stage 3 says about one hop.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Obs {
    pub cands: [Cand; MAX_CANDS],
    pub n: usize,
    /// The candidates' total mass: P(voiced) before the HMM.
    pub pv: f32,
}

impl Obs {
    pub(super) fn cands(&self) -> &[Cand] {
        &self.cands[..self.n]
    }
}

/// **The constants of one analysis**, from the rate and the options.
#[derive(Debug, Clone)]
pub(super) struct Plan {
    /// Source frames per hop.
    pub hop_frames: f64,
    /// The decimation factor (1: none).
    pub factor: usize,
    /// The FIR, `2 * half_taps + 1` long, centred; empty when `factor` is 1.
    pub taps: Vec<f32>,
    pub half_taps: usize,
    /// The decimated rate.
    pub dec_rate: f64,
    /// The integration window, decimated samples (even).
    pub w: usize,
    pub tau_min: usize,
    pub tau_max: usize,
    /// The level window's half length, source frames.
    pub level_half: usize,
    /// The search range, cents of MIDI.
    pub lo_c: f64,
    pub hi_c: f64,
    /// `cum[i]`: the prior mass of thresholds `0.01 ..= i / 100`.
    pub cum: [f64; THRESHOLDS + 1],
}

impl Plan {
    pub(super) fn new(rate: u32, opts: &Options) -> Self {
        let rate_f = f64::from(rate.max(1));
        let factor = ((rate_f / TARGET_RATE).round() as usize).max(1);
        let dec_rate = rate_f / factor as f64;
        let (taps, half_taps) = if factor == 1 { (Vec::new(), 0) } else { lowpass(factor) };
        let w = (((WINDOW_S * dec_rate) / 2.0).round() as usize).max(4) * 2;
        let (lo_hz, hi_hz) = opts.range.hz();
        let tau_max = ((dec_rate / f64::from(lo_hz)).ceil() as usize).max(4);
        let tau_min = ((dec_rate / f64::from(hi_hz)).floor() as usize).clamp(2, tau_max - 1);
        let mut cum = [0.0f64; THRESHOLDS + 1];
        let beta = BETA_ALPHA2_BETA;
        for (i, c) in cum.iter_mut().enumerate() {
            // The Beta(2, beta) CDF in closed form: 1 - (1 - x)^beta (1 + beta x).
            let x = i as f64 / THRESHOLDS as f64;
            *c = if i == THRESHOLDS { 1.0 } else { 1.0 - detmath::exp(beta * detmath::ln(1.0 - x)) * (1.0 + beta * x) };
        }
        Self {
            hop_frames: HOP_S * rate_f,
            factor,
            taps,
            half_taps,
            dec_rate,
            w,
            tau_min,
            tau_max,
            level_half: (LEVEL_HALF_S * rate_f) as usize,
            lo_c: detmath::cents_of_hz(f64::from(lo_hz)),
            hi_c: detmath::cents_of_hz(f64::from(hi_hz)),
            cum,
        }
    }

    /// The source frame hop `h` is centred on (`Analysis::frame_of`).
    pub(super) fn centre_frame(&self, h: usize) -> i64 {
        (h as f64 * self.hop_frames).round() as i64
    }

    /// The first decimated sample of hop `h`'s integration window, which is
    /// centred on the hop.
    fn yin_start(&self, h: usize) -> i64 {
        let p = h as f64 * self.hop_frames / self.factor as f64;
        (p + 0.5).floor() as i64 - (self.w / 2) as i64
    }

    /// How many decimated samples a YIN frame reads.
    fn yin_len(&self) -> usize {
        self.w + self.tau_max + 2
    }
}

/// **The decimation filter**: a Blackman-windowed sinc cut at the new
/// Nyquist, its transition band symmetric about it, normalised to unity at
/// DC. Returns the taps and the half length.
fn lowpass(factor: usize) -> (Vec<f32>, usize) {
    use std::f64::consts::PI;
    // Transition 0.25 of the new rate wide; a Blackman window needs about
    // 5.5 / width taps for its 74 dB stopband.
    let half = (11 * factor).max(2);
    let n = 2 * half + 1;
    let fc = 0.5 / factor as f64;
    let mut h: Vec<f64> = (0..n)
        .map(|i| {
            let x = i as f64 - half as f64;
            let sinc = if x == 0.0 { 2.0 * fc } else { detmath::sin(2.0 * PI * fc * x) / (PI * x) };
            let a = 2.0 * PI * i as f64 / (n - 1) as f64;
            let win = 0.42 - 0.5 * detmath::cos(a) + 0.08 * detmath::cos(2.0 * a);
            sinc * win
        })
        .collect();
    let sum: f64 = h.iter().sum();
    for v in &mut h {
        *v /= sum;
    }
    (h.into_iter().map(|v| v as f32).collect(), half)
}

/// A dot product with eight running sums combined in a fixed order: fast
/// (the compiler keeps the sums in vector registers) and the same bits on
/// every target, because no sum is ever reassociated.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut acc = [0.0f32; 8];
    let mut ca = a.chunks_exact(8);
    let mut cb = b.chunks_exact(8);
    for (x, y) in (&mut ca).zip(&mut cb) {
        for l in 0..8 {
            acc[l] += x[l] * y[l];
        }
    }
    let mut tail = 0.0f32;
    for (x, y) in ca.remainder().iter().zip(cb.remainder()) {
        tail += x * y;
    }
    (((acc[0] + acc[4]) + (acc[1] + acc[5])) + ((acc[2] + acc[6]) + (acc[3] + acc[7]))) + tail
}

/// **The YIN difference** `d[tau] = sum_j (x[j] - x[j + tau])^2`, `j` over
/// the integration window, for every `tau` in `0..d.len()`.
///
/// Summed directly, not through the FFT the design names: the loop over
/// `tau` for a fixed `j` is one contiguous vector operation. Measured on
/// 36,000 frames (three minutes of hops at 16 kHz, 2026-11-10, a loaded
/// machine): 0.17 s this way against 0.40 s by `crate::fft` with both real
/// transforms packed into one (a 1024-point forward and inverse per hop).
/// And the sum of squared differences has none of the cancellation that
/// `e(0) + e(tau) - 2 r(tau)` suffers exactly where the trough is read.
/// Each `d[tau]` is summed in `j` order, so the bits do not depend on how
/// the compiler vectorises it.
pub(super) fn difference(x: &[f32], w: usize, d: &mut [f32]) {
    let t = d.len();
    d.fill(0.0);
    for j in 0..w {
        let a = x[j];
        for (acc, &b) in d.iter_mut().zip(&x[j..j + t]) {
            let e = a - b;
            *acc += e * e;
        }
    }
}

/// **pYIN's candidates** from one frame's difference function: the troughs
/// a threshold prior nominates, their mass, their interpolated pitch.
pub(super) fn candidates(plan: &Plan, d: &[f32], cmnd: &mut [f32], out: &mut Obs) {
    out.n = 0;
    out.pv = 0.0;
    // The cumulative mean normalised difference.
    cmnd[0] = 1.0;
    let mut run = 0.0f64;
    for tau in 1..d.len() {
        run += f64::from(d[tau]);
        cmnd[tau] = if run > 0.0 { (f64::from(d[tau]) * tau as f64 / run) as f32 } else { 1.0 };
    }
    // Walk the troughs in order of lag. A threshold nominates the first
    // trough under it, so a trough is nominated only by the thresholds
    // between its value and the lowest value before it: only new record
    // lows carry mass.
    let index = |v: f32| -> usize { ((f64::from(v) * THRESHOLDS as f64).floor().max(0.0) as usize).min(THRESHOLDS) };
    let mut record = THRESHOLDS; // index of the lowest trough so far (none: all thresholds)
    let mut lowest: Option<(usize, f32)> = None;
    // At most one record low per threshold, and the global minimum.
    let mut found: [(usize, f64); THRESHOLDS + 2] = [(0, 0.0); THRESHOLDS + 2];
    let room = found.len();
    let mut nf = 0usize;
    for tau in plan.tau_min..=plan.tau_max {
        let v = cmnd[tau];
        if !(v < cmnd[tau - 1] && v <= cmnd[tau + 1]) {
            continue;
        }
        if lowest.is_none_or(|(_, lv)| v < lv) {
            lowest = Some((tau, v));
        }
        let at = index(v);
        if at < record {
            let mass = plan.cum[record] - plan.cum[at];
            if mass > 0.0 && nf < room {
                found[nf] = (tau, mass);
                nf += 1;
            }
            record = at;
        }
    }
    let Some((low_tau, low_v)) = lowest else {
        return;
    };
    // The thresholds no trough is under give P_A of their mass to the
    // deepest trough.
    let rest = P_A * plan.cum[index(low_v)];
    if rest > 0.0 {
        match found[..nf].iter_mut().find(|(t, _)| *t == low_tau) {
            Some(f) => f.1 += rest,
            None if nf < room => {
                found[nf] = (low_tau, rest);
                nf += 1;
            }
            None => {}
        }
    }
    // Most probable first when there are too many to keep (ties by lag).
    let found = &mut found[..nf];
    if nf > MAX_CANDS {
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    }
    let mut pv = 0.0f64;
    for &(tau, mass) in found.iter().take(MAX_CANDS) {
        // Parabolic interpolation on the raw difference, not the normalised
        // one, whose rising mean would bias it (YIN, section II.E).
        let (a, b, c) = (f64::from(d[tau - 1]), f64::from(d[tau]), f64::from(d[tau + 1]));
        let den = a - 2.0 * b + c;
        let shift = if den > 0.0 { (0.5 * (a - c) / den).clamp(-1.0, 1.0) } else { 0.0 };
        let period = tau as f64 + shift;
        out.cands[out.n] = Cand { cents: detmath::cents_of_hz(plan.dec_rate / period) as f32, p: mass as f32 };
        out.n += 1;
        pv += mass;
    }
    out.pv = pv.min(1.0) as f32;
}

/// **The front end, fed in pieces.**
#[derive(Debug)]
pub(super) struct Front {
    plan: Plan,
    /// Mono source; `mono[i]` is frame `mono_off + i`.
    mono: Vec<f32>,
    mono_off: usize,
    /// Frames pushed.
    frames: usize,
    /// Decimated signal; `dec[i]` is sample `dec_off + i`, `dec_len` made.
    dec: Vec<f32>,
    dec_off: usize,
    dec_len: usize,
    /// The next hop to measure the level of, and to run YIN on.
    next_level: usize,
    next_yin: usize,
    /// Scratch, sized once.
    frame: Vec<f32>,
    d: Vec<f32>,
    cmnd: Vec<f32>,
    edge: Vec<f32>,
}

impl Front {
    pub(super) fn new(plan: Plan) -> Self {
        let t = plan.tau_max + 2;
        let len = plan.yin_len();
        let edge = vec![0.0; plan.taps.len()];
        Self {
            plan,
            mono: Vec::new(),
            mono_off: 0,
            frames: 0,
            dec: Vec::new(),
            dec_off: 0,
            dec_len: 0,
            next_level: 0,
            next_yin: 0,
            frame: vec![0.0; len],
            d: vec![0.0; t],
            cmnd: vec![0.0; t],
            edge,
        }
    }

    pub(super) fn plan(&self) -> &Plan {
        &self.plan
    }

    /// **More mono samples.** Appends every level and every observation that
    /// has become computable.
    pub(super) fn push(&mut self, mono: &[f32], levels: &mut Vec<i8>, obs: &mut Vec<Obs>) {
        self.mono.extend_from_slice(mono);
        self.frames += mono.len();
        self.run(None, levels, obs);
        self.trim();
    }

    /// **The end of the decode**: everything left, reading zeros past it.
    pub(super) fn finish(&mut self, levels: &mut Vec<i8>, obs: &mut Vec<Obs>) {
        let hops = super::hop_count(self.frames as u64, 1, self.plan.hop_frames);
        self.run(Some(hops), levels, obs);
    }

    /// Computes what can be computed; with `end = Some(hops)`, everything up
    /// to that many hops.
    fn run(&mut self, end: Option<usize>, levels: &mut Vec<i8>, obs: &mut Vec<Obs>) {
        let p = &self.plan;
        // Levels: a hop's window is known once its last frame is.
        loop {
            let h = self.next_level;
            let c = p.centre_frame(h);
            let past = c + p.level_half as i64;
            let ready = match end {
                None => past <= self.frames as i64,
                Some(n) => h < n,
            };
            if !ready {
                break;
            }
            levels.push(self.level(c));
            self.next_level += 1;
        }
        // The decimated signal, then YIN for every hop whose frame is in it.
        let want = match end {
            None => None,
            Some(0) => Some(0),
            Some(n) => Some((self.plan.yin_start(n - 1) + self.plan.yin_len() as i64).max(0) as usize),
        };
        self.decimate(want);
        loop {
            let h = self.next_yin;
            if end.is_some_and(|n| h >= n) {
                break;
            }
            let s = self.plan.yin_start(h);
            if s + self.plan.yin_len() as i64 > self.dec_len as i64 {
                break;
            }
            obs.push(self.yin(s));
            self.next_yin += 1;
        }
    }

    /// The level of the hop centred on source frame `c`, dBFS rounded,
    /// `i8::MIN` for digital silence. Reads `[c - half, c + half)`, clamped
    /// to the decode.
    fn level(&self, c: i64) -> i8 {
        let half = self.plan.level_half as i64;
        let a = (c - half).max(0) as usize;
        let b = ((c + half) as usize).min(self.frames);
        if b <= a {
            return i8::MIN;
        }
        let xs = &self.mono[a - self.mono_off..b - self.mono_off];
        let mut acc = [0.0f64; 4];
        let mut it = xs.chunks_exact(4);
        for q in &mut it {
            for l in 0..4 {
                acc[l] += f64::from(q[l]) * f64::from(q[l]);
            }
        }
        let mut tail = 0.0f64;
        for v in it.remainder() {
            tail += f64::from(*v) * f64::from(*v);
        }
        let sum = ((acc[0] + acc[2]) + (acc[1] + acc[3])) + tail;
        if sum <= 0.0 {
            return i8::MIN;
        }
        let ms = sum / (b - a) as f64;
        detmath::power_db(ms).round().clamp(-127.0, 127.0) as i8
    }

    /// Makes decimated samples: while every input they read has been pushed,
    /// or with `want = Some(k)`, up to sample `k` reading zeros past the end.
    fn decimate(&mut self, want: Option<usize>) {
        let p = &self.plan;
        if p.factor == 1 {
            let upto = want.unwrap_or(self.frames).max(self.dec_len);
            while self.dec_len < upto {
                let n = self.dec_len;
                let v = if n < self.frames { self.mono[n - self.mono_off] } else { 0.0 };
                self.dec.push(v);
                self.dec_len += 1;
            }
            return;
        }
        let half = p.half_taps as i64;
        loop {
            let k = self.dec_len;
            let centre = (k * p.factor) as i64;
            let ready = match want {
                None => centre + half < self.frames as i64,
                Some(upto) => k < upto,
            };
            if !ready {
                break;
            }
            let first = centre - half;
            let last = centre + half; // inclusive
            let v = if first >= self.mono_off as i64 && last < self.frames as i64 {
                let a = first as usize - self.mono_off;
                dot(&self.plan.taps, &self.mono[a..a + self.plan.taps.len()])
            } else {
                // At the edges: zeros before the start and past the end.
                for (i, e) in self.edge.iter_mut().enumerate() {
                    let n = first + i as i64;
                    *e = if n >= 0 && n < self.frames as i64 { self.mono[n as usize - self.mono_off] } else { 0.0 };
                }
                dot(&self.plan.taps, &self.edge)
            };
            self.dec.push(v);
            self.dec_len += 1;
        }
    }

    /// YIN and pYIN's candidates for the frame starting at decimated sample
    /// `s` (zeros before the start).
    fn yin(&mut self, s: i64) -> Obs {
        for (i, f) in self.frame.iter_mut().enumerate() {
            let n = s + i as i64;
            *f = if n >= 0 && (n as usize) < self.dec_len { self.dec[n as usize - self.dec_off] } else { 0.0 };
        }
        let w = self.plan.w;
        let mut out = Obs::default();
        let mut e0 = 0.0f64;
        for v in &self.frame[..w] {
            e0 += f64::from(*v) * f64::from(*v);
        }
        if e0 / w as f64 <= FLOOR_MS {
            return out;
        }
        difference(&self.frame, w, &mut self.d);
        candidates(&self.plan, &self.d, &mut self.cmnd, &mut out);
        out
    }

    /// Lets go of input no output can read any more.
    fn trim(&mut self) {
        let p = &self.plan;
        let need_level = (p.centre_frame(self.next_level) - p.level_half as i64).max(0) as usize;
        let need_dec = ((self.dec_len * p.factor) as i64 - p.half_taps as i64).max(0) as usize;
        let need = need_level.min(need_dec).min(self.frames);
        if need > self.mono_off + (1 << 16) {
            self.mono.drain(..need - self.mono_off);
            self.mono_off = need;
        }
        let need = (p.yin_start(self.next_yin).max(0) as usize).min(self.dec_len);
        if need > self.dec_off + (1 << 15) {
            self.dec.drain(..need - self.dec_off);
            self.dec_off = need;
        }
    }
}
