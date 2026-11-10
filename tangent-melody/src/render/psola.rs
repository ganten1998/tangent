//! **Epoch-synchronous TD-PSOLA**, pitch only (Moulines and Charpentier
//! 1990): two-period Hann grains centred on the analysis marks, laid at
//! synthesis marks spaced by the shifted period, each grain taken from the
//! nearest analysis mark so the length is kept. Implemented from the paper;
//! the `tdpsola` crate is MPL and is not read.
//!
//! Ownership: the render lane, signatures included.

use crate::analysis::Analysis;
use crate::plan::PitchRegion;

use super::epochs::Marks;

/// **Shift one region of one channel** into `out` (the same length as
/// `chan`, already holding the source copy).
#[expect(clippy::todo, reason = "a lane stub: the render lane fills it and drops this line")]
pub fn shift_region(
    _chan: &[f32],
    _rate: u32,
    _marks: &Marks,
    _analysis: &Analysis,
    _region: &PitchRegion,
    _out: &mut [f32],
) {
    // MERGE-ME(melody/render): synthesis marks from the delta curve, grain
    // overlap-add on voiced frames, unvoiced frames left as copied, 2-3
    // period crossfades on a mark at the region's edges.
    todo!()
}
