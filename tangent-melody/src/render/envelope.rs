//! **The true spectral envelope** (Robel and Rodet 2005): the cepstrally
//! smoothed log spectrum, iterated so the envelope rests on the harmonic
//! peaks instead of averaging through the valleys between them. What lets
//! the vocoder move the harmonics and leave the formants where they were.
//!
//! Ownership: the render lane, signatures included.

use crate::fft::Fft;

/// **The true envelope of one frame's log magnitude** (`log_mag` holds
/// bins `0..=n / 2` of an `fft.size()`-point transform, natural log), with
/// cepstral `order` (about `rate / (2 * f0)`), written to `out` (the same
/// length as `log_mag`).
#[expect(clippy::todo, reason = "a lane stub: the render lane fills it and drops this line")]
pub fn true_envelope(_fft: &Fft, _log_mag: &[f32], _order: usize, _out: &mut [f32]) {
    // MERGE-ME(melody/render): iterate cepstral lifter + max(log_mag, env)
    // until the envelope sits on the peaks (a few iterations, a tolerance in
    // dB), using the crate FFT.
    todo!()
}
