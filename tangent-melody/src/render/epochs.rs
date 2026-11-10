//! **Glottal epochs (pitch marks) for TD-PSOLA.**
//!
//! A polarity check first (every method in the literature assumes positive
//! polarity, F7), then SEDREAMS-style marks (Drugman et al. 2012) with the
//! mean-based signal's window taken from the LOCAL pYIN period, refined at
//! the source rate to the LP-residual peak, with F0-integrated fallback
//! marks where the signal gives none, and a consistency check that tells
//! the renderer where the marks cannot be trusted (R9). REAPER
//! (Apache-2.0) may be read as a reference; nothing GPL.
//!
//! Ownership: the render lane, signatures included.

use crate::analysis::Analysis;

/// **The marks of one decode.**
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    /// Glottal closure instants, fractional source frames, ascending.
    pub at: Vec<f64>,
    /// +1.0 or -1.0: the polarity the marks were found at.
    pub polarity: f32,
    /// Source-frame spans `[start, end)` where the marks pass the
    /// consistency check; PSOLA is used only inside them.
    pub reliable: Vec<(u64, u64)>,
}

/// **Find the marks** in a mono fold of the decode `analysis` describes.
#[expect(clippy::todo, reason = "a lane stub: the render lane fills it and drops this line")]
#[must_use]
pub fn find(_mono: &[f32], _rate: u32, _analysis: &Analysis) -> Marks {
    // MERGE-ME(melody/render): polarity, SEDREAMS mean-based signal with the
    // local pYIN T0 window, residual-peak refinement, fallback marks, and the
    // reliability spans. An inverted copy must give the same marks within
    // 0.1 ms (F7); jitter <= 2x the f0 track's on the synth's chest,
    // falsetto and creaky voices (R9, against `synth::Truth::epochs`).
    todo!()
}
