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
//! **An attack is heard once.** A crossing repeats, or leaves out, what it
//! jumps over, so it keeps clear of every burst and of every place where the
//! sound sets in ([`bursts`]). And where a move ends on the beginning of a
//! note, nothing behind that end is read: the crossings near it would play the
//! first of the next note, go back, and play it again in its place.
//!
//! **What is left over.** The periods never add up to exactly the frames a
//! move has to gain. A silence takes the rest unheard, for any two pieces of
//! one meet there; so a note that ends in one ends up to half a period early or
//! late, and the move reaches a little way in to make that up ([`REST_S`]).
//! Between notes sung without a gap there is none, and what is left goes
//! whichever way is heard least: more crossings by whole periods, or the take
//! read a little fast or slow. Of that each 5 ms take what they can hide
//! ([`Slack`]): a held note as little as there can be, a glide, noise and the
//! last of a dying note more, an attack nothing. A crossing between two places
//! of a loud voice that are not alike is a crackle, and waits as long as there
//! is another way.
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
/// Neighbouring periods of a rough voice are no better alike than that
/// themselves: a crossing may be as much worse than they are.
const ROUGHER: f64 = 0.1;
/// A crossing this far under the loud part of its move is not heard, as a
/// share of the energy (30 dB).
const UNHEARD: f64 = 1e-3;
/// The cents off its pitch a held note may be read by that cost as much as a
/// crossing between strangers at its full level.
const LEAN_C: f64 = 60.0;
/// What a crossing costs against that: one between places of a voice that are
/// not alike, where the closures break step, and any other, which is hardly
/// heard at all.
const BROKEN: f64 = 3.0;
const ORDINARY: f64 = 0.1;
/// The most crossings that are added to make a move come out.
const FITTED: usize = 8;
/// **The ways a move is walked**: how far the take gets from where it should
/// be before it is crossed back, as a share of the jump, and how many times
/// longer the jumps are. The first is right for nearly all. A short note made
/// shorter still can end a period out with no room left to jump, and then the
/// others are tried, until one costs no more than this.
const WAYS: [(f64, f64); 5] = [(0.5, 1.0), (0.2, 1.0), (0.5, 2.0), (0.8, 1.0), (0.2, 2.0)];
const GOOD: f64 = 0.02;
/// **A burst**: a millisecond whose sharpest corner is this many times the
/// fourth sharpest of the [`NEARBY_MS`] either side of it (a voice's closures
/// come at least that often, and are alike), and no less than this share of
/// the sharpest in reach. A crossing that jumps over one plays it twice, or
/// not at all, so it waits up to this many jumps for a place that does not.
const BURST: f64 = 2.5;
const NEARBY_MS: usize = 30;
const BURST_HEARD: f64 = 0.03;
const WAITS: f64 = 4.0;
/// **An attack**: a millisecond with this many times the energy (12 dB) of any
/// of the [`BEFORE_MS`] before it, or of the period before it in a voice so low
/// that this is longer; the one just before is not asked, since a consonant
/// takes two to rise. What comes after does not matter, as it does for a
/// burst: a vowel behind a consonant is as sharp as the consonant. Under this
/// share of the loudest millisecond in reach (30 dB) it is no matter either.
/// And the milliseconds of it that are heard as one with it, before and after.
const ATTACK: f64 = 16.0;
const BEFORE_MS: usize = 12;
const ATTACK_HEARD: f64 = 1e-3;
const ATTACK_MS: (usize, usize) = (1, 2);
/// The furthest a move reads past its own ends, seconds.
const MARGIN_S: f64 = 0.080;
/// A move shorter than this takes some of the block beside it, seconds: room
/// to cross over by a period of a low voice.
const SHORTEST_S: f64 = 0.010;
/// What a move that ends with a note takes of the rest behind it, seconds, and
/// no more than half of that rest: room to spend what is left over where no
/// two pieces of the take can be told apart. The note ends up to half a period
/// early or late for it, which nobody hears; the next one begins where it did.
const REST_S: f64 = 0.030;
/// How freely time is spent in what is not sung, against a vowel's one: in a
/// silence, and in a breath or a consonant.
const SILENCE: f64 = 3.0;
const NOISE: f64 = 0.3;
/// Levels against the loudest hop near a move, dB, that count as those two;
/// and how far under it the loud part of a move is taken to be at least.
const SILENT_DB: f64 = -38.0;
const NOISY_DB: f64 = -24.0;
const BESIDE_DB: f64 = 20.0;
/// How much further than a held note other sound may be read off its speed for
/// the same harm: a glide, by so much a semitone a second up to the most, and
/// noise; and up to how much further again what is not as loud, by its level.
/// So can the first and the last of a voice, by this many seconds, where there
/// is no pitch to hear yet or any more. A burst or an attack hides nothing.
const GLIDES: (f64, f64) = (0.16, 6.0);
const EDGE: (f64, f64) = (0.025, 6.0);
const NOISE_TAKES: f64 = 4.0;
const SOFT_TAKES: f64 = 10.0;
const SHARP_TAKES: f64 = 0.1;
/// The furthest any 5 ms are read off their speed as long as the others can
/// take what is left, as a share of it: a voice at its full level (a
/// semitone), more by as much as it is softer up to the most, and noise. Where
/// a move is too short for that, three semitones, or half in the quiet, 20 dB
/// under the loud part.
const STEEP_SUNG: f64 = 0.055;
const STEEP_NOISE: f64 = 0.15;
/// A held note read this far off its speed (a third of a semitone) hides what
/// is left over better than a crossing between places that are not alike does.
/// Further than that it is out of tune, and one crossing in a rough voice is
/// the smaller harm.
const HIDDEN: f64 = 0.02;
const STEEPEST: f64 = 0.2;
const STEEPEST_QUIET: f64 = 0.5;
const QUIET: f64 = 0.01;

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
    /// The layout of `anchors` over a take of `frames` that `analysis` heard.
    /// An anchor past the take, or not after the one before it, is left out.
    #[must_use]
    pub fn new(anchors: &[TimeAnchor], frames: usize, analysis: &Analysis) -> Self {
        let rate = analysis.rate;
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
        let least = (SHORTEST_S * f64::from(rate)).ceil() as usize;
        let mut layout = Self { frames: knots[knots.len() - 1].1, blocks, moves };
        layout.part(analysis, least);
        layout.give_rests(analysis);
        layout.give_room(least);
        layout
    }

    /// **Moves that follow one another are parted where a note sets in**. An
    /// ordinary quantize leaves no stretch of a take at its own length, so all
    /// of it was one move, and how a note was played hung on every note before
    /// it: held by itself it was not the song's, and moving one made them all
    /// again. Out of a rest both sides of that frame are the take's own, as
    /// they are beside a block.
    fn part(&mut self, analysis: &Analysis, least: usize) {
        for m in std::mem::take(&mut self.moves) {
            let end = m.knots[m.knots.len() - 1].1;
            let mut from = 0;
            for (i, k) in m.knots.iter().enumerate().skip(1) {
                if k.1 - m.knots[from].1 >= least && end - k.1 >= least && sets_in(analysis, k.0) {
                    self.moves.push(Move { knots: m.knots[from..=i].to_vec() });
                    from = i;
                }
            }
            self.moves.push(Move { knots: m.knots[from..].to_vec() });
        }
    }

    /// A move that ends where a note does takes the first of the rest behind
    /// it: see [`REST_S`].
    fn give_rests(&mut self, analysis: &Analysis) {
        let most = (REST_S * f64::from(analysis.rate)) as usize;
        for m in &mut self.moves {
            let last = m.knots[m.knots.len() - 1];
            let next = analysis.notes.partition_point(|n| n.start as usize <= last.0);
            // The anchors stand on whole frames of another rate now and then.
            if !next.checked_sub(1).is_some_and(|i| (analysis.notes[i].end as usize).abs_diff(last.0) <= 2) {
                continue;
            }
            let Some(b) = self.blocks.iter_mut().find(|b| b.src == last.0 && b.dst == last.1) else { continue };
            let rest = analysis.notes.get(next).map_or(b.src + b.len, |n| n.start as usize).saturating_sub(last.0);
            let by = most.min(rest / 2).min(b.len);
            if by > 0 {
                (b.src, b.dst, b.len) = (b.src + by, b.dst + by, b.len - by);
                m.knots.push((last.0 + by, last.1 + by));
            }
        }
        self.blocks.retain(|b| b.len > 0);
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

/// Whether a note begins at this frame of the take, within one, out of a rest.
/// Where the voice runs on into it, it has no beginning to be heard.
fn sets_in(analysis: &Analysis, at: usize) -> bool {
    let next = analysis.notes.partition_point(|n| n.start + 1 < at as u64);
    let begins = analysis.notes.get(next).is_some_and(|n| n.start <= at as u64 + 1);
    let hop = at as f64 / analysis.hop_frames();
    begins && !(0..3).all(|h| sung(analysis, (hop - f64::from(h)).round().max(0.0) as usize).is_some())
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
    let layout = Layout::new(anchors, interleaved.len() / channels, analysis);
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
    /// How many milliseconds of [`BURST`]s and [`ATTACK`]s there are up to each
    /// one, and how many frames one of those is.
    bursts: Vec<u32>,
    ms: usize,
    /// The frame nothing is read from: the take's end, or the move's own.
    end: i64,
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
    /// `period` answers for a frame of the take, where it has one.
    fn new(interleaved: &[f32], channels: usize, src: Range<usize>, end: usize, margin: usize, ms: usize, period: &dyn Fn(f64) -> Option<f64>) -> Self {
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
        let bursts = bursts(&x, &sum, ms, &|i| period((base + i as i64) as f64));
        Self { base, x, sum, bursts, ms, end: end.min(frames) as i64 }
    }

    /// Whether a crossing of `half` frames each side, from around one frame of
    /// the take to around another, stays inside what may be read. None may do
    /// anything else. A take that was cut off in the middle of a note stops as
    /// sharply as any burst, and a note that has been begun and left again is
    /// heard to begin twice.
    fn stays(&self, p: i64, q: i64, half: usize) -> bool {
        p.min(q) >= half as i64 && p.max(q) + half as i64 <= self.end
    }

    /// Whether it jumps over a burst or an attack.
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

/// The milliseconds of bursts and of attacks up to each one of `x`, whose
/// energy up to each frame is `sum`. A corner is the second difference, what a
/// consonant has and the body of a vowel does not, over the same time at any
/// rate: from one frame to the next at 96 kHz it is the hiss at the top of the
/// band.
fn bursts(x: &[f32], sum: &[f64], ms: usize, period: &dyn Fn(usize) -> Option<f64>) -> Vec<u32> {
    let far = (ms / 44).max(1);
    let sharp: Vec<f32> = (0..x.len().div_ceil(ms))
        .map(|k| {
            let part = &x[(k * ms).saturating_sub(2 * far)..((k + 1) * ms).min(x.len())];
            part.windows(2 * far + 1).fold(0.0f32, |m, w| m.max((w[0] - 2.0 * w[far] + w[2 * far]).abs()))
        })
        .collect();
    let floor = BURST_HEARD * f64::from(sharp.iter().fold(0.0f32, |m, v| m.max(*v)));
    let energy: Vec<f64> = (0..sharp.len()).map(|k| sum[((k + 1) * ms).min(x.len())] - sum[k * ms]).collect();
    let heard = ATTACK_HEARD * energy.iter().fold(0.0f64, |m, e| m.max(*e));
    let mut attack = vec![false; sharp.len()];
    for k in 2..energy.len() {
        let since = |ms: usize| energy[k.saturating_sub(ms)..k - 1].iter().fold(0.0f64, |m, e| m.max(*e));
        if energy[k] <= heard.max(ATTACK * since(BEFORE_MS)) {
            continue;
        }
        let low = period(k * ms).map_or(0, |p| (1.3 * p / ms as f64) as usize + 1);
        if low <= BEFORE_MS || energy[k] > ATTACK * since(low) {
            attack[k.saturating_sub(ATTACK_MS.0)..(k + ATTACK_MS.1 + 1).min(sharp.len())].fill(true);
        }
    }
    let mut out = Vec::with_capacity(sharp.len() + 1);
    let mut count = 0;
    out.push(count);
    let mut around: Vec<f32> = Vec::with_capacity(2 * NEARBY_MS + 1);
    for (k, own) in sharp.iter().enumerate() {
        around.clear();
        let near = k.saturating_sub(NEARBY_MS)..(k + NEARBY_MS + 1).min(sharp.len());
        around.extend(near.filter(|i| i.abs_diff(k) > 1).map(|i| sharp[i]));
        let fourth = if around.len() > 3 { *around.select_nth_unstable_by(3, |a, b| b.total_cmp(a)).1 } else { 0.0 };
        count += u32::from(attack[k] || f64::from(*own) > (BURST * f64::from(fourth)).max(floor));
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
        let regions: Vec<&PitchRegion> = near(pitch, src.clone(), margin(analysis.rate)).collect();
        // Nothing of the note behind a rest is played before that note begins.
        let end = if sets_in(analysis, src.end) { src.end } else { usize::MAX };
        let ear = Ear::new(interleaved, channels, src.clone(), end, margin(analysis.rate), ms, &|at| period(analysis, &regions, at));
        let mut levels: Vec<f64> = (src.start..src.end).step_by(5 * ms).map(|at| ear.level(at as i64, 3 * ms)).collect();
        levels.sort_by(f64::total_cmp);
        // A rest is as quiet as the notes beside it are loud, whatever it is
        // against itself.
        let beside = detmath::exp((top_db(analysis, &src) - BESIDE_DB) / 10.0 * std::f64::consts::LN_10);
        let loud = levels.get(levels.len().saturating_sub(1) * 9 / 10).copied().unwrap_or(0.0).max(beside).max(1e-12);
        let walk = Walk {
            ear,
            analysis,
            pitch: regions,
            src: src.clone(),
            len: dst.len(),
            rate,
            loud,
        };
        let mut map = walk.map(self);
        let mut best: Option<(f64, Path)> = None;
        for way in WAYS {
            let (cost, path) = walk.path(&mut map, way);
            // The longer jumps are, the further from its place each moment is
            // played: another way has to be worth it.
            if best.as_ref().is_none_or(|b| cost < 0.5 * b.0) {
                best = Some((cost, path));
            }
            if best.as_ref().is_some_and(|b| b.0 <= GOOD) {
                break;
            }
        }
        best.map_or_else(Path::default, |b| b.1)
    }
}

/// The period of what the pitch stage left at a frame of the take, in frames.
fn period(analysis: &Analysis, pitch: &[&PitchRegion], at: f64) -> Option<f64> {
    let hop = (at / analysis.hop_frames()).round().max(0.0) as usize;
    let cents = sung(analysis, hop)?;
    let moved = pitch
        .iter()
        .find(|r| (r.start..r.end).contains(&(at.max(0.0) as u64)))
        .and_then(|r| r.delta_c.get((hop as u64).checked_sub(r.hop0)? as usize))
        .filter(|d| d.is_finite())
        .map_or(0.0, |d| f64::from(*d));
    Some(f64::from(analysis.rate) / (A4_HZ * detmath::exp((cents + moved - 6900.0) / 1200.0 * std::f64::consts::LN_2)))
}

impl Walk<'_> {
    fn period(&self, at: f64) -> Option<f64> {
        period(self.analysis, &self.pitch, at)
    }

    /// One way through the move, and what is heard of it, against a crossing
    /// between strangers at full level.
    fn path(&self, map: &mut Map, way: (f64, f64)) -> (f64, Path) {
        let mut crosses = self.crosses(map, way);
        let mut left = self.src.len() as f64 - self.len as f64 - crosses.iter().map(|c| c.by).sum::<f64>();
        // What the walk left over: as many more crossings as make less of it
        // heard than they are themselves, and the rest read off the take's own
        // speed.
        let mut slack = self.slack(&crosses);
        for _ in 0..FITTED {
            if left == 0.0 {
                break;
            }
            let Some((_, cross, i)) = self.place(&crosses, left, &slack).filter(|p| p.0 < slack.cost(left) * self.loud) else { break };
            left -= cross.by;
            self.insert(&mut crosses, i, cross);
            slack = self.slack(&crosses);
        }
        let mut cost = slack.cost(left);
        let mut off = 0.0;
        for c in &crosses {
            let p = (self.src.start as f64 + c.at as f64 + off) as i64;
            let q = p + c.by as i64;
            // One between two places that are alike is not counted: there is
            // no other way to gain time, and a few long jumps are no better
            // than many short ones.
            if let Some(l) = self.told(p, q, c.half).filter(|l| l.score() < UNLIKE && self.voice(p, q).is_some()) {
                cost += self.heard(p, q, l, self.ear.level(p, c.half).max(self.ear.level(q, c.half))) / self.loud;
            }
            cost += f64::from(u8::from(self.ear.jumps_a_burst(p, q, c.half)));
            off += c.by;
        }
        let mut path = Path { src: self.src.start, len: self.len, crosses, lean: Vec::new(), lean_step: slack.step };
        if left != 0.0 {
            path.lean = slack.lean(left);
            path.keep_places();
        }
        (cost, path)
    }

    /// How alike two places are to an ear, that a crossing of `half` frames
    /// each side goes between. Any two are for a few frames: in a voice it
    /// takes half a period each side to tell.
    fn told(&self, p: i64, q: i64, half: usize) -> Option<Likeness> {
        let wide = self.voice(p, q).map_or(half, |p| half.max((0.5 * p) as usize));
        self.ear.alike(p, q, wide).or_else(|| self.ear.alike(p, q, half))
    }

    /// The period at either of two places: a crossing out of a voice or into
    /// one is heard as much as one inside it.
    fn voice(&self, p: i64, q: i64) -> Option<f64> {
        self.period(p as f64).or_else(|| self.period(q as f64))
    }

    /// Whether a crossing between two places is of no matter for being soft, or
    /// for being in no voice. A note that dies away falls by several dB within
    /// a period, so it is heard over all of one.
    fn soft(&self, p: i64, q: i64) -> bool {
        self.voice(p, q).is_none_or(|v| self.ear.level(p, v as usize).max(self.ear.level(q, v as usize)) < UNHEARD * self.loud)
    }

    /// The energy a frame of what is heard of a crossing between two frames of
    /// the take, where it is `level` loud.
    fn heard(&self, p: i64, q: i64, l: Likeness, level: f64) -> f64 {
        let broken = l.score() < UNLIKE && self.voice(p, q).is_some();
        let worth = if broken { BROKEN } else { ORDINARY };
        worth * level * (1.0 - l.score()).max(0.0)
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
    fn step(&self, at: f64, speed: f64, longer: f64) -> Step {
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
        lag *= longer;
        if lag < need {
            lag = (need / unit).ceil() * unit;
        }
        Step { lag, half: (0.5 * fade).ceil() as usize, period }
    }

    /// **The crossings on the way through a move**: the take is played until
    /// it is half a jump from where the map wants it, and then crossed over to
    /// half a jump on the other side.
    fn crosses(&self, map: &mut Map, (lead, longer): (f64, f64)) -> Vec<Cross> {
        let tick = (0.001 * self.rate).round().max(1.0) as usize;
        let mut out: Vec<Cross> = Vec::new();
        // The take's frame at the render's frame t is t + off, both counted
        // from the move's start; `owed` is the part of a frame the jumps have
        // been rounded by.
        let (mut off, mut owed, mut free, mut t) = (0.0f64, 0.0f64, 0usize, 0usize);
        while t < self.len {
            let (want, speed) = map.at(t as f64);
            let late = want - (t as f64 + off);
            let here = self.src.start as f64 + t as f64 + off;
            let step = self.step(here, speed, longer);
            // The other way only when it is far out: what has just been jumped
            // over is not jumped back.
            let lead = if (late > 0.0) == (speed > 1.0) { lead } else { 1.2 - lead };
            if late.abs() < lead * step.lag || t < free + step.half || t + step.half > self.len {
                t += tick;
                continue;
            }
            let found = self.cross((free, self.len), t, off, late.signum(), &step, late.abs() / step.lag);
            let Some((at, ideal, likeness)) = found else {
                t += tick;
                continue;
            };
            let by = (ideal + owed).round();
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
            let found = self.lag(source(at), way, step.lag, 0.25, step.half);
            // The likest may be further off, and over something.
            let (lag, likeness) = found.filter(|(lag, _)| late >= WAITS || !burst(at, *lag)).or_else(|| {
                let lag = way * step.lag;
                Some((lag, self.ear.alike(source(at), source(at) + lag.round() as i64, step.half)?))
            })?;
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
        // One between unlike places waits, the longer the more there is of it
        // to hear.
        let (p, q) = (source(at), source(at) + lag.round() as i64);
        let level = self.ear.level(p, step.half).max(self.ear.level(q, step.half)) / self.loud;
        let (soft, harm) = (self.soft(p, q), self.heard(p, q, likeness, level));
        let fits = likeness.score() >= UNLIKE
            || (soft && harm < GOOD * late * late * late * late)
            || step.period.and_then(|period| self.own(p, period, step.half)).is_some_and(|own| likeness.score() >= own - ROUGHER);
        (stays(at, lag) && (late >= WAITS || (fits && !burst(at, lag)))).then_some((at, lag, likeness))
    }

    /// How alike the voice and its own next period are, or the one before.
    /// Not asked where it sets in or dies away: there they are unlike however
    /// smooth it is.
    fn own(&self, from: i64, period: f64, half: usize) -> Option<f64> {
        let edge = EDGE.0 * self.rate;
        (self.period(from as f64 - edge)?, self.period(from as f64 + edge)?);
        Some([1.0, -1.0].iter().filter_map(|way| self.lag(from, *way, period, NEAR, half)).fold(-1.0, |m, (_, k)| k.score().max(m)))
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

    /// **The best place for one more crossing** of `left` frames, or of as many
    /// whole periods as come nearest to them there: what it costs, the
    /// crossing, and which of `crosses` it goes in front of. The cost is an
    /// energy a frame: how loud it is there and how unlike the two sides are,
    /// more by as much as it is quicker than it should be, and as much as
    /// anything can cost for a burst jumped over; with what the frames it does
    /// not take cost, read off the take's speed.
    fn place(&self, crosses: &[Cross], left: f64, slack: &Slack) -> Option<(f64, Cross, usize)> {
        let ms = (0.001 * self.rate).round().max(1.0) as usize;
        struct Try {
            top: f64,
            burst: f64,
            lag: f64,
            whole: bool,
            at: usize,
            half: usize,
            i: usize,
            here: i64,
        }
        let mut tried: Vec<Try> = Vec::new();
        let mut off = 0.0;
        let mut free = 0;
        let tail = crosses.last().map_or(0, |c| self.len - c.at - c.half);
        for i in 0..=crosses.len() {
            let next = crosses.get(i);
            // The crossings after it keep their places in the take, so they
            // come as many frames sooner as it jumps over.
            let until = next.map_or(self.len, |c| c.at - c.half);
            // Every millisecond, and the middle: in a narrow place that is the
            // one there is.
            for at in (free..until).step_by(ms).chain([free.midpoint(until)]) {
                let here = self.src.start as f64 + at as f64 + off;
                let period = self.period(here);
                let fade = period.map_or(0.75 * NOISE_FADE_S * self.rate, |p| p.max(LEAST_FADE_S * self.rate));
                let whole = period.map(|p| (left / p).round() * p).filter(|l| *l != 0.0);
                // The last milliseconds of a note are the quietest a voice has,
                // and only a short crossing fits into them.
                let least = Some(left).filter(|_| fade > 1.5 * LEAST_FADE_S * self.rate);
                for (lag, whole, long) in [(Some(left), false, fade), (least, false, LEAST_FADE_S * self.rate), (whole, true, fade)] {
                    let Some(lag) = lag else { continue };
                    // One that may land near it has to leave room for the
                    // furthest.
                    let far = if whole { 1.1 * lag } else { lag };
                    let until = until as f64 - if next.is_some() { far.max(0.0) } else { 0.0 };
                    let room = until - free as f64;
                    let half = (0.5 * long).min(0.5 * room).floor() as usize;
                    if room <= 0.0 || half < 8 || at < free + half || (at + half) as f64 > until || (next.is_some() && (tail as f64) < -far) {
                        continue;
                    }
                    let (v, u) = (here as i64, (here + lag).round() as i64);
                    if !self.ear.stays(v, (here + far).round() as i64, half) {
                        continue;
                    }
                    let top = self.ear.loudest(v.min(u) - half as i64, v.max(u) + half as i64, 2 * ms) * 0.5 * fade / half as f64;
                    let burst = if self.ear.jumps_a_burst(v, u, half) { self.loud } else { 0.0 };
                    tried.push(Try { top, burst, lag, whole, at, half, i, here: v });
                }
            }
            if let Some(c) = next {
                off += c.by;
                free = c.at + c.half;
            }
        }
        // The quiet places, and a row of others: in a held vowel a jump of any
        // length can be as good as none.
        tried.sort_by(|a, b| (a.top + a.burst).total_cmp(&(b.top + b.burst)).then(a.at.cmp(&b.at)).then(a.whole.cmp(&b.whole)));
        let every = (tried.len() / 96).max(1);
        let hides = slack.steepness(left).is_some_and(|s| s.0 < HIDDEN);
        let mut best: Option<(f64, Cross, usize)> = None;
        for (_, t) in tried.iter().enumerate().filter(|(k, _)| *k < 24 || k % every == 0) {
            let found = if t.whole {
                self.lag(t.here, t.lag.signum(), t.lag.abs(), 0.08, t.half).map(|(lag, l)| (lag.round(), l))
            } else {
                self.ear.alike(t.here, t.here + t.lag as i64, t.half).map(|l| (t.lag, l))
            };
            let Some((by, likeness)) = found else { continue };
            let burst = if t.whole && self.ear.jumps_a_burst(t.here, t.here + by as i64, t.half) { self.loud } else { t.burst };
            let told = self.told(t.here, t.here + by as i64, t.half).unwrap_or(likeness);
            // Never a loud voice between unlike places while what is left can
            // be hidden.
            if hides && told.score() < UNLIKE && !self.soft(t.here, t.here + by as i64) {
                continue;
            }
            let cost = burst + self.heard(t.here, t.here + by as i64, told, t.top) + slack.cost(left - by) * self.loud;
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, Cross::new(t.at, t.half, by, &likeness), t.i));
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

    /// **Where a move can be read off the take's own speed**, along the way it
    /// takes with `crosses`: how much of it each 5 ms can hide.
    fn slack(&self, crosses: &[Cross]) -> Slack {
        let step = (0.005 * self.rate).round().max(1.0) as usize;
        let hop = self.analysis.hop_frames();
        let mut off = 0.0;
        let mut next = crosses.iter().peekable();
        let parts = (0..self.len.div_ceil(step))
            .map(|k| {
                let mid = (k * step + step / 2).min(self.len - 1);
                while next.peek().is_some_and(|c| c.at <= mid) {
                    off += next.next().map_or(0.0, |c| c.by);
                }
                let at = self.src.start as f64 + mid as f64 + off;
                let level = (self.ear.level(at as i64, step) / self.loud).max(1e-9);
                let sung = match (self.period(at - hop), self.period(at + hop)) {
                    (Some(a), Some(b)) => {
                        let semitones = 12.0 * detmath::ln(a / b).abs() / std::f64::consts::LN_2;
                        Some((semitones / (2.0 * self.analysis.hop_s) * GLIDES.0).clamp(1.0, GLIDES.1))
                    }
                    _ => self.period(at).map(|_| EDGE.1),
                };
                // Where a voice sets in or stops, there is no pitch to hear yet
                // or any more.
                let edge = EDGE.0 * self.rate;
                let edge = self.period(at - edge).is_none() || self.period(at + edge).is_none();
                let sung = sung.map(|s| if edge { EDGE.1 } else { s });
                let soft = (1.0 / level).sqrt().max(1.0);
                // How soft a voice is hides its pitch less than it hides noise.
                let soft = if sung.is_some() { soft.sqrt() } else { soft };
                // The first ten milliseconds of an attack are heard as it.
                let (half, rings) = (step as i64 / 2, 2 * step as i64);
                Part5 {
                    len: step.min(self.len - k * step) as f64,
                    takes: if self.ear.jumps_a_burst(at as i64 - half - rings, at as i64 + half, 0) { SHARP_TAKES } else { sung.unwrap_or(NOISE_TAKES) * soft.min(SOFT_TAKES) },
                    most: [
                        if sung.is_some() { (STEEP_SUNG * soft).min(STEEPEST) } else { STEEP_NOISE },
                        if level < QUIET { STEEPEST_QUIET } else { STEEPEST },
                    ],
                }
            })
            .collect();
        Slack::new(parts, step)
    }
}

/// Five milliseconds of a move: how long they are, how much further off their
/// speed they can be read than a held note at the move's full level, and the
/// furthest: as long as the others take what is left, and at all.
struct Part5 {
    len: f64,
    takes: f64,
    most: [f64; 2],
}

/// **What a move can hide of being read faster or slower**: to each part by
/// what it takes, and to none more than its most as long as the others can take
/// it, so that a held note is read off its pitch by as little as there can be.
struct Slack {
    parts: Vec<Part5>,
    step: usize,
    /// For either most, the steepness of a held note at which each part is at
    /// it, in order, with the frames all of them take there.
    full: [Vec<(f64, f64)>; 2],
}

impl Slack {
    fn new(parts: Vec<Part5>, step: usize) -> Self {
        let full = [0, 1].map(|most| {
            let mut order: Vec<&Part5> = parts.iter().collect();
            let at = |p: &Part5| p.most[most] / p.takes;
            order.sort_by(|a, b| at(a).total_cmp(&at(b)));
            let mut open: f64 = parts.iter().map(|p| p.len * p.takes).sum();
            let mut held = 0.0;
            order
                .iter()
                .map(|p| {
                    let all = held + at(p) * open;
                    held += p.len * p.most[most];
                    open -= p.len * p.takes;
                    (at(p), all)
                })
                .collect()
        });
        Self { parts, step, full }
    }

    /// How far off its speed a held note is read, as a share of it, for the
    /// move to come out `owed` frames shorter or longer, and which of its mosts
    /// a part is held to. `None` when that is more than all of it takes.
    fn steepness(&self, owed: f64) -> Option<(f64, usize)> {
        let owed = owed.abs();
        self.full.iter().enumerate().find_map(|(most, full)| {
            let i = full.partition_point(|f| f.1 < owed);
            let up = full.get(i)?;
            let down = if i > 0 { full[i - 1] } else { (0.0, 0.0) };
            let c = if up.1 > down.1 { down.0 + (up.0 - down.0) * (owed - down.1) / (up.1 - down.1) } else { up.0 };
            Some((c, most))
        })
    }

    /// What that costs, against a crossing between strangers at full level.
    fn cost(&self, owed: f64) -> f64 {
        let cents = |steep: f64| 1200.0 * detmath::ln(1.0 + steep) / std::f64::consts::LN_2;
        let c = match self.steepness(owed) {
            Some((c, _)) => cents(c),
            None => cents(STEEPEST + owed.abs() / (self.step * self.parts.len()) as f64),
        };
        (c / LEAN_C) * (c / LEAN_C)
    }

    /// **Read the take ahead of itself by `owed` frames in all**: how far it is
    /// at every step.
    fn lean(&self, owed: f64) -> Vec<f64> {
        let all: f64 = self.parts.iter().map(|p| p.len).sum();
        let steep = self.steepness(owed);
        let mut lean = Vec::with_capacity(self.parts.len() + 1);
        let mut done = 0.0;
        lean.push(done);
        for p in &self.parts {
            done += match steep {
                Some((c, most)) => owed.signum() * p.len * (c * p.takes).min(p.most[most]),
                None => owed * p.len / all,
            };
            lean.push(done);
        }
        // The sum is a hair off, and the block after the move is not.
        if let Some(end) = lean.last_mut() {
            *end = owed;
        }
        lean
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

    /// Every crossing back to the place in the take it was found at, which the
    /// lean has moved it away from: what is not jumped over there is not jumped
    /// over here.
    fn keep_places(&mut self) {
        let mut free = 0;
        let mut tail: usize = self.crosses.iter().map(|c| 2 * c.half).sum();
        for i in 0..self.crosses.len() {
            let c = self.crosses[i];
            let mut at = c.at as f64;
            for _ in 0..4 {
                at = c.at as f64 - self.ahead((at.max(0.0) as usize).min(self.len - 1));
            }
            tail -= 2 * c.half;
            let last = (self.len - tail).saturating_sub(c.half);
            self.crosses[i].at = (at.round().max(0.0) as usize).min(last).max(free + c.half);
            free = self.crosses[i].at + c.half;
        }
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
