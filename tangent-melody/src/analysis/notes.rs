//! **Stage 5: notes.** A three-state note HMM over the decided pitch track,
//! decoded with a fixed lag, then the host's onsets, the 100 ms prune and
//! the merge of same-pitch neighbours, all applied in hop order so a note
//! is emitted once and never revised.
//!
//! **The HMM** follows the shape of Tony's (Mauch et al. 2015, after
//! Ryynanen and Klapuri 2004), implemented from the papers' descriptions:
//! three states per note pitch (Attack, Stable, Silent), pitches three to
//! a semitone over the track's range, a Gaussian pitch likelihood of 5
//! semitones in Attack and 0.9 in Stable with a pitch-trust floor of 0.1,
//! self-transitions 0.9 / 0.99 / 0.9999, and Silent opening the Attack of a
//! note at the same pitch or at least 2/3 of a semitone away, at most 13
//! semitones, nearer more likely. One addition the papers do not have:
//! Stable may open another pitch's Attack directly (probability 0.001), so
//! a legato step with no gap in the voicing is two notes (N3).
//!
//! **The host's onsets** are folded in the way Tony folds its own amplitude
//! onsets: the hop just before an onset is made unvoiced for the note HMM,
//! which cuts any note running through it, and no merge crosses an onset.
//!
//! **The prune and the merges** (DESIGN-INPUTS 3.1 stage 8, in hop order):
//! neighbours on one pitch (within a note pitch, 33 cents) less than 50 ms
//! apart are one note unless an onset parts them; a note under 100 ms joins
//! a neighbour on its pitch, or is dropped. One departure from the design's
//! rule, measured on the owner's vocals: a short fragment whose voicing runs
//! straight into a neighbour, with no gap and no onset, joins that
//! neighbour whatever its pitch (the following one first), because it is a
//! scoop into the note or a fall out of it, which the HMM grouped apart
//! because it paused on the way. Dropped, it left the note's vowel up to
//! 200 ms after the voice began. A note's centre is taken over its body,
//! the part that was not such a fragment: the design's "Attack-state
//! frames out".
//!
//! **Emitted once.** A note leaves this stage only when nothing that comes
//! later can change it: the next note has been seen far enough to know it
//! will not be merged into it, or the voicing has stayed off long enough
//! that nothing can be. That is what lets a running stream show a note that
//! the finished analysis will have in exactly the same place.

use super::front::Plan;
use super::Detected;
use crate::detmath;

/// Note pitches per semitone.
const STEPS_PER_SEMITONE: f64 = 3.0;
/// The Attack and Stable pitch likelihoods' widths, cents.
const SIGMA_ATTACK_C: f64 = 500.0;
const SIGMA_STABLE_C: f64 = 90.0;
/// The share of the pitch likelihood that trusts no pitch at all.
const TRUST_FLOOR: f64 = 0.1;
/// Transitions per hop.
const ATTACK_STAY: f64 = 0.9;
const STABLE_TO_SILENT: f64 = 0.01;
const STABLE_TO_LEGATO: f64 = 0.001;
const SILENT_TO_ATTACK: f64 = 1e-4;
/// The widest interval a new note may open at, in note pitches.
const MAX_INTERVAL: usize = 39;
/// How fast a wider interval gets less likely, in note pitches.
const INTERVAL_DECAY: f64 = 12.0;
/// How likely a note state finds an unvoiced hop (a dropout inside a note).
const NOTE_UNVOICED: f64 = 0.01;
/// The voicing probability is kept inside this margin of 0 and 1.
const V_MARGIN: f64 = 1e-3;

/// Merge two notes on (nearly) one pitch whose voicing gap is shorter than
/// this many hops (50 ms).
const MERGE_GAP_HOPS: usize = 10;
/// Notes shorter than this many hops (100 ms) are pruned: merged into a
/// neighbour on the same pitch, or dropped.
const MIN_NOTE_HOPS: usize = 20;
/// The consonant before a vowel: at most this many hops (200 ms) back, no
/// quieter than this far under the vowel's loudest early hop, dB, and never
/// under the floor.
const CONSONANT_MAX_HOPS: usize = 40;
const CONSONANT_RANGE_DB: i16 = 35;
const CONSONANT_FLOOR_DB: i16 = -75;
/// The walk back crosses at most this many quiet hops (20 ms, a voice
/// onset time) to reach a plosive's burst, which must be at most this far
/// under the vowel, dB: a fading tail of the note before is not a burst.
const CONSONANT_GAP_HOPS: usize = 4;
const CONSONANT_BURST_DB: i16 = 25;
/// A hop this sure of its voicing is sung, and ends the walk; a weaker one
/// outside any note is part of the consonant.
const CONSONANT_SUNG_PV: f32 = 0.5;
/// A host onset this close before the walked-back start still marks it, s.
const ONSET_SNAP_S: f64 = 0.030;

/// The curves a note is read from: the decided hops so far.
pub(super) struct Curves<'a> {
    pub f0: &'a [f32],
    pub voiced: &'a [u8],
    pub pv: &'a [f32],
    pub energy: &'a [i8],
    pub hop_frames: f64,
    pub hop_s: f64,
    /// The decode's length so far (final at the end).
    pub frames: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Attack,
    Stable,
    Silent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    kind: Kind,
    pitch: usize,
}

/// **The note HMM**: forward scores of the last `lag + 1` hops.
#[derive(Debug)]
struct NoteHmm {
    k: usize,
    /// The note pitches' cents.
    lo_c: f64,
    step_c: f64,
    lag: usize,
    /// ln of the pitch likelihoods by whole cents of distance.
    ln_attack: Vec<f32>,
    ln_stable: Vec<f32>,
    ln_floor: f32,
    /// ln transitions.
    aa: f32,
    as_: f32,
    ss: f32,
    sz: f32,
    zz: f32,
    /// Silent to Attack and Stable to Attack by interval `d`, index `d +
    /// MAX_INTERVAL`.
    on: Vec<f32>,
    leg: Vec<f32>,
    /// Scores, hop `f` at slot `f % (lag + 1)`, laid out `[attack | stable |
    /// silent]`, `k` each.
    ring: Vec<f32>,
    hops: usize,
    decided: usize,
    /// Scratch.
    pad_z: Vec<f32>,
    pad_s: Vec<f32>,
    next: Vec<f32>,
}

impl NoteHmm {
    fn new(plan: &Plan, lag: usize) -> Self {
        let step_c = 100.0 / STEPS_PER_SEMITONE;
        let lo_c = (plan.lo_c / 100.0).floor() * 100.0;
        let k = ((plan.hi_c - lo_c) / step_c).ceil() as usize + 1;
        let floor = TRUST_FLOOR / k as f64;
        let table = |sigma: f64| -> Vec<f32> {
            let peak = step_c / (sigma * (2.0 * std::f64::consts::PI).sqrt());
            (0..=(6.0 * sigma) as usize)
                .map(|x| {
                    let z = x as f64 / sigma;
                    detmath::ln((1.0 - TRUST_FLOOR) * peak * detmath::exp(-0.5 * z * z) + floor) as f32
                })
                .collect()
        };
        let weights = |same: bool| -> Vec<f32> {
            let ok = |d: usize| (same && d == 0) || (2..=MAX_INTERVAL).contains(&d);
            let raw: Vec<f64> = (0..=2 * MAX_INTERVAL)
                .map(|i| {
                    let d = i.abs_diff(MAX_INTERVAL);
                    if ok(d) { detmath::exp(-(d as f64) / INTERVAL_DECAY) } else { 0.0 }
                })
                .collect();
            let total: f64 = raw.iter().sum();
            raw.into_iter().map(|w| if w > 0.0 { detmath::ln(w / total) as f32 } else { f32::NEG_INFINITY }).collect()
        };
        let ln = |p: f64| detmath::ln(p) as f32;
        let on = weights(true).into_iter().map(|w| w + ln(SILENT_TO_ATTACK)).collect();
        let leg = weights(false).into_iter().map(|w| w + ln(STABLE_TO_LEGATO)).collect();
        let slots = lag + 1;
        let mut ring = vec![f32::NEG_INFINITY; slots * 3 * k];
        // Before the first hop: silence, any pitch.
        let _ = &mut ring;
        Self {
            k,
            lo_c,
            step_c,
            lag,
            ln_attack: table(SIGMA_ATTACK_C),
            ln_stable: table(SIGMA_STABLE_C),
            ln_floor: ln(floor),
            aa: ln(ATTACK_STAY),
            as_: ln(1.0 - ATTACK_STAY),
            ss: ln(1.0 - STABLE_TO_SILENT - STABLE_TO_LEGATO),
            sz: ln(STABLE_TO_SILENT),
            zz: ln(1.0 - SILENT_TO_ATTACK),
            on,
            leg,
            ring,
            hops: 0,
            decided: 0,
            pad_z: vec![f32::NEG_INFINITY; k + 2 * MAX_INTERVAL],
            pad_s: vec![f32::NEG_INFINITY; k + 2 * MAX_INTERVAL],
            next: vec![f32::NEG_INFINITY; 3 * k],
        }
    }

    fn slot(&self, hop: usize) -> usize {
        hop % (self.lag + 1)
    }

    fn ln_pitch(&self, table: &[f32], dist_c: f64) -> f32 {
        let i = dist_c.abs().round();
        if i < table.len() as f64 { table[i as usize] } else { self.ln_floor }
    }

    /// One hop: its pitch (`NaN` unvoiced), its voicing probability, and
    /// whether an onset forces it silent. Returns the decision that fell
    /// due, if any.
    fn step(&mut self, f0: f32, pv: f32, forced: bool) -> Option<(usize, State)> {
        let k = self.k;
        // Emissions.
        let (mut em_a, mut em_s) = (vec![0.0f32; 0], vec![0.0f32; 0]);
        let em_z: f32;
        let (flat_a, flat_s): (f32, f32);
        if forced {
            em_z = 0.0;
            flat_a = f32::NEG_INFINITY;
            flat_s = f32::NEG_INFINITY;
        } else if f0.is_finite() {
            let v = f64::from(pv).clamp(V_MARGIN, 1.0 - V_MARGIN);
            let ln_v = detmath::ln(v) as f32;
            // Silence explains the pitch as well as any pitch: uniformly over
            // the note pitches, the same yardstick the note states' pitch
            // likelihoods are measured by. Without it a voiced hop was
            // cheaper to call silent than a note, and every vowel began a
            // hop or two late.
            em_z = (detmath::ln(1.0 - v) - detmath::ln(k as f64)) as f32;
            em_a = (0..k).map(|j| ln_v + self.ln_pitch(&self.ln_attack, f64::from(f0) - (self.lo_c + j as f64 * self.step_c))).collect();
            em_s = (0..k).map(|j| ln_v + self.ln_pitch(&self.ln_stable, f64::from(f0) - (self.lo_c + j as f64 * self.step_c))).collect();
            flat_a = 0.0;
            flat_s = 0.0;
        } else {
            em_z = 0.0;
            flat_a = detmath::ln(NOTE_UNVOICED) as f32;
            flat_s = flat_a;
        }
        let ea = |j: usize| if em_a.is_empty() { flat_a } else { em_a[j] };
        let es = |j: usize| if em_s.is_empty() { flat_s } else { em_s[j] };

        let here = self.slot(self.hops);
        if self.hops == 0 {
            for j in 0..k {
                self.next[j] = f32::NEG_INFINITY;
                self.next[k + j] = f32::NEG_INFINITY;
                self.next[2 * k + j] = em_z;
            }
        } else {
            let prev = self.slot(self.hops - 1) * 3 * k;
            let (pa, ps, pz) = (prev, prev + k, prev + 2 * k);
            let r = MAX_INTERVAL;
            for j in 0..k {
                self.pad_z[j + r] = self.ring[pz + j];
                self.pad_s[j + r] = self.ring[ps + j];
            }
            // Attack: from its own attack, from any silence, from another
            // pitch's stable (legato).
            let mut into = vec![f32::NEG_INFINITY; k];
            for (di, (&lon, &lleg)) in self.on.iter().zip(&self.leg).enumerate() {
                if lon.is_finite() {
                    for (b, &z) in into.iter_mut().zip(&self.pad_z[di..di + k]) {
                        *b = b.max(z + lon);
                    }
                }
                if lleg.is_finite() {
                    for (b, &s) in into.iter_mut().zip(&self.pad_s[di..di + k]) {
                        *b = b.max(s + lleg);
                    }
                }
            }
            for j in 0..k {
                let a = (self.ring[pa + j] + self.aa).max(into[j]);
                let s = (self.ring[pa + j] + self.as_).max(self.ring[ps + j] + self.ss);
                let z = (self.ring[ps + j] + self.sz).max(self.ring[pz + j] + self.zz);
                self.next[j] = ea(j) + a;
                self.next[k + j] = es(j) + s;
                self.next[2 * k + j] = em_z + z;
            }
        }
        let top = self.next.iter().fold(f32::NEG_INFINITY, |a, &b| a.max(b));
        if top.is_finite() {
            for v in &mut self.next {
                *v -= top;
            }
        }
        let at = here * 3 * k;
        self.ring[at..at + 3 * k].copy_from_slice(&self.next);
        self.hops += 1;
        if self.hops > self.lag {
            let target = self.hops - 1 - self.lag;
            let s = self.trace(self.best(self.hops - 1), self.hops - 1, target, None);
            self.decided = target + 1;
            return Some((target, s));
        }
        None
    }

    fn flush(&mut self, out: &mut Vec<(usize, State)>) {
        if self.hops == 0 || self.decided >= self.hops {
            return;
        }
        let last = self.hops - 1;
        let first = self.decided;
        let mut states = vec![State { kind: Kind::Silent, pitch: 0 }; last + 1 - first];
        self.trace(self.best(last), last, first, Some((&mut states, first)));
        for (i, s) in states.into_iter().enumerate() {
            out.push((first + i, s));
        }
        self.decided = self.hops;
    }

    fn score(&self, hop: usize, s: State) -> f32 {
        let base = self.slot(hop) * 3 * self.k;
        let off = match s.kind {
            Kind::Attack => 0,
            Kind::Stable => self.k,
            Kind::Silent => 2 * self.k,
        };
        self.ring[base + off + s.pitch]
    }

    /// The best state of a hop: Attack, then Stable, then Silent, lowest
    /// pitch first among equals.
    fn best(&self, hop: usize) -> State {
        let mut best = State { kind: Kind::Silent, pitch: 0 };
        let mut score = f32::NEG_INFINITY;
        for kind in [Kind::Attack, Kind::Stable, Kind::Silent] {
            for pitch in 0..self.k {
                let s = State { kind, pitch };
                let v = self.score(hop, s);
                if v > score {
                    score = v;
                    best = s;
                }
            }
        }
        best
    }

    fn trace(&self, mut state: State, from: usize, to: usize, mut record: Option<(&mut Vec<State>, usize)>) -> State {
        let mut hop = from;
        if let Some((r, base)) = record.as_mut() {
            r[hop - *base] = state;
        }
        while hop > to {
            let p = hop - 1;
            let j = state.pitch;
            let mut best = state;
            let mut score = f32::NEG_INFINITY;
            let mut consider = |s: State, v: f32| {
                if v > score {
                    score = v;
                    best = s;
                }
            };
            match state.kind {
                Kind::Attack => {
                    consider(State { kind: Kind::Attack, pitch: j }, self.score(p, State { kind: Kind::Attack, pitch: j }) + self.aa);
                    let lo = j.saturating_sub(MAX_INTERVAL);
                    let hi = (j + MAX_INTERVAL).min(self.k - 1);
                    for i in lo..=hi {
                        let di = i + MAX_INTERVAL - j;
                        let z = State { kind: Kind::Silent, pitch: i };
                        consider(z, self.score(p, z) + self.on[di]);
                        let s = State { kind: Kind::Stable, pitch: i };
                        consider(s, self.score(p, s) + self.leg[di]);
                    }
                }
                Kind::Stable => {
                    let a = State { kind: Kind::Attack, pitch: j };
                    consider(a, self.score(p, a) + self.as_);
                    let s = State { kind: Kind::Stable, pitch: j };
                    consider(s, self.score(p, s) + self.ss);
                }
                Kind::Silent => {
                    let s = State { kind: Kind::Stable, pitch: j };
                    consider(s, self.score(p, s) + self.sz);
                    let z = State { kind: Kind::Silent, pitch: j };
                    consider(z, self.score(p, z) + self.zz);
                }
            }
            state = best;
            hop = p;
            if let Some((r, base)) = record.as_mut() {
                r[hop - *base] = state;
            }
        }
        state
    }
}

/// A note as the HMM grouped it (and the merges joined it): its first and
/// last voiced hops, its note pitch at each end, and its body: the hops of
/// the note proper, without the fragments it absorbed; `None` for a chain
/// of fragments with no note in it yet.
#[derive(Debug, Clone, Copy)]
struct Raw {
    h0: usize,
    h1: usize,
    pitch_first: usize,
    pitch_last: usize,
    body: Option<(usize, usize)>,
}

impl Raw {
    fn new(h0: usize, h1: usize, pitch_first: usize, pitch_last: usize) -> Self {
        Self { h0, h1, pitch_first, pitch_last, body: Some((h0, h1)) }
    }

    /// Under 100 ms of note proper: a fragment.
    fn short(&self) -> bool {
        self.body.is_none_or(|(a, b)| b + 1 - a < MIN_NOTE_HOPS)
    }

    /// One note with the next on its pitch: the bodies and what lies
    /// between them are one body.
    fn joined_same(self, b: Raw) -> Raw {
        let first = self.body.map_or(self.h0, |x| x.0);
        let last = b.body.map_or(b.h1, |x| x.1);
        Raw { h0: self.h0, h1: b.h1, pitch_first: self.pitch_first, pitch_last: b.pitch_last, body: Some((first, last)) }
    }

    /// A fragment and the note it runs into or out of (or two fragments):
    /// the note's pitch and body are the whole's.
    fn joined_touching(self, b: Raw) -> Raw {
        let (pitch_first, pitch_last, body) = match (self.short(), b.short()) {
            (false, _) => (self.pitch_first, self.pitch_last, self.body),
            (true, false) => (b.pitch_first, b.pitch_last, b.body),
            (true, true) => (self.pitch_first, b.pitch_last, None),
        };
        Raw { h0: self.h0, h1: b.h1, pitch_first, pitch_last, body }
    }
}

/// The note the decided states are inside of, if any.
#[derive(Debug, Clone, Copy)]
struct Open {
    first_voiced: Option<usize>,
    last_voiced: usize,
    pitch_first: usize,
    pitch_last: usize,
    last_kind: Kind,
}

/// **Stage 5, fed one decided pitch hop at a time.**
#[derive(Debug)]
pub(super) struct NoteStage {
    hmm: NoteHmm,
    /// Hops an onset forces silent, ascending, and the onsets in frames.
    forced: Vec<usize>,
    onset_frames: Vec<u64>,
    /// Hops fed to the HMM.
    fed: usize,
    open: Option<Open>,
    /// Grouped notes not yet emitted.
    pending: Vec<Raw>,
    /// The last decided note state's hop.
    frontier: Option<usize>,
    /// The last emitted note: its last voiced hop and its end frame.
    last: Option<(usize, u64)>,
    out: Vec<Detected>,
}

impl NoteStage {
    pub(super) fn new(plan: &Plan, lag: usize, onsets_s: &[f64], rate: u32) -> Self {
        let hop_s = plan.hop_frames / f64::from(rate.max(1));
        let mut forced: Vec<usize> = Vec::new();
        let mut onset_frames: Vec<u64> = Vec::new();
        for &t in onsets_s {
            if !t.is_finite() || t < 0.0 {
                continue;
            }
            // The last hop centred before the onset.
            let h = (t / hop_s).ceil() as usize;
            if h >= 1 {
                forced.push(h - 1);
            }
            onset_frames.push((t * f64::from(rate)).round() as u64);
        }
        forced.sort_unstable();
        forced.dedup();
        onset_frames.sort_unstable();
        Self {
            hmm: NoteHmm::new(plan, lag),
            forced,
            onset_frames,
            fed: 0,
            open: None,
            pending: Vec::new(),
            frontier: None,
            last: None,
            out: Vec::new(),
        }
    }

    /// The notes emitted so far.
    pub(super) fn notes(&self) -> &[Detected] {
        &self.out
    }

    /// Feeds every decided hop not yet fed.
    pub(super) fn push(&mut self, c: &Curves<'_>) {
        while self.fed < c.f0.len() {
            let h = self.fed;
            let forced = self.forced.binary_search(&h).is_ok();
            let d = self.hmm.step(c.f0[h], c.pv[h], forced);
            self.fed += 1;
            if let Some((hop, s)) = d {
                self.on_state(hop, s, c);
            }
        }
    }

    /// The end: the HMM's tail, the open note, and every pending note.
    pub(super) fn finish(&mut self, c: &Curves<'_>) {
        self.push(c);
        let mut tail = Vec::new();
        self.hmm.flush(&mut tail);
        for (hop, s) in tail {
            self.on_state(hop, s, c);
        }
        self.close();
        // Nothing follows: resolve what is left in order.
        self.frontier = Some(usize::MAX / 2);
        self.settle(c);
    }

    fn close(&mut self) {
        if let Some(o) = self.open.take() {
            if let Some(h0) = o.first_voiced {
                self.pending.push(Raw::new(h0, o.last_voiced, o.pitch_first, o.pitch_last));
            }
        }
    }

    fn on_state(&mut self, hop: usize, s: State, c: &Curves<'_>) {
        let voiced = c.f0[hop].is_finite();
        match s.kind {
            Kind::Silent => self.close(),
            kind => {
                let boundary = self.open.is_some_and(|o| (kind == Kind::Attack && o.last_kind == Kind::Stable) || s.pitch.abs_diff(o.pitch_last) >= 2);
                if boundary {
                    self.close();
                }
                let o = self.open.get_or_insert(Open {
                    first_voiced: None,
                    last_voiced: hop,
                    pitch_first: s.pitch,
                    pitch_last: s.pitch,
                    last_kind: kind,
                });
                o.pitch_last = s.pitch;
                o.last_kind = kind;
                if voiced {
                    o.first_voiced.get_or_insert(hop);
                    o.last_voiced = hop;
                }
            }
        }
        self.frontier = Some(hop);
        self.settle(c);
    }

    fn onset_between(&self, a: usize, b: usize) -> bool {
        let i = self.forced.partition_point(|&h| h <= a);
        self.forced.get(i).is_some_and(|&h| h < b)
    }

    /// Pending note `i`, or past the pending ones the open note if it has
    /// voicing in it (and then `false`: not complete).
    fn item(&self, i: usize) -> Option<(Raw, bool)> {
        match self.pending.get(i) {
            Some(&b) => Some((b, true)),
            None if i == self.pending.len() => {
                self.open.and_then(|o| o.first_voiced.map(|h0| (Raw::new(h0, o.last_voiced, o.pitch_first, o.pitch_last), false)))
            }
            None => None,
        }
    }

    /// Whether `b` follows `a` with no gap in the voicing and no onset.
    fn touch(&self, a: &Raw, b: &Raw) -> bool {
        b.h0 == a.h1 + 1 && !self.onset_between(a.h1, b.h0)
    }

    /// **Where the chain of touching fragments from item `i` leads**: into a
    /// note (`Some(true)`), or out into a gap (`Some(false)`); `None` while
    /// that cannot be known yet.
    fn chain_reaches_note(&self, mut i: usize) -> Option<bool> {
        loop {
            let (e, done) = self.item(i)?;
            if !e.short() {
                return Some(true);
            }
            if !done {
                return None;
            }
            // A complete fragment: a touching successor would already be
            // visible, as the next item.
            match self.item(i + 1) {
                Some((n, _)) if self.touch(&e, &n) => i += 1,
                _ => return Some(false),
            }
        }
    }

    /// Emits or drops every pending note whose fate is sealed: decided on
    /// the head note and what follows it, waiting whenever what follows is
    /// not known well enough yet.
    fn settle(&mut self, c: &Curves<'_>) {
        let Some(frontier) = self.frontier else {
            return;
        };
        while let Some(&a) = self.pending.first() {
            let Some((b, b_done)) = self.item(1) else {
                // Nothing has followed: once the gap is past merging, nothing
                // can.
                if frontier >= a.h1 + MERGE_GAP_HOPS {
                    self.resolve_alone(c);
                    continue;
                }
                return;
            };
            let gap = b.h0 - a.h1 - 1;
            let onset = self.onset_between(a.h1, b.h0);
            let same = gap < MERGE_GAP_HOPS && a.pitch_last.abs_diff(b.pitch_first) <= 1;
            // Same pitch and near: one note, unless an onset parts two long
            // ones (an open note that is still short may yet be long).
            if same && (!onset || a.short() || b.short()) {
                if !b_done {
                    return;
                }
                self.pending[0] = a.joined_same(b);
                self.pending.remove(1);
                continue;
            }
            if !self.touch(&a, &b) || (!a.short() && !b.short()) {
                self.resolve_alone(c);
                continue;
            }
            if a.short() {
                // A fragment: it scoops into the note its chain leads to, or,
                // leading nowhere, is dropped.
                match self.chain_reaches_note(1) {
                    None => return,
                    Some(false) => {
                        self.resolve_alone(c);
                        continue;
                    }
                    Some(true) => {
                        if !b_done {
                            return;
                        }
                    }
                }
            } else {
                // A note, and a fragment after it: the fragment falls out of
                // this note, unless its chain scoops into the next one.
                match self.chain_reaches_note(1) {
                    None => return,
                    Some(true) => {
                        self.resolve_alone(c);
                        continue;
                    }
                    Some(false) => {}
                }
            }
            self.pending[0] = a.joined_touching(b);
            self.pending.remove(1);
        }
    }

    /// The head note has nothing to merge with: emit it, or drop it if it
    /// has under 100 ms of note proper.
    fn resolve_alone(&mut self, c: &Curves<'_>) {
        let a = self.pending.remove(0);
        if !a.short() {
            let d = self.detected(a, c);
            self.last = Some((a.h1, d.end));
            self.out.push(d);
        }
    }

    fn detected(&self, a: Raw, c: &Curves<'_>) -> Detected {
        let hf = c.hop_frames;
        let frame = |x: f64| -> u64 { (x * hf).round().max(0.0) as u64 };
        let vowel = frame(a.h0 as f64 - 0.5);
        let end = frame(a.h1 as f64 + 0.5).min(c.frames).max(vowel + 1);
        // The consonant: back over unvoiced hops loud enough to be part of
        // the note (across a short silence, to a plosive's burst), never
        // into the previous note.
        let lower = self.last.map_or(0, |(h1, _)| h1 + 1).max(a.h0.saturating_sub(CONSONANT_MAX_HOPS));
        let reference = c.energy[a.h0..=a.h1.min(a.h0 + MIN_NOTE_HOPS - 1)].iter().map(|&e| i16::from(e)).max().unwrap_or(i16::from(i8::MIN));
        let floor = (reference - CONSONANT_RANGE_DB).max(CONSONANT_FLOOR_DB);
        let burst = reference - CONSONANT_BURST_DB;
        let (mut k, mut at, mut quiet) = (a.h0, a.h0, 0usize);
        while at > lower && !(c.f0[at - 1].is_finite() && c.pv[at - 1] >= CONSONANT_SUNG_PV) {
            at -= 1;
            let e = i16::from(c.energy[at]);
            if e >= if quiet == 0 { floor } else { burst } {
                k = at;
                quiet = 0;
            } else {
                quiet += 1;
                if quiet > CONSONANT_GAP_HOPS {
                    break;
                }
            }
        }
        let prev_end = self.last.map_or(0, |(_, e)| e);
        let mut start = if k == a.h0 { vowel } else { frame(k as f64 - 0.5).max(prev_end).min(vowel) };
        // A host onset at or just before that start is where the consonant
        // began, as the transient detector heard it.
        let snap = (ONSET_SNAP_S * hf / c.hop_s).round() as u64;
        let from = self.onset_frames.partition_point(|&o| o < start.saturating_sub(snap).max(prev_end));
        if let Some(&o) = self.onset_frames.get(from) {
            if o <= vowel {
                start = o;
            }
        }
        // The centre of the body: a scoop or a fall the note absorbed is its
        // attack and release, not where it is sung.
        let (b0, b1) = a.body.unwrap_or((a.h0, a.h1));
        let body_vowel = frame(b0 as f64 - 0.5);
        let body_end = frame(b1 as f64 + 0.5).min(c.frames).max(body_vowel + 1);
        let hops = super::hops_span(hf, c.f0.len(), body_vowel, body_end);
        let centre_c = crate::shape::centre_of(c.f0, c.voiced, c.energy, hops, c.hop_s);
        let (mut sum, mut n) = (0.0f64, 0u32);
        for h in a.h0..=a.h1 {
            if c.f0[h].is_finite() {
                sum += f64::from(c.pv[h]);
                n += 1;
            }
        }
        let confidence = if n == 0 { 0.0 } else { (sum / f64::from(n)) as f32 };
        Detected { start, vowel, end, centre_c, confidence }
    }
}
