//! The factory presets: thirty sounds over the ten instruments, in the words
//! of the panel.
//!
//! **One theme over all of them**: the keyboards of records made by session
//! players in the 1970s and 80s, Japanese city pop and AOR, Brazilian
//! popular song and American AOR. What those keyboards do is narrow and
//! precise. The tine piano is either bright, with a bell over the note, or
//! low by its pickup and barking, and it comps short; the suitcase throbs;
//! the clav is muted nearly to a click; the grand is hard-hammered and small
//! in a chorus, and soft and close in a bossa. Each preset is one of those,
//! voiced with the knobs the instrument already has.
//!
//! **What a preset holds.** A sound, a name, a line about it, and the knobs
//! that differ from the sound as it ships, by the panel's names for them.
//! [`Factory::knobs`] fills in the rest: a preset is a whole sound and not
//! an edit to whatever the knobs held. On disk a knob is its position
//! (`knob0` to `knob7`), as every Keys preset spells it, so rewording a name
//! moves no file.
//!
//! **Where they go.** The host writes them as ordinary preset files into
//! `Presets/Tangent Keys/`, once each by name (`crate::shipped`). The menu
//! lists the presets of the sound that is chosen and no other's, so every
//! sound has at least two: a sound whose menu was empty would look as if
//! none had come.
//!
//! **Voiced on the bench, not by ear.** `keysrig presets` plays each one the
//! part it was made for (`crate::audition`) and prints how loud it is, where
//! its weight sits, how it speaks and rings, and how far it is from the
//! sound as it ships. An instrument without a volume knob is balanced by its
//! voicing: the tests at the foot hold every sound's presets within 3 dB of
//! one another and of the sound itself, on one part. Whether a name fits is
//! the owner's to say. None is anybody else's: no maker, player, song or
//! record is named here or in a line.

use super::{Patch, MAX_PARAMS};

/// **The menu's categories, in the order it has them**: the amp's six, since
/// what a keyboard does through one is said in the same words. Written out
/// here because the bench builds this folder without the units; a test in
/// `factory.rs` holds the two lists together.
pub const CATEGORIES: [&str; 6] = ["Clean", "Driven", "Warm/Classic", "Ambient", "Modulated", "Experimental"];

/// One shipped sound.
pub struct Factory {
    pub patch: Patch,
    pub name: &'static str,
    /// Its group in the menu, one of [`CATEGORIES`].
    pub category: &'static str,
    pub about: &'static str,
    /// `(knob, value)` for every knob that is not where the sound ships it,
    /// by the name the panel prints.
    pub set: &'static [(&'static str, f32)],
}

impl Factory {
    /// The sound's place in [`Patch::ALL`], which is how a preset's file
    /// names it.
    pub fn slot(&self) -> usize {
        Patch::ALL.iter().position(|p| *p == self.patch).unwrap_or(0)
    }

    /// Every knob of the sound, in the order it stores them.
    pub fn knobs(&self) -> [f32; MAX_PARAMS] {
        let mut out = self.patch.defaults();
        for (slot, spec) in out.iter_mut().zip(self.patch.params()) {
            if let Some((_, v)) = self.set.iter().find(|(name, _)| *name == spec.name) {
                *slot = *v;
            }
        }
        out
    }
}

/// **The thirty.** Six on the dry tine piano and four on the suitcase, four
/// and three on the two grands, three on the electric grand, and two on each
/// of the clavs, the reed pianos and the guitar.
pub const FACTORY: [Factory; 30] = [
    // ── the tine piano, dry ──
    Factory {
        patch: Patch::EpMk1,
        name: "Bright Avenue",
        category: "Clean",
        about: "hard tips and a clear bell over every note: the polished one, for a ballad's verse",
        set: &[("Voicing", 0.85), ("Bell", 0.86), ("Bark", 0.3), ("Decay", 0.6), ("Width", 0.85)],
    },
    Factory {
        patch: Patch::EpMk1,
        name: "Basement Session",
        category: "Warm/Classic",
        about: "no bell, no width, the tines close to the pickup: warm when touched, barking when leaned on",
        set: &[("Bell", 0.0), ("Bark", 1.0), ("Decay", 0.3), ("Tonebar", 0.85), ("Release", 0.65), ("Width", 0.0)],
    },
    Factory {
        patch: Patch::EpMk1,
        name: "Glass Terrace",
        category: "Clean",
        about: "nearly all bell, long and wide: the glassy electric piano of the eighties",
        set: &[("Voicing", 1.0), ("Bell", 0.95), ("Bark", 0.05), ("Chime", 0.7), ("Decay", 0.8), ("Width", 1.0)],
    },
    Factory {
        patch: Patch::EpMk1,
        name: "Last Set",
        category: "Warm/Classic",
        about: "soft tips, tines well back from the pickup: round, sleepy chords for after midnight",
        set: &[("Voicing", 0.0), ("Bell", 0.0), ("Bark", 0.0), ("Decay", 0.6), ("Release", 0.7)],
    },
    Factory {
        patch: Patch::EpMk1,
        name: "Quick Hands",
        category: "Clean",
        about: "dry and quick off the key: tight sixteenth-note comping that leaves the bass its room",
        set: &[("Voicing", 0.8), ("Bell", 0.6), ("Bark", 0.75), ("Decay", 0.05), ("Release", 0.1), ("Width", 0.3)],
    },
    Factory {
        patch: Patch::EpMk1,
        name: "Paper Lantern",
        category: "Ambient",
        about: "the tonebar turned up: long notes beat slowly by themselves, so leave them room",
        set: &[("Tonebar", 0.95), ("Decay", 0.75), ("Bell", 0.65), ("Bark", 0.4), ("Width", 0.9)],
    },
    // ── the tine piano through its amp ──
    Factory {
        patch: Patch::EpSuitcase,
        name: "Night Harbour",
        category: "Modulated",
        about: "the two speakers trading every chord, deep and wide: hold it and let it move",
        set: &[("Voicing", 0.2), ("Bell", 0.3), ("Bark", 0.3), ("Tremolo", 0.9), ("Decay", 0.75), ("Width", 1.0)],
    },
    Factory {
        patch: Patch::EpSuitcase,
        name: "Motorway at Dusk",
        category: "Modulated",
        about: "a bright bell and only a little throb: verses that keep moving",
        set: &[("Voicing", 0.85), ("Bell", 0.95), ("Bark", 0.35), ("Tremolo", 0.25), ("Decay", 0.6)],
    },
    Factory {
        patch: Patch::EpSuitcase,
        name: "Velvet Booth",
        category: "Warm/Classic",
        about: "no bell, soft tips, a steady throb: dark chords under a low voice",
        set: &[("Voicing", 0.0), ("Bell", 0.0), ("Bark", 0.0), ("Tremolo", 0.5), ("Release", 0.7)],
    },
    Factory {
        patch: Patch::EpSuitcase,
        name: "House Band",
        category: "Driven",
        about: "the amp worked hard: bark on the accents, short notes, the throb filling the gaps",
        set: &[("Voicing", 0.7), ("Bark", 1.0), ("Tremolo", 0.5), ("Decay", 0.25), ("Release", 0.3), ("Width", 0.5)],
    },
    // ── the intimate grand ──
    Factory {
        patch: Patch::Piano1,
        name: "Sunday Veranda",
        category: "Warm/Classic",
        about: "soft felt, short strings, close and small: bossa comping behind a quiet voice",
        set: &[("Voicing", 0.2), ("Decay", 0.42), ("Brilliance", 0.3), ("Width", 0.3), ("Unison", 0.3), ("Soundboard", 0.6)],
    },
    Factory {
        patch: Patch::Piano1,
        name: "Evening Rain",
        category: "Ambient",
        about: "long strings, warm felt and the whole body speaking: slow chords, played alone",
        set: &[("Voicing", 0.3), ("Decay", 0.75), ("Soundboard", 0.7), ("Unison", 0.3), ("Release", 0.65)],
    },
    Factory {
        patch: Patch::Piano1,
        name: "Dry Room",
        category: "Clean",
        about: "bright felt and damped strings, narrow, no room round it: sits in a full mix without spreading",
        set: &[("Voicing", 0.9), ("Decay", 0.3), ("Brilliance", 0.7), ("Width", 0.1), ("Soundboard", 0.0)],
    },
    Factory {
        patch: Patch::Piano1,
        name: "Corner Piano",
        category: "Warm/Classic",
        about: "strings drifted apart in every course: the piano in the corner of the bar, for a samba",
        set: &[("Voicing", 0.7), ("Unison", 1.0), ("Stretch", 1.0), ("Decay", 0.35), ("Brilliance", 0.7), ("Width", 0.3)],
    },
    // ── the concert grand ──
    Factory {
        patch: Patch::Piano2,
        name: "Front Row",
        category: "Clean",
        about: "hard hammers and a quick top: eighth-note chords bright enough to cut through a whole band",
        set: &[("Voicing", 1.0), ("Brilliance", 0.75), ("Decay", 0.45), ("Width", 0.75), ("Unison", 0.6)],
    },
    Factory {
        patch: Patch::Piano2,
        name: "Hotel Ballroom",
        category: "Ambient",
        about: "long, wide and deep: the pedalled introduction, before the strings come in",
        set: &[("Voicing", 0.4), ("Decay", 0.75), ("Soundboard", 0.8), ("Width", 1.0), ("Brilliance", 0.6)],
    },
    Factory {
        patch: Patch::Piano2,
        name: "Far Balcony",
        category: "Ambient",
        about: "dark felt, wide and deep in its own soundboard: a grand heard from the back of the hall",
        set: &[("Voicing", 0.0), ("Brilliance", 0.1), ("Decay", 0.6), ("Soundboard", 1.0), ("Width", 1.0)],
    },
    // ── the clav ──
    Factory {
        patch: Patch::Clav,
        name: "Tight Alley",
        category: "Clean",
        about: "the damper pad pushed in, fresh hard tips: short and dry, all rhythm",
        set: &[("Voicing", 0.9), ("Mute", 0.8), ("Tone", 0.9), ("Release", 0.25), ("Snap", 0.3)],
    },
    Factory {
        patch: Patch::Clav,
        name: "Neon Stairs",
        category: "Clean",
        about: "one coil against the other: thin, nasal and bright, for the gaps the guitar leaves",
        set: &[("Voicing", 0.7), ("Pickup", 1.0), ("Tone", 1.0), ("Snap", 0.65), ("Mute", 0.2)],
    },
    // ── the clav through its filter ──
    Factory {
        patch: Patch::ClavWah,
        name: "Loose Talk",
        category: "Modulated",
        about: "the filter opens on every accent: a clav that answers the singer",
        set: &[("Voicing", 0.75), ("Wah", 0.62), ("Mute", 0.35), ("Decay", 0.4), ("Snap", 0.4)],
    },
    Factory {
        patch: Patch::ClavWah,
        name: "Half Open",
        category: "Modulated",
        about: "the filter sits low and moves only when you dig in: round and vocal, behind the beat",
        set: &[("Voicing", 0.35), ("Pickup", 0.0), ("Wah", 0.57), ("Decay", 0.6)],
    },
    // ── the reed piano ──
    Factory {
        patch: Patch::Wurli200,
        name: "Practice Room",
        category: "Warm/Classic",
        about: "soft hammer, long reeds, no amp: hollow quarter-note chords under a singer",
        set: &[("Voicing", 0.0), ("Growl", 0.0), ("Thump", 0.0), ("Decay", 0.8), ("Release", 0.7), ("Width", 0.5)],
    },
    Factory {
        patch: Patch::Wurli200,
        name: "Loading Dock",
        category: "Driven",
        about: "packed hammers and quick reeds with a little throb: it barks and lets go",
        set: &[("Voicing", 1.0), ("Growl", 1.0), ("Thump", 0.85), ("Decay", 0.15), ("Release", 0.25), ("Tremolo", 0.25)],
    },
    // ── the reed piano through its amp ──
    Factory {
        patch: Patch::Wurli140,
        name: "Low Lamp",
        category: "Modulated",
        about: "the amp's throb turned well up, the hammer soft: slow songs, one light on",
        set: &[("Voicing", 0.0), ("Growl", 0.1), ("Tremolo", 1.0), ("Decay", 0.85), ("Release", 0.7), ("Width", 0.8)],
    },
    Factory {
        patch: Patch::Wurli140,
        name: "Gravel Lot",
        category: "Driven",
        about: "hard hammers into the amp and barely a throb: a shuffle with grit on it",
        set: &[("Voicing", 1.0), ("Growl", 1.0), ("Tremolo", 0.1), ("Decay", 0.2), ("Thump", 0.8), ("Release", 0.3)],
    },
    // ── the electric grand ──
    Factory {
        patch: Patch::ElectricGrand,
        name: "Upper Tier",
        category: "Ambient",
        about: "long strings, a slow shimmer, octaves under the pedal: the ballad that fills a stadium",
        set: &[("Voicing", 0.6), ("Decay", 0.8), ("Unison", 0.8), ("Width", 1.0), ("Brilliance", 0.65)],
    },
    Factory {
        patch: Patch::ElectricGrand,
        name: "Chrome Rail",
        category: "Clean",
        about: "lacquered hammers on short, stiff strings: hard and bright, halfway to a guitar",
        set: &[("Voicing", 1.0), ("Decay", 0.3), ("Brilliance", 0.9), ("Unison", 0.15), ("Stretch", 0.8), ("Width", 0.5)],
    },
    Factory {
        patch: Patch::ElectricGrand,
        name: "Slow Ferry",
        category: "Warm/Classic",
        about: "soft hammers, the pickups at their roundest: a stage piano that has calmed down",
        set: &[("Voicing", 0.0), ("Decay", 0.7), ("Brilliance", 0.1), ("Pickup", 0.0), ("Unison", 0.65)],
    },
    // ── the nylon guitar ──
    Factory {
        patch: Patch::Guitar,
        name: "Kitchen Table",
        category: "Clean",
        about: "close and dry, a little nail on the string: thumb and fingers in a small room",
        set: &[("Voicing", 0.75), ("Body", 0.1), ("Width", 0.2), ("Decay", 0.25), ("Position", 0.45), ("Strings", 0.0)],
    },
    Factory {
        patch: Patch::Guitar,
        name: "Open Courtyard",
        category: "Ambient",
        about: "fingertips over the soundhole, the open strings ringing on: slow chords with air round them",
        set: &[("Voicing", 0.3), ("Body", 0.75), ("Width", 1.0), ("Decay", 0.7), ("Position", 0.65), ("Strings", 1.0), ("Release", 0.75)],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audition::{apart_db, loudness, part, peak, picture, Ev, Phrase, BLOCK, KEYS_COMMON, KEYS_PARTS, RATE};
    use crate::keys::Keys;

    /// A phrase through a sound with its knobs at `knobs`.
    fn play(patch: Patch, knobs: &[f32; MAX_PARAMS], phrase: Phrase) -> Vec<f32> {
        let mut synth = Keys::new(RATE);
        synth.set_patch(patch);
        for (i, v) in knobs.iter().enumerate() {
            synth.set_param(i, *v);
        }
        phrase.score().render(|events, block| {
            for (_, ev) in events {
                match *ev {
                    Ev::On(p, v) => synth.note_on(p, f32::from(v) / 127.0),
                    Ev::Off(p) => synth.note_off(p),
                    Ev::Pedal(down) => synth.set_pedal(down),
                }
            }
            synth.render(block, BLOCK, 2);
        })
    }

    /// **Every preset is spelled in the panel's own words**: knobs its sound
    /// has, each once, on the dial and away from where the sound ships it
    /// (a knob named at its default says something was meant that is not
    /// there). Names of their own, short enough for the menu, one part each
    /// to be judged on, and nobody else's name in a name or a line. And
    /// every sound has at least two, the electric pianos and the grands
    /// more, because the menu lists one sound's at a time.
    #[test]
    fn the_factory_turns_real_knobs_and_reaches_every_sound() {
        let mut names: Vec<&str> = FACTORY.iter().map(|f| f.name).collect();
        let played: Vec<&str> = KEYS_PARTS.iter().map(|(n, _)| *n).collect();
        for f in &FACTORY {
            assert!(played.contains(&f.name), "{} has no part to be judged on", f.name);
            assert!(!f.set.is_empty(), "{} is the sound as it ships", f.name);
            for (i, (knob, v)) in f.set.iter().enumerate() {
                let spec = f.patch.params().iter().find(|s| s.name == *knob);
                let spec = spec.unwrap_or_else(|| panic!("{}: {:?} has no knob called {knob}", f.name, f.patch));
                assert!((0.0..=1.0).contains(v), "{}: {knob} = {v} is off the dial", f.name);
                assert!((v - spec.default).abs() > 0.01, "{}: {knob} is named and not moved", f.name);
                assert!(f.set[..i].iter().all(|(k, _)| k != knob), "{} sets {knob} twice", f.name);
            }
            assert!(f.name.chars().count() <= 24, "{} is too long for the menu", f.name);
            assert!(!f.about.is_empty(), "{} says nothing about itself", f.name);
            assert!(f.about.chars().count() <= 100, "{}: its line is longer than a hover should be", f.name);
            assert!(!f.about.contains('\u{2014}'), "{}: a long dash in its line", f.name);
            for word in ["Rhodes", "Fender", "Wurli", "Hohner", "Clavinet", "Yamaha", "Steinway", "Dyno", "CP-"] {
                let said = f.name.contains(word) || f.about.contains(word);
                assert!(!said, "{} wears a maker's name", f.name);
            }
        }
        for patch in Patch::ALL {
            let n = FACTORY.iter().filter(|f| f.patch == patch).count();
            let least = match patch {
                Patch::Piano1 | Patch::Piano2 | Patch::EpMk1 | Patch::EpSuitcase | Patch::ElectricGrand => 3,
                _ => 2,
            };
            assert!(n >= least, "{patch:?} has {n}");
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), FACTORY.len(), "a name repeats");
        assert_eq!(played.len(), FACTORY.len(), "a part belongs to no preset");
    }

    /// **Stepping down one sound's presets is a change of tone and not of
    /// level.** Every preset of a sound, and the sound as it ships, on one
    /// part: all within 3 dB by the desk's own loudness, and no two of them
    /// within 2.5 dB of each other in tone, ring and motion
    /// (`audition::apart_db`; an ear tells one). There is no volume knob to
    /// do the first with, so it is the voicing's to keep. And each preset on
    /// the part it was made for speaks, stays finite and stays under full
    /// scale.
    ///
    /// Measured: the widest sound is the clav, 2.6 dB, and the nearest pair
    /// Basement Session and EP Mk.1 as it ships, 3.0 dB apart. Seen to fail
    /// with Tight Alley's Mute at 1: "Clav: 4.6 dB from Tight Alley to Neon
    /// Stairs".
    #[test]
    fn a_sounds_presets_are_level_with_each_other_and_none_is_another() {
        let sound = |slot: usize| {
            let patch = Patch::ALL[slot];
            let mut bad = Vec::new();
            let mut set = vec![("as it ships", play(patch, &patch.defaults(), KEYS_COMMON[slot]))];
            for f in FACTORY.iter().filter(|f| f.patch == patch) {
                set.push((f.name, play(patch, &f.knobs(), KEYS_COMMON[slot])));
                let own = play(patch, &f.knobs(), part(&KEYS_PARTS, f.name).expect("a part"));
                let top = peak(&own);
                if !own.iter().all(|v| v.is_finite()) || !(0.125..1.0).contains(&top) {
                    bad.push(format!("{} peaks at {top:.2} on its own part", f.name));
                }
            }
            let mut levels: Vec<(f32, &str)> = set.iter().map(|(n, x)| (loudness(x), *n)).collect();
            levels.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (low, high) = (levels[0], levels[levels.len() - 1]);
            println!("{patch:?}: {:.1} dB from {} to {}", high.0 - low.0, low.1, high.1);
            if high.0 - low.0 > 3.0 {
                bad.push(format!("{patch:?}: {:.1} dB from {} to {}", high.0 - low.0, low.1, high.1));
            }
            let pictures: Vec<_> = set.iter().map(|(n, x)| (*n, picture(x))).collect();
            for (i, (name, x)) in pictures.iter().enumerate() {
                for (other, y) in &pictures[..i] {
                    let d = apart_db(x, y);
                    if d < 2.5 {
                        bad.push(format!("{patch:?}: {name} is {d:.1} dB from {other}"));
                    }
                }
            }
            bad
        };
        let bad: Vec<String> = std::thread::scope(|scope| {
            let sound = &sound;
            let hands: Vec<_> = (0..Patch::ALL.len()).map(|slot| scope.spawn(move || sound(slot))).collect();
            hands.into_iter().flat_map(|h| h.join().expect("a sound")).collect()
        });
        assert!(bad.is_empty(), "the presets:\n  {}", bad.join("\n  "));
    }

    /// **The reed pianos' Reed knob is a knob, and its own.** On their
    /// comping part each quarter turn is a step an ear tells, the travel is
    /// worth several of any other tone knob's, the level does not follow it,
    /// and no setting of the three knobs beside it comes near either of its
    /// ends. Measured: 14.6 and 17.0 dB from end to end by the measure
    /// the presets are held apart with, 3.2 to 8.5 a quarter turn, the
    /// loudness within 0.5 dB, and the nearest of the others, Voicing at 1,
    /// 7 % of the way to the top. Seen to fail on the knob as it was: 0.0 dB.
    #[test]
    fn the_reed_knob_is_heard_and_is_no_other_knob() {
        let bad: Vec<String> = std::thread::scope(|scope| {
            let hands: Vec<_> = [Patch::Wurli200, Patch::Wurli140]
                .into_iter()
                .map(|patch| {
                    scope.spawn(move || {
                        let slot = Patch::ALL.iter().position(|p| *p == patch).expect("a slot");
                        let at = |knob: &str, v: f32| {
                            let mut k = patch.defaults();
                            k[patch.params().iter().position(|s| s.name == knob).expect("a knob")] = v;
                            play(patch, &k, KEYS_COMMON[slot])
                        };
                        let mut bad = Vec::new();
                        let travel: Vec<Vec<f32>> = [0.0, 0.25, 0.5, 0.75, 1.0].iter().map(|v| at("Reed", *v)).collect();
                        let seen: Vec<_> = travel.iter().map(|x| picture(x)).collect();
                        let steps: Vec<f32> = seen.windows(2).map(|w| apart_db(&w[0], &w[1])).collect();
                        let loud: Vec<f32> = travel.iter().map(|x| loudness(x)).collect();
                        let whole = apart_db(&seen[0], &seen[4]);
                        println!("{patch:?}: {whole:.1} dB end to end, by quarters {steps:.1?}, loudness {loud:.1?}");
                        if whole < 8.0 || steps.iter().any(|s| *s < 2.5) {
                            bad.push(format!("{patch:?}: Reed moves {whole:.1} dB, {steps:.1?}"));
                        }
                        let spread = loud.iter().fold(f32::MIN, |m, v| m.max(*v)) - loud.iter().fold(f32::MAX, |m, v| m.min(*v));
                        if spread > 1.5 {
                            bad.push(format!("{patch:?}: {spread:.1} dB of loudness across Reed"));
                        }
                        for other in ["Voicing", "Growl", "Thump"] {
                            for v in [0.0, 1.0] {
                                let x = picture(&at(other, v));
                                for (end, mine) in [(0, &seen[0]), (1, &seen[4])] {
                                    let (near, home) = (apart_db(&x, mine), apart_db(&seen[2], mine));
                                    if near < 0.85 * home {
                                        bad.push(format!("{patch:?}: {other} at {v} is {near:.1} dB from Reed at {end}, the sound as it ships {home:.1}"));
                                    }
                                }
                            }
                        }
                        bad
                    })
                })
                .collect();
            hands.into_iter().flat_map(|h| h.join().expect("a sound")).collect()
        });
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
