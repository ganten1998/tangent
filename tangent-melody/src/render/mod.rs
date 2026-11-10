//! **The pitch renderers.**
//!
//! Pitch only and frame-preserving: the output has exactly the input's
//! length, every frame outside the plan's regions is the source's own bits
//! (R2), and time edits are not this module's business (the host's warp
//! renders them after this stage). Two backends behind one call, because no
//! head-to-head test of them on SUNG pitch edits exists (DESIGN-INPUTS 3.1):
//!
//! - [`Backend::Psola`]: epoch-synchronous TD-PSOLA (Moulines and
//!   Charpentier 1990) on the voiced frames of each region, marks from
//!   [`epochs`] (a polarity check first, SEDREAMS-style marks from the local
//!   pYIN period, refined at the source rate), the same marks for every
//!   channel, unvoiced frames copied, 2-3 period crossfades on a mark at
//!   region edges, and a per-region fall back to the vocoder where the
//!   marks fail their consistency check;
//! - [`Backend::Vocoder`]: a phase vocoder pitch shift with true-envelope
//!   formant preservation ([`envelope`]; Laroche and Dolson 1999, Robel and
//!   Rodet 2005), robust to bad marks, the default if the listening test
//!   ties (D22).
//!
//! The listening test picks the default per material; both must pass the
//! same R-tests.
//!
//! Ownership: the render lane owns this file and the four below it. The
//! contract is [`Backend`] and the signature and laws of [`render`]; the
//! submodules' functions are the lane's to reshape.

pub mod envelope;
pub mod epochs;
pub mod psola;
pub mod vocoder;

use crate::analysis::Analysis;
use crate::plan::Plan;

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
/// region edge (R4). Deterministic: identical bits on any machine, and for
/// any worker count if the lane parallelises regions (R7).
#[expect(clippy::todo, reason = "a lane stub: the render lane fills it and drops this line")]
#[must_use]
pub fn render(
    _interleaved: &[f32],
    _channels: usize,
    _rate: u32,
    _analysis: &Analysis,
    _plan: &Plan,
    _backend: Backend,
) -> Option<Vec<f32>> {
    // MERGE-ME(melody/render): None for an identity pitch plan; otherwise
    // copy the source, fold a mid for the marks (Psola), and per region and
    // channel render the delta curve (linear between hops) into the copy,
    // crossfading at the region's edges. Psola falls back to the vocoder per
    // region where `epochs` reports the marks unreliable.
    todo!()
}
