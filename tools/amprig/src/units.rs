//! The amp, what it is made of, and the seven pedals: the one true copy of
//! each, by `#[path]`. They name each other as `super::..`, and this file is
//! what makes those paths exist in the bench as well as in the app. A file of
//! its own for the reason `tools/analogrig/src/units.rs` gives.
#![allow(dead_code)]

#[path = "../../../tangent/src/units/amp.rs"]
pub mod amp;
#[path = "../../../tangent/src/units/amp_presets.rs"]
pub mod amp_presets;
#[path = "../../../tangent/src/units/cab.rs"]
pub mod cab;
#[path = "../../../tangent/src/units/chorus.rs"]
pub mod chorus;
#[path = "../../../tangent/src/units/comp.rs"]
pub mod comp;
#[path = "../../../tangent/src/units/drive.rs"]
pub mod drive;
#[path = "../../../tangent/src/units/echo.rs"]
pub mod echo;
#[path = "../../../tangent/src/units/halfband.rs"]
pub mod halfband;
#[path = "../../../tangent/src/units/plate.rs"]
pub mod plate;
#[path = "../../../tangent/src/units/spring.rs"]
pub mod spring;
#[path = "../../../tangent/src/units/trem.rs"]
pub mod trem;
#[path = "../../../tangent/src/units/valve.rs"]
pub mod valve;
#[path = "../../../tangent/src/units/wah.rs"]
pub mod wah;
