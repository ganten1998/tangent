//! **What the plugins with a small set ship, and the one shape it is written
//! in.** The amp, the Analog and the Keys have their own (`amp_presets`,
//! `analog::presets`, `keys::presets`); these are the effects somebody puts on
//! a track, a mix or a send, with a handful of starting points each.
//!
//! Two files hold the sets, `unit_presets_a` and `unit_presets_b`, so that two
//! hands could write them at once. `factory.rs` names each [`Shelf`] in its
//! table and turns it into files, with every knob in them.
//!
//! **A name says the job** ("Bus Glue", "Telephone"), and the line under it
//! says where the preset goes. That is not decoration: a reverb on a send has
//! to be all wet and the same reverb on the track must not be, so the two are
//! two presets and the line is how a person tells them apart.
//!
//! **None of these is where its plugin opens.** A fresh one opens on its own
//! defaults, as it always has.

use crate::factory::Sound;

/// Where in a song a preset is meant to stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// On the track itself: whatever is mixed in stands behind the dry sound.
    Track,
    /// Over several tracks at once, or over the whole song.
    Mix,
    /// On a send, beside the dry sound and not over it: all wet.
    Send,
}

impl Place {
    /// The word its line has to say.
    pub const fn word(self) -> &'static str {
        match self {
            Place::Track => "track",
            Place::Mix => "mix",
            Place::Send => "send",
        }
    }

    /// The group it stands in, one of [`CATEGORIES`], once a person has so
    /// many presets of their own that the menu is grouped.
    pub const fn category(self) -> &'static str {
        CATEGORIES[self as usize]
    }
}

/// The categories of every one of these plugins, in the menu's order: where
/// the preset goes, which is the first thing to know about it.
pub const CATEGORIES: [&str; 3] = ["On a track", "On a mix", "On a send"];

/// One shipped preset.
pub struct UnitPreset {
    pub name: &'static str,
    /// What it is for and where it goes, one line.
    pub about: &'static str,
    pub place: Place,
    /// `(symbol, value)` for the knobs it is about. The rest stand where the
    /// shelf's [`Shelf::rest`] has them.
    pub set: &'static [(&'static str, f32)],
}

/// One plugin's set.
pub struct Shelf {
    pub path: &'static str,
    /// **Every knob of the plugin, and where a preset that says nothing about
    /// it has it.** Written here and not read off the plugin's defaults: a
    /// preset is what it was the day it shipped, whatever a later build makes
    /// a knob's default. A test holds it to every knob there is, so a knob a
    /// later build adds has to be given its place here too.
    pub rest: &'static [(&'static str, f32)],
    pub presets: &'static [UnitPreset],
}

impl Shelf {
    /// Every knob of one preset, in the plugin's own order.
    pub fn values(&self, preset: &UnitPreset) -> Vec<(&'static str, f32)> {
        self.rest
            .iter()
            .map(|(symbol, rest)| {
                let set = preset.set.iter().find(|(s, _)| s == symbol);
                (*symbol, set.map_or(*rest, |(_, v)| *v))
            })
            .collect()
    }

    /// The set as `factory.rs` hands it over. No learned levels, no pedals,
    /// nothing but knobs, and none of them the one a fresh plugin opens on.
    pub fn sounds(&self) -> Vec<Sound> {
        self.presets
            .iter()
            .map(|p| Sound {
                unit: self.path.to_owned(),
                name: p.name,
                category: p.place.category(),
                about: p.about,
                values: self.values(p).into_iter().map(|(s, v)| (s.to_owned(), f64::from(v))).collect(),
                state: Vec::new(),
                start: false,
            })
            .collect()
    }
}
