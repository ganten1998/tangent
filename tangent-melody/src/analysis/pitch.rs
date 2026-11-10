//! **Stages 4 and 6: the pitch-and-voicing HMM, decoded with a fixed lag,
//! and the octave prior.**
//!
//! pYIN's second stage (Mauch and Dixon 2014): a voiced and an unvoiced
//! state per pitch bin of `bin_c` cents, a triangular pitch transition at
//! most about 215 cents wide per 5 ms hop (pYIN's 25 bins per 5.8 ms frame,
//! scaled to this hop), a voicing switch probability of 0.01. A voiced
//! state's observation is the candidate mass in its bin and an unvoiced
//! state's is a fixed share of the mass left over (see [`UNVOICED_SHARE`]
//! for why not pYIN's spread over the bins).
//!
//! **What it answers is the exact candidate**, never a bin centre: a
//! voiced state is only possible where a candidate fell, so the decoded bin
//! always holds one, and the hop gets that candidate's interpolated pitch.
//!
//! **Fixed lag, everywhere.** Hop `t` is decided when hop `t + lag` has been
//! seen, by backtracking from the best state there; the last `lag` hops of a
//! decode are decided at its end from its best final state. A whole
//! analysis and a stream decode the same way, so they agree by construction
//! (pYIN's own fixed-lag option, used here for the whole decode too, rather
//! than a full Viterbi chunked at long unvoiced runs: it bounds memory the
//! same way and costs nothing extra).
//!
//! Only state SCORES are kept per hop, not backpointers: a backtrack
//! recomputes each step's best predecessor from the previous hop's scores,
//! which costs 2 x 43 comparisons a step against storing 1,122 pointers a
//! hop.
//!
//! **The octave prior** (DESIGN-INPUTS 3.1 stage 6, after Mauch et al. 2015
//! section 3.4.1): candidates are reweighted by a Gaussian of 8 semitones
//! around the track's running pitch, renormalised so the hop's voiced mass
//! is unchanged. The running pitch is causal (an exponential mean of the
//! confident candidates already seen), where Tony takes the whole track's,
//! because a stream cannot see the end of its take.

use super::front::{Cand, Obs, Plan, MAX_CANDS};
use crate::detmath;

/// Largest pitch move per hop, cents: pYIN's 25 bins of 10 cents per
/// 256-sample hop at 44.1 kHz (5.8 ms), as a rate, at 5 ms.
const MAX_STEP_C: f64 = 215.0;
/// The voicing switch probability per hop.
const SWITCH: f64 = 0.01;
/// The least unvoiced mass an observation is credited with, so a hop of
/// perfect periodicity does not make unvoiced impossible.
const MIN_UNVOICED: f64 = 1e-3;
/// **The share of a hop's unvoiced mass each unvoiced state sees**, the
/// same whatever the bin width. pYIN as librosa writes it spreads the mass
/// over the bins (`1 / M`, 1/561 here), which makes the decoder M times
/// keener on a voiced state than on an unvoiced one and ties the voicing to
/// the grid: measured, 10-cent bins voiced 7 hops of breath (F5's bar is 9)
/// and 20-cent bins none. Swept (VDE on the synthetic phrase at 48 kHz,
/// voiced hops of breath, the owner's v02 and v05 looked at):
/// 1/561: 1.11 %, 7; 0.01: 1.06 %, 0; 0.03: 0.66 %, 0; 0.1: 0.60 %, 0 but
/// v02's low voice starts to lose voiced hops inside a note; 0.3: 0.86 %
/// (now too unvoiced); 1: 1.11 %. At 0.03 the stray blips on the owner's
/// takes (a B3 a hop long between two notes, a climb to B3 after a phrase)
/// are gone and no note is lost or split.
const UNVOICED_SHARE: f64 = 0.03;
/// The octave prior's width, cents.
const PRIOR_SIGMA_C: f64 = 800.0;
/// Confident hops seen before the prior applies.
const PRIOR_MIN_HOPS: u32 = 40;
/// The running pitch's smoothing per confident hop (a 2 s memory).
const PRIOR_ALPHA: f64 = 1.0 / 400.0;
/// What counts as a confident hop for the running pitch.
const PRIOR_CONFIDENT: f32 = 0.5;
/// A runner-up must sit this far from the answer to be one, cents.
const ALT_APART_C: f32 = 50.0;

/// **One decided hop.**
#[derive(Debug, Clone, Copy)]
pub(super) struct Decision {
    /// The pitch, cents of MIDI, `NaN` where unvoiced.
    pub cents: f32,
    /// The runner-up candidate, `NaN` where none.
    pub alt: f32,
    /// The candidates' total mass.
    pub pv: f32,
}

#[derive(Debug, Clone, Copy)]
struct Prior {
    mean: f64,
    count: u32,
}

impl Prior {
    fn reweight(&self, obs: &Obs) -> Obs {
        if self.count < PRIOR_MIN_HOPS || obs.n == 0 {
            return *obs;
        }
        let mut out = *obs;
        let mut total = 0.0f64;
        for c in out.cands[..out.n].iter_mut() {
            let x = (f64::from(c.cents) - self.mean) / PRIOR_SIGMA_C;
            let w = f64::from(c.p) * detmath::exp(-0.5 * x * x);
            c.p = w as f32;
            total += w;
        }
        if total > 0.0 {
            let scale = f64::from(obs.pv) / total;
            for c in out.cands[..out.n].iter_mut() {
                c.p = (f64::from(c.p) * scale) as f32;
            }
        } else {
            return *obs;
        }
        out
    }

    fn update(&mut self, obs: &Obs) {
        let Some(best) = best_cand(obs.cands()) else {
            return;
        };
        if best.p < PRIOR_CONFIDENT {
            return;
        }
        let c = f64::from(best.cents);
        self.mean = if self.count == 0 { c } else { self.mean + PRIOR_ALPHA * (c - self.mean) };
        self.count = self.count.saturating_add(1);
    }
}

/// The most probable candidate (the first of equals).
fn best_cand(cands: &[Cand]) -> Option<Cand> {
    let mut best: Option<Cand> = None;
    for c in cands {
        if best.is_none_or(|b| c.p > b.p) {
            best = Some(*c);
        }
    }
    best
}

/// **The pitch track**: forward scores, a ring of the last `lag + 1` hops,
/// and decisions as they fall due.
#[derive(Debug)]
pub(super) struct PitchTrack {
    m: usize,
    lo_c: f64,
    bin_c: f64,
    dmax: usize,
    lag: usize,
    /// ln of the triangular transition at offset `d`, index `d + dmax`.
    logt: Vec<f32>,
    stay: f32,
    switch: f32,
    /// ln of the share of the unvoiced mass each unvoiced state sees.
    ln_unvoiced_share: f64,
    /// Scores of the last `lag + 1` hops, hop `f` at slot `f % (lag + 1)`.
    ring_v: Vec<f32>,
    ring_u: Vec<f32>,
    ring_obs: Vec<Obs>,
    /// Hops stepped, and hops decided.
    hops: usize,
    decided: usize,
    prior: Prior,
    /// Scratch: the best predecessors, padded with `dmax` minus infinities
    /// each side; the next hop's scores; the best way into each bin.
    pad: Vec<f32>,
    next_v: Vec<f32>,
    next_u: Vec<f32>,
    into: Vec<f32>,
}

impl PitchTrack {
    pub(super) fn new(plan: &Plan, bin_c: f32, lag: usize) -> Self {
        let bin_c = if bin_c.is_finite() && bin_c >= 1.0 { f64::from(bin_c) } else { 10.0 };
        let m = ((plan.hi_c - plan.lo_c) / bin_c).floor() as usize + 1;
        let dmax = ((MAX_STEP_C / bin_c).round() as usize).max(1);
        // Triangular: weight (dmax + 1 - |d|), normalised by (dmax + 1)^2.
        let z = ((dmax + 1) * (dmax + 1)) as f64;
        let logt = (0..=2 * dmax)
            .map(|i| {
                let d = i.abs_diff(dmax);
                detmath::ln((dmax + 1 - d) as f64 / z) as f32
            })
            .collect();
        let slots = lag + 1;
        Self {
            m,
            lo_c: plan.lo_c,
            bin_c,
            dmax,
            lag,
            logt,
            stay: detmath::ln(1.0 - SWITCH) as f32,
            switch: detmath::ln(SWITCH) as f32,
            ln_unvoiced_share: detmath::ln(UNVOICED_SHARE),
            ring_v: vec![f32::NEG_INFINITY; slots * m],
            ring_u: vec![f32::NEG_INFINITY; slots * m],
            ring_obs: vec![Obs::default(); slots],
            hops: 0,
            decided: 0,
            prior: Prior { mean: 0.0, count: 0 },
            pad: vec![f32::NEG_INFINITY; m + 2 * dmax],
            next_v: vec![f32::NEG_INFINITY; m],
            next_u: vec![f32::NEG_INFINITY; m],
            into: vec![f32::NEG_INFINITY; m],
        }
    }

    fn bin(&self, cents: f32) -> usize {
        let b = ((f64::from(cents) - self.lo_c) / self.bin_c).round();
        (b.max(0.0) as usize).min(self.m - 1)
    }

    fn slot(&self, hop: usize) -> usize {
        hop % (self.lag + 1)
    }

    /// **One more hop's observation.** Returns the decision that fell due,
    /// if one did (always the next undecided hop).
    pub(super) fn step(&mut self, raw: &Obs) -> Option<(usize, Decision)> {
        let obs = self.prior.reweight(raw);
        self.prior.update(raw);
        let m = self.m;
        let em_u = (detmath::ln((1.0 - f64::from(obs.pv)).max(MIN_UNVOICED)) + self.ln_unvoiced_share) as f32;
        // The voiced observation: candidate mass per bin.
        let mut bins: [(usize, f64); MAX_CANDS] = [(0, 0.0); MAX_CANDS];
        let mut nb = 0;
        for c in obs.cands() {
            let b = self.bin(c.cents);
            match bins[..nb].iter_mut().find(|(x, _)| *x == b) {
                Some(e) => e.1 += f64::from(c.p),
                None => {
                    bins[nb] = (b, f64::from(c.p));
                    nb += 1;
                }
            }
        }
        let here = self.slot(self.hops);
        self.next_v.fill(f32::NEG_INFINITY);
        self.next_u.fill(em_u);
        if self.hops == 0 {
            // Start unvoiced; a voiced start pays one switch.
            for &(b, mass) in &bins[..nb] {
                if mass > 0.0 {
                    self.next_v[b] = detmath::ln(mass) as f32 + self.switch;
                }
            }
        } else {
            let prev = self.slot(self.hops - 1);
            let (pv, pu) = (&self.ring_v[prev * m..(prev + 1) * m], &self.ring_u[prev * m..(prev + 1) * m]);
            // Unvoiced, dense: the best way in from every bin within reach.
            let dmax = self.dmax;
            for i in 0..m {
                self.pad[i + dmax] = (pu[i] + self.stay).max(pv[i] + self.switch);
            }
            self.into.fill(f32::NEG_INFINITY);
            for (di, &lt) in self.logt.iter().enumerate() {
                for (b, &s) in self.into.iter_mut().zip(&self.pad[di..di + m]) {
                    *b = b.max(s + lt);
                }
            }
            for (u, b) in self.next_u.iter_mut().zip(&self.into) {
                *u = em_u + b;
            }
            // Voiced, sparse: only bins a candidate fell in.
            for &(j, mass) in &bins[..nb] {
                if mass <= 0.0 {
                    continue;
                }
                let lo = j.saturating_sub(dmax);
                let hi = (j + dmax).min(m - 1);
                let mut b = f32::NEG_INFINITY;
                for i in lo..=hi {
                    let lt = self.logt[i + dmax - j];
                    b = b.max((pv[i] + self.stay).max(pu[i] + self.switch) + lt);
                }
                self.next_v[j] = detmath::ln(mass) as f32 + b;
            }
        }
        // Normalise so the scores stay near zero.
        let top = self.next_v.iter().chain(self.next_u.iter()).fold(f32::NEG_INFINITY, |a, &b| a.max(b));
        if top.is_finite() {
            for v in self.next_v.iter_mut().chain(self.next_u.iter_mut()) {
                *v -= top;
            }
        }
        self.ring_v[here * m..(here + 1) * m].copy_from_slice(&self.next_v);
        self.ring_u[here * m..(here + 1) * m].copy_from_slice(&self.next_u);
        self.ring_obs[here] = obs;
        self.hops += 1;
        if self.hops > self.lag {
            let target = self.hops - 1 - self.lag;
            let state = self.trace(self.best_state(self.hops - 1), self.hops - 1, target, None);
            self.decided = target + 1;
            return Some((target, self.decide(target, state)));
        }
        None
    }

    /// **The end**: every hop not yet decided, from the best final state.
    pub(super) fn flush(&mut self, out: &mut Vec<(usize, Decision)>) {
        if self.hops == 0 || self.decided >= self.hops {
            return;
        }
        let last = self.hops - 1;
        let first = self.decided;
        let mut states = vec![(0usize, false); last + 1 - first];
        self.trace(self.best_state(last), last, first, Some((&mut states, first)));
        for (k, s) in states.into_iter().enumerate() {
            out.push((first + k, self.decide(first + k, s)));
        }
        self.decided = self.hops;
    }

    /// The best state of hop `hop`: `(bin, voiced)`, voiced first and the
    /// lowest bin among equals.
    fn best_state(&self, hop: usize) -> (usize, bool) {
        let m = self.m;
        let s = self.slot(hop);
        let (v, u) = (&self.ring_v[s * m..(s + 1) * m], &self.ring_u[s * m..(s + 1) * m]);
        let mut best = (0usize, false);
        let mut score = f32::NEG_INFINITY;
        for (i, &x) in v.iter().enumerate() {
            if x > score {
                score = x;
                best = (i, true);
            }
        }
        for (i, &x) in u.iter().enumerate() {
            if x > score {
                score = x;
                best = (i, false);
            }
        }
        best
    }

    /// Backtracks from `state` at hop `from` to hop `to`, returning the state
    /// there; with `record`, writes every state on the way (index `hop -
    /// base`).
    fn trace(&self, mut state: (usize, bool), from: usize, to: usize, mut record: Option<(&mut Vec<(usize, bool)>, usize)>) -> (usize, bool) {
        let m = self.m;
        let dmax = self.dmax;
        let mut hop = from;
        if let Some((r, base)) = record.as_mut() {
            r[hop - *base] = state;
        }
        while hop > to {
            let s = self.slot(hop - 1);
            let (pv, pu) = (&self.ring_v[s * m..(s + 1) * m], &self.ring_u[s * m..(s + 1) * m]);
            let (j, voiced) = state;
            let (from_v, from_u) = if voiced { (self.stay, self.switch) } else { (self.switch, self.stay) };
            let lo = j.saturating_sub(dmax);
            let hi = (j + dmax).min(m - 1);
            let mut best = (j, voiced);
            let mut score = f32::NEG_INFINITY;
            for i in lo..=hi {
                let lt = self.logt[i + dmax - j];
                let a = (pv[i] + from_v) + lt;
                if a > score {
                    score = a;
                    best = (i, true);
                }
                let b = (pu[i] + from_u) + lt;
                if b > score {
                    score = b;
                    best = (i, false);
                }
            }
            state = best;
            hop -= 1;
            if let Some((r, base)) = record.as_mut() {
                r[hop - *base] = state;
            }
        }
        state
    }

    /// What hop `hop` says, in state `state`.
    fn decide(&self, hop: usize, (bin, voiced): (usize, bool)) -> Decision {
        let obs = &self.ring_obs[self.slot(hop)];
        let pv = obs.pv;
        if !voiced {
            return Decision { cents: f32::NAN, alt: f32::NAN, pv };
        }
        let mut chosen: Option<Cand> = None;
        for c in obs.cands() {
            if self.bin(c.cents) == bin && chosen.is_none_or(|b| c.p > b.p) {
                chosen = Some(*c);
            }
        }
        let Some(chosen) = chosen else {
            // Unreachable on a valid path (a voiced state needs a candidate);
            // answered as unvoiced rather than invented.
            return Decision { cents: f32::NAN, alt: f32::NAN, pv };
        };
        let mut alt: Option<Cand> = None;
        for c in obs.cands() {
            if (c.cents - chosen.cents).abs() > ALT_APART_C && alt.is_none_or(|b| c.p > b.p) {
                alt = Some(*c);
            }
        }
        let alt = alt.map_or(f32::NAN, |c| c.cents);
        Decision { cents: chosen.cents, alt, pv }
    }
}
