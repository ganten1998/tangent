//! **Where a render ends**: the one rule every pass asks, as pure code.
//!
//! The owner, 2026-12-22: "it should absolutely not export with missing audio
//! information include the reverb fully and export at digital silence".
//!
//! A pass renders its span to the END, and from there on it renders for as long
//! as anything it writes still sounds. It is over when every file of the pass,
//! the master and each stem, has been digital silence for longer than the
//! longest gap anything on the desk can leave before it sounds again. What was
//! rendered to wait for that is not kept.
//!
//! What ended a render before this file, so nobody looks for it again: a fixed
//! two seconds past the END on the full speed road, on the realtime road (by
//! the host's clock) and in a track's freeze; and,
//! under all three, the engine's own park, which stands an effect lane down
//! eight seconds after its output fell under -80 dBFS and so ended a long tail
//! well over the limit here, however long the render went on. A pass turns that
//! last one off (`Engine::set_whole_tail`).
//!
//! Nothing here touches a file, an engine or a clock. [`TailWatch`] is fed the
//! very samples the files are given and says how far the caller may render
//! before it has to ask again ([`TailWatch::room`]), what the fade does to them
//! ([`TailWatch::fade`]) and, in the end, how long the files are
//! ([`TailWatch::over`]).

/// **Digital silence**: what a 24-bit file holds as zero. A sample under this
/// rounds to the integer 0 at that depth; the comparison is made on the float
/// signal, before any depth is chosen, so every format of one pass is as long
/// as every other.
pub const SILENCE: f32 = 1.0 / 16_777_216.0;

/// The least silence that counts as the end, in seconds, whatever the desk
/// holds.
pub const LEAST_HOLD_S: f64 = 3.0;

/// How much longer than the longest gap the silence has to last.
const GAP_MARGIN: f64 = 1.25;

/// What a plugin that calls its own tail endless is waited for, in seconds of
/// silence. Endless is not a gap; the level rule below is what ends such a
/// plugin when it never gets quiet, and this is what it is given when it does.
pub const ENDLESS_GAP_S: f64 = 10.0;

/// The stretch a level is measured over, in seconds.
pub const WINDOW_S: f64 = 10.0;

/// How far a level has to fall from one stretch to the next to be a tail, in
/// decibels.
pub const FALL_DB: f64 = 1.0;

/// How many stretches in a row may fail to fall before the sound is taken for
/// one that never ends.
pub const STEADY_WINDOWS: u32 = 2;

/// The moment the loudest thing in a stretch is measured over, in seconds: a
/// short echo over a hiss is most of what is heard and next to nothing of the
/// stretch's energy.
const MOMENT_S: f64 = 0.01;

/// How many stretches a sound may go without being quieter than it has yet
/// been before it is taken for one that never ends: three minutes. What only
/// goes up and down (a hiss through a slow sweep) falls in every other
/// stretch, and would hold a pass for the whole ten minutes.
const NO_LOWER_WINDOWS: u32 = 18;

/// The fade that ends a sound that never does, in seconds.
pub const FADE_S: f64 = 2.0;

/// The most any tail may take, its fade included, in seconds.
pub const CAP_S: f64 = 600.0;

/// The true zeros after the last sample that is not silence, in seconds.
pub const ZEROS_S: f64 = 0.005;

/// How long the silence has to last on a desk whose longest gap is `gap_s`
/// seconds: longer than the gap, with a margin, and never under
/// [`LEAST_HOLD_S`].
pub fn hold_s(gap_s: f64) -> f64 {
    let gap = if gap_s.is_finite() { gap_s.max(0.0) } else { ENDLESS_GAP_S };
    (gap * GAP_MARGIN).clamp(LEAST_HOLD_S, CAP_S)
}

/// The gap a hosted plugin asks for, out of the tail it reports in samples:
/// none for 0, [`ENDLESS_GAP_S`] for the format's word for endless, and its own
/// figure in between.
pub fn hosted_gap_s(tail_samples: u32, rate: f64) -> f64 {
    match tail_samples {
        u32::MAX => ENDLESS_GAP_S,
        n => (f64::from(n) / rate.max(1.0)).min(CAP_S),
    }
}

/// One lane of the desk as the gap sees it: what its own rack can hold back,
/// and the lanes it is heard through (its folder, the buses it is sent to).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hop {
    pub gap_s: f64,
    pub into: Vec<usize>,
}

/// **The longest gap along any road through the desk**, in seconds: gaps in a
/// chain add up, gaps side by side do not. `lanes` name each other by index.
/// The desk has no loops; one drawn by mistake is walked once.
pub fn longest_gap_s(lanes: &[Hop]) -> f64 {
    fn walk(lanes: &[Hop], at: usize, seen: &mut Vec<Option<f64>>) -> f64 {
        let Some(hop) = lanes.get(at) else { return 0.0 };
        if let Some(done) = seen[at] {
            return done;
        }
        // Written before the walk goes on, so a loop ends here.
        seen[at] = Some(hop.gap_s);
        let on = hop.into.iter().map(|&to| walk(lanes, to, seen)).fold(0.0, f64::max);
        let all = hop.gap_s + on;
        seen[at] = Some(all);
        all
    }
    let mut seen = vec![None; lanes.len()];
    (0..lanes.len()).map(|at| walk(lanes, at, &mut seen)).fold(0.0, f64::max)
}

/// Why a pass ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Everything it writes is digital silence.
    Quiet,
    /// It never got quiet: faded out ([`FALL_DB`], [`STEADY_WINDOWS`]).
    Steady,
    /// It was still falling after [`CAP_S`]: faded out.
    TooLong,
    /// The person ended it.
    Stopped,
}

/// How a pass came out: what is kept of what was rendered, and how long the
/// files are, in frames. The frames from `keep` to `len` are true zeros.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Over {
    pub keep: u64,
    pub len: u64,
    pub ending: Ending,
    /// Seconds between the END and the last thing kept.
    pub tail_s: f64,
}

impl Over {
    /// **What the receipt says**, when the tail did not end of itself. A plain
    /// sentence; `None` for a pass that rang out to silence.
    pub fn said(&self) -> Option<String> {
        let s = self.tail_s.round() as u64;
        match self.ending {
            Ending::Quiet => None,
            Ending::Steady => Some(format!(
                "Something in it never gets quiet (a hiss, a hum, or an echo feeding itself), \
                 so it was faded out {s} seconds after the end."
            )),
            Ending::TooLong => Some(format!(
                "It was still ringing ten minutes after the end, so it was faded out there, {s} seconds in."
            )),
            Ending::Stopped if s == 0 => Some("It was stopped by hand.".to_owned()),
            Ending::Stopped => Some(format!(
                "It was stopped by hand {s} seconds after the end, while it was still ringing out."
            )),
        }
    }
}

/// How loud one stretch of one file was: the energy of all of it, and of the
/// loudest [`MOMENT_S`] in it. None is looked for in the first half of the
/// first stretch: what the song leaves there, a click on its last frame, is
/// louder than any hiss, and would make the hiss a fall.
#[derive(Debug, Clone, Copy, Default)]
struct Loud {
    whole: f64,
    moment: f64,
}

impl Loud {
    /// Whether this one is [`FALL_DB`] under `was`, as a whole or at its
    /// loudest. A level that is no number is under nothing.
    fn under(self, was: Self) -> bool {
        let fall = 10f64.powf(-FALL_DB / 10.0);
        let under = |now: f64, was: f64| was > 0.0 && was.is_finite() && now <= was * fall;
        under(self.whole, was.whole) || under(self.moment, was.moment)
    }
}

/// The level of one file, stretch by stretch.
#[derive(Debug, Clone, Copy, Default)]
struct Level {
    /// The stretch so far, the moment being measured, and the highest sample.
    now: Loud,
    moment: f64,
    peak: f32,
    /// The stretch before and the one before that, once there are any.
    before: Option<Loud>,
    second: Option<Loud>,
    /// How many stretches in a row did not fall.
    flat: u32,
    /// The quietest stretch yet that sounded, and how many have sounded since.
    low: Option<Loud>,
    since: u32,
}

impl Level {
    /// **A stretch is over**: whether the file still sounds, and whether it has
    /// stopped falling. `left_s` is how long a tail may still take.
    fn turn(&mut self, left_s: f64) -> (bool, bool) {
        let sounds = !(self.peak < SILENCE);
        let now = Loud { whole: self.now.whole, moment: self.now.moment.max(self.moment) };
        self.flat = match self.before {
            Some(before) if sounds && !now.under(before) => self.flat + 1,
            _ => 0,
        };
        let there = self.gets_there(now, left_s);
        if sounds {
            if self.low.is_none_or(|low| now.under(low)) {
                (self.low, self.since) = (Some(now), 0);
            } else if !there {
                self.since += 1;
            }
        }
        let steady = (self.flat >= STEADY_WINDOWS && !there) || self.since >= NO_LOWER_WINDOWS;
        *self = Self { second: self.before, before: Some(now), flat: self.flat, low: self.low, since: self.since, ..Self::default() };
        (sounds, sounds && steady)
    }

    /// **Whether it is on its way to silence all the same**: falling, too
    /// slowly for [`FALL_DB`], and there within `left_s` at the rate of the
    /// last two stretches, a quarter allowed for how roughly that says it. A
    /// long string or the end of a long reverb does; a hiss does not.
    fn gets_there(&self, now: Loud, left_s: f64) -> bool {
        let Some(then) = self.second else { return false };
        let fell = 10.0 * (then.whole / now.whole).log10();
        let over = 20.0 * f64::from(self.peak / SILENCE).log10();
        fell > 0.0 && over / fell * 2.0 * WINDOW_S <= left_s * 1.25
    }
}

/// **One pass, watched.** Fed in the order the files are written:
///
/// 1. [`room`](Self::room) says how many frames may come before the next edge.
/// 2. [`fade`](Self::fade) is applied to every file's frames, then they are
///    written and shown to [`hear`](Self::hear), file by file.
/// 3. [`advance`](Self::advance) moves on by as many.
/// 4. [`over`](Self::over) answers once the pass has ended.
///
/// The answer does not depend on how the frames were cut into blocks.
#[derive(Debug, Clone)]
pub struct TailWatch {
    rate: f64,
    end: u64,
    hold: u64,
    window: u64,
    moment: u64,
    fade: u64,
    cap: u64,
    zeros: u64,
    at: u64,
    /// One past the last frame after the END that is not silence, in any file;
    /// the END itself while there is none.
    loud_to: u64,
    /// How far the pass goes on through silence ([`busy_to`](Self::busy_to)),
    /// which is counted from there, and through a level sound
    /// ([`plays_to`](Self::plays_to)).
    busy_to: u64,
    plays_to: u64,
    files: Vec<Level>,
    /// The frame the fade began on, and why.
    fading: Option<(u64, Ending)>,
    over: Option<Over>,
}

impl TailWatch {
    /// A pass of `files` files at `rate` frames a second whose END falls after
    /// `end` frames of them, on a desk that can leave `gap_s` seconds of
    /// silence before it sounds again.
    pub fn new(files: usize, end: u64, rate: f64, gap_s: f64) -> Self {
        let rate = rate.max(1.0);
        let frames = |s: f64| (s * rate).round().max(1.0) as u64;
        Self {
            rate,
            end,
            hold: frames(hold_s(gap_s)),
            window: frames(WINDOW_S),
            moment: frames(MOMENT_S),
            fade: frames(FADE_S),
            cap: frames(CAP_S),
            zeros: frames(ZEROS_S),
            at: 0,
            loud_to: end,
            busy_to: end,
            plays_to: end,
            files: vec![Level::default(); files],
            fading: None,
            over: None,
        }
    }

    /// How many frames may be rendered before the watch has to be asked again:
    /// up to the END, then up to the next stretch, the end of the silence that
    /// is being waited out, or the end of the fade. 0 once the pass is over.
    pub fn room(&self) -> u64 {
        if self.over.is_some() {
            return 0;
        }
        if self.at < self.end {
            return self.end - self.at;
        }
        if let Some((from, _)) = self.fading {
            return from + self.fade - self.at;
        }
        let into = self.at - self.end;
        let stretch = self.window - into % self.window;
        let quiet = self.quiet_from() + self.hold - self.at;
        let cap = (self.cap - self.fade).saturating_sub(into).max(1);
        stretch.min(quiet).min(cap)
    }

    /// The fade, onto the next frames of one file. A wire until the pass is
    /// being faded out.
    pub fn fade(&self, samples: &mut [f32], channels: usize) {
        let Some((from, _)) = self.fading else { return };
        let into = self.at - from;
        for (i, frame) in samples.chunks_mut(channels.max(1)).enumerate() {
            // A raised cosine: level at both ends, and exactly nothing on its
            // last frame.
            let t = (into + i as u64 + 1) as f64 / self.fade as f64;
            let g = if t >= 1.0 { 0.0 } else { (0.5 + 0.5 * (std::f64::consts::PI * t).cos()) as f32 };
            for s in frame {
                *s *= g;
            }
        }
    }

    /// The next frames of file `file`, as they are written.
    pub fn hear(&mut self, file: usize, samples: &[f32], channels: usize) {
        if self.at < self.end || self.over.is_some() {
            return;
        }
        let Some(level) = self.files.get_mut(file) else { return };
        for (i, frame) in samples.chunks(channels.max(1)).enumerate() {
            let into = self.at - self.end + i as u64;
            if into % self.moment == 0 {
                level.now.moment = level.now.moment.max(std::mem::take(&mut level.moment));
            }
            for &s in frame {
                let energy = f64::from(s) * f64::from(s);
                level.now.whole += energy;
                level.moment += if into * 2 >= self.window { energy } else { 0.0 };
                // Written so that a sample that is not a number is loud.
                if !(s.abs() < SILENCE) {
                    level.peak = if s.is_nan() { f32::INFINITY } else { level.peak.max(s.abs()) };
                    self.loud_to = self.loud_to.max(self.at + i as u64 + 1);
                }
            }
        }
    }

    /// Every file has been given its next `frames` frames.
    pub fn advance(&mut self, frames: u64) {
        if self.over.is_some() {
            return;
        }
        debug_assert!(frames <= self.room(), "a block ran over an edge of the watch");
        self.at += frames;
        if self.at < self.end {
            return;
        }
        let into = self.at - self.end;
        if let Some((from, why)) = self.fading {
            if self.at >= from + self.fade {
                self.finish(why);
            }
            return;
        }
        if self.at >= self.quiet_from() + self.hold {
            self.finish(Ending::Quiet);
            return;
        }
        if into > 0 && into % self.window == 0 && self.stretch_over() {
            self.fading = Some((self.at, Ending::Steady));
            return;
        }
        if into >= self.cap - self.fade {
            // Nothing to fade when only a silent one-shot held it open.
            if self.at >= self.loud_to + self.hold {
                self.finish(Ending::Quiet);
            } else {
                self.fading = Some((self.at, Ending::TooLong));
            }
        }
    }

    /// How far the pass goes on however silent it is.
    #[cfg(test)]
    pub fn waits_to(&self) -> u64 {
        self.busy_to
    }

    /// Where the silence that is being waited out began.
    fn quiet_from(&self) -> u64 {
        self.loud_to.max(self.busy_to)
    }

    /// **Something still moves up to frame `at`** that can bring back what is
    /// silent, a fader above all. Said before [`advance`](Self::advance) has
    /// passed it. It holds the pass open and never makes a file longer: only
    /// sound does, and a hiss is one under a curve too.
    pub fn busy_to(&mut self, at: u64) {
        self.busy_to = self.busy_to.max(at);
    }

    /// **A recording is still playing up to frame `at`**: with a hole in it it
    /// is not over, however long the hole ([`busy_to`](Self::busy_to)), and one
    /// that stays level has an end of its own.
    pub fn plays_to(&mut self, at: u64) {
        self.busy_to(at);
        self.plays_to = self.plays_to.max(at);
    }

    /// A stretch is over: how each file's level moved, and whether everything
    /// that still sounds has stopped falling. A file that falls holds the pass
    /// open for the ones that do not, and so does what was still playing in the
    /// stretch: it ends by itself, however level it is.
    fn stretch_over(&mut self) -> bool {
        // A frame into it is the END rounded another way.
        let plays = self.at - self.window + self.moment < self.plays_to;
        let left_s = (self.end + self.cap - self.fade).saturating_sub(self.at) as f64 / self.rate;
        let (mut sounding, mut steady) = (0, 0);
        for l in &mut self.files {
            let (sounds, stays) = l.turn(left_s);
            if plays {
                (l.flat, l.since) = (0, 0);
            }
            sounding += u32::from(sounds);
            steady += u32::from(stays);
        }
        sounding > 0 && steady == sounding && !plays
    }

    /// The person ended the pass here.
    pub fn stop(&mut self) {
        if self.over.is_none() {
            self.finish(Ending::Stopped);
        }
    }

    fn finish(&mut self, ending: Ending) {
        let keep = self.loud_to.min(self.at).max(self.end.min(self.at));
        let len = if keep > self.end { keep + self.zeros } else { keep };
        self.over = Some(Over {
            keep,
            len,
            ending,
            tail_s: keep.saturating_sub(self.end) as f64 / self.rate,
        });
    }

    /// How the pass came out, once it has.
    pub fn over(&self) -> Option<Over> {
        self.over
    }

    /// Seconds past the END, once the pass is past it: what the window says
    /// while the tail rings out.
    pub fn ringing_s(&self) -> Option<f64> {
        (self.at > self.end).then(|| (self.at - self.end) as f64 / self.rate)
    }

    /// The frames given so far, and the frame the END falls on.
    pub fn at(&self) -> u64 {
        self.at
    }
    pub fn end(&self) -> u64 {
        self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 1_000.0;

    /// Run a pass whose files are `sound(file, frame)`, in blocks of at most
    /// `block` frames, and answer how it came out with what the files were
    /// given.
    fn run(files: usize, end: u64, gap_s: f64, block: u64, sound: impl Fn(usize, u64) -> f32) -> (Over, Vec<Vec<f32>>) {
        let mut w = TailWatch::new(files, end, RATE, gap_s);
        let mut got = vec![Vec::new(); files];
        while w.over().is_none() {
            let n = w.room().min(block);
            assert!(n > 0, "the watch gave no room and is not over");
            for (f, out) in got.iter_mut().enumerate() {
                let mut buf: Vec<f32> = (0..n).map(|i| sound(f, w.at() + i)).collect();
                w.fade(&mut buf, 1);
                w.hear(f, &buf, 1);
                out.extend(buf);
            }
            w.advance(n);
        }
        (w.over().expect("over"), got)
    }

    /// A level `db` decibels down.
    fn db(db: f64) -> f64 {
        10f64.powf(db / 20.0)
    }

    /// Noise that is the same on every run, at most 1.
    fn noise(t: u64) -> f64 {
        let mut x = t.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
        x ^= x >> 31;
        x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 29;
        (x as f64 / u64::MAX as f64) * 2.0 - 1.0
    }

    /// **A song dry at its END ends there**, to the frame, and nothing is
    /// added. Red with `len` always given its zeros.
    #[test]
    fn a_dry_song_ends_at_its_end_exactly() {
        let (over, _) = run(2, 7_321, 0.0, 256, |_, t| if t < 7_321 { 0.5 } else { 0.0 });
        assert_eq!(over, Over { keep: 7_321, len: 7_321, ending: Ending::Quiet, tail_s: 0.0 });
    }

    /// **A tail is kept to its last sample over the limit**, and a few true
    /// zeros follow. The last loud frame is the last one kept: one later is
    /// under the limit for good. Red with the pass ended a fixed time past the
    /// END, and with the bar at the park's -80 dBFS.
    #[test]
    fn a_tail_is_kept_to_the_last_sample_a_24_bit_file_can_hold() {
        // 60 dB in 20 s, from full scale.
        let sound = |_: usize, t: u64| {
            if t < 2_000 {
                1.0
            } else {
                db(-60.0 * (t - 2_000) as f64 / 20_000.0) as f32
            }
        };
        let (over, _) = run(1, 2_000, 0.0, 512, sound);
        assert_eq!(over.ending, Ending::Quiet);
        assert!(sound(0, over.keep - 1) >= SILENCE, "the last frame kept was already silence");
        assert!((over.keep..over.keep + 100_000).all(|t| sound(0, t) < SILENCE), "something over the limit was dropped");
        assert_eq!(over.len, over.keep + 5);
        assert!((over.tail_s - 48.16).abs() < 0.1, "{}", over.tail_s);
    }

    /// **The answer does not depend on the blocks.**
    #[test]
    fn the_same_sound_ends_the_same_way_in_blocks_of_any_size() {
        let sound = |f: usize, t: u64| (noise(t + f as u64) * db(-9.0 * t as f64 / 1_000.0)) as f32;
        let one = run(3, 500, 0.4, 1, sound);
        for block in [7, 64, 1_000, 1 << 40] {
            assert_eq!(run(3, 500, 0.4, block, sound), one, "blocks of {block}");
        }
        let hiss = |_: usize, t: u64| (noise(t) * 1e-4) as f32;
        let one = run(1, 500, 0.0, 1, hiss);
        for block in [7, 1_000, 1 << 40] {
            assert_eq!(run(1, 500, 0.0, block, hiss), one, "blocks of {block}");
        }
    }

    /// **A gap is not the end.** Repeats six seconds apart on a desk that says
    /// it can leave six are all kept; the silence after the last is waited out
    /// and not written. Red with the hold at its floor whatever the desk says.
    #[test]
    fn a_gap_shorter_than_the_desks_longest_is_not_the_end() {
        let sound = |_: usize, t: u64| {
            if t % 6_000 == 0 && t <= 60_000 {
                db(-2.0 * t as f64 / 1_000.0) as f32
            } else {
                0.0
            }
        };
        let (over, _) = run(1, 1_000, 6.0, 300, sound);
        assert_eq!((over.keep, over.ending), (60_001, Ending::Quiet), "a repeat was lost");
        // And the same sound on a desk that never said so ends at the END,
        // which is why the desk is asked.
        assert_eq!(run(1, 1_000, 0.0, 300, sound).0.keep, 1_000);
    }

    /// Never under three seconds, more than the gap, and an endless answer is
    /// a wait and not a wait for ever.
    #[test]
    fn the_silence_waited_for_is_longer_than_the_gap_and_never_under_three_seconds() {
        assert_eq!(hold_s(0.0), 3.0);
        assert_eq!(hold_s(1.5), 3.0);
        assert!(hold_s(6.0) > 6.5);
        assert_eq!(hosted_gap_s(0, 48_000.0), 0.0);
        assert_eq!(hosted_gap_s(96_000, 48_000.0), 2.0);
        assert_eq!(hosted_gap_s(u32::MAX, 48_000.0), ENDLESS_GAP_S);
        assert!(hold_s(f64::INFINITY).is_finite() && hold_s(f64::NAN) >= LEAST_HOLD_S);
    }

    /// Gaps in a chain add up and gaps side by side do not.
    #[test]
    fn the_longest_gap_is_the_longest_road_through_the_desk() {
        let hop = |gap_s: f64, into: &[usize]| Hop { gap_s, into: into.to_vec() };
        // Two tracks into a bus into the master, and one straight to it.
        let desk = [hop(1.5, &[2]), hop(1.0, &[2, 3]), hop(2.0, &[3]), hop(0.25, &[]), hop(3.0, &[3])];
        assert_eq!(longest_gap_s(&desk), 3.75);
        assert_eq!(longest_gap_s(&[]), 0.0);
        // A loop is walked once and ends, and a lane that is not there is none.
        assert!(longest_gap_s(&[hop(1.0, &[1]), hop(1.0, &[0, 9])]) <= 3.0);
    }

    /// **A hole in a one-shot is not the end**, however long: a pad that is
    /// still playing holds the pass open through it, and adds nothing to the
    /// file when it was only silence. Red with `busy_to` doing nothing.
    #[test]
    fn a_hole_in_a_one_shot_is_not_the_end() {
        // A knock 8 s after the END, out of a sample that lasts 12.
        let run = |knock: u64| {
            let mut w = TailWatch::new(1, 1_000, RATE, 0.0);
            while w.over().is_none() {
                let n = w.room().min(64);
                let buf: Vec<f32> = (0..n).map(|i| if w.at() + i == knock { 0.5 } else { 0.0 }).collect();
                w.hear(0, &buf, 1);
                if w.at() < 13_000 {
                    w.plays_to(w.at() + n);
                }
                w.advance(n);
            }
            w.over().expect("over")
        };
        let over = run(9_000);
        assert_eq!((over.keep, over.ending), (9_001, Ending::Quiet), "the sound after the hole was lost");
        let over = run(u64::MAX);
        assert_eq!((over.keep, over.len), (1_000, 1_000), "a silent one-shot made the file longer");
    }

    /// **A one-shot that does not fall is not a hiss**: it has an end of its
    /// own, and the pass waits for it. Red with a level sound faded whatever
    /// is still playing: a drone of a minute was gone at thirty seconds.
    #[test]
    fn a_level_one_shot_plays_to_its_own_end() {
        // Over on the edge of a stretch, and within one.
        for to in [61_000, 60_000] {
            let mut w = TailWatch::new(1, 1_000, RATE, 0.0);
            while w.over().is_none() {
                let n = w.room().min(64).min(if w.at() < to { to - w.at() } else { 64 });
                let buf = vec![if w.at() < to { 0.1 } else { 0.0 }; n as usize];
                w.hear(0, &buf, 1);
                if w.at() < to {
                    w.plays_to(w.at() + n);
                }
                w.advance(n);
            }
            assert_eq!(w.over().map(|o| (o.keep, o.ending)), Some((to, Ending::Quiet)));
        }
    }

    /// **All files of a pass are one length**, the longest any of them needs.
    /// Red with the last loud frame kept per file.
    #[test]
    fn every_file_of_a_pass_is_as_long_as_the_one_that_rings_longest() {
        let (over, got) = run(3, 1_000, 0.0, 128, |f, t| if t < 1_000 + 2_500 * f as u64 { 0.1 } else { 0.0 });
        assert_eq!((over.keep, over.len), (6_000, 6_005));
        assert!(got.iter().all(|f| f.len() == got[0].len()));
    }

    /// **What never gets quiet is faded out and said**: thirty seconds past the
    /// END, over two, down to nothing. Red with the level rule off (the pass
    /// runs to its ten minutes).
    #[test]
    fn a_steady_hiss_is_faded_out_and_said() {
        let (over, got) = run(1, 1_000, 0.0, 333, |_, t| (noise(t) * db(-90.0)) as f32);
        assert_eq!(over.ending, Ending::Steady);
        assert!((over.tail_s - 32.0).abs() < 0.2, "{}", over.tail_s);
        let said = over.said().expect("nothing said");
        assert!(said.contains("never gets quiet") && said.contains("32 seconds"), "{said}");
        let rms = |a: usize| (got[0][a..a + 200].iter().map(|s| f64::from(s * s)).sum::<f64>() / 200.0).sqrt();
        assert!(rms(30_750) > 0.8 * rms(29_000), "it was faded before its time");
        assert!(rms(31_900) > 0.3 * rms(29_000), "it was cut and not faded");
        assert!(rms(32_700) < 0.2 * rms(29_000), "the fade did not come down");
        assert_eq!(got[0].last(), Some(&0.0));
    }

    /// An echo fed past its limit is the same: a level that goes up and down
    /// around one place.
    #[test]
    fn an_echo_that_feeds_itself_is_faded_out() {
        let (over, _) = run(1, 0, 1.5, 512, |_, t| if t % 1_500 < 40 { 0.8 } else { 0.0 });
        assert_eq!(over.ending, Ending::Steady);
    }

    /// **A tail that swells before it falls is a tail.** Red with one stretch
    /// that does not fall enough to call it steady.
    #[test]
    fn a_tail_that_swells_before_it_falls_is_not_cut() {
        // Up for fifteen seconds and then away.
        let sound = |_: usize, t: u64| {
            let s = t as f64 / 1_000.0;
            let level = if s < 15.0 { db(-60.0 + 4.0 * s) } else { db(-10.0 * (s - 15.0)) };
            (noise(t) * level) as f32
        };
        let (over, _) = run(1, 100, 0.0, 512, sound);
        assert_eq!(over.ending, Ending::Quiet);
        assert!((over.tail_s - 29.4).abs() < 0.3, "{}", over.tail_s);
    }

    /// **A tail that is still falling is never taken for a hiss**, however slow
    /// it is, and one stem that hisses does not cut the one beside it that is
    /// still ringing. Red with the pass ended by the first steady file.
    #[test]
    fn a_steady_file_waits_for_the_one_that_still_rings() {
        let (over, _) = run(2, 100, 0.0, 512, |f, t| {
            let level = if f == 0 { db(-90.0) } else { db(-1.5 * t as f64 / 1_000.0) };
            (noise(t + f as u64) * level) as f32
        });
        assert_eq!(over.ending, Ending::Steady);
        // The falling one crosses the limit 96 s in; the hiss is faded at the
        // stretch after that.
        assert!(over.tail_s > 96.0 && over.tail_s < 113.0, "{}", over.tail_s);
    }

    /// **A repeat that still stands out of the hiss it falls into is still
    /// falling**, however little of the stretch it is. Red with the energy of
    /// the whole stretch alone asked: the hiss outweighed the repeats and they
    /// were faded with it, nineteen decibels over it.
    #[test]
    fn a_short_echo_falling_into_a_hiss_is_not_faded_while_it_is_heard() {
        // Every second and a half, 4 ms long, a third of a decibel down each
        // time, over a hiss at -80.
        let repeat = |t: u64| -40.0 - 0.33 * (t / 1_500) as f64;
        let sound = |_: usize, t: u64| (noise(t) * (db(-80.0) + if t % 1_500 < 4 { db(repeat(t)) } else { 0.0 })) as f32;
        let (over, _) = run(1, 0, 1.5, 512, sound);
        assert_eq!(over.ending, Ending::Steady);
        let left = repeat((over.tail_s * RATE) as u64 - 2_000);
        assert!(left < -77.0, "a repeat at {left} dB over a hiss at -80 was faded {} s in", over.tail_s);
    }

    /// **A level that falls by less than a decibel in ten seconds and does get
    /// to silence is a tail**, whole: the owner's words before the rule's
    /// number. Red with [`Level::gets_there`] always false: half a decibel in
    /// ten seconds was faded at thirty.
    #[test]
    fn a_slow_fall_that_reaches_silence_is_not_faded() {
        for per_ten in [0.5f64, 0.7, 0.95] {
            // From 20 dB over the limit.
            let sound = |_: usize, t: u64| (noise(t) * db(-124.5 - per_ten * t as f64 / 10_000.0)) as f32;
            let (over, _) = run(1, 0, 0.0, 4_096, sound);
            assert_eq!(over.ending, Ending::Quiet, "{per_ten}: {over:?}");
            assert!((over.tail_s - 200.0 / per_ten).abs() < 25.0, "{per_ten}: {}", over.tail_s);
        }
        // And one that would take an hour is a hiss.
        let (over, _) = run(1, 0, 0.0, 4_096, |_, t| (noise(t) * db(-60.0 - 0.2 * t as f64 / 10_000.0)) as f32);
        assert_eq!(over.ending, Ending::Steady);
        assert!(over.tail_s < 40.0, "{}", over.tail_s);
    }

    /// **The end of the song does not make the hiss under it a tail**: with a
    /// click at the END and without, it is faded at the same place. Red with
    /// the loudest moment looked for from the END on: ten seconds more of hiss.
    #[test]
    fn a_click_at_the_end_does_not_make_a_hiss_longer() {
        let last = |loud: f64| {
            let sound = move |_: usize, t: u64| (noise(t) * if t < 60 { loud } else { db(-70.0) }) as f32;
            run(1, 20, 0.0, 512, sound).0
        };
        let (click, bare) = (last(0.002), last(db(-70.0)));
        assert_eq!(bare.ending, Ending::Steady);
        assert_eq!((click.keep, click.ending), (bare.keep, bare.ending));
    }

    /// **What only goes up and down never gets quiet either**: a hiss through a
    /// sweep of twenty seconds falls in every other stretch. Three minutes
    /// with no new low, and it is faded. Red with [`Level::since`] never
    /// counted: ten minutes of it, in real time on that road.
    #[test]
    fn a_hiss_that_swells_and_falls_for_ever_is_faded_out() {
        let sound = |_: usize, t: u64| {
            let sweep = (std::f64::consts::TAU * t as f64 / 20_000.0).sin();
            (noise(t) * db(-70.0 + 12.0 * sweep)) as f32
        };
        let (over, _) = run(1, 0, 0.0, 4_096, sound);
        assert_eq!(over.ending, Ending::Steady);
        assert!(over.tail_s < 420.0, "{}", over.tail_s);
    }

    /// **Ten minutes is the most**, fade and all, and it is said.
    #[test]
    fn a_tail_that_falls_for_longer_than_ten_minutes_is_ended_and_said() {
        // 1.2 dB every ten seconds: a tail by the rule, for twenty minutes.
        let (over, _) = run(1, 0, 0.0, 4_096, |_, t| (noise(t) * db(-0.12 * t as f64 / 1_000.0)) as f32);
        assert_eq!(over.ending, Ending::TooLong);
        assert!((over.tail_s - 600.0).abs() < 0.05, "{}", over.tail_s);
        assert!(over.said().expect("nothing said").contains("ten minutes"));
    }

    /// Stopped by hand: what there is, and a word about it. Before the END it
    /// is as long as it got; in the tail it ends with the last sound.
    #[test]
    fn a_pass_stopped_by_hand_keeps_what_there_is_and_says_so() {
        let mut w = TailWatch::new(1, 5_000, RATE, 0.0);
        w.hear(0, &[0.5; 2_000], 1);
        w.advance(2_000);
        w.stop();
        let over = w.over().expect("over");
        assert_eq!((over.keep, over.len, over.ending), (2_000, 2_000, Ending::Stopped));
        assert!(over.said().is_some());
        let mut w = TailWatch::new(1, 1_000, RATE, 0.0);
        w.advance(1_000);
        w.hear(0, &[0.5; 2_000], 1);
        w.advance(2_000);
        w.stop();
        assert_eq!(w.over().map(|o| (o.keep, o.len)), Some((3_000, 3_005)));
        assert!(w.over().and_then(|o| o.said()).expect("a word").contains("2 seconds"));
    }

    /// The limit is the one a 24-bit file sets: what is under it is written as
    /// the integer 0, what is at it is not.
    #[test]
    fn silence_is_what_a_24_bit_file_holds_as_zero() {
        let held = |x: f32| (f64::from(x) * 8_388_608.0).round() as i32;
        assert_eq!(held(SILENCE * 0.999), 0);
        assert_eq!(held(SILENCE), 1);
        assert_eq!(held(-SILENCE), -1);
    }

    /// A sample that is not a number is not silence, so a pass holding one is
    /// ended by the level rule, with a word, and never taken for quiet.
    #[test]
    fn a_sample_that_is_not_a_number_is_not_silence() {
        let (over, _) = run(1, 0, 0.0, 512, |_, _| f32::NAN);
        assert_eq!(over.ending, Ending::Steady);
    }
}
