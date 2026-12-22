//! **The renderers**: pitch here, and time in [`time`].
//!
//! These are pitch only and frame-preserving: the output has exactly the input's
//! length, every frame outside the plan's regions is the source's own bits
//! (R2). Two backends behind one call, because no head-to-head test of them
//! on SUNG pitch edits exists (DESIGN-INPUTS 3.1):
//!
//! - [`Backend::Psola`]: epoch-synchronous TD-PSOLA (Moulines and
//!   Charpentier 1990) on the voiced frames of each region, marks from
//!   [`epochs`] (a polarity check first, SEDREAMS-style marks from the local
//!   pYIN period, spaced by correlation), the same marks for every channel,
//!   unvoiced frames copied, and a per-region fall back to the vocoder where
//!   the marks fail their consistency check or the shift is further down
//!   than grains reach;
//! - [`Backend::Vocoder`]: a phase vocoder pitch shift with true-envelope
//!   formant preservation ([`envelope`]; Laroche and Dolson 1999, Robel and
//!   Rodet 2005), robust to bad marks, the default if the listening test
//!   ties (D22).
//!
//! The listening test picks the default per material; both must pass the
//! same R-tests.
//!
//! What the two share is [`bend`]: a region cut into its voiced runs, and
//! for each run one curve that says how far the voice has been turned by
//! when. Both backends render from that curve, for every channel at once,
//! and hand back buffers this module fades into the copy of the source. The
//! renders are therefore the same waveform up to how each one makes it, and
//! a run rendered by either ends in step with the source.
//!
//! Time comes after pitch and is a stage of its own, [`time`]: it plays what
//! these made, or the source, from other places and never makes a sound.
//!
//! Ownership: the render lane owns this file and the ones below it. The
//! contract is [`Backend`] and the signature and laws of [`render`]; the
//! submodules' functions are the lane's to reshape.

pub mod bend;
pub mod envelope;
pub mod epochs;
pub mod psola;
mod spectrum;
pub mod time;
pub mod vocoder;

use crate::analysis::Analysis;
use crate::plan::{PitchRegion, Plan};

/// **Which renderer.** The default is the vocoder (D22) until the listening
/// test says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Backend {
    /// Epoch-synchronous TD-PSOLA.
    Psola,
    /// Phase vocoder with true-envelope formant preservation.
    #[default]
    Vocoder,
}

/// **Render a plan's pitch half over a decode.**
///
/// `interleaved` holds `channels` channels at `rate`, the decode `analysis`
/// was made from (`analysis.fits(rate, frames)`). Returns `None` when
/// [`Plan::pitch_is_identity`]: the caller keeps its source `Arc`, which is
/// how R1's pointer identity survives (never return a copy for "no change").
/// Otherwise a buffer of exactly `interleaved.len()` samples: the source's
/// bits outside every region, the shifted audio inside, with no step at a
/// region edge (R4). Unvoiced hops, and hops the plan leaves at zero before
/// and after what it moves, keep the source's bits too.
///
/// Deterministic: identical bits on any machine. It is the patches of every
/// [`region`] laid over a copy, each made from the source and the analysis
/// alone, so a caller that hands the regions out to workers gets the same
/// bits as one that does not (R7).
///
/// A sample that is not finite is heard as silence by everything around it
/// and never spreads; a delta that is not finite counts as zero.
#[must_use]
pub fn render(
    interleaved: &[f32],
    channels: usize,
    rate: u32,
    analysis: &Analysis,
    plan: &Plan,
    backend: Backend,
) -> Option<Vec<f32>> {
    if plan.pitch_is_identity() {
        return None;
    }
    let mut out = interleaved.to_vec();
    let mut renderer = Renderer::new(rate);
    for asked in &plan.pitch {
        for patch in renderer.region(interleaved, channels, analysis, asked, backend) {
            patch.lay(&mut out, channels);
        }
    }
    Some(out)
}

/// **A stretch of finished audio**: interleaved, `(end - start) * channels`
/// samples, already faded into the source at both ends, so laying it is a
/// plain copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Patch {
    pub start: u64,
    pub end: u64,
    pub samples: Vec<f32>,
}

impl Patch {
    /// Copy it into its place in a buffer the length of the source.
    pub fn lay(&self, out: &mut [f32], channels: usize) {
        let at = self.start as usize * channels;
        if let Some(to) = out.get_mut(at..at + self.samples.len()) {
            to.copy_from_slice(&self.samples);
        }
    }
}

/// **What [`render`] writes for one region**, and nothing where the source's
/// bits stay: a patch per voiced run the region changes, in order, none of
/// them overlapping.
///
/// It reads the source and the analysis and no other region, so a host can
/// keep patches by [`region_key`] and lay them in any order, from any
/// thread, over a copy of the source: the result is [`render`]'s to the bit.
/// (Regions that overlap each other are outside the plan's contract; there
/// the later one wins.)
///
/// Nothing is prepared for the whole file: the cost is the region's own,
/// and for PSOLA that of the unbroken voicing it lies in, plus about a
/// millisecond to build the transforms, which a [`Renderer`] kept between
/// calls saves.
#[must_use]
pub fn region(
    interleaved: &[f32],
    channels: usize,
    rate: u32,
    analysis: &Analysis,
    region: &PitchRegion,
    backend: Backend,
) -> Vec<Patch> {
    Renderer::new(rate).region(interleaved, channels, analysis, region, backend)
}

/// **The key of a region's patches**: equal regions on equal backends give
/// equal keys, by the deltas' bit patterns, and anything else almost surely
/// does not. The source, the analysis and [`crate::ALGO`] are the caller's
/// to add, as they are for [`Plan::pitch_sig`].
#[must_use]
pub fn region_key(region: &PitchRegion, backend: Backend) -> u64 {
    let backend = match backend {
        Backend::Psola => 1,
        Backend::Vocoder => 2,
    };
    let head = [backend, region.start, region.end, region.hop0, region.delta_c.len() as u64];
    let deltas = region.delta_c.iter().map(|d| u64::from(d.to_bits()));
    // The FNV-1a-style fold every signature in this crate is made with.
    head.into_iter().chain(deltas).fold(0xcbf2_9ce4_8422_2325, |h: u64, w| (h ^ w).wrapping_mul(0x0000_0100_0000_01b3))
}

/// **What the backends keep between regions**: transforms and windows by
/// size, for one sample rate. It holds nothing of any file, and what it
/// renders does not depend on what it rendered before.
#[derive(Debug)]
pub struct Renderer {
    rate: u32,
    vocoder: vocoder::Vocoder,
}

impl Renderer {
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self { rate, vocoder: vocoder::Vocoder::new(rate) }
    }

    /// [`region`], on the workspace.
    #[must_use]
    pub fn region(
        &mut self,
        interleaved: &[f32],
        channels: usize,
        analysis: &Analysis,
        region: &PitchRegion,
        backend: Backend,
    ) -> Vec<Patch> {
        let frames = interleaved.len().checked_div(channels).unwrap_or(0);
        if frames == 0 || self.rate == 0 {
            return Vec::new();
        }
        let bends = bend::runs(analysis, region, frames as u64);
        // The epochs decide for the whole region: one voice, one renderer.
        let marks: Option<Vec<epochs::Marks>> = match backend {
            Backend::Vocoder => None,
            Backend::Psola => {
                let mid = |n: i64| -> f32 {
                    let Ok(n) = usize::try_from(n) else { return 0.0 };
                    let Some(f) = interleaved.get(n * channels..(n + 1) * channels) else { return 0.0 };
                    f.iter().map(|s| heard(*s)).sum::<f32>() / channels as f32
                };
                bends.iter().map(|b| epochs::around(&mid, self.rate, analysis, b.hop).filter(|m| m.cover(b))).collect()
            }
        };
        bends
            .iter()
            .enumerate()
            .map(|(i, bend)| {
                let made = match &marks {
                    Some(marks) => {
                        let src = Segment::cut(interleaved, channels, bend, psola::margin(&marks[i], bend));
                        psola::shift(&src, &marks[i], bend)
                    }
                    None => {
                        let src = Segment::cut(interleaved, channels, bend, self.vocoder.margin(bend));
                        self.vocoder.shift(&src, bend)
                    }
                };
                fade(interleaved, channels, bend, &made)
            })
            .collect()
    }
}

/// **One rendered run, faded into the source at both ends.**
fn fade(interleaved: &[f32], channels: usize, bend: &bend::Bend, made: &[Vec<f32>]) -> Patch {
    let mut samples = interleaved[bend.start * channels..bend.end * channels].to_vec();
    for (i, frame) in samples.chunks_exact_mut(channels).enumerate() {
        let w = bend.weight(bend.start + i) as f32;
        for (s, chan) in frame.iter_mut().zip(made) {
            let y = chan[i];
            if y.is_finite() {
                let x = heard(*s);
                *s = x + (y - x) * w;
            }
        }
    }
    Patch { start: bend.start as u64, end: bend.end as u64, samples }
}

/// **A stretch of the source, a channel at a time**: what a run reads, with
/// silence past the file's ends and in place of anything not a number.
#[derive(Debug, Clone)]
pub struct Segment {
    /// The source frame the first sample is; below zero before the file.
    pub base: i64,
    pub channels: Vec<Vec<f32>>,
}

/// Samples past this are damage, not sound, and their squares would leave
/// the range of an `f32`.
const LOUDEST: f32 = 1e9;

/// A sample as the renderers hear it.
fn heard(x: f32) -> f32 {
    if x.abs() <= LOUDEST { x } else { 0.0 }
}

impl Segment {
    fn cut(interleaved: &[f32], channels: usize, bend: &bend::Bend, margin: usize) -> Self {
        let base = bend.start as i64 - margin as i64;
        let len = bend.end - bend.start + 2 * margin;
        let frames = interleaved.len() / channels;
        let from = usize::try_from(base).unwrap_or(0);
        let to = (bend.end + margin).min(frames);
        let lead = (from as i64 - base) as usize;
        let channels = (0..channels)
            .map(|c| {
                let mut x = vec![0.0f32; len];
                for (y, f) in x[lead..].iter_mut().zip(interleaved[from * channels..to * channels].chunks_exact(channels)) {
                    *y = heard(f[c]);
                }
                x
            })
            .collect();
        Self { base, channels }
    }
}
