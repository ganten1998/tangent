//! **Phase vocoder pitch shift with formant preservation.**
//!
//! Time-varying shift by a peak-locked phase vocoder (Laroche and Dolson
//! 1999) and resampling, with the spectral envelope measured by
//! [`super::envelope`] before the shift and restored after it, so a sung
//! vowel keeps its formants (R5). The in-tree peak-locked vocoder
//! (`tangent/src/stretch.rs`) is the shape to follow; Signalsmith Stretch
//! (MIT) may be read as a reference. Rubber Band, SoundTouch and Bungee
//! (GPL) are not read.
//!
//! Ownership: the render lane, signatures included.

use crate::analysis::Analysis;
use crate::plan::PitchRegion;

/// **Shift one region of one channel** into `out` (the same length as
/// `chan`, already holding the source copy).
#[expect(clippy::todo, reason = "a lane stub: the render lane fills it and drops this line")]
pub fn shift_region(
    _chan: &[f32],
    _rate: u32,
    _analysis: &Analysis,
    _region: &PitchRegion,
    _out: &mut [f32],
) {
    // MERGE-ME(melody/render): STFT over the region plus margins, per-frame
    // ratio from the delta curve, peak-locked phase propagation, envelope
    // divide / shift / multiply, overlap-add, crossfade at the edges.
    todo!()
}
