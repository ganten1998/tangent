//! Standalone DSP kernels for the coming plugin suite.
//!
//! Each unit is one insert's whole signal path in a single struct: a
//! `new(sample_rate)`, an in-place `process` over interleaved stereo, and a
//! `clear` — proven by its own tests before anything reaches it from a UI.
//! Nothing in here may assume an engine, a window or a settings file; the
//! hosts that will own these are not written yet, and until they are the
//! units exist to compile and to keep their tests honest. One `pub mod`
//! line per unit, and only that line, so two units landing at once never
//! collide in this file.

pub mod amp;
/// The amp's factory presets, as data; `crate::factory` writes them out.
#[cfg(feature = "recorder")]
pub mod amp_presets;
pub mod bitcrush;
pub(crate) mod cab;
/// Wraps DSP that lives in the recorder-gated `effects` module, so the
/// Minimal build — which has no effects chain to borrow from — skips it.
#[cfg(feature = "recorder")]
pub mod chorus;
pub mod comp;
pub mod convolver;
pub mod denoise;
pub mod drive;
/// Wraps DSP that lives in the recorder-gated `effects` module, so the
/// Minimal build — which has no effects chain to borrow from — skips it.
#[cfg(feature = "recorder")]
pub mod echo;
pub mod eq;
pub(crate) mod halfband;
pub mod hwinsert;
pub mod imager;
/// Runs the arithmetic of the recorder-gated `effects` module, so the
/// Minimal build, which has none, skips it.
#[cfg(feature = "recorder")]
pub mod phaser;
/// The eight settings the phaser ships with.
#[cfg(feature = "recorder")]
pub mod phaser_presets;
/// Wraps DSP that lives in the recorder-gated `effects` module, so the
/// Minimal build — which has no effects chain to borrow from — skips it.
#[cfg(feature = "recorder")]
pub mod plate;
pub mod sampler;
pub(crate) mod spring;
pub mod sweep;
pub mod tape;
pub mod trem;
pub(crate) mod valve;
pub mod wah;
/// Not an insert: the pitch wheel the three built-in instruments share.
pub mod wheel;
