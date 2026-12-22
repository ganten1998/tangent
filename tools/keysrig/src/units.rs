//! The one pitch wheel, reached the way `dx7.rs` reaches the synth: the one
//! true copy of `units/wheel.rs`, by `#[path]`. The DX7 names it as
//! `crate::units::wheel`, and this file is what makes that path exist in the
//! bench crate as well as the app. A file of its own for the reason `dx7.rs`
//! gives.
#![allow(dead_code)]

#[path = "../../../tangent/src/units/wheel.rs"]
pub mod wheel;
