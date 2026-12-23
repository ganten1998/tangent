//! **What the Trem, the Chorus, the Echo, the Plate, the Wah and the Bitcrush
//! ship**: the starting points a person steps through with the arrows. The
//! shape they are written in, and the other half of the sets, are in
//! `unit_presets` and `unit_presets_a`.
//!
//! **All of them are for the track itself, and none for a send.** The Chorus,
//! the Echo and the Plate add what they make to the dry sound and never take
//! the dry sound away: all the way up, their Mix is the dry at full strength
//! with as much again beside it. So no place of that knob is the "all wet" a
//! send wants, and no line here says one is. What Mix does here is say how far
//! behind the note the echo or the plate stands.
//!
//! **The five that are also pedals** (all but the Bitcrush) list these same
//! presets in the window a pedal opens over the amp, because a pedal is the
//! same plugin in another place. The board an amp arrives with has them at
//! their own defaults, all the way up, and goes on doing so.
//!
//! Voiced on the takes in `preset_rig` and held to its law by the tests at the
//! foot, with one more test for each thing a line promises: how fast it sways,
//! what is left of it in one speaker, when the repeats are gone.

use crate::builtin_fx::{BITCRUSH_PATH, CHORUS_PATH, ECHO_PATH, PLATE_PATH, TREM_PATH, WAH_PATH};
use crate::units::unit_presets::{Place, Shelf, UnitPreset};

/// **The Tremolo.** It only ever takes away and has no knob to give back, so a
/// deep one is a quieter track: the three that go deep are 4 to 5 dB down on
/// the dry sound, and the other three stay inside the 3 dB the rest keep to.
pub static TREM: Shelf = Shelf {
    path: TREM_PATH,
    rest: &[("speed", 0.35), ("depth", 0.6), ("stereo", 0.0)],
    presets: &[
        UnitPreset {
            name: "Slow Sway",
            about: "on a track of held chords: slow and not deep, it breathes and nobody counts it",
            place: Place::Track,
            set: &[("speed", 0.08), ("depth", 0.45)],
        },
        UnitPreset {
            name: "Surf Pulse",
            about: "on a guitar track: deep and even, five times a second, for a chord left to ring",
            place: Place::Track,
            set: &[("speed", 0.54), ("depth", 0.65)],
        },
        UnitPreset {
            name: "Side to Side",
            about: "on a keys track: one side goes down as the other comes up, and the two together hold still",
            place: Place::Track,
            set: &[("speed", 0.13), ("depth", 0.52), ("stereo", 1.0)],
        },
        UnitPreset {
            name: "Round the Room",
            about: "on a pad track: the two sides a quarter turn apart, as slow as it goes",
            place: Place::Track,
            set: &[("speed", 0.0), ("depth", 0.55), ("stereo", 0.5)],
        },
        UnitPreset {
            name: "Fast Flutter",
            about: "on a track of single notes: a quick shiver on the ones that are held",
            place: Place::Track,
            set: &[("speed", 0.88), ("depth", 0.62)],
        },
        UnitPreset {
            name: "Hard Chop",
            about: "on a track with one long chord: as deep as it goes, four times a second, and quieter for it",
            place: Place::Track,
            set: &[("speed", 0.34), ("depth", 1.0)],
        },
    ],
};

/// **The Chorus.** Width is at one end or the other in all of them. All the way
/// up, the two sides get the same copy in opposite polarity: as wide as it can
/// be, and gone when they are summed, so what one speaker is left with is the
/// note as it was. At nothing both sides get the same. Half way the right side
/// has no copy at all and the track leans, which is no starting point; and a
/// bass leans 2 dB with it all the way up, so the bass's stands in the middle.
pub static CHORUS: Shelf = Shelf {
    path: CHORUS_PATH,
    rest: &[("rate", 0.28), ("depth", 0.55), ("width", 0.85), ("tone", 0.45), ("mix", 1.0)],
    presets: &[
        UnitPreset {
            name: "Barely There",
            about: "on any track: the note a little thicker, the same in one speaker as in two",
            place: Place::Track,
            set: &[("rate", 0.12), ("depth", 0.2), ("width", 0.0), ("tone", 0.6), ("mix", 0.4)],
        },
        UnitPreset {
            name: "Wide Clean",
            about: "on a clean guitar track: slow, bright and wide, the picking still in the middle",
            place: Place::Track,
            set: &[("rate", 0.15), ("depth", 0.5), ("width", 1.0), ("tone", 0.85), ("mix", 0.7)],
        },
        UnitPreset {
            name: "Doubled Voice",
            about: "on a vocal track: a second singer out at the sides, well under the first",
            place: Place::Track,
            set: &[("rate", 0.22), ("depth", 0.7), ("width", 1.0), ("tone", 0.6), ("mix", 0.5)],
        },
        UnitPreset {
            name: "Singing Bass",
            about: "on a bass track: dark, slow and in the middle, for long notes high on the neck",
            place: Place::Track,
            set: &[("rate", 0.1), ("depth", 0.6), ("width", 0.0), ("tone", 0.2), ("mix", 0.6)],
        },
        UnitPreset {
            name: "Slow Swirl",
            about: "on a track of long chords: one turn in five seconds, as wide as it goes",
            place: Place::Track,
            set: &[("rate", 0.026), ("depth", 1.0), ("width", 1.0), ("tone", 0.4), ("mix", 0.8)],
        },
        UnitPreset {
            name: "Seasick",
            about: "on a track that should not stand still: fast, deep and out of tune on purpose",
            place: Place::Track,
            set: &[("rate", 0.74), ("depth", 1.0), ("width", 0.0), ("tone", 0.4), ("mix", 0.8)],
        },
    ],
};

/// **The Echo.** It runs free of the song's tempo, so the one that names a time
/// names the tempo it is for. Near Runaway's Feedback is as far up as it goes
/// with the bottom of the repeats still dying: the tape puts back a little
/// under 100 Hz on each pass, and from about 0.68 that part grows by itself
/// after the rest has gone.
pub static ECHO: Shelf = Shelf {
    path: ECHO_PATH,
    rest: &[("time", 0.645_634), ("feedback", 0.42), ("tone", 0.55), ("mix", 1.0)],
    presets: &[
        UnitPreset {
            name: "Quick Double",
            about: "on a track that sounds thin: one copy right behind it, too close to hear as an echo",
            place: Place::Track,
            set: &[("time", 0.039), ("feedback", 0.0), ("tone", 0.9), ("mix", 0.45)],
        },
        UnitPreset {
            name: "Slap",
            about: "on a vocal or a guitar track: one short repeat off the back wall, and then nothing",
            place: Place::Track,
            set: &[("time", 0.332), ("feedback", 0.08), ("tone", 0.8), ("mix", 0.4)],
        },
        UnitPreset {
            name: "Dotted Line",
            about: "on a track of eighths at 120: repeats a dotted eighth behind; turn Time for another tempo",
            place: Place::Track,
            set: &[("feedback", 0.36), ("tone", 0.6), ("mix", 0.45)],
        },
        UnitPreset {
            name: "Long Trail",
            about: "on a lead track: slow repeats that fill the gap after a phrase and stay under it",
            place: Place::Track,
            set: &[("time", 0.766), ("feedback", 0.55), ("tone", 0.5), ("mix", 0.35)],
        },
        UnitPreset {
            name: "Dark Repeats",
            about: "on a track with bright picking: each repeat duller than the last, so none is in the way",
            place: Place::Track,
            set: &[("time", 0.692), ("feedback", 0.48), ("tone", 0.05), ("mix", 0.55)],
        },
        UnitPreset {
            name: "Near Runaway",
            about: "on a track with room to spare: repeats that hang on for ten seconds, a hair from staying for good",
            place: Place::Track,
            set: &[("time", 0.613), ("feedback", 0.64), ("tone", 0.35), ("mix", 0.35)],
        },
    ],
};

/// **The Plate.** No knob here says how bright it is, so no preset is called
/// bright or dark. What there is to choose is how long, how late, how wide and
/// how far behind.
pub static PLATE: Shelf = Shelf {
    path: PLATE_PATH,
    rest: &[("decay", 0.34), ("predelay", 0.0), ("width", 0.8), ("mix", 1.0)],
    presets: &[
        UnitPreset {
            name: "Vocal Plate",
            about: "on a vocal track: two seconds, a breath behind the word and well under it",
            place: Place::Track,
            set: &[("decay", 0.3), ("predelay", 0.25), ("width", 1.0), ("mix", 0.5)],
        },
        UnitPreset {
            name: "Snare Plate",
            about: "on a drum track: straight off the stroke, and gone before the next backbeat",
            place: Place::Track,
            set: &[("decay", 0.13), ("width", 1.0), ("mix", 0.7)],
        },
        UnitPreset {
            name: "Short and Close",
            about: "on a dry track: half a second round the note, more a place than a reverb",
            place: Place::Track,
            set: &[("decay", 0.0), ("width", 1.0), ("mix", 0.6)],
        },
        UnitPreset {
            name: "Long Tail",
            about: "on a track of slow chords: four and a half seconds, each one ringing into the next",
            place: Place::Track,
            set: &[("decay", 0.8), ("predelay", 0.1), ("width", 1.0), ("mix", 0.55)],
        },
        UnitPreset {
            name: "Late Plate",
            about: "on a lead track: a tenth of a second of nothing first, so the note stays in front",
            place: Place::Track,
            set: &[("decay", 0.38), ("predelay", 0.73), ("width", 1.0), ("mix", 0.55)],
        },
        UnitPreset {
            name: "One Pickup",
            about: "on a track that wants an old plate: all in the middle, the same in one speaker as in two",
            place: Place::Track,
            set: &[("decay", 0.3), ("width", 0.0), ("mix", 0.45)],
        },
    ],
};

/// **The Wah.** It opens with how loud the track is, and from about -15 dBFS it
/// stands open: a loud, even part holds it there, and what moves is the start
/// and the end of each note. How fast it opens and shuts is not a knob, so no
/// preset is called slow.
pub static WAH: Shelf = Shelf {
    path: WAH_PATH,
    rest: &[("sens", 0.55), ("base", 0.5), ("q", 0.5), ("mix", 1.0)],
    presets: &[
        UnitPreset {
            name: "Funk Pick",
            about: "on a guitar track: opens as hard as you pick, for sixteenths that talk back",
            place: Place::Track,
            set: &[("sens", 0.9), ("base", 0.4), ("q", 0.55), ("mix", 0.8)],
        },
        UnitPreset {
            name: "Low Vowel",
            about: "on a lead track: it says \"oh\" and not \"wah\", low and round",
            place: Place::Track,
            set: &[("sens", 0.3), ("base", 0.28), ("q", 0.4), ("mix", 0.8)],
        },
        UnitPreset {
            name: "Bass Quack",
            about: "on a bass track: a note opens it and the gap shuts it, with half the bass left as it is",
            place: Place::Track,
            set: &[("sens", 0.85), ("base", 0.12), ("q", 0.65), ("mix", 0.5)],
        },
        UnitPreset {
            name: "Parked Filter",
            about: "on a track that wants a narrower place: it hardly moves, a nose and not a sweep",
            place: Place::Track,
            set: &[("sens", 0.0), ("base", 0.8), ("q", 0.45), ("mix", 0.7)],
        },
        UnitPreset {
            name: "Drum Talk",
            about: "on a drum track: every stroke opens it wide, with the kit still there behind",
            place: Place::Track,
            set: &[("sens", 1.0), ("base", 0.4), ("q", 0.7), ("mix", 0.45)],
        },
    ],
};

/// **The Bitcrusher.** Output takes back what Drive puts in, so that each is as
/// loud as the track was. Old Broadcast is the one with dither, whose hiss goes
/// on over silence, at -51 dBFS; its line says so.
pub static BITCRUSH: Shelf = Shelf {
    path: BITCRUSH_PATH,
    rest: &[("bits", 0.304_347_83), ("rate", 0.75), ("drive", 0.5), ("mix", 1.0), ("output", 0.5), ("dither", 0.0), ("aa", 0.0)],
    presets: &[
        UnitPreset {
            name: "Twelve Bit Kit",
            about: "on a drum track: twelve bits at 22 kHz, an old sampler and nothing more",
            place: Place::Track,
            set: &[("bits", 0.4783), ("rate", 0.8581)],
        },
        UnitPreset {
            name: "Eight Bit Game",
            about: "on a keys track: eight bits at 8 kHz with nothing smoothed, a ring over every note",
            place: Place::Track,
            set: &[("rate", 0.6731)],
        },
        UnitPreset {
            name: "Slow Clock",
            about: "on a track of single notes: every bit there and the clock too slow, so other notes come up",
            place: Place::Track,
            set: &[("bits", 1.0), ("rate", 0.4941), ("mix", 0.7)],
        },
        UnitPreset {
            name: "Dirty Half",
            about: "on a drum track: half the kit as it is and half of it broken",
            place: Place::Track,
            set: &[("bits", 0.087), ("rate", 0.5466), ("drive", 0.625), ("mix", 0.5), ("output", 0.427)],
        },
        UnitPreset {
            name: "Old Broadcast",
            about: "on a vocal track: dull and hissing, a voice from far off; the hiss is there in the gaps too",
            place: Place::Track,
            set: &[("bits", 0.2609), ("rate", 0.6206), ("drive", 0.6875), ("output", 0.3125), ("dither", 1.0), ("aa", 1.0)],
        },
        UnitPreset {
            name: "Gravel Bass",
            about: "on a bass track: a rough edge on top and the note untouched below",
            place: Place::Track,
            set: &[("bits", 0.1739), ("rate", 0.5466), ("drive", 0.6875), ("mix", 0.25), ("output", 0.432)],
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audition::{db, RATE};
    use crate::builtin_fx::{describe, spec_for};
    use crate::units::preset_rig::{by_ear, hear, octaves, Law, Take};
    use crate::units::wah::{Wah, WahParams};
    use tangent_melody::synth::Lcg;

    /// What each set answers for. All of them are told apart by ear, that is
    /// by tone, ring and motion with the level taken out; the Echo, the Plate
    /// and the Bitcrusher on the drums, where there is a gap to ring in and a
    /// top to fold.
    static LAWS: [Law; 6] = [
        Law {
            shelf: &TREM,
            parts: &[
                ("Slow Sway", Take::Guitar),
                ("Surf Pulse", Take::Guitar),
                ("Side to Side", Take::Piano),
                ("Round the Room", Take::Pad),
                ("Fast Flutter", Take::Lead),
                ("Hard Chop", Take::Pad),
            ],
            // Deep, on a plugin that has no level of its own to give back.
            meant: &[("Surf Pulse", -5.0, -3.0), ("Fast Flutter", -6.0, -4.0), ("Hard Chop", -5.0, -3.0)],
            common: Take::Pad,
            apart: by_ear,
            least: 2.5,
        },
        Law {
            shelf: &CHORUS,
            parts: &[
                ("Barely There", Take::Voice),
                ("Wide Clean", Take::Guitar),
                ("Doubled Voice", Take::Voice),
                ("Singing Bass", Take::Bass),
                ("Slow Swirl", Take::Pad),
                ("Seasick", Take::Guitar),
            ],
            meant: &[],
            common: Take::Guitar,
            apart: by_ear,
            least: 2.5,
        },
        Law {
            shelf: &ECHO,
            parts: &[
                ("Quick Double", Take::Voice),
                ("Slap", Take::Voice),
                ("Dotted Line", Take::Lead),
                ("Long Trail", Take::Lead),
                ("Dark Repeats", Take::Guitar),
                ("Near Runaway", Take::Lead),
            ],
            meant: &[],
            common: Take::Drums,
            apart: by_ear,
            least: 2.5,
        },
        Law {
            shelf: &PLATE,
            parts: &[
                ("Vocal Plate", Take::Voice),
                ("Snare Plate", Take::Drums),
                ("Short and Close", Take::Guitar),
                ("Long Tail", Take::Pad),
                ("Late Plate", Take::Lead),
                ("One Pickup", Take::Voice),
            ],
            meant: &[],
            common: Take::Drums,
            apart: by_ear,
            least: 2.5,
        },
        Law {
            shelf: &WAH,
            parts: &[
                ("Funk Pick", Take::Guitar),
                ("Low Vowel", Take::Lead),
                ("Bass Quack", Take::Bass),
                ("Parked Filter", Take::Guitar),
                ("Drum Talk", Take::Drums),
            ],
            meant: &[],
            common: Take::Guitar,
            apart: by_ear,
            least: 2.5,
        },
        Law {
            shelf: &BITCRUSH,
            parts: &[
                ("Twelve Bit Kit", Take::Drums),
                ("Eight Bit Game", Take::Piano),
                ("Slow Clock", Take::Guitar),
                ("Dirty Half", Take::Drums),
                ("Old Broadcast", Take::Voice),
                ("Gravel Bass", Take::Bass),
            ],
            meant: &[],
            common: Take::Drums,
            apart: by_ear,
            least: 2.5,
        },
    ];

    /// Seen to fail with Quick Double put down as one for a send, its line and
    /// its Mix as they are.
    #[test]
    fn the_six_sets_are_spelled_in_their_panels_words() {
        LAWS.iter().for_each(Law::is_spelled_right);
    }

    /// Seen to fail with Low Vowel's Q at 0.75, as it was first tried: 5.1 dB
    /// over the dry line.
    #[test]
    fn the_six_sets_change_the_sound_and_not_the_level() {
        LAWS.iter().for_each(Law::is_level);
    }

    /// Seen to fail with Late Plate no later and no longer than Vocal Plate.
    #[test]
    fn no_two_of_a_set_are_one_sound() {
        LAWS.iter().for_each(Law::has_no_two_alike);
    }

    /// **An arrow pressed under a held note does not tick**, from any preset
    /// of a set to any other and from a fresh one to each, by
    /// [`Law::steps_without_a_tick`]. Measured: 4.9 times the note's own corner
    /// at most, on the Plate. What holds them is the pedals' own travel
    /// (`builtin_fx::Knobs`), which has its test there.
    #[test]
    fn a_step_between_two_of_a_set_does_not_tick() {
        LAWS.iter().for_each(Law::steps_without_a_tick);
    }

    /// The law the preset called `name` is held to.
    fn law(name: &str) -> &'static Law {
        LAWS.iter().find(|l| l.parts.iter().any(|(n, _)| *n == name)).unwrap_or_else(|| panic!("no {name}"))
    }

    /// The preset called `name` with `dry` through it.
    fn play(name: &str, dry: &[f32], tail: f32) -> Vec<f32> {
        hear(law(name).shelf.path, &law(name).values(name), dry, tail).wet
    }

    /// The level of a stretch, dBFS, from `from` seconds for `long`.
    fn level(x: &[f32], from: f32, long: f32) -> f32 {
        let at = |s: f32| ((s * RATE) as usize * 2).min(x.len());
        let part = &x[at(from)..at(from + long)];
        db((part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).sqrt())
    }

    /// `secs` of noise, the same on both sides.
    fn noise(secs: f32) -> Vec<f32> {
        let mut n = Lcg::new(3);
        (0..(secs * RATE) as usize)
            .flat_map(|_| {
                let v = 0.4 * n.uniform();
                [v, v]
            })
            .collect()
    }

    /// **None of them is for a send, because three of these plugins have no
    /// wet of their own to send**: with Mix all the way up the Chorus, the
    /// Echo and the Plate still hand on the whole of the dry sound, and a
    /// preset that called itself all wet would double the track it came from.
    ///
    /// Seen to fail with Quick Double put down as one for a send.
    #[test]
    fn none_of_them_says_it_is_for_a_send() {
        for shelf in [&CHORUS, &ECHO, &PLATE] {
            let fresh = spec_for(shelf.path).expect("the plugin").defaults();
            assert_eq!(fresh.last(), Some(&1.0), "{}: Mix is not where this looks for it", shelf.path);
            // One sample, and what is there at the same instant.
            let mut click = vec![0.0; 9_600];
            click[..2].fill(0.5);
            let first = hear(shelf.path, &fresh, &click, 0.0).wet[0];
            assert!((first - 0.5).abs() < 1e-4, "{}: the dry comes out at {first}: it can be all wet now", shelf.path);
        }
        for p in LAWS.iter().flat_map(|l| l.shelf.presets) {
            assert_eq!(p.place, Place::Track, "{}", p.name);
        }
    }

    /// **The figures in the lines are the knobs'.** Seen to fail with Dotted
    /// Line's Time at 601 ms.
    #[test]
    fn a_line_that_names_a_figure_reads_it_off_the_panel() {
        for (name, symbol, reads) in [
            ("Dotted Line", "time", 375.0),
            ("Vocal Plate", "decay", 2_000.0),
            ("Short and Close", "decay", 500.0),
            ("Long Tail", "decay", 4_500.0),
            ("Late Plate", "predelay", 110.0),
            ("Twelve Bit Kit", "bits", 12.0),
            ("Twelve Bit Kit", "rate", 22_000.0),
            ("Eight Bit Game", "bits", 8.0),
            ("Eight Bit Game", "rate", 8_000.0),
            ("Surf Pulse", "speed", 5.0),
            ("Hard Chop", "speed", 4.0),
        ] {
            let (path, all) = (law(name).shelf.path, law(name).values(name));
            let spec = spec_for(path).expect("the plugin");
            let at = spec.params.iter().position(|p| p.symbol == symbol).expect("the knob");
            let said = describe(path, spec.params[at].id, all[at], &all);
            let (figure, unit) = said.split_once(' ').expect("a figure and a unit");
            let figure: f32 = figure.parse().expect("a figure");
            let figure = if ["kHz", "s"].contains(&unit) { figure * 1_000.0 } else { figure };
            assert!((figure / reads - 1.0).abs() < 0.05, "{name}: {symbol} reads {said}, and its line says {reads}");
        }
    }

    /// How far a row of levels swings, dB, and how many times a second, the
    /// levels a hundredth of a second apart.
    fn sway(levels: &[f32]) -> (f32, f32) {
        let mut sorted = levels.to_vec();
        sorted.sort_by(f32::total_cmp);
        let (low, high) = (sorted[sorted.len() / 20], sorted[sorted.len() * 19 / 20]);
        // Up through a third and then down through it is one swing.
        let (mut over, mut times) = (false, 0);
        for v in levels {
            if !over && *v > low + (high - low) * 0.66 {
                (over, times) = (true, times + 1);
            } else if over && *v < low + (high - low) * 0.33 {
                over = false;
            }
        }
        (high - low, times as f32 * 100.0 / levels.len() as f32)
    }

    /// **The Tremolo's sway as their lines say**, on a steady noise: how deep,
    /// how fast, and what the two sides do together.
    ///
    /// Measured: Slow Sway 4.6 dB at 2.9 Hz, Surf Pulse 9.8 at 5.4, Fast
    /// Flutter 7.3 at 8.5, Hard Chop 14.5 at 4.2; Side to Side 6.6 a side and
    /// 1.5 together; Round the Room 7.6 a side, and 14 from one side being the
    /// louder to the other. Seen to fail with Side to Side's Stereo left at
    /// nothing: the two together swing 6.6 dB.
    #[test]
    fn the_tremolos_sway_as_their_lines_say() {
        let steady = noise(7.0);
        for (name, deep, fast, together, between) in [
            ("Slow Sway", 3.0..6.0, 2.5..3.2, 3.0..6.0, 0.0..0.1),
            ("Surf Pulse", 8.0..12.0, 5.0..5.7, 8.0..12.0, 0.0..0.1),
            ("Side to Side", 5.0..9.0, 2.8..3.5, 0.0..2.5, 10.0..20.0),
            ("Round the Room", 6.0..9.0, 2.3..2.8, 5.0..9.0, 10.0..20.0),
            ("Fast Flutter", 5.0..9.0, 8.0..9.0, 5.0..9.0, 0.0..0.1),
            ("Hard Chop", 12.0..18.0, 3.8..4.4, 12.0..18.0, 0.0..0.1),
        ] {
            let heard = play(name, &steady, 0.0);
            // Each side's power over 40 ms, a hundredth apart, from the first
            // second on.
            let sides: [Vec<f32>; 2] = std::array::from_fn(|c| {
                let x: Vec<f32> = heard.chunks_exact(2).skip(RATE as usize).map(|f| f[c] * f[c]).collect();
                x.windows(1_920).step_by(480).map(|w| w.iter().sum::<f32>() / 1_920.0).collect()
            });
            let of = |f: &dyn Fn(f32, f32) -> f32| -> (f32, f32) {
                let row: Vec<f32> = sides[0].iter().zip(&sides[1]).map(|(l, r)| 10.0 * f(*l, *r).log10()).collect();
                sway(&row)
            };
            let ((one, hz), (both, _), (apart, _)) = (of(&|l, _| l), of(&|l, r| l + r), of(&|l, r| l / r));
            println!("{name}: a side {one:.1} dB at {hz:.2} Hz, together {both:.1}, one over the other {apart:.1}");
            assert!(deep.contains(&one) && fast.contains(&hz), "{name}: {one:.1} dB at {hz:.2} Hz");
            assert!(together.contains(&both) && between.contains(&apart), "{name}: together {both:.1}, apart {apart:.1}");
        }
    }

    /// **What one speaker is left with.** The ones that stand in the middle
    /// come out the same on both sides, and the wide choruses leave the two
    /// sides' sum the dry sound itself: the copies are in opposite polarity
    /// and take each other away.
    ///
    /// Seen to fail with Doubled Voice's Width where a fresh chorus has it,
    /// at 0.85: a part of the copy is left in the sum. And with One Pickup's
    /// where a fresh plate has it.
    #[test]
    fn what_a_chorus_and_a_plate_leave_in_one_speaker() {
        let dry = Take::Voice.dry();
        assert!(dry.chunks_exact(2).all(|f| f[0] == f[1]), "the voice is not in the middle to begin with");
        for name in ["Barely There", "Singing Bass", "Seasick", "One Pickup"] {
            let wet = play(name, dry, 0.0);
            let off = wet.chunks_exact(2).map(|f| (f[0] - f[1]).abs()).fold(0.0, f32::max);
            assert!(off < 1e-5, "{name}: the sides are {off} apart");
        }
        for name in ["Wide Clean", "Doubled Voice", "Slow Swirl"] {
            let wet = play(name, dry, 0.0);
            let sum = |x: &[f32]| 0.5 * (x[0] + x[1]);
            let off = wet.chunks_exact(2).zip(dry.chunks_exact(2)).map(|(w, d)| (sum(w) - sum(d)).abs()).fold(0.0, f32::max);
            let wide = wet.chunks_exact(2).map(|f| (f[0] - f[1]).abs()).fold(0.0, f32::max);
            assert!(off < 1e-5, "{name}: one speaker has {off} of the copy left");
            assert!(wide > 0.1, "{name} is not wide: {wide}");
        }
    }

    /// **The Echo's repeats end where their lines say**: Quick Double is one
    /// copy inside 40 ms and Slap one repeat, its second 24 dB under it; and
    /// Near Runaway hangs on for ten seconds and dies, every second under the
    /// one before, down to the tape's own hiss.
    ///
    /// Measured, Near Runaway, a second of the lead line and then silence:
    /// -31 dBFS at first, -57 at five seconds, -85 at ten, -116 at thirty.
    /// Seen to fail with its Feedback at 0.7, which turns at twelve seconds
    /// and is back at -53 by thirty; and with Slap's where a fresh echo has it.
    #[test]
    fn the_echoes_end_and_the_near_runaway_dies_away() {
        // Struck once the tape is up to speed: it glides from where a fresh
        // echo stands to where the preset puts it.
        const AT: f32 = 3.0;
        let mut struck = vec![0.0; (AT * RATE) as usize * 2];
        struck.extend(noise(0.02));
        struck.resize(((AT + 1.0) * RATE) as usize * 2, 0.0);
        let double = play("Quick Double", &struck, 0.0);
        let (stroke, copy) = (level(&double, AT, 0.02), level(&double, AT + 0.03, 0.03));
        assert!(copy > stroke - 18.0, "Quick Double has no copy at 35 ms: {copy:.0} after {stroke:.0} dBFS");
        let on = level(&double, AT + 0.07, 0.9);
        assert!(on < -100.0, "Quick Double goes on: {on:.0} dBFS");
        let slap = play("Slap", &struck, 0.0);
        let (first, second) = (level(&slap, AT + 0.105, 0.03), level(&slap, AT + 0.215, 0.03));
        println!("Quick Double {copy:.0} after {stroke:.0} dBFS, then {on:.0}; Slap {first:.0} and then {second:.0}");
        assert!(first > stroke - 20.0 && second < first - 20.0, "Slap: {first:.0} and then {second:.0} dBFS");

        let line = &Take::Lead.dry()[..RATE as usize * 2];
        let heard = play("Near Runaway", line, 32.0);
        let after: Vec<f32> = (1..32).map(|s| level(&heard, s as f32, 1.0)).collect();
        println!("Near Runaway, second by second: {after:.0?}");
        assert!(after[8] > after[0] - 60.0, "it is gone in nine seconds: {:.0} from {:.0} dBFS", after[8], after[0]);
        for (s, pair) in after.windows(2).enumerate().skip(1) {
            assert!(pair[1] < pair[0] || pair[1] < -100.0, "it grows, {} s on: {:.1} to {:.1} dBFS", s + 1, pair[0], pair[1]);
        }
        assert!(after[30] < -100.0, "it has not ended in thirty seconds: {:.0} dBFS", after[30]);
    }

    /// **The Plate is as late and as long as its lines say**, by what a stroke
    /// leaves behind it once the stroke itself is taken away: nothing at all
    /// for a tenth of a second under Late Plate; Snare Plate 62 dB down when
    /// the next backbeat falls, at the drums' own tempo; and Long Tail only 37
    /// two seconds on.
    ///
    /// Seen to fail with Snare Plate as long as a fresh plate, 40 dB down, and
    /// with Late Plate no later than Vocal Plate.
    #[test]
    fn the_plates_are_as_late_and_as_long_as_their_lines_say() {
        let mut stroke = noise(0.005);
        stroke.resize(RATE as usize * 6, 0.0);
        let behind = |name: &str| -> Vec<f32> {
            play(name, &stroke, 0.0).iter().zip(&stroke).map(|(w, d)| w - d).collect()
        };
        let late = behind("Late Plate");
        assert!(level(&late, 0.0, 0.105) < -120.0, "Late Plate is there at {:.0} dBFS", level(&late, 0.0, 0.105));
        assert!(level(&late, 0.12, 0.1) > -60.0, "Late Plate never comes");
        let fell = |name: &str, by: f32| {
            let x = behind(name);
            level(&x, 0.03, 0.05) - level(&x, by, 0.05)
        };
        let backbeat = 2.0 * 60.0 / crate::audition::DRUMS_BPM;
        let (snare, long) = (fell("Snare Plate", backbeat), fell("Long Tail", 2.0));
        println!("Snare Plate {snare:.0} dB down at the next backbeat, Long Tail {long:.0} down at two seconds");
        assert!(snare > 55.0, "Snare Plate is only {snare:.0} dB down when the next one falls");
        assert!(long < 40.0, "Long Tail is {long:.0} dB down in two seconds");
    }

    /// **Where the Wah's filter goes**: Low Vowel no higher than the "oh" of a
    /// voice however hard it is hit, Parked Filter an octave and no more, Drum
    /// Talk over two octaves on its own drums, and Bass Quack shut again in
    /// the gaps of its own bass line.
    ///
    /// Seen to fail with Low Vowel's Sens where a fresh wah has it.
    #[test]
    fn the_wahs_open_as_far_as_their_lines_say() {
        // The corner's lowest and highest over a take.
        let opened = |name: &str, dry: &[f32]| -> (f32, f32) {
            let v = law(name).values(name);
            let dials = WahParams { sens: v[0], base: v[1], q: v[2], mix: v[3] };
            let mut wah = Wah::new(RATE);
            let mut hz = (f32::MAX, f32::MIN);
            for block in dry.chunks_exact(96) {
                wah.process(&mut block.to_vec(), 48, 2, &dials);
                let at = wah.corner_hz(&dials);
                hz = (hz.0.min(at), hz.1.max(at));
            }
            println!("{name}: {:.0} to {:.0} Hz", hz.0, hz.1);
            hz
        };
        let loud: Vec<f32> = [vec![0.0; 9_600], vec![1.0; 48_000]].concat();
        assert!(opened("Low Vowel", &loud).1 < 600.0, "Low Vowel says wah");
        let parked = opened("Parked Filter", &loud);
        assert!(parked.1 < 2.01 * parked.0, "Parked Filter sweeps from {:.0} to {:.0} Hz", parked.0, parked.1);
        let drums = opened("Drum Talk", Take::Drums.dry());
        assert!(drums.1 > 4.0 * drums.0, "Drum Talk only goes from {:.0} to {:.0} Hz", drums.0, drums.1);
        let bass = opened("Bass Quack", Take::Bass.dry());
        assert!(bass.1 > 4.0 * bass.0, "Bass Quack only goes from {:.0} to {:.0} Hz", bass.0, bass.1);
    }

    /// **What the Bitcrusher leaves alone**: the two octaves a bass stands on
    /// under Gravel Bass, to 1 dB, and silence under every one of them but Old
    /// Broadcast, whose line says it hisses.
    ///
    /// Seen to fail with Gravel Bass's Output left at unity, its bottom 3.2 dB
    /// up, and with the dither on under Twelve Bit Kit.
    #[test]
    fn the_crushers_leave_the_bottom_and_the_silence_alone() {
        let dry = Take::Bass.dry();
        let (was, is) = (octaves(dry), octaves(&play("Gravel Bass", dry, 0.0)));
        for k in 1..3 {
            assert!((is[k] - was[k]).abs() < 1.0, "Gravel Bass moves the octave at {} Hz by {:+.1} dB", 31 << k, is[k] - was[k]);
        }
        for p in BITCRUSH.presets {
            let still = level(&play(p.name, &[0.0; 48_000], 0.0), 0.1, 0.4);
            if p.name == "Old Broadcast" {
                assert!((-60.0..-48.0).contains(&still), "Old Broadcast hisses at {still:.0} dBFS");
            } else {
                assert!(still < -150.0, "{} sounds over silence: {still:.0} dBFS", p.name);
            }
        }
    }

    /// **A pedal brings its own presets.** The four of these an amp's board
    /// arrives with, and the Plate that stood where its Verb does, are the
    /// plugins themselves in another place: the folder
    /// is found by the path in the pedal's bay, and what the host lists out of
    /// it for a pedal's window is this set, each row with its line and its
    /// category. (That the window asks, and shows what it is given, is held in
    /// the app: `a_pedals_window_lists_the_presets_of_its_own_unit`.)
    ///
    /// Undone (one of them out of `factory::TABLES`), its list is empty.
    #[test]
    fn a_pedal_on_an_amps_board_brings_the_same_set() {
        let board = tangent_ui::recorder::AMP_DEFAULT_BOARD;
        let mut held = 0;
        for shelf in LAWS.iter().map(|l| l.shelf) {
            assert_eq!(board.contains(&shelf.path), ![BITCRUSH_PATH, PLATE_PATH].contains(&shelf.path), "{}", shelf.path);
            let tag = shelf.path.trim_start_matches('@');
            let dir = std::env::temp_dir().join(format!("tangent-pedal-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(crate::factory::seed(shelf.path, &dir), shelf.presets.len(), "{}", shelf.path);
            let rows = crate::desktop::preset_rows_in(&dir, shelf.path);
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(rows.len(), shelf.presets.len(), "{}: {rows:?}", shelf.path);
            for p in shelf.presets {
                let row = rows.iter().find(|r| r.name == p.name).unwrap_or_else(|| panic!("{} is not listed", p.name));
                assert_eq!((row.about.as_str(), row.category.as_str()), (p.about, p.place.category()), "{}", p.name);
            }
            held += rows.len();
        }
        assert_eq!(held, 35);
    }

    /// The six sets as they ship, as WAVs with the dry takes beside them, into
    /// the folder `LISTEN` names: `LISTEN=<folder> <binary> write_the_six_sets
    /// --ignored --nocapture`.
    #[test]
    #[ignore = "a tool: it writes the sets out as sound, and holds nothing"]
    fn write_the_six_sets() {
        let folder = std::env::var("LISTEN").expect("LISTEN names a folder");
        LAWS.iter().for_each(|law| law.write_out(std::path::Path::new(&folder)));
    }
}
