//! **Tangent Melody: a monophonic pitch editor's arithmetic.**
//!
//! Melody is a built-in unit that sits on a track like any insert, does
//! nothing on the audio thread, and switches on an OFFLINE pitch render of
//! that track's clips. Every track that carries one shows in one Melody
//! window: the detected notes and the pitch curve against the song's grid,
//! slice, join, lengthen and shorten, and three macros applied by
//! percentage (pitch centering, pitch correction, rhythm quantization), all
//! reversible because only the parameters are stored and the audio is
//! recomputed from them.
//!
//! This crate is the half of that with no window and no host:
//!
//! - [`analysis`]: pYIN f0 candidates, the voicing HMM, the note HMM, onsets
//!   folded in, and a streaming form for a take that is still growing;
//! - [`shape`]: what a note IS, as a centre plus vibrato plus slow drift;
//! - [`model`]: the user's edits and the per-track macros, and their JSON;
//! - [`scale`]: pitch targets, chromatic or in a key, and key suggestion;
//! - [`plan`]: [`compose`](plan::compose), which turns detection, edits and
//!   macros into a [`Plan`](plan::Plan) of pitch deltas and time anchors;
//! - [`render`]: the pitch renderers (epoch TD-PSOLA and a phase vocoder
//!   with true-envelope formant preservation);
//! - [`sustain`]: a note made to last, for the hand that holds it down;
//! - [`fft`]: the one FFT both of the heavy halves use;
//! - `synth` (tests, or the `synth` feature): a synthetic singer with an
//!   answer key, so every claim above can be tested against ground truth.
//!
//! # Where it sits
//!
//! Below the firewall, beside `tangent-core`: it depends on serde and
//! serde_json and nothing else. `tangent-ui` uses it for view data and the
//! editor's preview; the binary will use it for the host side (the crew,
//! the caches, the `clip_audio` seam). Neither can be reached from here,
//! which is the point: the preview the editor draws and the render the host
//! plays are the same functions, and a function cannot drift from itself.
//! The binary's transient detector reaches the analysis as a slice of onset
//! seconds, because this crate cannot call it.
//!
//! # Units, everywhere in this crate
//!
//! - **Pitch is in cents of MIDI**: `MIDI * 100`, so A4 (MIDI 69, 440 Hz) is
//!   6900.0 and a semitone is 100. See [`cents_of_hz`] and [`hz_of_cents`].
//! - **Time in a clip is SOURCE FRAMES at the analysis rate**: frames of the
//!   decode the analysis was made from ([`analysis::Analysis::rate`]), never
//!   timeline seconds. A split or a loop pass of the same file reads the same
//!   frames, and the host rescales on read when the decode rate differs, the
//!   rule `warp_rate` already follows.
//! - **Curves are sampled every [`HOP_S`]** (5 ms). Hop `h` is centred on
//!   source time `h * HOP_S`, so on source frame `h * HOP_S * rate`, which is
//!   not an integer at 44.1 kHz; the helpers on
//!   [`analysis::Analysis`] do the rounding in one place.
//! - **Timeline (heard) time is seconds**, and it only appears where a grid
//!   does: [`plan::TimeMap`] converts.

pub mod analysis;
#[cfg(any(test, feature = "synth"))]
pub mod clicks;
mod detmath;
pub mod fft;
pub mod model;
pub mod plan;
pub mod render;
pub mod scale;
pub mod shape;
pub mod sustain;
#[cfg(any(test, feature = "synth"))]
pub mod synth;

/// **The algorithm's version.** Part of every render signature, so a change
/// to what the analysis detects or how the renderers sound re-renders every
/// clip that depended on it instead of mixing old and new audio. Bump it
/// with any change a listener could hear or a note list could show, and say
/// so in the release notes: a macro-only clip (no snapshot, see
/// [`model::ClipEdits`]) re-detects after a bump and can sound different.
pub const ALGO: u32 = 1;

/// **The analysis hop**, in seconds: one value of every curve per 5 ms.
pub const HOP_S: f64 = 0.005;

/// Concert pitch: A4, MIDI 69, in hertz. Targets are equal-tempered from it.
pub const A4_HZ: f64 = 440.0;

/// Hertz to cents of MIDI (`MIDI * 100`). Not finite for `hz <= 0`.
#[must_use]
pub fn cents_of_hz(hz: f64) -> f64 {
    6900.0 + 1200.0 * (hz / A4_HZ).log2()
}

/// Cents of MIDI to hertz: the inverse of [`cents_of_hz`].
#[must_use]
pub fn hz_of_cents(cents: f64) -> f64 {
    A4_HZ * ((cents - 6900.0) / 1200.0).exp2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_is_sixty_nine_hundred_cents_and_back() {
        assert!((cents_of_hz(440.0) - 6900.0).abs() < 1e-9);
        assert!((cents_of_hz(880.0) - 8100.0).abs() < 1e-9);
        assert!((hz_of_cents(6000.0) - 261.625_565_300_598_6).abs() < 1e-9);
        for c in [2400.0, 4567.5, 6900.0, 9999.0] {
            assert!((cents_of_hz(hz_of_cents(c)) - c).abs() < 1e-9);
        }
    }
}
