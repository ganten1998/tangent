//! **A note made to last**: what somebody hears who presses a note in the
//! editor and keeps the button down.
//!
//! The note is played once as it is, up to the end of its steady part, and
//! from there a stretch of that part goes round for as long as it is held.
//! The whole of it is made here, into one buffer, so whoever plays it only
//! ever moves an index: at the last frame it goes back to [`Held::wrap`].
//!
//! Three things make a loop audible, and each is answered where it comes
//! from:
//!
//! - **a step** at the seam: the two sides are faded across each other, and
//!   the frames before the wrap already are the frames after it;
//! - **beating** through the fade: the two sides are laid on each other where
//!   they agree best ([`agreement`] over the whole length of the fade), which
//!   for a voice is a whole number of its periods, and the weights are made
//!   up for how well they agree, so neither a dip nor a bump is left;
//! - **pumping**, a level or a pitch that starts over with every round: the
//!   part that goes round is brought to one level first, and it is as long
//!   as the note allows.
//!
//! **And it goes round at the pitch the note is tuned to**, not at the one the
//! voice happened to have there. A round out of one side of a vibrato is as
//! smooth as any and up to half a semitone off, and somebody who tunes by ear
//! hears that and nothing else. So the round is read a few parts in a hundred
//! faster or slower ([`tuned`]), the speed coming in over the fade.
//!
//! A breath or a consonant has no period to be laid on. A short piece of
//! noise that repeats is a flutter, so its round is woven from pieces taken
//! here and there in it instead, a second of them, closed on itself.
//!
//! Pure arithmetic over a buffer, deterministic, and nothing of it runs on an
//! audio thread.

use std::ops::Range as Span;

use crate::render::psola::{delay, REACH};

/// **A note and the round it goes into.** `samples` is interleaved: play it
/// from the front, and from its end go back to frame `wrap`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Held {
    pub samples: Vec<f32>,
    /// Where the round begins. Equal to the length only when there is no
    /// sound to hold at all.
    pub wrap: usize,
}

/// The longest round, seconds. Past about this a listener takes the round for
/// the note going on, and the search costs what it finds.
const LONGEST_S: f64 = 0.8;
/// How long the seam's fade is where the note has the room, seconds.
const FADE_S: f64 = 0.040;
/// How long the woven round of a sound without a pitch is, seconds.
const WOVEN_S: f64 = 1.0;
/// The longest piece it is woven from, seconds.
const PIECE_S: f64 = 0.120;
/// How far below its loudest a stretch may lie and still be the steady part.
const FAINT: f32 = 0.4;
/// The least agreement at the seam that still counts as a voice.
const AGREES: f32 = 0.35;
/// What the longest round there could be is worth, in agreement at its seam.
const LONGER: f32 = 0.1;
/// The most a stretch is raised or lowered to level the round.
const MOST_GAIN: f32 = 4.0;
/// The most a round is read faster or slower than it was sung, to bring it to
/// its pitch: a semitone, over which a voice is still the same voice.
const MOST_SPEED: f64 = 1.06;
/// The steps between two frames a read is worked out at. Between two of them
/// it goes straight.
const STEPS: usize = 64;

/// **Make a note last.**
///
/// `note` is the note alone, interleaved, as it is to be heard. `steady` is
/// the part of it between its attack and its end, in its frames, and `period`
/// the length of one period of the pitch it is to be held at, in frames, as it
/// sounds now; `None` for a sound with no pitch. `sway` is how far the voice
/// is above that pitch as it goes, `(frame, cents)` in order, and empty for
/// one that stands on it. All three are hints: a `steady` that says nothing is
/// the whole note, and a period the sound does not bear out is not used.
///
/// The first `wrap` frames are the note's own bits but for the last fade
/// before the round.
#[must_use]
pub fn hold(note: &[f32], channels: usize, rate: u32, steady: Span<usize>, period: Option<f64>, sway: &[(usize, f32)]) -> Held {
    let frames = note.len().checked_div(channels).unwrap_or(0);
    if frames == 0 || rate == 0 {
        return Held::default();
    }
    let note: Vec<f32> = note[..frames * channels].iter().map(|s| if s.is_finite() { *s } else { 0.0 }).collect();
    let mono: Vec<f32> = note.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
    let least = (0.008 * f64::from(rate)) as usize;
    let steady = steady.start.min(frames)..steady.end.min(frames);
    let steady = if steady.len() < least { 0..frames } else { steady };
    let period = period.filter(|p| p.is_finite() && *p >= 2.0);
    let window = period.map_or(0.0, |p| 2.0 * p).max(0.025 * f64::from(rate)) as usize;
    let level = levels(&note, channels, window);
    let room = period.map_or(least, |p| (3.0 * p).ceil() as usize).max(least);
    let steady = loud_part(&level, steady, room);
    let sound = Sound { note: &note, channels, rate, level: &level };
    period
        .and_then(|p| seam(&mono, rate, steady.clone(), p, &Sway::new(sway)))
        .map(|s| sound.round(&s))
        .unwrap_or_else(|| sound.woven(steady))
}

/// Where the round is cut: `[a, b)` goes round, and the `fade` frames before
/// `b` are faded into the `fade` frames before `a`, which agree by `alike`.
/// It is read in `long` frames, which are `b - a` where the voice stands on
/// its pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seam {
    a: usize,
    b: usize,
    fade: usize,
    alike: f32,
    long: usize,
}

/// **How far a voice is above the pitch it is held at, as it goes**: the frame,
/// the cents there, and their sum up to there, so the mean over any stretch
/// is two reads.
struct Sway(Vec<(f64, f64, f64)>);

impl Sway {
    fn new(sway: &[(usize, f32)]) -> Self {
        let mut walk: Vec<(f64, f64, f64)> = Vec::with_capacity(sway.len());
        for &(t, c) in sway.iter().filter(|(_, c)| c.is_finite()) {
            let (t, c) = (t as f64, f64::from(c));
            match walk.last() {
                None => walk.push((t, c, 0.0)),
                Some(&(t0, c0, sum)) if t > t0 => walk.push((t, c, sum + (t - t0) * (c + c0) / 2.0)),
                Some(_) => {}
            }
        }
        Self(walk)
    }

    /// The mean over `[a, b)`, cents. Past either end it goes on as it was.
    fn mean(&self, a: usize, b: usize) -> f64 {
        let up_to = |t: f64| {
            let k = self.0.partition_point(|w| w.0 <= t);
            match (k.checked_sub(1).and_then(|k| self.0.get(k)), self.0.get(k)) {
                (Some(&(t0, c0, sum)), Some(&(t1, c1, _))) => {
                    let here = c0 + (c1 - c0) * (t - t0) / (t1 - t0);
                    sum + (t - t0) * (c0 + here) / 2.0
                }
                (Some(&(t0, c0, sum)), None) | (None, Some(&(t0, c0, sum))) => sum + (t - t0) * c0,
                (None, None) => 0.0,
            }
        };
        if b > a { (up_to(b as f64) - up_to(a as f64)) / (b - a) as f64 } else { 0.0 }
    }
}

/// **How many frames the round `[a, b)` takes at the pitch it is held at.**
///
/// It is whole periods, so what is heard is their number over its length, to
/// the cent. What was measured of the voice only has to say how many they are,
/// and is taken at its word where the two do not go together. Half way
/// through its fade the round leaves the side of `b` for the side of `a`, so
/// that is where it is measured from and to.
fn tuned(a: usize, b: usize, fade: usize, period: f64, sway: &Sway) -> usize {
    let len = (b - a) as f64;
    let half = fade / 2;
    let turns = len / period * (sway.mean(a.saturating_sub(half), b.saturating_sub(half)) / 1200.0).exp2();
    let whole = turns.round().max(1.0);
    let turns = if (turns - whole).abs() < 0.25 { whole } else { turns };
    (turns * period).clamp(len / MOST_SPEED, len * MOST_SPEED).round() as usize
}

/// **A sound read between its frames.** A whole frame is itself, to the bit.
struct Between<'a> {
    note: &'a [f32],
    channels: usize,
    taps: Vec<[f32; 2 * REACH]>,
}

impl<'a> Between<'a> {
    /// With `off` false nothing is going to be read but whole frames.
    fn new(note: &'a [f32], channels: usize, off: bool) -> Self {
        let taps = if off { (0..=STEPS).map(|k| delay(k as f64 / STEPS as f64)).collect() } else { Vec::new() };
        Self { note, channels, taps }
    }

    fn read(&self, at: f64, out: &mut [f32]) {
        let (ch, last) = (self.channels, self.note.len() / self.channels - 1);
        let fine = at.max(0.0).fract() * STEPS as f64;
        let (whole, k) = (at.max(0.0) as usize, fine as usize);
        let (Some(p), Some(q)) = (self.taps.get(k), self.taps.get(k + 1)) else {
            let at = whole.min(last) * ch;
            out.copy_from_slice(&self.note[at..at + ch]);
            return;
        };
        out.fill(0.0);
        let u = (fine - k as f64) as f32;
        for (i, (p, q)) in p.iter().zip(q).enumerate() {
            let at = (whole + i + 1).saturating_sub(REACH).min(last) * ch;
            let tap = p + (q - p) * u;
            out.iter_mut().zip(&self.note[at..at + ch]).for_each(|(y, x)| *y += x * tap);
        }
    }
}

struct Sound<'a> {
    note: &'a [f32],
    channels: usize,
    rate: u32,
    level: &'a [f32],
}

impl Sound<'_> {
    /// What frame `t` is multiplied by to stand at `target`.
    fn gain(&self, t: usize, target: f32) -> f32 {
        let l = self.level[t];
        if l > 0.0 { (target / l).clamp(1.0 / MOST_GAIN, MOST_GAIN) } else { 1.0 }
    }

    /// The level the round is held at: the one the note has when it gets
    /// there, so going into it is no change.
    fn target(&self, b: usize, fade: usize) -> f32 {
        let last = &self.level[b.saturating_sub(fade.max(1))..b];
        last.iter().sum::<f32>() / last.len().max(1) as f32
    }

    /// **A voice's round**: whole periods of it, brought to one level and to
    /// one pitch.
    ///
    /// Both sides of a fade are read as far before `b` as before `a`, so they
    /// lie on each other as well as they did where the seam was looked for,
    /// whatever speed they are read at.
    fn round(&self, s: &Seam) -> Held {
        let ch = self.channels;
        let target = self.target(s.b, s.fade);
        let speed = (s.b - s.a) as f64 / s.long as f64;
        let fade = s.fade.min(s.long);
        // On the way in the speed goes from the note's own to the round's, so
        // the fade reads the mean of the two, and a whole frame is where it
        // begins.
        let gone = (fade as f64 * (1.0 + speed) / 2.0).ceil();
        let bend = (gone - fade as f64) / (fade * fade).max(1) as f64;
        let first = s.b - gone as usize;
        let note = Between::new(self.note, ch, s.long != s.b - s.a);
        let gain = |at: f64| self.gain((at.max(0.0).round() as usize).min(self.level.len() - 1), target);
        let mut samples = Vec::with_capacity((first + fade + s.long) * ch);
        samples.extend_from_slice(&self.note[..first * ch]);
        let (mut left, mut right) = (vec![0.0f32; ch], vec![0.0f32; ch]);
        // Frame `i` of a fade, `back` frames before its two sides meet.
        let mut across = |samples: &mut Vec<f32>, i: usize, back: f64, leaves: f32| {
            let (out, into) = weights((i as f32 + 0.5) / fade as f32, s.alike);
            let from = s.a as f64 - back;
            note.read(s.b as f64 - back, &mut left);
            note.read(from, &mut right);
            let g = gain(from) * into;
            samples.extend(left.iter().zip(&right).map(|(l, r)| l * leaves * out + r * g));
        };
        // Once where the note goes into the round...
        for i in 0..fade {
            let t = i as f64;
            across(&mut samples, i, gone - t - bend * t * t, 1.0);
        }
        let wrap = first + fade;
        let mut here = vec![0.0f32; ch];
        for i in 0..s.long - fade {
            let at = s.b as f64 - (s.long - i) as f64 * speed;
            note.read(at, &mut here);
            let g = gain(at);
            samples.extend(here.iter().map(|x| x * g));
        }
        // ...and once where the round closes on itself.
        for i in 0..fade {
            let back = (fade - i) as f64 * speed;
            across(&mut samples, i, back, gain(s.b as f64 - back));
        }
        Held { samples, wrap }
    }

    /// **The round of a sound without a pitch**: pieces from all over the
    /// steady part, half over each other and closed in a ring, so nothing in
    /// it comes back at a rate anybody could hear.
    fn woven(&self, steady: Span<usize>) -> Held {
        let ch = self.channels;
        let (from, b) = (steady.start, steady.end);
        let most = (PIECE_S * f64::from(self.rate)) as usize;
        // Even, so a half is a half; and at most half the part, so there is
        // somewhere else for the next piece to come from.
        let piece = ((b - from) / 2).clamp(2, most.max(2)) & !1;
        let piece = piece.min((b - from) & !1);
        if piece < 2 {
            return Held { samples: self.note.to_vec(), wrap: self.note.len() / ch };
        }
        let half = piece / 2;
        let count = ((WOVEN_S * f64::from(self.rate)) as usize).div_ceil(half).max(4);
        let len = count * half;
        let target = self.target(b, half);
        let mut ring = vec![0.0f32; len * ch];
        let mut dice = 0x2545_F491_4F6C_DD1D_u64;
        let mut last = usize::MAX;
        let span = b - from - piece + 1;
        for k in 0..count {
            // The piece before this one goes on into where it is taken from
            // `half` further on: taken there again the two would be the same
            // sound laid on itself, so another place is asked for.
            let mut at = from;
            for _ in 0..4 {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                at = from + (dice >> 16) as usize % span;
                if last == usize::MAX || at.abs_diff(last + half) > half / 4 {
                    break;
                }
            }
            last = at;
            for i in 0..piece {
                let w = (std::f32::consts::PI * (i as f32 + 0.5) / piece as f32).sin();
                let g = self.gain(at + i, target) * w;
                let to = (k * half + i) % len;
                for c in 0..ch {
                    ring[to * ch + c] += self.note[(at + i) * ch + c] * g;
                }
            }
        }
        let mut samples = Vec::with_capacity((b + len) * ch);
        samples.extend_from_slice(&self.note[..b * ch]);
        for i in 0..half {
            let (out, into) = weights((i as f32 + 0.5) / half as f32, 0.0);
            let (at, from) = (b - half + i, len - half + i);
            for c in 0..ch {
                samples[at * ch + c] = samples[at * ch + c] * out + ring[from * ch + c] * into;
            }
        }
        samples.extend_from_slice(&ring);
        Held { samples, wrap: b }
    }
}

/// **The weights of a fade between two sounds that agree by `alike`** (1 the
/// same sound, 0 nothing in common), at `x` of the way: the sum keeps the
/// level the two have, where a plain fade dips between two that do not agree
/// and a fade of equal powers bulges between two that do.
fn weights(x: f32, alike: f32) -> (f32, f32) {
    let into = (std::f32::consts::FRAC_PI_2 * x).sin().powi(2);
    let out = 1.0 - into;
    let power = into * into + out * out + 2.0 * alike.clamp(0.0, 1.0) * into * out;
    let level = power.sqrt().max(f32::MIN_POSITIVE);
    (out / level, into / level)
}

/// The level around each frame: the RMS over `window` frames, smoothed over
/// as many again, so neither a period nor a seam shows in it.
fn levels(note: &[f32], channels: usize, window: usize) -> Vec<f32> {
    let power: Vec<f64> = note
        .chunks_exact(channels)
        .map(|f| f.iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>() / channels as f64)
        .collect();
    let once = around(&power, window);
    around(&once, window).into_iter().map(|p| p.max(0.0).sqrt() as f32).collect()
}

/// The mean of the `window` values around each one, of those there are.
fn around(x: &[f64], window: usize) -> Vec<f64> {
    let mut sum = Vec::with_capacity(x.len() + 1);
    sum.push(0.0);
    let mut s = 0.0;
    for v in x {
        s += v;
        sum.push(s);
    }
    let half = (window / 2).max(1);
    (0..x.len())
        .map(|i| {
            let (from, to) = (i.saturating_sub(half), (i + half + 1).min(x.len()));
            (sum[to] - sum[from]) / (to - from) as f64
        })
        .collect()
}

/// **The longest stretch of `steady` that is not faint beside the rest of
/// it**, or `steady` when that leaves less than `room` frames: the tail of a
/// note let go has no business going round.
fn loud_part(level: &[f32], steady: Span<usize>, room: usize) -> Span<usize> {
    let loudest = level[steady.clone()].iter().fold(0.0f32, |m, l| m.max(*l));
    let mut best = steady.start..steady.start;
    let mut from = None;
    for t in steady.clone().chain([steady.end]) {
        let loud = t < steady.end && level[t] >= FAINT * loudest;
        match (loud, from) {
            (true, None) => from = Some(t),
            (false, Some(f)) => {
                if t - f > best.len() {
                    best = f..t;
                }
                from = None;
            }
            _ => {}
        }
    }
    if best.len() < room.min(steady.len()) { steady } else { best }
}

/// How well the `n` frames before `a` and before `b` agree: 1 for the same
/// sound at any two levels, 0 for two with nothing in common.
fn agreement(x: &[f32], a: usize, b: usize, n: usize) -> f32 {
    let (p, q) = (&x[a - n..a], &x[b - n..b]);
    let (mut pq, mut pp, mut qq) = (0.0f32, 0.0f32, 0.0f32);
    for (u, v) in p.iter().zip(q) {
        pq += u * v;
        pp += u * u;
        qq += v * v;
    }
    let power = (pp * qq).sqrt();
    if power > 1e-20 { pq / power } else { 0.0 }
}

/// **Where a voice is cut for its round**: the two places in its steady part
/// that agree best over the whole fade, the further apart the better. `None`
/// when no two do, or when the part is too short to hold a round at all.
///
/// Never nearer than the fade is long, or the round would fade into itself. A
/// voice agrees best with the period it has just sung, so the search has to
/// begin there: a best place that is then turned down leaves none at all.
fn seam(x: &[f32], rate: u32, steady: Span<usize>, period: f64, sway: &Sway) -> Option<Seam> {
    let len = steady.len() as f64;
    if len < 3.0 * period {
        return None;
    }
    // Whole periods: as many as the fade's own length holds, two at least,
    // and never more than a third of what there is.
    let turns = (FADE_S * f64::from(rate) / period).max(2.0).min((len / 3.0 / period).floor()).max(1.0).floor();
    let fade = (turns * period).round() as usize;
    let least = (((2.0 * period).min(len - fade as f64 - period).max(period)).round() as usize).max(fade);
    let most = ((LONGEST_S * f64::from(rate)) as usize).min(steady.len().saturating_sub(fade)).max(least);

    // **Coarse first**: some sixteen samples to a period hold everything the
    // choice depends on, and the search is by the square of how many.
    let by = ((period / 16.0) as usize).max(1);
    let small: Vec<f32> = x[steady.clone()].chunks_exact(by).map(|c| c.iter().sum::<f32>() / by as f32).collect();
    let (n, end) = ((fade / by).max(4), small.len());
    let mut best: Option<(f32, usize, usize)> = None;
    // A few places to end at, the last fifth of the part between them.
    let step = (steady.len() / 5 / by / 3).max(1);
    for k in 0..4 {
        let Some(b) = end.checked_sub(k * step) else { break };
        let (near, far) = (least.div_ceil(by), (most / by).max(least.div_ceil(by)));
        for apart in near..=far {
            let Some(a) = b.checked_sub(apart).filter(|a| *a >= n) else { break };
            // A long round is worth something: a short one is the same few
            // periods over and over, which no voice is.
            let worth = agreement(&small, a, b, n) + LONGER * (apart as f32 / far as f32);
            if best.is_none_or(|(w, ..)| worth > w) {
                best = Some((worth, a, b));
            }
        }
    }
    let (_, a, b) = best?;
    // Then to the frame, around the place found.
    let b = steady.start + b * by;
    let near = steady.start + a * by;
    let floor = steady.start + fade;
    let (a, alike) = (near.saturating_sub(by + 1).max(floor)..=(near + by + 1).min(b.saturating_sub(fade)))
        .map(|a| (a, agreement(x, a, b, fade)))
        .max_by(|p, q| p.1.total_cmp(&q.1))?;
    (alike >= AGREES).then(|| Seam { a, b, fade, alike, long: tuned(a, b, fade, period, sway) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{above, sing, Lcg, Phonation, SynthNote, Vibrato, VoiceSpec};

    const RATE: u32 = 48_000;

    /// The held note as it is played, `s` seconds of its left side.
    fn play(h: &Held, channels: usize, s: f64) -> Vec<f32> {
        let frames = h.samples.len() / channels;
        let mut at = 0;
        (0..(s * f64::from(RATE)) as usize)
            .map(|_| {
                let v = h.samples.get(at * channels).copied().unwrap_or(0.0);
                at += 1;
                if at >= frames && h.wrap < frames {
                    at = h.wrap;
                }
                v
            })
            .collect()
    }

    fn stereo(mono: &[f32]) -> Vec<f32> {
        mono.iter().flat_map(|s| [*s, *s]).collect()
    }

    /// A tone with a few harmonics, `s` long.
    fn tone(hz: f64, s: f64, level: impl Fn(f64) -> f64) -> Vec<f32> {
        (0..(s * f64::from(RATE)) as usize)
            .map(|i| {
                let t = i as f64 / f64::from(RATE);
                let x: f64 = (1..=5)
                    .filter(|k| hz * f64::from(*k) < 9000.0)
                    .map(|k| (std::f64::consts::TAU * hz * f64::from(k) * t + 0.7 * f64::from(k)).sin() / f64::from(k))
                    .sum();
                (0.25 * x * level(t)) as f32
            })
            .collect()
    }

    /// The largest second difference: a click shows here long before it does
    /// in the samples.
    fn roughest(x: &[f32]) -> f32 {
        x.windows(3).fold(0.0f32, |m, w| m.max((w[2] - 2.0 * w[1] + w[0]).abs()))
    }

    /// The RMS of each `window` in decibels, least and most.
    fn swing(x: &[f32], window: usize) -> (f32, f32) {
        x.chunks_exact(window)
            .map(|c| 10.0 * (c.iter().map(|s| s * s).sum::<f32>() / window as f32).max(1e-12).log10())
            .fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
    }

    /// **No step, no beat, at any pitch**: a steady tone held for ten seconds
    /// is that tone for ten seconds.
    ///
    /// Revert check, performed: with the seam laid where there is room and
    /// not where the two sides agree, the level swings by 1.3 dB at 82 Hz;
    /// with no fade the step at 110 Hz is three times the tone's own.
    #[test]
    fn a_steady_tone_goes_on_as_itself_at_every_pitch() {
        for hz in [82.4, 110.0, 196.0, 311.1, 440.0, 659.3, 987.8, 1396.9] {
            for s in [0.12, 0.35, 1.4] {
                let mono = tone(hz, s, |_| 1.0);
                let n = mono.len();
                let held = hold(&stereo(&mono), 2, RATE, n / 8..n - n / 8, Some(f64::from(RATE) / hz), &[]);
                let out = play(&held, 2, 10.0);
                assert!(
                    roughest(&out) <= roughest(&mono) * 1.05,
                    "{hz} Hz, {s} s: a step of {} where the tone itself has {}",
                    roughest(&out),
                    roughest(&mono)
                );
                let window = (f64::from(RATE) / hz * (0.03 * hz).ceil()).round() as usize;
                let (lo, hi) = swing(&out, window);
                assert!(hi - lo < 0.35, "{hz} Hz, {s} s: the held level swings by {} dB", hi - lo);
            }
        }
    }

    /// **The first time through is the note**, to the bit, up to the fade
    /// into the round.
    #[test]
    fn the_first_time_through_is_the_note() {
        let mono = tone(220.0, 0.6, |t| 1.0 - t);
        let note = stereo(&mono);
        let n = mono.len();
        let held = hold(&note, 2, RATE, n / 8..n - n / 8, Some(f64::from(RATE) / 220.0), &[]);
        let fade = (FADE_S * f64::from(RATE)) as usize + 300;
        let same = (held.wrap - fade) * 2;
        assert!(held.wrap > n / 2, "the round began at {} of {n}", held.wrap);
        assert_eq!(held.samples[..same], note[..same]);
    }

    /// **A note that dies away is held where it got to**, and no round of it
    /// is louder than the one before.
    ///
    /// Revert check, performed: with the round's level left as sung every
    /// round starts 6 dB up and falls again.
    #[test]
    fn a_note_that_dies_away_does_not_pump() {
        let mono = tone(196.0, 1.2, |t| 10f64.powf(-9.0 * t / 20.0));
        let n = mono.len();
        let held = hold(&stereo(&mono), 2, RATE, n / 10..n - n / 10, Some(f64::from(RATE) / 196.0), &[]);
        let out = play(&held, 2, 8.0);
        let (lo, hi) = swing(&out[held.wrap..], 48 * 50);
        assert!(hi - lo < 0.8, "the held level swings by {} dB", hi - lo);
    }

    /// **A sung note**, its vibrato, its breath and its creak in it, goes
    /// round with no click and no pumping, a short one as a long one.
    ///
    /// Revert check, performed: with no fade at the seam the lowest of them
    /// clicks at twice the voice's own roughest place.
    #[test]
    fn a_sung_note_goes_round_without_a_click() {
        for how in [Phonation::Chest, Phonation::Falsetto, Phonation::Creaky] {
            for (cents, s, sway) in [(4500.0, 1.1, 40.0), (5700.0, 1.1, 60.0), (6900.0, 0.4, 30.0), (7600.0, 0.15, 0.0)] {
                let mut spec = VoiceSpec::new(RATE)
                    .phonation(how)
                    .note(SynthNote::new(cents, s).vibrato(Vibrato::new(5.5, sway)));
                spec.noise_db = Some(-60.0);
                let (mono, truth) = sing(&spec);
                let sung = truth.notes[0];
                let note = &mono[sung.vowel as usize..sung.end as usize];
                let n = note.len();
                let period = f64::from(RATE) / crate::hz_of_cents(f64::from(cents));
                let held = hold(&stereo(note), 2, RATE, n / 8..n - n / 6, Some(period), &[]);
                let out = play(&held, 2, 10.0);
                let tail = &out[held.wrap..];
                assert!(
                    roughest(tail) <= roughest(note) * 1.15,
                    "{how:?} at {cents} for {s} s: the round clicks, {} where the voice has {}",
                    roughest(tail),
                    roughest(note)
                );
                let (lo, hi) = swing(tail, 48 * 60);
                assert!(hi - lo < 2.5, "{how:?} at {cents} for {s} s: the held voice swings by {} dB", hi - lo);
            }
        }
    }

    /// **A voice that changes as it is sung is held as a voice** and not woven
    /// like a breath: it agrees best with the period it has just sung, which
    /// is nearer than a round may be short.
    ///
    /// Revert check, performed: with a place nearer than the fade let win and
    /// then turned down, the one at 247 Hz is woven.
    #[test]
    fn a_voice_that_moves_is_still_held_as_one() {
        for (hz, up) in [(130.8, 1.06), (246.9, 1.09), (392.0, 1.04)] {
            let mut phase = 0.0;
            let mono: Vec<f32> = (0..RATE as usize * 7 / 10)
                .map(|i| {
                    let x = i as f64 / (0.7 * f64::from(RATE));
                    phase += std::f64::consts::TAU * hz * f64::powf(up, x) / f64::from(RATE);
                    // The vowel opens as the pitch goes up.
                    ((1..=8).map(|k| (phase * f64::from(k)).sin() * f64::powi(0.35 + 0.4 * x, k)).sum::<f64>() * 0.3) as f32
                })
                .collect();
            let n = mono.len();
            let period = f64::from(RATE) / (hz * f64::sqrt(up));
            let held = hold(&stereo(&mono), 2, RATE, n / 10..n - n / 10, Some(period), &[]);
            let round = held.samples.len() / 2 - held.wrap;
            assert!(round < RATE as usize * 9 / 10, "{hz} Hz is held for a breath");
            let out = play(&held, 2, 5.0);
            let (lo, hi) = swing(&out[held.wrap..], 48 * 60);
            assert!(hi - lo < 1.0, "{hz} Hz: the held level swings by {} dB", hi - lo);
        }
    }

    /// A voice whose pitch goes `cents(t)` about `hz`, and that curve as an
    /// analysis would hand it over.
    fn swaying(hz: f64, s: f64, cents: impl Fn(f64) -> f64) -> (Vec<f32>, Vec<(usize, f32)>) {
        let (n, mut phase) = ((s * f64::from(RATE)) as usize, 0.0);
        let at = |i: usize| cents(i as f64 / f64::from(RATE));
        let mono = (0..n)
            .map(|i| {
                phase += std::f64::consts::TAU * hz * (at(i) / 1200.0).exp2() / f64::from(RATE);
                ((1..=8).map(|k| (phase * f64::from(k)).sin() * 0.6f64.powi(k)).sum::<f64>() * 0.3) as f32
            })
            .collect();
        (mono, (0..n).step_by(240).map(|i| (i, at(i) as f32)).collect())
    }

    /// **A note is held at the pitch it is tuned to**, whatever the voice did
    /// where its round was cut: a wide vibrato, a scoop, a fall. And it gets
    /// there with no click and no dip.
    ///
    /// Revert check, performed: with the round read at the speed it was sung
    /// at, the first of them is held 60 cents off and the worst 77.
    #[test]
    fn a_note_is_held_at_the_pitch_it_is_tuned_to() {
        type Way = fn(f64, f64) -> f64;
        let ways: [(&str, Way); 4] = [
            ("a wide vibrato", |t, _| 90.0 * (std::f64::consts::TAU * 5.3 * t).sin()),
            ("a scoop", |t, _| -160.0 * (-t / 0.10).exp()),
            ("a fall", |t, s| 60.0 - 120.0 * t / s),
            ("a rise and a sway", |t, s| 80.0 * (t / s - 0.5) + 50.0 * (std::f64::consts::TAU * 6.0 * t).cos()),
        ];
        for (what, way) in ways {
            for hz in [98.0, 174.6, 246.9, 440.0] {
                for s in [0.14, 0.26, 0.45, 1.3] {
                    let (mono, sway) = swaying(hz, s, |t| way(t, s));
                    let n = mono.len();
                    let held = hold(&stereo(&mono), 2, RATE, n / 6..n - n / 8, Some(f64::from(RATE) / hz), &sway);
                    let out = play(&held, 2, 4.0);
                    let round = held.samples.len() / 2 - held.wrap;
                    let off = above(&out[held.wrap..held.wrap + (2 * RATE as usize).div_ceil(round) * round], RATE, hz);
                    assert!(off.abs() < 5.0, "{what} at {hz} Hz for {s} s is held {off:+.0} cents off");
                    assert!(roughest(&out) <= roughest(&mono) * 1.1, "{what} at {hz} Hz for {s} s: a click");
                    let (lo, hi) = swing(&out[n / 6..], 48 * 60);
                    assert!(hi - lo < 1.5, "{what} at {hz} Hz for {s} s: the held level swings by {} dB", hi - lo);
                }
            }
        }
    }

    /// **A breath is held as a breath**: level, with nothing in it that comes
    /// round at a rate somebody would hear.
    ///
    /// Revert check, performed: a plain round of the same 90 ms is the same
    /// sound again every 80 ms; woven, no stretch of it is a third like
    /// another.
    #[test]
    fn a_breath_is_held_without_a_flutter() {
        let mut dice = Lcg::new(7);
        let mono: Vec<f32> = (0..RATE as usize * 9 / 100).map(|_| dice.uniform() * 0.3).collect();
        let n = mono.len();
        let held = hold(&stereo(&mono), 2, RATE, 0..n, None, &[]);
        let out = play(&held, 2, 6.0);
        let tail = &out[held.wrap..];
        let (lo, hi) = swing(tail, 48 * 40);
        assert!(hi - lo < 3.0, "the held breath swings by {} dB", hi - lo);
        let window = RATE as usize / 4;
        for apart in (480..window).step_by(1) {
            let alike = agreement(tail, window, window + apart, window);
            assert!(alike < 0.34, "the held breath comes round every {apart} frames ({alike})");
        }
    }

    /// Whatever it is handed it answers, and a sound of any length at all is
    /// held.
    #[test]
    fn nothing_and_next_to_nothing_are_answered() {
        assert_eq!(hold(&[], 2, RATE, 0..0, None, &[]), Held::default());
        for n in [1usize, 2, 3, 17, 300, 900] {
            let mono: Vec<f32> = (0..n).map(|i| if i % 7 == 3 { f32::NAN } else { 0.1 }).collect();
            for period in [None, Some(100.0), Some(0.0), Some(f64::NAN)] {
                let held = hold(&stereo(&mono), 2, RATE, 0..usize::MAX, period, &[]);
                assert!(held.samples.iter().all(|s| s.is_finite()));
                assert!(held.wrap <= held.samples.len() / 2);
                assert!(n < 17 || held.wrap < held.samples.len() / 2, "{n} frames were not held");
            }
        }
    }
}
