//! **The time stage of a voice**: its notes where the plan put them, at the
//! pitch and with the vowels they were sung with.
//!
//! The host's warp was made for hits. It cuts a take at every anchor,
//! stretches each piece by itself and butts the pieces together, and a hit
//! hides the joint. A plan for a voice has two or three anchors a note, most
//! of them inside a held vowel, and there every joint was a step.
//!
//! So nothing is cut at an anchor here. The render plays the TAKE, sample for
//! sample, and leaves it only where it has to gain or lose time: there it
//! crosses over, within a period or so, to the same waveform a whole number of
//! periods further on or further back. Between two such places the samples are
//! the singer's own. The method is the pitch-synchronous overlap-add of
//! Moulines and Charpentier (1990) for a change of time alone, where a grain
//! laid at its own distance from the last IS the source; the places are found
//! by likeness, as in the waveform-similarity method of Verhelst and Hemon
//! (1993), with the melody known, so that no search can find half a period.
//!
//! What follows from that:
//!
//! - A stretch of the map that runs at the voice's own speed is a copy, to the
//!   bit ([`Block`]): a note nobody moved, a consonant, the first 40 ms of a
//!   vowel. A plan with no move in it is no render at all.
//! - Both ends of every other stretch ([`Move`]) are the take's own samples on
//!   the way into the block beside it. An anchor is not a joint any more.
//! - The pitch is the source's, for nothing is resampled; every channel is
//!   read at the same places, so the image stands still.
//! - Time is gained and lost in the vowels and the silences. A breath, a
//!   sibilant or a burst inside a rest gives a third of what they do.
//!
//! **What is left over.** The periods never add up to exactly the frames a
//! move has to gain. The rest, half a period at most, is spent in the quietest
//! place there is, where any two pieces of the take meet unheard; a rest
//! nearly always has one. Between two notes sung without a gap there is none,
//! and there the voice is read a few cents fast or slow, in the glides first
//! ([`super::bend`] spends its own remainder the same way).
//!
//! **By region.** A move is rendered from the source and the analysis alone,
//! so its [`Path`], a few numbers, can be kept under [`Move::key`] and laid
//! again from any thread.
//!
//! Ownership: the render lane.

use std::ops::Range;
use std::sync::OnceLock;

use super::{bend::sung, heard, region_key, Backend};
use crate::analysis::Analysis;
use crate::detmath;
use crate::plan::{PitchRegion, TimeAnchor};
use crate::A4_HZ;

/// The jump the voiced parts are moved by, seconds: as many whole periods as
/// come nearest to it, one at least.
const JUMP_S: f64 = 0.004;
/// The jump in what is not sung, seconds.
const NOISE_JUMP_S: f64 = 0.020;
/// The crossing in what is not sung, and the shortest there is anywhere,
/// seconds. In a voice it is a period.
const NOISE_FADE_S: f64 = 0.008;
const LEAST_FADE_S: f64 = 0.003;
/// How much further a jump goes than the crossings need at the least, where
/// they come thick: a voice at twice its speed still plays as long between two
/// of them as it takes to cross, and finds the places it likes.
const SLACK: f64 = 1.5;
/// How far from the pitch's own period a jump is looked for, as a share.
const NEAR: f64 = 0.12;
/// Two places are the same waveform at this likeness, and not worth crossing
/// between in a voice under that one while there is time to wait.
const ALIKE: f64 = 0.95;
const UNLIKE: f64 = 0.6;
/// A crossing this far under the loud part of its move is not heard, as a
/// share of the energy (30 dB).
const UNHEARD: f64 = 1e-3;
/// What a crossing may cost, as a share of the loud part's energy, before
/// reading off the take's speed is thought of: what one between two
/// neighbouring periods of a real voice costs. And the cents of that which
/// cost as much as a crossing between strangers at full level.
const FITS: f64 = 0.02;
const LEAN_C: f64 = 250.0;
/// **A burst**: a millisecond whose sharpest corner is this many times the
/// fourth sharpest of the [`NEARBY_MS`] either side of it (a voice's closures
/// come at least that often, and are alike), and no less than this share of
/// the sharpest in reach. A crossing that jumps over one plays it twice, or
/// not at all, so it waits up to this many jumps for a place that does not.
const BURST: f64 = 2.5;
const NEARBY_MS: usize = 30;
const BURST_HEARD: f64 = 0.03;
const WAITS: f64 = 4.0;
/// The furthest a move reads past its own ends, seconds.
const MARGIN_S: f64 = 0.080;
/// A move shorter than this takes some of the block beside it, seconds: room
/// to cross over by a period of a low voice.
const SHORTEST_S: f64 = 0.010;
/// How freely time is spent in what is not sung, against a vowel's one: in a
/// silence, and in a breath or a consonant.
const SILENCE: f64 = 3.0;
const NOISE: f64 = 0.3;
/// Levels against the loudest hop near a move, dB, that count as those two;
/// and how far under it the loud part of a move is taken to be at least.
const SILENT_DB: f64 = -38.0;
const NOISY_DB: f64 = -24.0;
const BESIDE_DB: f64 = 20.0;
/// The cents a held pitch may be read off by without anybody hearing it, and
/// what a glide hides: as in [`super::bend`].
const HELD_C: f64 = 3.0;
const GLIDE_S: f64 = 0.012;
const GLIDE_C: f64 = 60.0;
/// The furthest any 5 ms are read off their speed while others can still take
/// some, as a share of it: in the sound (three semitones), and in the quiet.
const STEEPEST: f64 = 0.2;
const STEEPEST_QUIET: f64 = 0.5;

// ── the layout ─────────────────────────────────────────────────────────────

/// A stretch of the take that is copied: `len` frames from `src` to `dst`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub src: usize,
    pub dst: usize,
    pub len: usize,
}

/// **A stretch of the take that comes out longer or shorter**, between two
/// blocks. `knots` run from its first frame to one past its last, in the
/// take's frames and the render's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub knots: Vec<(usize, usize)>,
}

/// **A list of anchors as what there is to do**: copies, and moves between
/// them. Everything in neither (before a take that starts later than it did)
/// is silence.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    /// How long the render is: the last anchor's landing and the tail at its
    /// own length, exactly as `warp::projected_frames` counts it.
    pub frames: usize,
    pub blocks: Vec<Block>,
    pub moves: Vec<Move>,
}

impl Layout {
    /// The layout of `anchors` over a take of `frames` at `rate`. An anchor
    /// past the take, or not after the one before it, is left out.
    #[must_use]
    pub fn new(anchors: &[TimeAnchor], frames: usize, rate: u32) -> Self {
        let mut knots: Vec<(usize, usize)> = Vec::with_capacity(anchors.len() + 2);
        for a in anchors {
            let (from, to) = (a.src as usize, a.dst as usize);
            if from < frames && knots.last().is_none_or(|l| from > l.0 && to > l.1) {
                knots.push((from, to));
            }
        }
        let Some(&(from, to)) = knots.last() else {
            let whole = Block { src: 0, dst: 0, len: frames };
            return Self { frames, blocks: vec![whole], moves: Vec::new() };
        };
        let last = knots.len();
        knots.push((frames, to + frames - from));
        // A take whose first frames are asked to land on nothing begins later
        // in itself.
        let lead = knots[0].0 > 0 && knots[0].1 > 0;
        if lead {
            knots.insert(0, (0, 0));
        }
        let last = last + usize::from(lead) - 1;
        // A stretch a frame off its own length is one that was not to change,
        // rounded: at another rate, or through the clip's quantize. The frame
        // goes to its neighbour, and an onset stays a copy.
        for i in 0..last.saturating_sub(1) {
            let (len, out) = (knots[i + 1].0 - knots[i].0, knots[i + 1].1 - knots[i].1);
            let to = knots[i].1 + len;
            if len.abs_diff(out) == 1 && to < knots[i + 2].1 {
                knots[i + 1].1 = to;
            }
        }
        let mut blocks: Vec<Block> = Vec::new();
        let mut moves: Vec<Move> = Vec::new();
        for k in knots.windows(2) {
            let (len, out) = (k[1].0 - k[0].0, k[1].1 - k[0].1);
            if len == out {
                match blocks.last_mut() {
                    Some(b) if b.src + b.len == k[0].0 && b.dst + b.len == k[0].1 => b.len += len,
                    _ => blocks.push(Block { src: k[0].0, dst: k[0].1, len }),
                }
            } else {
                match moves.last_mut() {
                    Some(m) if m.knots.last() == Some(&k[0]) => m.knots.push(k[1]),
                    _ => moves.push(Move { knots: k.to_vec() }),
                }
            }
        }
        let mut layout = Self { frames: knots[knots.len() - 1].1, blocks, moves };
        layout.give_room((SHORTEST_S * f64::from(rate)).ceil() as usize);
        layout
    }

    /// Too short a move has no room to cross over in: it takes what it needs
    /// of the block before it, or after it when there is none before.
    fn give_room(&mut self, least: usize) {
        for m in &mut self.moves {
            let (first, last) = (m.knots[0], m.knots[m.knots.len() - 1]);
            let short = least.saturating_sub(last.1 - first.1);
            if short == 0 {
                continue;
            }
            if let Some(b) = self.blocks.iter_mut().find(|b| b.dst + b.len == first.1 && b.src + b.len == first.0) {
                let by = short.min(b.len);
                b.len -= by;
                m.knots.insert(0, (first.0 - by, first.1 - by));
            } else if let Some(b) = self.blocks.iter_mut().find(|b| b.dst == last.1 && b.src == last.0) {
                let by = short.min(b.len);
                (b.src, b.dst, b.len) = (b.src + by, b.dst + by, b.len - by);
                m.knots.push((last.0 + by, last.1 + by));
            }
        }
        self.blocks.retain(|b| b.len > 0);
    }
}

impl Move {
    /// The take's frames it plays, and the render's it fills.
    #[must_use]
    pub fn src(&self) -> Range<usize> {
        self.knots[0].0..self.knots[self.knots.len() - 1].0
    }

    #[must_use]
    pub fn dst(&self) -> Range<usize> {
        self.knots[0].1..self.knots[self.knots.len() - 1].1
    }

    /// **The key of a move's path**: where in the take it is, how long its
    /// parts become, and what the pitch stage did to the samples it reads. Not
    /// where it lands: a note moved as a block takes its neighbours' paths and
    /// leaves its own. The take and the analysis are the caller's to add, as
    /// for [`region_key`].
    #[must_use]
    pub fn key(&self, rate: u32, pitch: &[PitchRegion], backend: Backend) -> u64 {
        let fold = |h: u64, w: u64| (h ^ w).wrapping_mul(0x0000_0100_0000_01b3);
        let first = self.knots[0];
        let mut h = fold(0xcbf2_9ce4_8422_2325, first.0 as u64);
        for k in &self.knots[1..] {
            h = fold(fold(h, (k.0 - first.0) as u64), (k.1 - first.1) as u64);
        }
        for r in near(pitch, self.src(), margin(rate)) {
            h = fold(h, region_key(r, backend));
        }
        h
    }
}

fn margin(rate: u32) -> usize {
    (MARGIN_S * f64::from(rate)).ceil() as usize
}

/// The pitch regions a move can hear.
fn near(pitch: &[PitchRegion], src: Range<usize>, margin: usize) -> impl Iterator<Item = &PitchRegion> {
    let (from, to) = (src.start.saturating_sub(margin) as u64, (src.end + margin) as u64);
    pitch.iter().filter(move |r| r.start < to && r.end > from)
}

// ── the whole stage ────────────────────────────────────────────────────────

/// **Render a plan's time half**: `interleaved` is the voice as the pitch
/// stage left it (`pitch` are the regions it moved), and the answer is as long
/// as the anchors ask. `None` when nothing moves, and the caller keeps its
/// source `Arc`.
#[must_use]
pub fn render(interleaved: &[f32], channels: usize, analysis: &Analysis, pitch: &[PitchRegion], anchors: &[TimeAnchor]) -> Option<Vec<f32>> {
    if channels == 0 || anchors.iter().all(|a| a.src == a.dst) {
        return None;
    }
    let layout = Layout::new(anchors, interleaved.len() / channels, analysis.rate);
    let mut out = vec![0.0f32; layout.frames * channels];
    for b in &layout.blocks {
        b.lay(interleaved, channels, &mut out[b.dst * channels..(b.dst + b.len) * channels]);
    }
    for m in &layout.moves {
        let path = m.path(interleaved, channels, analysis, pitch);
        let dst = m.dst();
        path.lay(interleaved, channels, &mut out[dst.start * channels..dst.end * channels]);
    }
    Some(out)
}

impl Block {
    /// Copy it into its own part of the render.
    pub fn lay(&self, interleaved: &[f32], channels: usize, out: &mut [f32]) {
        out.copy_from_slice(&interleaved[self.src * channels..(self.src + self.len) * channels]);
    }
}

// ── one move ───────────────────────────────────────────────────────────────

/// **One crossing**: around frame `at` of the move the render leaves the take
/// where it is and goes on `by` frames away from there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cross {
    at: usize,
    half: usize,
    by: f64,
    /// The energy after it, and what the two sides share, against the energy
    /// before it: what keeps the level through the crossing.
    after: f32,
    shared: f32,
}

/// **How one move plays the take**: what is kept of a render, a few dozen
/// numbers for a note.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Path {
    /// The take's frame the move starts on, and how long it comes out.
    src: usize,
    len: usize,
    crosses: Vec<Cross>,
    /// How far ahead of its own speed the take is read, frames, every
    /// `lean_step` frames of the render; empty when it never is.
    lean: Vec<f64>,
    lean_step: usize,
}

/// What a move hears of the take: one ear for all channels, that no two
/// channels can be silent in together, and how loud it is.
struct Ear {
    /// The take's frame `x[0]` is.
    base: i64,
    x: Vec<f32>,
    /// The energy up to each frame.
    sum: Vec<f64>,
    /// How many [`BURST`]s there are up to each millisecond, and how many
    /// frames one of those is.
    bursts: Vec<u32>,
    ms: usize,
    /// How long the take is.
    frames: i64,
}

/// How alike two places are.
#[derive(Debug, Clone, Copy, Default)]
struct Likeness {
    first: f64,
    second: f64,
    shared: f64,
}

impl Likeness {
    /// 1 for the same waveform at the same level, 0 for strangers.
    fn score(&self) -> f64 {
        let own = self.first + self.second;
        if own > 0.0 { 2.0 * self.shared / own } else { 1.0 }
    }
}

impl Ear {
    fn new(interleaved: &[f32], channels: usize, src: Range<usize>, margin: usize, ms: usize) -> Self {
        let base = src.start as i64 - margin as i64;
        let len = src.len() + 2 * margin;
        let frames = interleaved.len() / channels;
        let from = src.start.saturating_sub(margin);
        let to = (src.end + margin).min(frames);
        let mut x = vec![0.0f32; len];
        let lead = (from as i64 - base) as usize;
        for (y, f) in x[lead..].iter_mut().zip(interleaved[from * channels..to * channels].chunks_exact(channels)) {
            // Each channel weighs a little less than the last, so a pair that
            // is one signal upside down does not cancel.
            let mut w = 1.0f32;
            for s in f {
                *y += w * heard(*s);
                w *= 0.7;
            }
        }
        let mut sum = Vec::with_capacity(len + 1);
        let mut e = 0.0f64;
        sum.push(e);
        for v in &x {
            e += f64::from(*v) * f64::from(*v);
            sum.push(e);
        }
        let bursts = bursts(&x, ms);
        Self { base, x, sum, bursts, ms, frames: frames as i64 }
    }

    /// Whether a crossing of `half` frames each side, from around one frame of
    /// the take to around another, stays inside the take. None may do anything
    /// else: a take that was cut off in the middle of a note stops as sharply
    /// as any burst.
    fn stays(&self, p: i64, q: i64, half: usize) -> bool {
        p.min(q) >= half as i64 && p.max(q) + half as i64 <= self.frames
    }

    /// Whether it jumps over a burst.
    fn jumps_a_burst(&self, p: i64, q: i64, half: usize) -> bool {
        let last = self.bursts.len() as i64 - 1;
        let at = |f: i64| ((f - self.base).div_euclid(self.ms as i64)).clamp(0, last) as usize;
        self.bursts[at(p.max(q) + half as i64 + self.ms as i64)] > self.bursts[at(p.min(q) - half as i64)]
    }

    fn index(&self, at: i64, half: usize) -> Option<usize> {
        let i = usize::try_from(at - self.base - half as i64).ok()?;
        (i + 2 * half <= self.x.len()).then_some(i)
    }

    /// The energy a frame, over `half` frames each side of `at`.
    fn level(&self, at: i64, half: usize) -> f64 {
        let len = self.x.len() as i64;
        let from = (at - self.base - half as i64).clamp(0, len) as usize;
        let to = (at - self.base + half as i64).clamp(0, len) as usize;
        if to > from { (self.sum[to] - self.sum[from]) / (to - from) as f64 } else { 0.0 }
    }

    /// The loudest `step` frames of a stretch.
    fn loudest(&self, from: i64, to: i64, step: usize) -> f64 {
        let mut top = 0.0f64;
        let mut at = from;
        while at < to {
            top = top.max(self.level(at + step as i64 / 2, step.div_ceil(2)));
            at += step as i64;
        }
        top
    }

    /// The `half` frames each side of two places, against each other.
    fn alike(&self, p: i64, q: i64, half: usize) -> Option<Likeness> {
        let (i, j) = (self.index(p, half)?, self.index(q, half)?);
        let n = 2 * half;
        let mut acc = [0.0f32; 8];
        let (a, b) = (&self.x[i..i + n], &self.x[j..j + n]);
        let (a8, b8) = (a.chunks_exact(8), b.chunks_exact(8));
        let rest: f32 = a8.remainder().iter().zip(b8.remainder()).map(|(a, b)| a * b).sum();
        for (a, b) in a8.zip(b8) {
            for ((s, a), b) in acc.iter_mut().zip(a).zip(b) {
                *s += a * b;
            }
        }
        Some(Likeness {
            first: self.sum[i + n] - self.sum[i],
            second: self.sum[j + n] - self.sum[j],
            shared: f64::from(acc.iter().sum::<f32>() + rest),
        })
    }
}

/// The bursts up to each millisecond of `x`, a corner being the second
/// difference: what a consonant has and the body of a vowel does not.
fn bursts(x: &[f32], ms: usize) -> Vec<u32> {
    let sharp: Vec<f32> = (0..x.len().div_ceil(ms))
        .map(|k| {
            let part = &x[(k * ms).saturating_sub(2)..((k + 1) * ms).min(x.len())];
            part.windows(3).fold(0.0f32, |m, w| m.max((w[0] - 2.0 * w[1] + w[2]).abs()))
        })
        .collect();
    let floor = BURST_HEARD * f64::from(sharp.iter().fold(0.0f32, |m, v| m.max(*v)));
    let mut out = Vec::with_capacity(sharp.len() + 1);
    let mut count = 0;
    out.push(count);
    let mut around: Vec<f32> = Vec::with_capacity(2 * NEARBY_MS + 1);
    for (k, own) in sharp.iter().enumerate() {
        around.clear();
        let near = k.saturating_sub(NEARBY_MS)..(k + NEARBY_MS + 1).min(sharp.len());
        around.extend(near.filter(|i| i.abs_diff(k) > 1).map(|i| sharp[i]));
        let fourth = if around.len() > 3 { *around.select_nth_unstable_by(3, |a, b| b.total_cmp(a)).1 } else { 0.0 };
        count += u32::from(f64::from(*own) > (BURST * f64::from(fourth)).max(floor));
        out.push(count);
    }
    out
}

/// Where the map wants the take to be at a frame of the render, both counted
/// from the move's start.
struct Map {
    knots: Vec<(f64, f64)>,
    near: usize,
}

impl Map {
    fn find(&mut self, t: f64) -> usize {
        let last = self.knots.len() - 2;
        while self.near < last && self.knots[self.near + 1].1 <= t {
            self.near += 1;
        }
        while self.near > 0 && self.knots[self.near].1 > t {
            self.near -= 1;
        }
        self.near
    }

    /// The take's frame, and the speed it runs at there.
    fn at(&mut self, t: f64) -> (f64, f64) {
        let i = self.find(t);
        let (a, b) = (self.knots[i], self.knots[i + 1]);
        let speed = (b.0 - a.0) / (b.1 - a.1).max(1e-9);
        (a.0 + (t - a.1) * speed, speed)
    }
}

/// What a place in the take asks of a crossing there.
struct Step {
    lag: f64,
    half: usize,
    /// The period, where there is one.
    period: Option<f64>,
}

/// The loudest hop of a stretch of the take or within 200 ms of it, dB.
fn top_db(a: &Analysis, src: &Range<usize>) -> f64 {
    let hop = a.hop_frames();
    let reach = (0.2 / a.hop_s).ceil() as usize;
    let (from, to) = ((src.start as f64 / hop) as usize, (src.end as f64 / hop) as usize);
    let near = from.saturating_sub(reach).min(a.energy_db.len())..(to + reach).min(a.energy_db.len());
    a.energy_db[near].iter().fold(-128.0, |m, d| f64::from(*d).max(m))
}

/// Everything a path is worked out from.
struct Walk<'a> {
    ear: Ear,
    analysis: &'a Analysis,
    pitch: Vec<&'a PitchRegion>,
    src: Range<usize>,
    len: usize,
    rate: f64,
    /// The energy a frame of the loud part of the move.
    loud: f64,
}

impl Move {
    /// **Work out how this move plays the take.**
    #[must_use]
    pub fn path(&self, interleaved: &[f32], channels: usize, analysis: &Analysis, pitch: &[PitchRegion]) -> Path {
        let (src, dst) = (self.src(), self.dst());
        let rate = f64::from(analysis.rate);
        let ms = (rate / 1000.0).round().max(1.0) as usize;
        let ear = Ear::new(interleaved, channels, src.clone(), margin(analysis.rate), ms);
        let mut levels: Vec<f64> = (src.start..src.end).step_by(5 * ms).map(|at| ear.level(at as i64, 3 * ms)).collect();
        levels.sort_by(f64::total_cmp);
        // A rest is as quiet as the notes beside it are loud, whatever it is
        // against itself.
        let beside = detmath::exp((top_db(analysis, &src) - BESIDE_DB) / 10.0 * std::f64::consts::LN_10);
        let loud = levels.get(levels.len().saturating_sub(1) * 9 / 10).copied().unwrap_or(0.0).max(beside).max(1e-12);
        let walk = Walk {
            ear,
            analysis,
            pitch: near(pitch, src.clone(), margin(analysis.rate)).collect(),
            src: src.clone(),
            len: dst.len(),
            rate,
            loud,
        };
        let mut map = walk.map(self);
        let mut crosses = walk.crosses(&mut map);
        let mut left = src.len() as f64 - dst.len() as f64 - crosses.iter().map(|c| c.by).sum::<f64>();
        // Whole periods that found no place on the way, of the last thing sung:
        // a move often ends in the rest after it.
        let hop = analysis.hop_frames();
        let hops = (src.len() as f64 / hop) as usize;
        let last = (0..=hops).find_map(|h| walk.period((src.end - 1) as f64 - h as f64 * hop));
        for _ in 0..4 {
            let Some(period) = last.filter(|p| left.abs() >= 0.6 * p) else { break };
            // A silence takes any length at all.
            if walk.place(&crosses, left, false).is_some_and(|p| p.0 < FITS * walk.loud) {
                break;
            }
            let lag = (left / period).round() * period;
            let Some((_, cross, i)) = walk.place(&crosses, lag, true) else { break };
            left -= cross.by;
            walk.insert(&mut crosses, i, cross);
        }
        let mut path = Path { src: src.start, len: dst.len(), crosses, lean: Vec::new(), lean_step: 0 };
        if left.abs() < 1e-6 {
            return path;
        }
        // Two ways to spend it: one more crossing, where it is quiet or where
        // that very jump happens to fit, or the take read off its own speed.
        let (lean, step, cents) = walk.lean(&path.crosses, left);
        match walk.place(&path.crosses, left, false) {
            Some((cost, cross, i)) if cost / walk.loud < (cents / LEAN_C).powi(2).max(FITS) => {
                walk.insert(&mut path.crosses, i, cross);
            }
            _ => (path.lean, path.lean_step) = (lean, step),
        }
        path
    }
}

impl Walk<'_> {
    /// The period of what the pitch stage left at a frame of the take, in
    /// frames.
    fn period(&self, at: f64) -> Option<f64> {
        let hop = (at / self.analysis.hop_frames()).round().max(0.0) as usize;
        let cents = sung(self.analysis, hop)?;
        let moved = self
            .pitch
            .iter()
            .find(|r| (r.start..r.end).contains(&(at.max(0.0) as u64)))
            .and_then(|r| r.delta_c.get((hop as u64).checked_sub(r.hop0)? as usize))
            .filter(|d| d.is_finite())
            .map_or(0.0, |d| f64::from(*d));
        Some(self.rate / (A4_HZ * detmath::exp((cents + moved - 6900.0) / 1200.0 * std::f64::consts::LN_2)))
    }

    /// **The move's own map**: from knot to knot, the time spent hop by hop in
    /// proportion to how freely each one gives it.
    fn map(&self, m: &Move) -> Map {
        let a = self.analysis;
        let hop = a.hop_frames();
        let db = |h: usize| a.energy_db.get(h).map_or(-128.0, |d| f64::from(*d));
        let top = top_db(a, &self.src);
        let gives = |at: f64| {
            let h = (at / hop).round() as usize;
            if sung(a, h).is_some() {
                return 1.0;
            }
            let part = ((db(h) - top - SILENT_DB) / (NOISY_DB - SILENT_DB)).clamp(0.0, 1.0);
            SILENCE * detmath::exp(part * detmath::ln(NOISE / SILENCE))
        };
        let first = m.knots[0];
        let mut knots = vec![(0.0, 0.0)];
        for k in m.knots.windows(2) {
            let (from, to) = (k[0].0 as f64, k[1].0 as f64);
            let (len, out) = (to - from, (k[1].1 - k[0].1) as f64);
            let mut parts: Vec<(f64, f64)> = Vec::new();
            let mut at = from;
            while at < to {
                let next = (((at / hop + 0.5).floor() + 0.5) * hop).max(at + 1.0).min(to);
                parts.push((next - at, gives(0.5 * (at + next))));
                at = next;
            }
            let longer = out > len;
            // No part gives more than four times its length, or twice what the
            // whole does.
            let most = (2.0 * if longer { out / len } else { len / out }).max(4.0);
            let speed = |c: f64, w: f64| (1.0 + c * w).min(most);
            let total = |c: f64| -> f64 {
                parts.iter().map(|(n, w)| if longer { n * speed(c, *w) } else { n / speed(c, *w) }).sum()
            };
            let (mut lo, mut hi) = (0.0f64, most / NOISE);
            for _ in 0..50 {
                let mid = 0.5 * (lo + hi);
                if (total(mid) < out) == longer {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let (mut s, mut d) = (from - first.0 as f64, (k[0].1 - first.1) as f64);
            // What the halving left over, a hair, is spread over all of it.
            let fit = out / total(lo).max(1e-9);
            for (n, w) in &parts {
                s += n;
                d += fit * if longer { n * speed(lo, *w) } else { n / speed(lo, *w) };
                knots.push((s, d));
            }
        }
        if let Some(end) = knots.last_mut() {
            *end = (self.src.len() as f64, self.len as f64);
        }
        Map { knots, near: 0 }
    }

    /// What a crossing at a frame of the take would be, where the map runs at
    /// `speed`.
    fn step(&self, at: f64, speed: f64) -> Step {
        let period = self.period(at);
        let (unit, fade, mut lag) = match period {
            Some(p) => (p, p.max(LEAST_FADE_S * self.rate), (JUMP_S * self.rate / p).round().max(1.0) * p),
            None => {
                let l = NOISE_JUMP_S * self.rate;
                (0.5 * l, NOISE_FADE_S * self.rate, l)
            }
        };
        // Far from the voice's own speed the crossings come close together, and
        // each has to be over before the next begins: jump further then.
        let need = SLACK * fade * (speed - 1.0).abs();
        if lag < need {
            lag = (need / unit).ceil() * unit;
        }
        Step { lag, half: (0.5 * fade).ceil() as usize, period }
    }

    /// **The crossings on the way through a move**: the take is played until
    /// it is half a jump from where the map wants it, and then crossed over to
    /// half a jump on the other side.
    fn crosses(&self, map: &mut Map) -> Vec<Cross> {
        let tick = (0.001 * self.rate).round().max(1.0) as usize;
        let mut out: Vec<Cross> = Vec::new();
        // The take's frame at the render's frame t is t + off, both counted
        // from the move's start; `owed` is the part of a frame the jumps have
        // been rounded by.
        let (mut off, mut owed, mut free, mut t) = (0.0f64, 0.0f64, 0usize, 0usize);
        // Further ahead than this and the move ends past the end of the take.
        let most = (self.ear.frames - (self.src.start + self.len) as i64) as f64;
        while t < self.len {
            let (want, speed) = map.at(t as f64);
            let late = want - (t as f64 + off);
            let here = self.src.start as f64 + t as f64 + off;
            let step = self.step(here, speed);
            if late.abs() < 0.5 * step.lag || t < free + step.half || t + step.half > self.len {
                t += tick;
                continue;
            }
            let found = self.cross((free, self.len), t, off, late.signum(), &step, late.abs() / step.lag);
            let Some((at, ideal, likeness)) = found else {
                t += tick;
                continue;
            };
            let by = (ideal + owed).round();
            if by > 0.0 && off + by > most {
                break;
            }
            owed += ideal - by;
            out.push(Cross::new(at, step.half, by, &likeness));
            off += by;
            free = at + step.half;
            t = free.max(t + 1);
        }
        out
    }

    /// **The best crossing near frame `t`**, `way` forward or back: where, by
    /// how much exactly, and how alike its two sides are. `None` when there is
    /// nothing worth crossing to and it can wait, being `late` jumps late.
    fn cross(&self, (free, end): (usize, usize), t: usize, off: f64, way: f64, step: &Step, late: f64) -> Option<(usize, f64, Likeness)> {
        let source = |at: usize| self.src.start as i64 + at as i64 + off as i64;
        let reach = (0.5 * step.period.unwrap_or(step.lag)) as usize;
        let places = |by: usize| {
            let (lo, hi) = (t.saturating_sub(reach).max(free + step.half), (t + reach).min(end - step.half));
            (lo..=hi.max(lo)).step_by(by.max(1))
        };
        let stays = |at: usize, lag: f64| self.ear.stays(source(at), source(at) + lag.round() as i64, step.half);
        let burst = |at: usize, lag: f64| !stays(at, lag) || self.ear.jumps_a_burst(source(at), source(at) + lag.round() as i64, step.half);
        if step.period.is_none() {
            // Noise is alike nowhere; what matters is that nothing happens in
            // what is played twice or not at all.
            let ms = (0.001 * self.rate).round().max(1.0) as usize;
            let cost = |at: usize| {
                let (v, u) = (source(at), source(at) + (way * step.lag) as i64);
                let ends = 0.5 * (self.ear.level(v, step.half) + self.ear.level(u, step.half));
                let top = self.ear.loudest(v.min(u) - step.half as i64, v.max(u) + step.half as i64, 2 * ms);
                (top + UNHEARD * self.loud) / (ends + UNHEARD * self.loud) * (1.0 + ends / self.loud)
            };
            let at = places(2 * ms).min_by(|a, b| burst(*a, way * step.lag).cmp(&burst(*b, way * step.lag)).then(cost(*a).total_cmp(&cost(*b))))?;
            if late < WAITS && burst(at, way * step.lag) {
                return None;
            }
            let (lag, likeness) = self.lag(source(at), way, step.lag, 0.25, step.half)?;
            return stays(at, lag).then_some((at, lag, likeness));
        }
        let (mut lag, mut likeness) = self.lag(source(t), way, step.lag, NEAR, step.half)?;
        let mut at = t;
        if likeness.score() < ALIKE || burst(t, lag) {
            for p in places((reach / 4).max(1)) {
                if let Some(l) = self.ear.alike(source(p), source(p) + lag.round() as i64, step.half) {
                    if (!burst(p, lag), l.score()) > (!burst(at, lag), likeness.score()) {
                        (at, likeness) = (p, l);
                    }
                }
            }
            (lag, likeness) = self.lag(source(at), way, lag.abs(), 0.05, step.half)?;
        }
        if likeness.score() < UNLIKE {
            // The melody may be wrong here: an octave, or a voice so rough that
            // it has no period. Any jump that fits will do.
            if let Some((l, k)) = self.lag(source(at), way, step.lag.max(0.008 * self.rate), 0.6, step.half) {
                if k.score() > likeness.score() + 0.05 {
                    (lag, likeness) = (l, k);
                }
            }
        }
        let fits = likeness.score() >= UNLIKE || late >= 1.0;
        (stays(at, lag) && (late >= WAITS || (fits && !burst(at, lag)))).then_some((at, lag, likeness))
    }

    /// **The jump of about `lag` frames that lands on the most similar
    /// waveform**, looked for within `near` of it, read between samples.
    fn lag(&self, from: i64, way: f64, lag: f64, near: f64, half: usize) -> Option<(f64, Likeness)> {
        let to = |l: i64| from + if way < 0.0 { -l } else { l };
        let score = |l: i64| self.ear.alike(from, to(l), half).map_or(-1.0, |k| k.score());
        let (lo, hi) = (((1.0 - near) * lag).floor().max(1.0) as i64, ((1.0 + near) * lag).ceil() as i64);
        // A twentieth of a millisecond is well inside the top of any
        // likeness a voice has.
        let coarse = ((self.rate / 20_000.0) as i64).max(1);
        let mut best = (lo, f64::NEG_INFINITY);
        let mut l = lo;
        while l <= hi {
            // Of two that are as good, the one nearer to what was asked.
            let s = score(l) - 0.02 * (l as f64 - lag).abs() / lag;
            if s > best.1 {
                best = (l, s);
            }
            l += coarse;
        }
        let near = (best.0 - coarse + 1).max(1)..=best.0 + coarse - 1;
        let l = near.max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
        let (a, b, c) = (score(l - 1), score(l), score(l + 1));
        let bow = a - 2.0 * b + c;
        let part = if bow < 0.0 && b >= a && b >= c { (0.5 * (a - c) / bow).clamp(-0.5, 0.5) } else { 0.0 };
        Some((way.signum() * (l as f64 + part), self.ear.alike(from, to(l), half)?))
    }

    /// **The cheapest place for one more crossing of `by` frames** (exactly,
    /// or the most similar waveform near it): what it costs, the crossing, and
    /// which of `crosses` it goes in front of. The cost is an energy a frame:
    /// how loud it is there and how unlike the two sides are, more by as much as
    /// it is quicker than it should be, and as much as anything can cost for a
    /// burst jumped over.
    fn place(&self, crosses: &[Cross], by: f64, similar: bool) -> Option<(f64, Cross, usize)> {
        let ms = (0.001 * self.rate).round().max(1.0) as usize;
        let mut tried: Vec<(f64, f64, usize, usize, usize, f64)> = Vec::new();
        let mut off = 0.0;
        let mut free = 0;
        let tail = crosses.last().map_or(0, |c| self.len - c.at - c.half);
        // One that may land near `by` has to leave room for the furthest.
        let far = if similar { 1.1 * by } else { by };
        for i in 0..=crosses.len() {
            let next = crosses.get(i);
            // The crossings after it keep their places in the take, so they
            // come `by` frames sooner.
            let until = next.map_or(self.len as f64, |c| (c.at - c.half) as f64 - far.max(0.0));
            let fits = next.is_none() || by >= 0.0 || tail as f64 >= -far;
            // Every millisecond, and the middle: in a narrow place that is the
            // one there is.
            let middle = ((free as f64 + until) * 0.5).max(0.0) as usize;
            for at in (free..until.max(0.0) as usize).step_by(ms).chain([middle]) {
                if !fits {
                    break;
                }
                let here = self.src.start as f64 + at as f64 + off;
                let fade = self.period(here).map_or(0.75 * NOISE_FADE_S * self.rate, |p| p.max(LEAST_FADE_S * self.rate));
                let room = until - free as f64;
                let half = ((0.5 * fade).min(0.5 * room)).floor() as usize;
                if half >= 8 && at >= free + half && (at + half) as f64 <= until {
                    let (v, u) = (here as i64, (here + by).round() as i64);
                    // The furthest it may land, where it may choose.
                    if !self.ear.stays(v, (here + far).round() as i64, half) {
                        continue;
                    }
                    let top = self.ear.loudest(v.min(u) - half as i64, v.max(u) + half as i64, 2 * ms);
                    let top = top * 0.5 * fade / half as f64;
                    let burst = if self.ear.jumps_a_burst(v, u, half) { self.loud } else { 0.0 };
                    tried.push((top, burst, at, half, i, here));
                }
            }
            if let Some(c) = next {
                off += c.by;
                free = c.at + c.half;
            }
        }
        // The quiet places, and a row of others: in a held vowel a jump of any
        // length can be as good as none.
        tried.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)).then(a.2.cmp(&b.2)));
        let every = (tried.len() / 48).max(1);
        let mut best: Option<(f64, Cross, usize)> = None;
        for (k, (top, burst, at, half, i, here)) in tried.iter().enumerate() {
            if k >= 24 && k % every != 0 {
                continue;
            }
            let from = *here as i64;
            let (lag, likeness) = if similar {
                let Some(found) = self.lag(from, by.signum(), by.abs(), 0.08, *half) else { continue };
                found
            } else {
                let Some(l) = self.ear.alike(from, from + by.round() as i64, *half) else { continue };
                (by, l)
            };
            let cost = burst + top * (1.0 - likeness.score()).max(0.0);
            if best.as_ref().is_none_or(|b| cost < b.0) {
                let by = if similar { lag.round() } else { by };
                best = Some((cost, Cross::new(*at, *half, by, &likeness), *i));
            }
        }
        best
    }

    /// Put a crossing in front of the `i`-th: those after it keep their places
    /// in the take.
    fn insert(&self, crosses: &mut Vec<Cross>, i: usize, cross: Cross) {
        for c in &mut crosses[i..] {
            c.at = (c.at as f64 - cross.by).round().max(0.0) as usize;
        }
        crosses.insert(i, cross);
    }

    /// **Read the take ahead of itself by `owed` frames in all**, spread over
    /// the move by how much each moment hides. With the step it is written at
    /// goes the furthest off its pitch that puts anything loud, in cents.
    fn lean(&self, crosses: &[Cross], owed: f64) -> (Vec<f64>, usize, f64) {
        let step = (0.005 * self.rate).round().max(1.0) as usize;
        let points = self.len.div_ceil(step);
        let mut off = 0.0;
        let mut next = crosses.iter().peekable();
        let weights: Vec<(f64, f64, bool)> = (0..points)
            .map(|k| {
                let mid = (k * step + step / 2).min(self.len - 1);
                while next.peek().is_some_and(|c| c.at <= mid) {
                    off += next.next().map_or(0.0, |c| c.by);
                }
                let at = self.src.start as f64 + mid as f64 + off;
                let hop = self.analysis.hop_frames();
                let c = match (self.period(at - hop), self.period(at + hop)) {
                    (Some(a), Some(b)) => {
                        let cents = 1200.0 * detmath::ln(a / b).abs() / std::f64::consts::LN_2;
                        HELD_C + (cents / (2.0 * self.analysis.hop_s) * GLIDE_S).min(GLIDE_C)
                    }
                    _ => GLIDE_C,
                };
                let quiet = self.ear.level(at as i64, step) < 0.01 * self.loud;
                let len = step.min(self.len - k * step) as f64;
                (len, if quiet { GLIDE_C * GLIDE_C } else { c * c }, quiet)
            })
            .collect();
        let shares = shared_out(&weights, owed);
        let mut lean = Vec::with_capacity(points + 1);
        let (mut done, mut steepest) = (0.0, 0.0f64);
        lean.push(0.0);
        for (share, (len, _, quiet)) in shares.iter().zip(&weights) {
            done += share;
            lean.push(done);
            let part = (share / len).abs();
            steepest = steepest.max(if *quiet { 0.2 * part } else { part });
        }
        // The sum is a hair off, and the block after the move is not.
        if let Some(end) = lean.last_mut() {
            *end = owed;
        }
        (lean, step, 1200.0 * detmath::ln(1.0 + steepest) / std::f64::consts::LN_2)
    }
}

/// `owed` frames over steps of a length, a weight and whether it is quiet
/// there: to each by its weight, and to none more than it can be read off its
/// speed by, as long as the others can take it.
fn shared_out(steps: &[(f64, f64, bool)], owed: f64) -> Vec<f64> {
    let most = |(len, _, quiet): &(f64, f64, bool)| len * if *quiet { STEEPEST_QUIET } else { STEEPEST };
    let mut shares: Vec<Option<f64>> = vec![None; steps.len()];
    let mut rest = owed;
    loop {
        let open: f64 = steps.iter().zip(&shares).filter(|(_, s)| s.is_none()).map(|(s, _)| s.0 * s.1).sum();
        if open <= 0.0 {
            let all: f64 = steps.iter().map(|s| s.0).sum();
            return steps.iter().map(|s| owed * s.0 / all).collect();
        }
        let each = rest / open;
        let mut full = false;
        for (step, share) in steps.iter().zip(&mut shares).filter(|(_, s)| s.is_none()) {
            if (each * step.0 * step.1).abs() > most(step) {
                *share = Some(most(step) * owed.signum());
                rest -= most(step) * owed.signum();
                full = true;
            }
        }
        if !full {
            return steps.iter().zip(shares).map(|(s, share)| share.unwrap_or(each * s.0 * s.1)).collect();
        }
    }
}

// ── laying it ──────────────────────────────────────────────────────────────

impl Cross {
    fn new(at: usize, half: usize, by: f64, l: &Likeness) -> Self {
        let own = l.first.max(1e-20);
        Self { at, half, by, after: (l.second / own).min(1e6) as f32, shared: (l.shared / own).clamp(0.0, 1e6) as f32 }
    }

    /// The two sides' shares at frame `i` of the crossing. They add up to one
    /// where the sides are one waveform and to more where they are not, so
    /// that a breath does not dip on its way across.
    fn shares(&self, i: usize) -> (f32, f32) {
        let x = (i as f32 + 0.5) / (2 * self.half) as f32;
        let b = x * x * (3.0 - 2.0 * x);
        let a = 1.0 - b;
        let whole = a + b * self.after;
        let got = a * a + b * b * self.after + 2.0 * a * b * self.shared;
        let g = if got > 1e-12 { (whole / got).sqrt().clamp(1.0, 1.5) } else { 1.0 };
        (a * g, b * g)
    }
}

/// Half the taps a read between two samples takes.
const REACH: usize = 16;
/// The steps between two samples the taps are kept at.
const STEPS: usize = 256;
/// The read's corner, as a share of the band.
const CUT: f64 = 0.96;

/// **The taps that read between samples**, a windowed sinc at every 256th of
/// one. Read straight between two rows, a sine at three quarters of the band
/// is right to 80 dB.
fn taps() -> &'static [[f32; 2 * REACH]] {
    static TAPS: OnceLock<Vec<[f32; 2 * REACH]>> = OnceLock::new();
    TAPS.get_or_init(|| {
        use std::f64::consts::PI;
        (0..=STEPS)
            .map(|k| {
                let part = k as f64 / STEPS as f64;
                let mut row = [0.0f64; 2 * REACH];
                for (i, t) in row.iter_mut().enumerate() {
                    let x = i as f64 - (REACH as f64 - 1.0) - part;
                    let a = PI * CUT * x;
                    let sinc = if a.abs() < 1e-9 { 1.0 } else { detmath::sin(a) / a };
                    *t = sinc * (0.5 + 0.5 * detmath::cos(PI * x / (REACH as f64 + 0.5)));
                }
                let sum: f64 = row.iter().sum();
                row.map(|t| (t / sum) as f32)
            })
            .collect()
    })
}

/// The take as a path reads it, whole frames or between them, silent past its
/// ends.
struct Take<'a> {
    x: &'a [f32],
    channels: usize,
}

impl Take<'_> {
    /// Frames `from..` of the take, `out.len()` samples of them.
    fn copy(&self, from: i64, out: &mut [f32]) {
        let n = out.len() / self.channels;
        match usize::try_from(from).ok().and_then(|f| self.x.get(f * self.channels..(f + n) * self.channels)) {
            Some(x) => out.copy_from_slice(x),
            None => {
                for (i, y) in out.chunks_exact_mut(self.channels).enumerate() {
                    let at = usize::try_from(from + i as i64).ok();
                    match at.and_then(|f| self.x.get(f * self.channels..(f + 1) * self.channels)) {
                        Some(x) => y.copy_from_slice(x),
                        None => y.fill(0.0),
                    }
                }
            }
        }
    }

    /// One frame at a time that need not be a whole one.
    fn between(&self, at: f64, taps: &[[f32; 2 * REACH]], out: &mut [f32]) {
        let whole = at.floor();
        let fine = (at - whole) * STEPS as f64;
        let k = (fine as usize).min(STEPS - 1);
        let u = (fine - k as f64) as f32;
        let from = whole as i64 + 1 - REACH as i64;
        out.fill(0.0);
        let mut row = [0.0f32; 2 * REACH];
        for ((r, a), b) in row.iter_mut().zip(&taps[k]).zip(&taps[k + 1]) {
            *r = a + (b - a) * u;
        }
        // Every clip on the desk is stereo and nearly every read is inside the
        // file: that one four frames at a time.
        if let (2, Some(x)) = (self.channels, usize::try_from(from).ok().and_then(|f| self.x.get(f * 2..(f + 2 * REACH) * 2))) {
            let mut acc = [0.0f32; 8];
            for (x, t) in x.chunks_exact(8).zip(row.chunks_exact(4)) {
                for ((a, x), t) in acc.chunks_exact_mut(2).zip(x.chunks_exact(2)).zip(t) {
                    a[0] += x[0] * t;
                    a[1] += x[1] * t;
                }
            }
            out[0] = acc[0] + acc[2] + acc[4] + acc[6];
            out[1] = acc[1] + acc[3] + acc[5] + acc[7];
            if out[0].is_finite() && out[1].is_finite() {
                return;
            }
            out.fill(0.0);
        }
        for (i, t) in row.iter().enumerate() {
            let at = usize::try_from(from + i as i64).ok();
            if let Some(x) = at.and_then(|f| self.x.get(f * self.channels..(f + 1) * self.channels)) {
                out.iter_mut().zip(x).for_each(|(y, x)| *y += heard(*x) * t);
            }
        }
    }
}

impl Path {
    /// How many times it leaves the take, and the most cents it reads it off
    /// its pitch by: for the lane's measurements.
    #[must_use]
    pub fn cost(&self) -> (usize, f64) {
        let long = |k: usize| self.lean_step.min(self.len - k * self.lean_step) as f64;
        let steepest = self.lean.windows(2).enumerate().map(|(k, w)| (w[1] - w[0]).abs() / long(k)).fold(0.0, f64::max);
        (self.crosses.len(), 1200.0 * detmath::ln(1.0 + steepest) / std::f64::consts::LN_2)
    }

    /// The take's frame that frame `at` of the move plays, the later one in a
    /// crossing's second half.
    #[must_use]
    pub fn from(&self, at: usize) -> f64 {
        let off: f64 = self.crosses.iter().take_while(|c| c.at <= at).map(|c| c.by).sum();
        self.src as f64 + at as f64 + off + self.ahead(at)
    }

    fn ahead(&self, t: usize) -> f64 {
        if self.lean.is_empty() {
            return 0.0;
        }
        let k = (t / self.lean_step).min(self.lean.len() - 2);
        let from = k * self.lean_step;
        let u = (t - from) as f64 / self.lean_step.min(self.len - from) as f64;
        self.lean[k] + (self.lean[k + 1] - self.lean[k]) * u
    }

    /// **Play the take along the path** into `out`, the move's own part of the
    /// render.
    pub fn lay(&self, interleaved: &[f32], channels: usize, out: &mut [f32]) {
        let take = Take { x: interleaved, channels };
        let len = out.len() / channels;
        // The take's frame less the render's, on this side of the next
        // crossing.
        let mut off = self.src as f64;
        let mut at = 0;
        for c in &self.crosses {
            let (from, to) = ((c.at - c.half).min(len), (c.at + c.half).min(len));
            self.read(&take, off, at, &mut out[at * channels..from * channels]);
            let mut after = vec![0.0f32; (to - from) * channels];
            let here = &mut out[from * channels..to * channels];
            self.read(&take, off, from, here);
            self.read(&take, off + c.by, from, &mut after);
            for (i, (y, z)) in here.chunks_exact_mut(channels).zip(after.chunks_exact(channels)).enumerate() {
                let (a, b) = c.shares(i);
                y.iter_mut().zip(z).for_each(|(y, z)| *y = a * heard(*y) + b * heard(*z));
            }
            off += c.by;
            at = to;
        }
        self.read(&take, off, at, &mut out[at * channels..]);
    }

    /// The take `off` frames ahead of the render, from the render's frame
    /// `at`.
    fn read(&self, take: &Take<'_>, off: f64, at: usize, out: &mut [f32]) {
        if self.lean.is_empty() {
            take.copy(off as i64 + at as i64, out);
            return;
        }
        let taps = taps();
        for (i, y) in out.chunks_exact_mut(take.channels).enumerate() {
            let t = at + i;
            take.between(off + t as f64 + self.ahead(t), taps, y);
        }
    }
}
