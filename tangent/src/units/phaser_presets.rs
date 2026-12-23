//! **The phaser's factory presets**: eight settings, two of each of the things
//! a phaser is reached for.
//!
//! **The first is the one a fresh phaser opens on**: a slow sweep of two
//! notches with a little feedback, which is the panel's own defaults
//! ([`PhaserParams::default`]). `factory::TABLES` names it, and a test there
//! holds the two together.
//!
//! They are as far apart as the dials go, because one phaser on every sound is
//! one sound. Slow or quick is the first thing a hand looks for, so it is what
//! the menu is ordered by; then how many notches there are and how hard they
//! ring; then whether the two sides go together.
//!
//! **A name is a place or a thing that goes by.** Never a player, a record or
//! anybody's product: the line under it says what it is for.

use super::phaser::PhaserParams;

/// The menu's categories, in the order it has them.
pub const CATEGORIES: [&str; 4] = ["Slow", "Deep", "Quick", "Wide"];

/// The preset a fresh phaser is on.
pub const START: &str = "Tide Table";

/// One shipped setting: every dial of it, so that a later build's defaults
/// move none of them.
pub struct Factory {
    pub name: &'static str,
    /// Its group in the menu, one of [`CATEGORIES`].
    pub category: &'static str,
    pub about: &'static str,
    pub dials: PhaserParams,
}

const TWO: f32 = 0.0;
const FOUR: f32 = 1.0 / 3.0;
const SIX: f32 = 2.0 / 3.0;
const EIGHT: f32 = 1.0;

pub const FACTORY: [Factory; 8] = [
    // Once round in three and a half seconds: a bar at a ballad's pace, so a
    // chord opens and shuts once while it lasts.
    Factory {
        name: START,
        category: "Slow",
        about: "two notches and a little ring, once round in a slow bar: under a clean chord that hangs",
        dials: PhaserParams { rate: 0.34, depth: 0.45, feedback: 0.30, stages: FOUR, stereo: 0.0, mix: 1.0 },
    },
    // One notch has nothing beside it to beat against, and with no loop it
    // has no voice of its own: the sound only ever leans.
    Factory {
        name: "Low Cloud",
        category: "Slow",
        about: "one soft notch that takes seven seconds: for a verse that should not seem to have anything on it",
        dials: PhaserParams { rate: 0.21, depth: 0.32, feedback: 0.10, stages: TWO, stereo: 0.0, mix: 0.85 },
    },
    // A drive fills the spectrum with something for three notches to cut, and
    // the loop puts a peak between each pair of them.
    Factory {
        name: "Overpass",
        category: "Deep",
        about: "three notches that ring, going by slowly: after a drive, for whole chords held down",
        dials: PhaserParams { rate: 0.27, depth: 0.62, feedback: 0.62, stages: SIX, stereo: 0.0, mix: 1.0 },
    },
    // Everything the unit has, and ten seconds to hear it in. A little apart
    // at the two sides, or the ring sits in the middle of the head.
    Factory {
        name: "Night Ferry",
        category: "Deep",
        about: "all eight stages, all the way up and nearly howling: for one chord, or a drone, left alone",
        dials: PhaserParams { rate: 0.14, depth: 1.0, feedback: 0.90, stages: EIGHT, stereo: 0.25, mix: 1.0 },
    },
    // So little travel that no notch is heard going anywhere.
    Factory {
        name: "Venetian Blinds",
        category: "Quick",
        about: "fast and shallow, a shimmer and not a sweep: for chords broken up high on the neck",
        dials: PhaserParams { rate: 0.87, depth: 0.14, feedback: 0.12, stages: FOUR, stereo: 0.0, mix: 0.75 },
    },
    // Once round in a beat at seventy-two, so sixteenths each land on
    // another place of it.
    Factory {
        name: "Escalator",
        category: "Quick",
        about: "once round a beat, with a bite to it: for a muted line of sixteenths that needs a voice",
        dials: PhaserParams { rate: 0.625, depth: 0.36, feedback: 0.55, stages: FOUR, stereo: 0.0, mix: 1.0 },
    },
    // Half a turn apart is as wide as it goes; little feedback, because a
    // long reverb after it holds on to whatever rings.
    Factory {
        name: "Two Harbours",
        category: "Wide",
        about: "one side rises while the other falls, slowly: in stereo, with a long space behind it",
        dials: PhaserParams { rate: 0.25, depth: 0.58, feedback: 0.22, stages: FOUR, stereo: 1.0, mix: 1.0 },
    },
    // The speed of a rotating speaker at its fast setting, a quarter turn
    // between the ears.
    Factory {
        name: "Revolving Door",
        category: "Wide",
        about: "quick and a quarter turn apart, so it goes round your head: for held chords, or an organ part",
        dials: PhaserParams { rate: 0.94, depth: 0.42, feedback: 0.0, stages: TWO, stereo: 0.5, mix: 0.9 },
    },
];
