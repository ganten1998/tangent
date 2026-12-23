//! **A knob walked to where it was put, not jumped there**: the pan, the
//! sends and the master fader, a frame at a time.
//!
//! A channel's fader always slewed (`instrument::glide`). These did not: the
//! engine read them once a chunk and multiplied, which a mouse gets away with
//! because its steps are small and many. A MIDI knob has 128 positions and
//! the window hands them on sixty times a second, so each is a step in the
//! signal and a slow turn is a row of clicks.
//!
//! **Why not the fader's one-pole.** It never arrives. It comes to rest a
//! hair away from the target, and every render that was ever pinned holds
//! the target itself. A straight line of a fixed length ends exactly on it,
//! and a knob that is not moving hands back the very number the engine
//! multiplied by before this file existed, so at rest the sound is bit for
//! bit what it was.

/// **`N` gains that move together**, as one knob makes them: a pan is two,
/// left and right.
///
/// Once a chunk it is told where to be ([`Self::begin`]) and then read at
/// each frame ([`Self::at`]). How the frames fall into chunks does not change
/// what comes out, only which frame a new target is first seen on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct KnobWalk<const N: usize> {
    /// Where it is going, and where it is once `left` is nothing.
    to: [f32; N],
    /// What a frame adds.
    step: [f32; N],
    /// Frames still to walk, counted from the head of this chunk.
    left: u32,
    /// This chunk's frames, which the next one takes off `left`.
    frames: u32,
    /// The chunk it was last begun in, by the engine's count, which is never
    /// nothing.
    chunk: u64,
}

impl<const N: usize> Default for KnobWalk<N> {
    fn default() -> Self {
        Self { to: [0.0; N], step: [0.0; N], left: 0, frames: 0, chunk: 0 }
    }
}

impl<const N: usize> KnobWalk<N> {
    /// Standing at `to` for good: a strip that has no knob of its own.
    pub fn standing(to: [f32; N]) -> Self {
        Self { to, ..Self::default() }
    }

    /// Whether this chunk's figures are in it already. Several passes read
    /// one strip's knobs in a chunk, and they must all read the same line.
    pub fn begun(&self, chunk: u64) -> bool {
        self.chunk == chunk
    }

    /// **Where to be, for a chunk of `frames`**, reached `over` frames from
    /// here if it is not where it was going already.
    ///
    /// It is put there at once, as the engine always did, when there is
    /// nothing to walk from: its first chunk, or one after a chunk it was not
    /// asked in, whose strip was silent. And when `over` is nothing, for a
    /// value that is not a knob's: a curve's, or an export's first frame.
    pub fn begin(&mut self, chunk: u64, frames: usize, to: [f32; N], over: u32) {
        if self.begun(chunk) {
            return;
        }
        let follows = self.chunk != 0 && self.chunk.wrapping_add(1) == chunk;
        self.left = self.left.saturating_sub(self.frames);
        self.frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.chunk = chunk;
        if !follows || over == 0 {
            *self = Self { to, step: [0.0; N], left: 0, ..*self };
            return;
        }
        if (0..N).all(|i| to[i].to_bits() == self.to[i].to_bits()) {
            return;
        }
        let from = self.after(self.left);
        let step: [f32; N] = std::array::from_fn(|i| (to[i] - from[i]) / over as f32);
        let sane = step.iter().all(|s| s.is_finite());
        self.to = to;
        self.step = if sane { step } else { [0.0; N] };
        self.left = if sane { over } else { 0 };
    }

    /// The gains with `left` frames of the walk still to come.
    #[inline(always)]
    fn after(&self, left: u32) -> [f32; N] {
        if left == 0 {
            return self.to;
        }
        std::array::from_fn(|i| self.to[i] - self.step[i] * left as f32)
    }

    /// **The gains at frame `f` of this chunk**. At rest, the target itself,
    /// not a sum that comes to it.
    #[inline(always)]
    pub fn at(&self, f: usize) -> [f32; N] {
        self.after(self.left.saturating_sub(f as u32 + 1))
    }

    /// Whether one number does for the whole chunk, so that a loop can be the
    /// one it always was.
    #[inline(always)]
    pub fn still(&self) -> bool {
        self.left == 0
    }

    /// Whether gain `i` lets anything through in this chunk.
    #[inline(always)]
    pub fn live(&self, i: usize) -> bool {
        self.to[i] != 0.0 || (self.left > 0 && self.step[i] != 0.0)
    }
}

/// **One strip's knobs**: its pan, and what it puts into the band's effects.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct StripWalk {
    /// `[left, right]`, by the equal-power law.
    pub pan: KnobWalk<2>,
    /// `[after the fader, ahead of it]`: `Renderer::fx_send` and
    /// `Renderer::fx_pre_send`.
    pub send: KnobWalk<2>,
}

impl StripWalk {
    /// **A row that hands its signal on as it is**: a folder's own row, whose
    /// pan and send are applied once, over the group.
    pub fn raw() -> Self {
        Self { pan: KnobWalk::standing([1.0; 2]), send: KnobWalk::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line a knob makes from 0.25 to 1.0 over 480 frames, asked for in
    /// chunks of these sizes in turn.
    fn line(chunks: &[usize]) -> Vec<f32> {
        let mut w = KnobWalk::<1>::default();
        w.begin(1, 64, [0.25], 480);
        assert!(w.still() && w.at(0) == [0.25], "the first chunk has nothing to walk from");
        let mut out = Vec::new();
        let mut chunk = 1;
        for n in chunks.iter().cycle() {
            if out.len() >= 1_000 {
                break;
            }
            chunk += 1;
            w.begin(chunk, *n, [1.0], 480);
            out.extend((0..*n).map(|f| w.at(f)[0]));
        }
        out.truncate(1_000);
        out
    }

    /// **A walk takes its whole length, evenly, and ends on the very number
    /// it was given**, whatever sizes the chunks come in.
    ///
    /// Bites: with every chunk counted as 128 frames, chunks of one frame arrived early.
    #[test]
    fn a_knob_arrives_exactly_and_in_even_steps() {
        let whole = line(&[1_000]);
        let step = 0.75 / 480.0;
        assert!((whole[0] - 0.25 - step).abs() < 1.0e-6, "the first frame already moves");
        for (a, b) in whole.iter().zip(&whole[1..480]) {
            assert!((b - a - step).abs() < 1.0e-6, "an uneven step: {a} to {b}");
        }
        assert!(whole[479..].iter().all(|v| v.to_bits() == 1.0f32.to_bits()), "it is not exactly there");
        for sizes in [&[128][..], &[1], &[479, 1, 7], &[480], &[333, 64]] {
            let cut: Vec<_> = line(sizes).iter().map(|v| v.to_bits()).collect();
            assert_eq!(cut, whole.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), "chunks of {sizes:?}");
        }
    }

    /// A target that moves on before the last one was reached is walked to
    /// from where the knob is, not from where it was going.
    ///
    /// Bites: with the line drawn from the old target, it stepped.
    #[test]
    fn a_new_target_on_the_way_starts_from_where_it_is() {
        let mut w = KnobWalk::<2>::default();
        w.begin(1, 128, [0.0, 1.0], 480);
        w.begin(2, 128, [1.0, 0.0], 480);
        let last = w.at(127);
        w.begin(3, 128, [0.0, 1.0], 480);
        let next = w.at(0);
        for (a, b) in last.iter().zip(next) {
            assert!((a - b).abs() < 2.0 / 480.0, "a step from {last:?} to {next:?}");
        }
        assert!(w.live(0) && w.live(1));
    }

    /// Where there is nothing to walk from, or nothing that may be walked,
    /// it is there at once.
    ///
    /// Bites: without asking which chunk came before, it walked over the gap.
    #[test]
    fn it_lands_when_there_is_nothing_to_walk_from() {
        let mut w = KnobWalk::<1>::default();
        w.begin(7, 128, [0.5], 480);
        assert_eq!((w.at(0), w.still()), ([0.5], true));
        // Asked twice in one chunk: the first answer stands.
        w.begin(7, 128, [0.9], 480);
        assert_eq!(w.at(0), [0.5]);
        // Not asked in chunk 8.
        w.begin(9, 128, [0.75], 480);
        assert_eq!(w.at(0), [0.75]);
        // A curve's value, and then the export's head.
        w.begin(10, 128, [0.1], 0);
        assert_eq!((w.at(0), w.still()), ([0.1], true));
        // Neither a number nor the way back from one.
        w.begin(11, 128, [f32::INFINITY], 480);
        assert!(w.still());
        w.begin(12, 128, [0.0], 480);
        assert_eq!((w.at(0), w.still(), w.live(0)), ([0.0], true, false));
    }
}
