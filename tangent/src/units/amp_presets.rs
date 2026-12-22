//! **The amp's factory presets**: seventeen tones, each one the amp and the
//! seven pedals in front of it, written in the words on their panels.
//!
//! What a session guitarist carried in the 1970s and 80s, from three places:
//! the slick band records of Japan, the samba and bossa ballads of Brazil,
//! the American radio of the same years. Clean first, because the amp is: a
//! big tube combo with its volume where the notes stay clear, and what makes
//! one of these different from the next is mostly the pedals, the microphone
//! and the room. Three of them push it, and only those break up on a chord.
//!
//! **A name is a place, an hour, a road or a room.** Never a player, a song,
//! a record or anybody's product, nor a hint at one: the line under the name
//! says what it is for.
//!
//! Voiced on the guitar in `audition.rs`, each on the part it is for
//! (`AMP_PARTS`), all of them on one common verse and all of them on a guitar
//! tuned down and played hard, which is how a real one straight in turned out
//! to differ from the other two: a clean amp hands on every decibel it is
//! given and a full one does not. The Output knob is what brings them to one
//! level; Volume is tone. Most of the compressors listen past the low strings
//! (`key_hpf`), or a bass note would duck the chord over it.
//!
//! `factory.rs` turns these into files, with every knob in them.

/// One of the seven places in front of the amp: what stands there, whether
/// its switch is down, and the dials that are not where the pedal ships.
pub struct Seat {
    pub path: &'static str,
    pub on: bool,
    pub set: &'static [(&'static str, f32)],
}

/// One shipped tone.
pub struct Factory {
    pub name: &'static str,
    pub about: &'static str,
    /// `(symbol, value)` for every one of the amp's dials that is not at its
    /// default.
    pub amp: &'static [(&'static str, f32)],
    pub board: [Seat; 7],
}

const fn on(path: &'static str, set: &'static [(&'static str, f32)]) -> Seat {
    Seat { path, on: true, set }
}

const fn off(path: &'static str) -> Seat {
    Seat { path, on: false, set: &[] }
}

const COMP: &str = "@tangent-comp";
const WAH: &str = "@tangent-wah";
const DRIVE: &str = "@tangent-drive";
const CHORUS: &str = "@tangent-chorus";
const TREM: &str = "@tangent-trem";
const ECHO: &str = "@tangent-echo";
const PLATE: &str = "@tangent-plate";

/// The cabinet knob's middle position; the amp ships on its last, two
/// twelves.
const ONE_TWELVE: f32 = 0.5;

pub const FACTORY: [Factory; 17] = [
    Factory {
        name: "Room Twelve",
        about: "the amp and nothing else, a little spring behind it: for any part that wants to be plain",
        amp: &[("volume", 0.81), ("bass", 0.44), ("reverb", 0.26), ("output", 0.355)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Morning Downbeat",
        about: "compressed, close and dry, as if into the desk: for the take at ten in the morning",
        amp: &[("bright", 1.0), ("volume", 0.55), ("treble", 0.47), ("middle", 0.7), ("bass", 0.4), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_dist", 0.05), ("output", 0.585)],
        board: [on(COMP, &[("threshold", 0.62), ("release", 0.45), ("makeup", 0.62), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Seventeenth Floor",
        about: "a slow chorus thrown wide and a bright plate: for ninths picked a string at a time over the lights",
        amp: &[("bright", 1.0), ("volume", 0.55), ("treble", 0.6), ("middle", 0.35), ("bass", 0.35), ("reverb", 0.1), ("output", 0.44)],
        board: [on(COMP, &[("threshold", 0.68), ("ratio", 0.35), ("makeup", 0.58), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.2), ("depth", 0.75), ("width", 1.0), ("tone", 0.8), ("mix", 0.95)]), off(TREM), off(ECHO), on(PLATE, &[("decay", 0.3), ("predelay", 0.15), ("width", 1.0), ("mix", 0.35)])],
    },
    Factory {
        name: "Ticket Gate",
        about: "short, bright and held tight: for sixteenths high on the neck, on time to the second",
        amp: &[("bright", 1.0), ("volume", 0.58), ("treble", 0.65), ("middle", 0.35), ("bass", 0.52), ("reverb", 0.05), ("cab", ONE_TWELVE), ("mic_pos", 0.12), ("mic_dist", 0.08), ("output", 0.37)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.65), ("attack", 0.25), ("release", 0.3), ("makeup", 0.7), ("key_hpf", 1.0)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Parking Level Two",
        about: "one hard repeat off a concrete wall: for a muted line that doubles the bass",
        amp: &[("volume", 0.6), ("treble", 0.6), ("middle", 0.65), ("bass", 0.4), ("reverb", 0.0), ("mic_pos", 0.3), ("output", 0.455)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.5), ("attack", 0.4), ("release", 0.35), ("makeup", 0.66), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.34), ("feedback", 0.08), ("tone", 0.7), ("mix", 0.6)]), off(PLATE)],
    },
    Factory {
        name: "Saturday Market",
        about: "dry, woody and forward, the middle up: for a samba with the thumb on the bass strings",
        amp: &[("volume", 0.65), ("treble", 0.35), ("middle", 0.95), ("bass", 0.15), ("reverb", 0.12), ("cab", ONE_TWELVE), ("mic_pos", 0.45), ("mic_dist", 0.3), ("output", 0.63)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Afternoon Shade",
        about: "round and soft, the top taken off: for a bossa chord melody played with the fingers",
        amp: &[("volume", 0.63), ("treble", 0.2), ("middle", 0.64), ("reverb", 0.15), ("mic_pos", 0.74), ("mic_dist", 0.35), ("output", 0.605)],
        board: [on(COMP, &[("threshold", 0.62), ("ratio", 0.39), ("attack", 0.5), ("release", 0.6), ("makeup", 0.57), ("key_hpf", 0.35)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), on(PLATE, &[("decay", 0.12), ("width", 0.7), ("mix", 0.3)])],
    },
    Factory {
        name: "Downstairs Bar",
        about: "a small combo in a low room, dark, the microphone at the edge: for walking under a singer",
        amp: &[("volume", 0.87), ("treble", 0.06), ("middle", 0.91), ("bass", 0.12), ("reverb", 0.18), ("cab", ONE_TWELVE), ("mic_pos", 1.0), ("mic_dist", 0.55), ("output", 0.45)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Ceiling Fan",
        about: "the amp's own vibrato, slow and deep, and the spring up: for a ballad with room in it",
        amp: &[("volume", 0.66), ("treble", 0.47), ("bass", 0.13), ("vib_on", 1.0), ("vib_speed", 0.1), ("vib_depth", 0.55), ("reverb", 0.35), ("mic_pos", 0.36), ("mic_dist", 0.19), ("output", 0.775)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Cabin Lights",
        about: "chords that sway from speaker to speaker and hang: for the last flight, everyone asleep",
        amp: &[("volume", 0.68), ("treble", 0.54), ("middle", 0.45), ("bass", 0.18), ("reverb", 0.0), ("mic_pos", 0.29), ("mic_dist", 0.11), ("output", 0.605)],
        board: [off(COMP), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.08), ("depth", 0.6), ("tone", 0.5), ("mix", 0.6)]), on(TREM, &[("speed", 0.0), ("depth", 0.42), ("stereo", 1.0)]), off(ECHO), on(PLATE, &[("decay", 0.7), ("predelay", 0.3), ("width", 1.0), ("mix", 0.6)])],
    },
    Factory {
        name: "Outer Loop",
        about: "clean and wide, the echo a dotted eighth behind: for a line that drives itself at night",
        amp: &[("bright", 1.0), ("volume", 0.6), ("middle", 0.45), ("bass", 0.35), ("reverb", 0.1), ("output", 0.42)],
        board: [on(COMP, &[("threshold", 0.65), ("ratio", 0.4), ("makeup", 0.62), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.15), ("depth", 0.5), ("width", 1.0), ("tone", 0.6), ("mix", 0.6)]), off(TREM), on(ECHO, &[("time", 0.663), ("feedback", 0.4), ("tone", 0.45), ("mix", 0.6)]), off(PLATE)],
    },
    // The compressor here holds the filter's follower down as well as the
    // peaks: the wah stands wide open from a level of about -15 dBFS, so with
    // any makeup in front of it there is nothing left for the pick to open.
    // What that costs is put back at the amp.
    Factory {
        name: "Arcade Floor",
        about: "a filter that opens as hard as you pick: for a funk part that talks back",
        amp: &[("volume", 0.82), ("treble", 0.36), ("middle", 0.62), ("bass", 0.41), ("reverb", 0.05), ("cab", ONE_TWELVE), ("mic_pos", 0.3), ("mic_dist", 0.13), ("output", 0.725)],
        board: [on(COMP, &[("threshold", 0.8), ("release", 0.45), ("makeup", 0.42)]), on(WAH, &[("sens", 0.85), ("base", 0.36), ("q", 0.58), ("mix", 0.7)]), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Dry Lake",
        about: "the spring turned well up and nothing in a hurry: for a slide, or two strings held to the horizon",
        amp: &[("treble", 0.6), ("middle", 0.6), ("bass", 0.25), ("reverb", 0.55), ("mic_pos", 0.2), ("mic_dist", 0.4), ("output", 0.495)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.4), ("release", 0.6), ("makeup", 0.62), ("key_hpf", 0.7)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Gravel Turnout",
        about: "the amp up to where it starts to answer back: for eighths with the windows down",
        amp: &[("bright", 1.0), ("volume", 0.88), ("treble", 0.69), ("middle", 0.55), ("bass", 0.25), ("mic_pos", 0.29), ("output", 0.205)],
        board: [on(COMP, &[("threshold", 0.68), ("ratio", 0.31), ("attack", 0.65), ("release", 0.45), ("makeup", 0.61), ("key_hpf", 0.89)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
    Factory {
        name: "Hillside Drive",
        about: "a little gain into an amp that is already full, one echo behind: for a solo that sings",
        amp: &[("volume", 0.86), ("treble", 0.49), ("middle", 0.7), ("bass", 0.35), ("reverb", 0.15), ("output", 0.345)],
        board: [off(COMP), off(WAH), on(DRIVE, &[("drive", 0.12), ("tone", 0.55), ("level", 0.5)]), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.62), ("feedback", 0.3), ("tone", 0.4), ("mix", 0.35)]), off(PLATE)],
    },
    Factory {
        name: "Long Shadows",
        about: "smooth, all middle, the notes held up by the pedal and a plate: for the chorus out",
        amp: &[("volume", 0.6), ("treble", 0.4), ("middle", 0.9), ("bass", 0.35), ("reverb", 0.0), ("mic_pos", 0.5), ("output", 0.375)],
        board: [on(COMP, &[("threshold", 0.6), ("makeup", 0.58), ("key_hpf", 0.8)]), off(WAH), on(DRIVE, &[("drive", 0.6), ("tone", 0.35), ("level", 0.6), ("symmetry", 1.0)]), off(CHORUS), off(TREM), off(ECHO), on(PLATE, &[("decay", 0.45), ("predelay", 0.2), ("width", 1.0), ("mix", 0.4)])],
    },
    Factory {
        name: "Standing Room",
        about: "the volume all the way round and a clean push into it: for whole chords, late, with the drummer",
        amp: &[("volume", 1.0), ("middle", 0.7), ("bass", 0.27), ("reverb", 0.1), ("mic_dist", 0.24), ("output", 0.14)],
        board: [on(COMP, &[("threshold", 1.0), ("ratio", 0.0), ("makeup", 0.69)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(PLATE)],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audition::{
        apart_db, db, guitar, loudness, low_guitar, picture, still_chord, stray, true_peak, Phrase, Pickup, AMP_PARTS,
        BLOCK, RATE,
    };
    use crate::builtin_fx::{spec_for, BuiltinUnit, AMP_PATH};
    use crate::factory::{amp_sounds, Sound};
    use crate::units::wah::{Wah, WahParams};

    /// The ones whose tone is the amp or a pedal giving way.
    const PUSHED: [&str; 3] = ["Hillside Drive", "Long Shadows", "Standing Room"];

    /// The units a shipped file asks for, in the order the signal meets
    /// them, read back out of what the file says as a load reads it. `still`
    /// leaves out what sways and what rings on: a vibrato puts notes beside a
    /// note and a filling tail is not steady, and neither is the amp breaking
    /// up.
    fn rig(sound: &Sound, still: bool) -> Vec<BuiltinUnit> {
        let (board, missing) = crate::board::preset_board(&sound.state, |_| false).expect("a board");
        assert_eq!(missing, Vec::<String>::new(), "{} asks for a pedal there is not", sound.name);
        let unit = |path: &str, values: &[(String, f64)]| {
            let values = crate::builtin_fx::preset_values(path, values).expect("a unit");
            let sways = |knob: &str| still && ["vib_on", "reverb"].contains(&knob);
            let values: Vec<f32> = values.iter().map(|(s, v)| if sways(s) { 0.0 } else { *v as f32 }).collect();
            spec_for(path).expect("a unit").create(RATE, &values)
        };
        let mut chain: Vec<BuiltinUnit> = board
            .iter()
            .filter(|s| s.on && !(still && [CHORUS, TREM, ECHO, PLATE].contains(&s.path.as_str())))
            .map(|s| unit(&s.path, &s.values))
            .collect();
        chain.push(unit(AMP_PATH, &sound.values));
        chain
    }

    fn play(sound: &Sound, dry: &[f32]) -> Vec<f32> {
        through(rig(sound, false), dry)
    }

    fn through(mut chain: Vec<BuiltinUnit>, dry: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(dry.len());
        for block in dry.chunks(BLOCK * 2) {
            let frames = block.len() / 2;
            let mut io: Vec<Vec<f32>> = (0..2).map(|c| block.iter().skip(c).step_by(2).copied().collect()).collect();
            for unit in &mut chain {
                let mut wet = vec![vec![0.0f32; frames]; 2];
                unit.process(&io, frames, &mut wet);
                io = wet;
            }
            out.extend((0..frames).flat_map(|f| [io[0][f], io[1][f]]));
        }
        out
    }

    /// **Every preset is spelled in the panels' own words**: knobs that are
    /// there, each once, on the dial and away from where the unit ships
    /// them; the seven pedals in the places a new amp has them; a part of
    /// its own to be judged on; and a name for the menu that is nobody
    /// else's, not another unit's preset, not a maker, not a player.
    #[test]
    fn the_factory_turns_real_knobs_and_wears_nobodys_name() {
        let knobs = |name: &str, path: &str, set: &[(&str, f32)]| {
            let spec = spec_for(path).unwrap_or_else(|| panic!("{name}: no unit {path}"));
            for (i, (knob, v)) in set.iter().enumerate() {
                let at = spec.params.iter().find(|p| p.symbol == *knob);
                let at = at.unwrap_or_else(|| panic!("{name}: {path} has no knob called {knob}"));
                assert!((0.0..=1.0).contains(v), "{name}: {path} {knob} = {v} is off the dial");
                assert!((v - at.default).abs() > 0.004, "{name}: {path} {knob} is named and not moved");
                assert!(set[..i].iter().all(|(k, _)| k != knob), "{name}: {path} sets {knob} twice");
            }
        };
        let theirs: Vec<&str> = crate::keys::presets::FACTORY
            .iter()
            .map(|f| f.name)
            .chain(crate::analog::presets::FACTORY.iter().map(|f| f.name))
            .collect();
        for (i, f) in FACTORY.iter().enumerate() {
            knobs(f.name, AMP_PATH, f.amp);
            for (seat, path) in f.board.iter().zip([COMP, WAH, DRIVE, CHORUS, TREM, ECHO, PLATE]) {
                assert_eq!(seat.path, path, "{}: a pedal out of its place", f.name);
                assert!(seat.on || seat.set.is_empty(), "{}: {path} is set and switched off", f.name);
                knobs(f.name, seat.path, seat.set);
            }
            assert_eq!(AMP_PARTS[i].0, f.name, "the parts are not in the presets' order");
            assert!(f.name.chars().count() <= 24, "{} is too long for the menu", f.name);
            assert!((1..=100).contains(&f.about.chars().count()), "{}: a line of {}", f.name, f.about.chars().count());
            assert!(!f.about.contains('\u{2014}'), "{}: a long dash in its line", f.name);
            assert!(!theirs.contains(&f.name), "{} is another unit's preset", f.name);
            assert!(FACTORY[..i].iter().all(|g| g.name != f.name), "{} is there twice", f.name);
        }
    }

    /// **Stepping down the list is a change of tone and not of level.** Each
    /// preset on the part it was made for, all of them on one verse, and all
    /// of them on a guitar tuned down and played hard: within 3 dB each time
    /// by the desk's own loudness, the highest point between the samples 3 dB
    /// and more under full scale (1 dB on the hot guitar, which comes in
    /// louder than a part should), and no two of them within 2.5 dB of each
    /// other on the verse in tone, ring and motion (`audition::apart_db`; an
    /// ear tells one).
    ///
    /// Measured: 2.8 dB on their own parts, 2.7 on the verse, 2.8 on the low
    /// guitar; the highest peaks are Arcade Floor's at -5.3 dBFS and, on the
    /// hot guitar, Ceiling Fan's at -1.4; the nearest pair is Morning Downbeat
    /// and Ticket Gate, 3.2 dB apart. Seen to fail with the presets as they
    /// were voiced on the first two alone: "on the low guitar: 7.5 dB from
    /// Arcade Floor to Downstairs Bar".
    #[test]
    fn the_presets_sit_together_and_no_two_are_one_tone() {
        let sounds = amp_sounds();
        let (verse, low) = (guitar(Phrase::Verse, Pickup::Neck), low_guitar());
        let heard: Vec<[Vec<f32>; 3]> = std::thread::scope(|scope| {
            let hands: Vec<_> = sounds
                .iter()
                .zip(&AMP_PARTS)
                .map(|(s, (_, phrase, pickup))| {
                    let (verse, low) = (&verse, &low);
                    scope.spawn(move || [play(s, &guitar(*phrase, *pickup)), play(s, verse), play(s, low)])
                })
                .collect();
            hands.into_iter().map(|h| h.join().expect("a preset")).collect()
        });
        let mut bad = Vec::new();
        for (on, (what, room)) in [("its own part", 3.0), ("the verse", 3.0), ("the low guitar", 1.0)].into_iter().enumerate() {
            let mut levels: Vec<(f32, &str)> = Vec::new();
            for (s, played) in sounds.iter().zip(&heard) {
                let x = &played[on];
                let top = db(true_peak(x));
                println!("{:<20} {what}: {:.1} LUFS, {top:.1} dBFS", s.name, loudness(x));
                if !x.iter().all(|v| v.is_finite()) || top > -room {
                    bad.push(format!("{} reaches {top:.1} dBFS on {what}", s.name));
                }
                levels.push((loudness(x), s.name));
            }
            levels.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (low, high) = (levels[0], levels[levels.len() - 1]);
            println!("on {what}: {:.2} dB from {} to {}", high.0 - low.0, low.1, high.1);
            if high.0 - low.0 > 3.0 {
                bad.push(format!("on {what}: {:.1} dB from {} to {}", high.0 - low.0, low.1, high.1));
            }
        }
        let pictures: Vec<_> = heard.iter().map(|played| picture(&played[1])).collect();
        let mut near = (f32::MAX, "", "");
        for i in 0..pictures.len() {
            for j in 0..i {
                let d = apart_db(&pictures[i], &pictures[j]);
                if d < near.0 {
                    near = (d, sounds[j].name, sounds[i].name);
                }
                if d < 2.5 {
                    bad.push(format!("{} is {d:.1} dB from {}", sounds[i].name, sounds[j].name));
                }
            }
        }
        println!("nearest: {} and {}, {:.1} dB", near.1, near.2, near.0);
        assert!(bad.is_empty(), "the presets:\n  {}", bad.join("\n  "));
    }

    /// The value of a pedal's knob in a shipped file.
    fn knob(sound: &Sound, path: &str, symbol: &str) -> f32 {
        let (board, _) = crate::board::preset_board(&sound.state, |_| false).expect("a board");
        let seat = board.iter().find(|s| s.path == path).expect("the pedal");
        seat.values.iter().find(|(k, _)| k == symbol).expect("its knob").1 as f32
    }

    /// **Arcade Floor's filter opens as hard as you pick**, as its line says.
    /// Its own compressor in front of its own wah, and where the wah's corner
    /// stands every millisecond while something sounds: over the part it is
    /// for it travels more than an octave from the tenth to the ninetieth
    /// hundredth, the same part picked 9 dB softer opens it more than an
    /// octave less, and a hot guitar tuned down does not hold it open.
    ///
    /// Measured: 345 to 1301 Hz over its part, open to 381 when picked
    /// softer, 668 to 1627 on the low guitar. Seen to fail with 7 dB of makeup
    /// in front of the wah, as it was: 843 to 1354 Hz, and picked softer or on
    /// the low guitar it stood at 1354 as well, as far as it goes.
    #[test]
    fn arcade_floors_filter_follows_the_pick() {
        let sounds = amp_sounds();
        let s = sounds.iter().find(|s| s.name == "Arcade Floor").expect("the preset");
        let at = |symbol: &str| knob(s, WAH, symbol);
        let dials = WahParams { sens: at("sens"), base: at("base"), q: at("q"), mix: at("mix") };
        // The tenth and the ninetieth hundredth of where the corner stood.
        let opened = |dry: &[f32]| {
            let mut comp = rig(s, false).swap_remove(0);
            let mut wah = Wah::new(RATE);
            let shut = wah.corner_hz(&dials);
            let mut hz = Vec::new();
            for block in dry.chunks_exact(48 * 2) {
                let io: Vec<Vec<f32>> = (0..2).map(|c| block.iter().skip(c).step_by(2).copied().collect()).collect();
                let mut held = vec![vec![0.0f32; 48]; 2];
                comp.process(&io, 48, &mut held);
                let mut both: Vec<f32> = (0..48).flat_map(|f| [held[0][f], held[1][f]]).collect();
                wah.process(&mut both, 48, 2, &dials);
                hz.push(wah.corner_hz(&dials));
            }
            hz.retain(|v| *v > shut * 1.05);
            hz.sort_by(f32::total_cmp);
            (hz[hz.len() / 10], hz[hz.len() * 9 / 10])
        };
        let part = guitar(Phrase::Funk, Pickup::Bridge);
        let soft: Vec<f32> = part.iter().map(|v| v * 0.355).collect();
        let (own, soft, low) = (opened(&part), opened(&soft), opened(&low_guitar()));
        println!("corner, Hz: {own:.0?} on its part, {soft:.0?} picked softer, {low:.0?} on the low guitar");
        assert!(own.1 > 2.0 * own.0, "over its own part the filter only goes from {:.0} to {:.0} Hz", own.0, own.1);
        assert!(own.1 > 2.0 * soft.1, "picked softer it still opens to {:.0} Hz of {:.0}", soft.1, own.1);
        assert!(low.1 > 2.0 * low.0, "a hot guitar holds it between {:.0} and {:.0} Hz", low.0, low.1);
    }

    /// How far a level swings, in dB, and how many times a second, read off a
    /// row of levels a hundredth of a second apart.
    fn swing(levels: &[f32]) -> (f32, f32) {
        let mut sorted = levels.to_vec();
        sorted.sort_by(f32::total_cmp);
        let (low, high) = (sorted[sorted.len() / 20], sorted[sorted.len() * 19 / 20]);
        // Up through a third and then down through it is one swing: noise
        // about the middle is not counted.
        let (up, down) = (low + (high - low) * 0.66, low + (high - low) * 0.33);
        let (mut over, mut times) = (false, 0);
        for v in levels {
            if !over && *v > up {
                (over, times) = (true, times + 1);
            } else if over && *v < down {
                over = false;
            }
        }
        (high - low, times as f32 * 100.0 / levels.len() as f32)
    }

    /// **What sways does so as its line says**: Ceiling Fan's vibrato slower
    /// than the amp's own speed and deep, and Cabin Lights' chords from one
    /// speaker to the other. A steady noise through each, eight seconds.
    ///
    /// Measured: Ceiling Fan 7.4 dB three times a second, where the amp's own
    /// speed is four; Cabin Lights 6.6 dB from side to side. Seen to fail with
    /// the vibrato's Speed at 0.4 ("4.49 times a second against 4.05") and with
    /// the tremolo's Depth at 0.3 ("barely leaves the middle: 2.6 dB").
    #[test]
    fn what_a_line_says_of_the_sway_is_heard() {
        let sounds = amp_sounds();
        let named = |name: &str| sounds.iter().find(|s| s.name == name).expect("the preset");
        let mut seed = 1u32;
        let steady: Vec<f32> = (0..(8.0 * RATE) as usize)
            .flat_map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let v = ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.12;
                [v, v]
            })
            .collect();
        // Each side's level over a tenth of a second, a hundredth apart, once
        // the first second has gone by.
        let sides = |s: &Sound| -> [Vec<f32>; 2] {
            let heard = play(s, &steady);
            std::array::from_fn(|c| {
                let x: Vec<f32> = heard.chunks_exact(2).skip(RATE as usize).map(|f| f[c]).collect();
                x.windows(4_800).step_by(480).map(|w| 10.0 * (w.iter().map(|v| v * v).sum::<f32>() / 4_800.0).log10()).collect()
            })
        };
        let (deep, times) = swing(&sides(named("Ceiling Fan"))[0]);
        let mut plain = amp_sounds().into_iter().find(|s| s.name == "Ceiling Fan").expect("the preset");
        let rest = spec_for(AMP_PATH).expect("the amp").params.iter().find(|p| p.symbol == "vib_speed").expect("it");
        plain.values.iter_mut().find(|(k, _)| k == "vib_speed").expect("it").1 = f64::from(rest.default);
        let (_, amps_own) = swing(&sides(&plain)[0]);
        println!("Ceiling Fan: {deep:.1} dB, {times:.2} times a second; at the amp's own speed {amps_own:.2}");
        assert!(deep > 6.0, "Ceiling Fan is not deep: {deep:.1} dB");
        assert!(times < 0.8 * amps_own, "Ceiling Fan is not slow: {times:.2} times a second against {amps_own:.2}");

        let [left, right] = sides(named("Cabin Lights"));
        let between: Vec<f32> = left.iter().zip(&right).map(|(l, r)| l - r).collect();
        let (far, times) = swing(&between);
        println!("Cabin Lights: {far:.1} dB from side to side, {times:.2} times a second");
        assert!(far > 5.0, "Cabin Lights barely leaves the middle: {far:.1} dB");
    }

    /// **The amp stays clean**: a chord held hard comes back as itself, with
    /// less than a twentieth of it turned into other notes, from every
    /// preset but the three that are meant to give way, and those do.
    ///
    /// Measured: the clean ones 0.4 to 2.4 %, Gravel Turnout at the edge
    /// 4.2 %, the pushed ones 18 to 42 %. Seen to fail with the drive left on
    /// in front of Room Twelve: 32 %.
    #[test]
    fn only_the_pushed_ones_break_up_on_a_chord() {
        let chord = still_chord();
        for s in amp_sounds() {
            let share = stray(&through(rig(&s, true), &chord));
            println!("{:<20} {:.1} %", s.name, share * 100.0);
            if PUSHED.contains(&s.name) {
                assert!(share > 0.15, "{} is as clean as the rest: {:.1} %", s.name, share * 100.0);
            } else {
                assert!(share < 0.05, "{} breaks up: {:.1} %", s.name, share * 100.0);
            }
        }
    }

    /// **A shipped preset says where every knob stands**, the spring and the
    /// cabinet among them. An amp's settings that do not name those two are
    /// from before it had them and open with both at nothing
    /// (`builtin_fx::absent_reads_as`), so a preset that left one unsaid at
    /// its default would arrive with no cabinet. Seen to fail with only the
    /// knobs in [`Factory::amp`] written: Room Twelve came with the cabinet
    /// at 0.
    #[test]
    fn a_shipped_preset_is_not_read_as_an_old_amp() {
        for (s, f) in amp_sounds().iter().zip(&FACTORY) {
            let read = crate::builtin_fx::preset_values(&s.unit, &s.values).expect("the amp");
            let at = |symbol: &str| read.iter().find(|(k, _)| k == symbol).map(|(_, v)| *v as f32).expect("a knob");
            for p in spec_for(AMP_PATH).expect("the amp").params {
                let meant = f.amp.iter().find(|(k, _)| *k == p.symbol).map_or(p.default, |(_, v)| *v);
                assert!((at(p.symbol) - meant).abs() < 1.0e-6, "{}: {} came as {}", f.name, p.symbol, at(p.symbol));
            }
            for (seat, was) in crate::board::preset_board(&s.state, |_| false).expect("a board").0.iter().zip(&f.board) {
                assert_eq!((seat.path.as_str(), seat.on), (was.path, was.on), "{}", f.name);
                for p in spec_for(was.path).expect("a pedal").params {
                    let meant = was.set.iter().find(|(k, _)| *k == p.symbol).map_or(p.default, |(_, v)| *v);
                    let got = seat.values.iter().find(|(k, _)| k == p.symbol).expect("its knob").1 as f32;
                    assert!((got - meant).abs() < 1.0e-6, "{}: {} {} came as {got}", f.name, was.path, p.symbol);
                }
            }
        }
    }
}
