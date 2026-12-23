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
/// The bench the amp's presets are voiced on, out of a file and with no build.
#[cfg(all(test, feature = "recorder"))]
mod amp_bench;
/// Any sound through every one of them, at its own rate.
#[cfg(all(test, feature = "recorder"))]
mod amp_player;
/// The amp's factory presets, as data; `crate::factory` writes them out.
#[cfg(feature = "recorder")]
pub mod amp_presets;
/// What keeps its later presets apart, counted and heard.
#[cfg(all(test, feature = "recorder"))]
mod amp_variety;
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
/// The bench the small sets are voiced on and the law they are held to.
#[cfg(all(test, feature = "recorder"))]
pub(crate) mod preset_rig;
pub mod sampler;
pub(crate) mod spring;
pub mod sweep;
pub mod tape;
pub mod trem;
/// The shape the small plugins' factory presets are written in; the sets are
/// beside it, and `crate::factory` writes them out.
#[cfg(feature = "recorder")]
pub mod unit_presets;
/// The EQ's, the Imager's, the Tape's, the Comp's, the Denoise's, the Drive's.
#[cfg(feature = "recorder")]
pub mod unit_presets_a;
/// The Trem's, the Chorus's, the Echo's, the Plate's, the Wah's, the Bitcrush's.
#[cfg(feature = "recorder")]
pub mod unit_presets_b;
pub(crate) mod valve;
pub mod verb;
/// The Verb's factory presets, as data; `crate::factory` writes them out.
#[cfg(feature = "recorder")]
pub mod verb_presets;
/// Holds the Verb's face to the kernel, in the one crate that sees both.
#[cfg(test)]
mod verb_face;
pub mod wah;
/// Not an insert: the pitch wheel the three built-in instruments share.
pub mod wheel;
