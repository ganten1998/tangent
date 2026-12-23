//! **What a pass writes**: its files, the watch that says where they end, and
//! the wave of each. Every road goes through here, the full speed export, the
//! realtime one, a track's freeze and the tests' own twin of them, so the rule
//! in [`crate::tail`] is asked in one place and every file of one pass is cut
//! in one place.
//!
//! The mix and the stems are given in the same call and in the same number of
//! frames. Anything that would leave a hole in a file (a write that failed, a
//! stem with no column in the tap, stems that fell behind the mix) fails the
//! pass aloud: see [`PassFiles::failed`].

use crate::desk_plan::Slot;
use crate::desktop::{any_sound, StemWriter};
use crate::instrument::Engine;
use crate::tail::{Over, TailWatch};
use tangent_record::wav::WavWriter;
use tangent_ui::ports::EXPORT_PEAKS;

/// The most frames one pull renders.
const BLOCK: usize = 1024;

/// **A wave drawn as it is heard, of a length nobody knows until the end**:
/// (min, max) cells of so many frames each, twice as many frames whenever they
/// run out, and [`columns`](Self::columns) for a picture of any length. Min and
/// max rather than a mean: a peak that only exists for two samples is exactly
/// what somebody watching an export is looking for.
#[derive(Debug, Clone)]
pub struct Wave {
    cells: Vec<(f32, f32)>,
    per: u64,
    at: u64,
}

impl Wave {
    /// Eight cells a column, so the picture is as sharp after the length has
    /// doubled three times.
    const CELLS: usize = EXPORT_PEAKS * 8;

    /// For a sound of about `frames` frames.
    pub fn new(frames: u64) -> Self {
        Self { cells: Vec::with_capacity(Self::CELLS), per: frames.div_ceil(Self::CELLS as u64).max(1), at: 0 }
    }

    pub fn push(&mut self, samples: &[f32], channels: usize) {
        for frame in samples.chunks(channels.max(1)) {
            let mut cell = (self.at / self.per) as usize;
            if cell >= Self::CELLS {
                self.per *= 2;
                self.cells = self
                    .cells
                    .chunks(2)
                    .map(|two| two.iter().fold(two[0], |m, c| (m.0.min(c.0), m.1.max(c.1))))
                    .collect();
                cell = (self.at / self.per) as usize;
            }
            if cell >= self.cells.len() {
                self.cells.resize(cell + 1, (0.0, 0.0));
            }
            for &v in frame {
                self.cells[cell].0 = self.cells[cell].0.min(v);
                self.cells[cell].1 = self.cells[cell].1.max(v);
            }
            self.at += 1;
        }
    }

    /// [`EXPORT_PEAKS`] columns of a picture `total` frames long, empty where
    /// nothing has been heard. Filled by place, so a cell that spans two
    /// columns fills both.
    pub fn columns(&self, total: u64) -> Vec<(f32, f32)> {
        let mut out = vec![(0.0f32, 0.0f32); EXPORT_PEAKS];
        let (cols, total) = (EXPORT_PEAKS as u64, total.max(1));
        for (i, cell) in self.cells.iter().enumerate() {
            let from = i as u64 * self.per;
            let to = (from + self.per).min(self.at).max(from + 1);
            // To the last column any of it reaches into: a render shorter than
            // the picture is wide has many to a frame.
            let (a, b) = (from * cols / total, (to * cols).div_ceil(total) - 1);
            for c in &mut out[a.min(cols - 1) as usize..=b.min(cols - 1) as usize] {
                *c = (c.0.min(cell.0), c.1.max(cell.1));
            }
        }
        out
    }
}

/// **The live engine's tap for a realtime pass**: the master first in each
/// frame and the armed lanes after it, from the first chunk that rolls from
/// the locate `from` names. `own` are the slots that take a folder's own row
/// (`desktop::arm_stem_tap_own`, the offline road's door to the same tap).
pub fn arm_live(e: &Engine, slots: &[Slot], own: &[Slot], dry: bool, from: u64) {
    e.arm_pass(slots, own, crate::instrument::PassTap { master: true, from });
    e.set_stems_dry(dry && !slots.is_empty());
}

/// A realtime pass is over, however it ended: the song is stopped, and the
/// desk is the live desk again. The level falls first, so the song cannot run
/// on in the moment it has no END.
pub fn end_live(e: &Engine) {
    e.set_rolling(false);
    e.set_song_end(None);
    e.set_whole_tail(None);
}

/// The files of one pass, fed until they are over.
pub struct PassFiles {
    master: Option<(std::path::PathBuf, WavWriter)>,
    stems: Vec<StemWriter>,
    mono: bool,
    watch: TailWatch,
    /// The mix's wave, drawn whether or not the mix is written, and one for
    /// each stem in their order.
    mix_wave: Wave,
    waves: Vec<Wave>,
    /// A freeze's stem drops its latency lead off the front: whether it does,
    /// and the frames left of it once the first block has said how many.
    drops_lead: bool,
    lead: Option<u64>,
    fold: Vec<f32>,
    block: Vec<f32>,
    tapped: Vec<f32>,
    failed: Option<String>,
    /// What the pass has to say whatever becomes of its tail.
    word: Option<String>,
    /// What it has to say if the audio was more than the computer could do.
    too_much: Option<String>,
}

impl PassFiles {
    /// `watch` watches the master first, when there is one, and then the stems
    /// in their order ([`PassFiles::count`]).
    pub fn new(
        master: Option<(std::path::PathBuf, WavWriter)>,
        stems: Vec<StemWriter>,
        mono: bool,
        watch: TailWatch,
    ) -> Self {
        let long = watch.end();
        Self {
            waves: vec![Wave::new(long); stems.len()],
            mix_wave: Wave::new(long),
            master,
            stems,
            mono,
            watch,
            drops_lead: false,
            lead: None,
            fold: Vec::new(),
            block: Vec::new(),
            tapped: Vec::new(),
            failed: None,
            word: None,
            too_much: None,
        }
    }

    /// With something to say when it is over ([`said`](Self::said)).
    pub fn with_word(mut self, word: Option<String>) -> Self {
        self.word = word;
        self
    }

    /// With what to say besides when audio was lost, if there is a reason the
    /// desk's own playback does not have (`thaw::Thaw::too_much`).
    pub fn with_limit(mut self, too_much: Option<String>) -> Self {
        self.too_much = too_much;
        self
    }

    /// How many files a pass writes.
    pub fn count(master: bool, stems: usize) -> usize {
        usize::from(master) + stems
    }

    /// A freeze's: its one stem begins where the song does, so the render's
    /// latency lead goes off its front (`Engine::offline_stem_lead`).
    pub fn without_lead(mut self) -> Self {
        self.drops_lead = true;
        self
    }

    /// **Render the next block and write it.** `false` once there is nothing
    /// left to render: the pass is over, or it failed.
    pub fn pull(&mut self, e: &mut Engine) -> bool {
        let n = (self.watch.room() as usize).min(BLOCK);
        if n == 0 || self.failed.is_some() {
            return false;
        }
        let mut block = std::mem::take(&mut self.block);
        block.clear();
        block.resize(n * 2, 0.0);
        e.render_offline(&mut block);
        let mut tapped = std::mem::take(&mut self.tapped);
        tapped.clear();
        if !self.stems.is_empty() {
            e.drain_stems(&mut tapped);
        }
        if e.one_shots_playing() {
            self.watch.plays_to(self.watch.at() + n as u64);
        }
        self.feed(e, &mut block, &tapped);
        self.block = block;
        self.tapped = tapped;
        !self.done()
    }

    /// **Take what a live engine's tap holds** (`Engine::arm_pass` with the
    /// master's pair first in each frame), in as many pieces as the watch asks
    /// for. What was played after the pass was over is let go, and so is what
    /// was lost after it. A pass that was still listening when the ring ran
    /// full is not whole, and fails.
    pub fn take_tap(&mut self, e: &mut Engine) {
        if self.done() {
            return;
        }
        let mut tapped = std::mem::take(&mut self.tapped);
        tapped.clear();
        e.drain_stems(&mut tapped);
        let wide = e.stem_frame_width().max(2);
        // Both read after the frames they speak of, and counted in them: the
        // window may come round long after a frame was played, so what plays
        // now is no word on it.
        self.watch.plays_to(e.one_shots_to());
        let whole = e.stem_lost_at().unwrap_or(u64::MAX);
        let mut block = std::mem::take(&mut self.block);
        let mut rest = &tapped[..];
        while !rest.is_empty() && !self.done() {
            let left = whole.saturating_sub(self.watch.at()).min(BLOCK as u64);
            let n = (self.watch.room().min(left) as usize).min(rest.len() / wide);
            if n == 0 {
                break;
            }
            let (now, after) = rest.split_at(n * wide);
            block.clear();
            block.extend(now.chunks_exact(wide).flat_map(|f| [f[0], f[1]]));
            self.feed(e, &mut block, now);
            rest = after;
        }
        self.block = block;
        self.tapped = tapped;
        if !self.done() && self.watch.at() >= whole {
            let lost = "the export could not keep up with the audio, and some of it is missing";
            self.fail(self.too_much.as_ref().map_or_else(|| lost.to_owned(), |why| format!("{lost}. {why}.")));
        }
    }

    /// One block: `mix` in stereo, and as many frames of the tap.
    fn feed(&mut self, e: &Engine, mix: &mut [f32], tapped: &[f32]) {
        let n = mix.len() / 2;
        let wide = e.stem_frame_width().max(2);
        if !self.stems.is_empty() && tapped.len() / wide != n {
            return self.fail("the stems fell behind the mix");
        }
        // The lead goes off the front of everything a freeze is told, so the
        // watch counts the file's own frames.
        let drop = if self.drops_lead {
            let lead = self.stems.first().map_or(0, |s| u64::from(e.offline_stem_lead(s.lane)));
            let left = *self.lead.get_or_insert(lead);
            let drop = left.min(n as u64);
            self.lead = Some(left - drop);
            drop as usize
        } else {
            0
        };
        let per = if self.mono { 1 } else { 2 };
        let written = n - drop;
        let mut fold = std::mem::take(&mut self.fold);
        let mut wrong = None;
        self.watch.fade(&mut mix[drop * 2..], 2);
        self.mix_wave.push(&mix[drop * 2..], 2);
        let mut file = 0;
        if let Some((_, w)) = self.master.as_mut() {
            fold.clear();
            if self.mono {
                fold.extend(mix[drop * 2..].chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5));
            } else {
                fold.extend_from_slice(&mix[drop * 2..]);
            }
            wrong = wrong.or(w.write_interleaved(&fold).err().map(|e| e.to_string()));
            self.watch.hear(file, &fold, per);
            file += 1;
        }
        for (s, wave) in self.stems.iter_mut().zip(&mut self.waves) {
            // The lane's own column of the tap, which was armed for the stems
            // this pass writes and no others.
            let Some(col) = e.stem_column(Slot(s.lane as u32)) else {
                wrong = wrong.or(Some("a stem's track was not being listened to".to_owned()));
                break;
            };
            fold.clear();
            for f in tapped.chunks_exact(wide).skip(drop) {
                let (l, r) = (f[col * 2], f[col * 2 + 1]);
                if self.mono {
                    fold.push((l + r) * 0.5);
                } else {
                    fold.extend([l, r]);
                }
            }
            self.watch.fade(&mut fold, per);
            s.loud |= any_sound(&fold);
            wave.push(&fold, per);
            wrong = wrong.or(s.writer.write_interleaved(&fold).err().map(|e| e.to_string()));
            self.watch.hear(file, &fold, per);
            file += 1;
        }
        self.fold = fold;
        self.watch.advance(written as u64);
        if let Some(why) = wrong {
            self.fail(why);
        } else if self.watch.over().is_some() {
            self.cut();
        }
    }

    /// Every file to the pass's one length.
    fn cut(&mut self) {
        let Some(over) = self.watch.over() else { return };
        let master = self.master.iter_mut().map(|(_, w)| w);
        let mut wrong = None;
        for w in master.chain(self.stems.iter_mut().map(|s| &mut s.writer)) {
            wrong = wrong.or(w.cut(over.keep, over.len).err());
        }
        if let Some(e) = wrong {
            self.fail(e.to_string());
        }
    }

    fn fail(&mut self, why: impl Into<String>) {
        self.failed.get_or_insert(why.into());
    }

    /// The person ended the pass here: what there is, is what there is.
    pub fn stop(&mut self) {
        if !self.done() {
            self.watch.stop();
            self.cut();
        }
    }

    /// How the pass came out, once it is over.
    pub fn over(&self) -> Option<Over> {
        self.watch.over()
    }

    /// **What the receipt says of the pass**, when it has anything to say: how
    /// it ended, if not of itself, and what it was given to say.
    pub fn said(&self) -> Option<String> {
        let said: Vec<String> = self.over().and_then(|o| o.said()).into_iter().chain(self.word.clone()).collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// **Why the pass cannot be kept**: something is missing from its files.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Nothing more is to be rendered.
    pub fn done(&self) -> bool {
        self.failed.is_some() || self.watch.over().is_some()
    }

    /// How far the bar is: full from the END on, however long the tail.
    pub fn fraction(&self) -> f32 {
        (self.watch.at() as f64 / self.watch.end().max(1) as f64).min(1.0) as f32
    }

    /// Seconds of tail so far, once the pass is past its END.
    pub fn ringing_s(&self) -> Option<f64> {
        self.watch.ringing_s()
    }

    /// **The waves as they stand**, the mix's and each stem's, over a picture
    /// that ends at the END until the pass is past it and where the pass is
    /// from there on, so the playhead stands at the right of what is drawn.
    pub fn waves(&self) -> (Vec<(f32, f32)>, Vec<Vec<(f32, f32)>>) {
        let total = self.watch.end().max(self.watch.at());
        (self.mix_wave.columns(total), self.waves.iter().map(|w| w.columns(total)).collect())
    }

    pub fn has_master(&self) -> bool {
        self.master.is_some()
    }

    /// The files, to be closed.
    pub fn into_files(self) -> (Option<(std::path::PathBuf, WavWriter)>, Vec<StemWriter>) {
        (self.master, self.stems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A block lands in the columns of its place in the render**, min and max
    /// over every channel, a cell that spans two columns in both, and nothing
    /// where nothing was heard.
    #[test]
    fn a_wave_is_drawn_by_its_place_in_the_render() {
        let cols = EXPORT_PEAKS as u64;
        let mut w = Wave::new(cols * 4);
        // Four frames a column: nothing for ten columns, then one stereo peak.
        w.push(&vec![0.0; 40 * 2], 2);
        w.push(&[0.9, -0.1, 0.0, -0.7], 2);
        let drawn = w.columns(cols * 4);
        assert_eq!(drawn[10], (-0.7, 0.9));
        assert!(drawn.iter().enumerate().all(|(i, c)| i == 10 || *c == (0.0, 0.0)));
        // A render shorter than the picture is wide leaves no gap in it.
        let mut w = Wave::new(48);
        w.push(&[0.5; 48], 1);
        assert!(w.columns(48).iter().all(|c| *c == (0.0, 0.5)));
        // Half heard is half drawn.
        let drawn = w.columns(96);
        assert_eq!(drawn[EXPORT_PEAKS / 2 - 1], (0.0, 0.5));
        assert_eq!(drawn[EXPORT_PEAKS / 2], (0.0, 0.0));
    }

    /// **A wave that goes on past the length it was made for keeps every peak
    /// in its place**: the picture closes up and nothing falls off its right
    /// end. Red with the columns clamped to the length that was expected.
    #[test]
    fn a_wave_that_outgrows_its_picture_keeps_every_peak_in_place() {
        let mut w = Wave::new(1_000);
        for t in 0..40_000u64 {
            w.push(&[if t % 10_000 == 5_000 { 1.0 } else { 0.0 }], 1);
        }
        let drawn = w.columns(40_000);
        for (i, c) in drawn.iter().enumerate() {
            let want = (0..4).any(|k| (i as i64 - ((k * 10_000 + 5_000) * EXPORT_PEAKS / 40_000) as i64).abs() <= 0);
            let near = (0..4).any(|k| (i as i64 - ((k * 10_000 + 5_000) * EXPORT_PEAKS / 40_000) as i64).abs() <= 1);
            assert!(!want || c.1 == 1.0, "a peak is not at its place, column {i}");
            assert!(near || c.1 == 0.0, "a peak stands where nothing sounded, column {i}");
        }
    }
}
