//! **The Verb's factory presets**: thirty-three places, each every dial of
//! the panel written out, the ones at rest too.
//!
//! **The first is the one a fresh Verb opens on** ([`START`]): one plain room
//! at home, heard a little. It is the panel's own defaults
//! (`builtin_fx::VERB_FACE_PARAMS`), so a bay is on it however it arrives and
//! nothing has to be loaded to put it there. `factory::TABLES` names it, and
//! the tests here and there hold the three together.
//!
//! **A category is where a preset's CATEGORY key stands**, so the menu's
//! seven groups are the panel's seven keys, in their order and their words,
//! and a preset cannot be filed under one and sound like another.
//!
//! **A name is a place, an hour or a thing at home.** Never a player, a
//! record or anybody's product, nor a hint at one: the line under the name
//! says what it is for.
//!
//! Voiced by measurement on a voice, a snare and chords, one beside the
//! other (`docs/design/verb.md`, "The factory presets"). On a return the
//! reverb is wanted alone: MIX goes to 100% there by hand, and is saved with
//! the session. No preset knows where it stands.
//!
//! `factory.rs` turns these into files.

use super::verb::{kind_of, DOME, GATED, HALL, KIND_LABELS, PLATE, REVERSE, ROOM, SPRING};

/// The preset a fresh Verb is on.
pub const START: &str = "Sitting Room";

/// One shipped place.
pub struct Factory {
    pub name: &'static str,
    pub about: &'static str,
    /// Every dial by its id, the category first.
    pub set: [f32; 16],
}

impl Factory {
    /// Its group in the menu, which is the key it is played on.
    pub fn category(&self) -> &'static str {
        KIND_LABELS[kind_of(self.set[0])]
    }
}

/// A row of the table: the category, then the other fifteen dials in the
/// order of their ids.
const fn of(kind: usize, name: &'static str, about: &'static str, dials: [f32; 15]) -> Factory {
    let mut set = [kind as f32 / 6.0; 16];
    let mut i = 0;
    while i < dials.len() {
        set[i + 1] = dials[i];
        i += 1;
    }
    Factory { name, about, set }
}

#[rustfmt::skip]
pub const FACTORY: [Factory; 33] = [
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(ROOM, "Sitting Room", "one plain room at home, heard a little: for anything, and the place to start from",
        [0.50, 0.50, 0.20, 0.50, 0.50, 0.40, 0.40, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.80, 0.25]),
    of(ROOM, "Coat Cupboard", "small, dead and close: for speech, or a guitar that went in too dry",
        [0.12, 0.05, 0.00, 0.20, 0.35, 0.50, 0.10, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.40, 0.30]),
    of(ROOM, "Boot Room", "tile and a low ceiling: for the crack on a snare or a hand clap",
        [0.38, 0.22, 0.10, 0.85, 0.30, 0.60, 0.30, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.80, 0.33]),
    of(ROOM, "Back Stairwell", "a loudspeaker three floors up and a microphone at the door: for a voice or a saxophone",
        [0.83, 0.38, 0.35, 0.68, 0.40, 0.68, 0.75, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.60, 0.30]),
    of(ROOM, "Long Barn", "old boards, a high roof, pushed a little: for the whole drum kit at once",
        [0.70, 0.85, 0.25, 0.55, 0.62, 0.30, 0.55, 0.50, 0.50, 0.50, 0.40, 0.35, 0.00, 1.00, 0.32]),
    of(ROOM, "Attic in the Rain", "low, soft and dark, blankets on everything: for nylon strings or a felt piano",
        [0.55, 0.35, 0.20, 0.12, 0.62, 0.40, 0.65, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.80, 0.30]),
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(HALL, "Town Hall at Ten", "the plain hall, two seconds: for strings, a choir, whatever should stand further back",
        [0.50, 0.50, 0.30, 0.50, 0.50, 0.40, 0.50, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.90, 0.28]),
    of(HALL, "Matinee Seats", "near the front, the stage still in focus: for a piano or a small group",
        [0.38, 0.35, 0.35, 0.65, 0.50, 0.40, 0.15, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.90, 0.27]),
    of(HALL, "House Lights Down", "warm, wide and three seconds long: for a ballad once everybody has sat down",
        [0.66, 0.60, 0.42, 0.38, 0.70, 0.40, 0.60, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 1.00, 0.30]),
    of(HALL, "School Assembly", "a boxy hall, a hard floor and a stage at one end: for brass, claps and a gang of voices",
        [0.30, 0.18, 0.15, 0.60, 0.35, 0.62, 0.35, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.60, 0.30]),
    of(HALL, "Snow on the Skylight", "long, dark and nearly still: for pads and slow guitars that ought to blur",
        [0.82, 0.80, 0.50, 0.12, 0.60, 0.40, 0.90, 0.50, 0.50, 0.50, 0.40, 0.00, 0.35, 1.00, 0.36]),
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(DOME, "Library Reading Room", "a low dome over books, its echo only just there: for a voice or a piano",
        [0.30, 0.50, 0.25, 0.45, 0.50, 0.40, 0.40, 0.52, 0.50, 0.50, 0.40, 0.00, 0.00, 0.80, 0.26]),
    of(DOME, "Observatory Floor", "the sound goes round and comes back to you: for one flute, one voice, one note at a time",
        [0.50, 0.62, 0.35, 0.50, 0.50, 0.40, 0.50, 0.80, 0.50, 0.50, 0.40, 0.00, 0.00, 1.00, 0.28]),
    of(DOME, "Station Concourse", "tile, glass and a long way up: for announcements, or a snare that should turn heads",
        [0.42, 0.80, 0.40, 0.75, 0.35, 0.62, 0.65, 0.88, 0.50, 0.50, 0.40, 0.00, 0.00, 1.00, 0.33]),
    of(DOME, "Winter Cistern", "brick, black water and thirteen seconds: for drones and single low notes",
        [0.85, 0.45, 0.50, 0.20, 0.72, 0.25, 0.85, 0.60, 0.50, 0.50, 0.40, 0.00, 0.50, 1.00, 0.36]),
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(PLATE, "Ten Past Nine", "the everyday plate, held back behind the words: for a lead voice",
        [0.48, 0.50, 0.40, 0.60, 0.50, 0.62, 0.40, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 1.00, 0.28]),
    of(PLATE, "Shop Window", "one second, bright and all at the front: for a snare or a strummed acoustic",
        [0.25, 0.40, 0.00, 0.90, 0.30, 0.68, 0.40, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 0.80, 0.33]),
    of(PLATE, "Twenty to One", "long, dark and late: for a ballad sung close to the microphone",
        [0.74, 0.50, 0.55, 0.25, 0.65, 0.40, 0.40, 0.50, 0.50, 0.50, 0.40, 0.00, 0.00, 1.00, 0.32]),
    of(PLATE, "Corrugated Shed", "a small thin sheet, all top and no body: for shakers, claps and a rhythm guitar",
        [0.35, 0.08, 0.12, 0.95, 0.10, 0.78, 0.40, 0.50, 0.85, 0.50, 0.40, 0.00, 0.00, 0.50, 0.38]),
    of(PLATE, "Canal at Dawn", "wide and gently moving: for an electric piano or a held string chord",
        [0.62, 0.80, 0.30, 0.50, 0.50, 0.40, 0.40, 0.50, 0.50, 0.50, 0.40, 0.00, 0.85, 1.00, 0.34]),
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(SPRING, "Open Garage", "the plain spring: for a clean guitar that was recorded without one",
        [0.48, 0.50, 0.20, 0.50, 0.50, 0.66, 0.40, 0.50, 0.50, 0.50, 0.40, 0.15, 0.00, 0.50, 0.28]),
    of(SPRING, "Slack Water Pier", "driven until it splashes: for low strings picked hard, loud and wet",
        [0.60, 0.62, 0.00, 0.72, 0.50, 0.74, 0.40, 0.50, 0.85, 0.50, 0.40, 0.65, 0.00, 0.60, 0.36]),
    of(SPRING, "Beach Kiosk", "a very small spring in a very small box: for a voice or an organ on an old wireless",
        [0.18, 0.08, 0.00, 0.30, 0.50, 0.85, 0.40, 0.50, 0.35, 0.50, 0.40, 0.40, 0.00, 0.10, 0.33]),
    of(SPRING, "Organ Loft", "long, soft and slow to speak: for an organ or a reed piano",
        [0.68, 0.75, 0.15, 0.35, 0.50, 0.50, 0.40, 0.50, 0.25, 0.50, 0.40, 0.00, 0.30, 0.80, 0.32]),
    of(SPRING, "Power Cut", "no bottom, all splash, four seconds: for one drum hit thrown into the dark",
        [0.75, 0.90, 0.00, 0.60, 0.50, 0.85, 0.40, 0.50, 0.65, 0.50, 0.40, 0.40, 0.00, 0.90, 0.47]),
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(GATED, "Lift Doors", "full, level, and then shut: for a snare or a tom",
        [0.50, 0.50, 0.00, 0.60, 0.50, 0.40, 0.40, 0.50, 0.50, 0.50, 0.15, 0.50, 0.00, 1.00, 0.36]),
    of(GATED, "Concrete Underpass", "big, squashed and swelling until it stops: for toms and a slow backbeat",
        [0.70, 0.80, 0.10, 0.42, 0.70, 0.40, 0.40, 0.50, 0.50, 0.62, 0.30, 0.60, 0.00, 1.00, 0.32]),
    of(GATED, "Shutter at Eight", "a tenth of a second, felt more than heard: for a thin kick, a bass or a rhythm part",
        [0.18, 0.25, 0.00, 0.50, 0.65, 0.30, 0.40, 0.50, 0.50, 0.35, 0.35, 0.20, 0.00, 0.80, 0.31]),
    of(GATED, "Ferry Ramp", "slopes off and closes softly: for a voice that needs a room and no tail",
        [0.75, 0.60, 0.30, 0.40, 0.50, 0.40, 0.40, 0.50, 0.50, 0.20, 0.85, 0.00, 0.00, 1.00, 0.30]),
    // time  size  pre   tone  bass  low   dist  echo  chirp shape edge  drive motn  width mix
    of(REVERSE, "Tide up the Slipway", "comes in behind a word and breaks: for the end of a line, or a copy moved early",
        [0.67, 0.50, 0.00, 0.60, 0.50, 0.60, 0.40, 0.50, 0.50, 0.50, 0.30, 0.00, 0.00, 1.00, 0.40]),
    of(REVERSE, "Fog off the Field", "slow and dark, with no edge to it: for guitars and pads that never quite begin",
        [0.95, 0.70, 0.10, 0.20, 0.50, 0.40, 0.40, 0.50, 0.50, 0.30, 0.80, 0.00, 0.00, 1.00, 0.70]),
    of(REVERSE, "Swing Door", "a quarter of a second, all of it at the end: for a drum pulled backwards",
        [0.27, 0.30, 0.00, 0.70, 0.50, 0.66, 0.40, 0.50, 0.50, 0.75, 0.10, 0.30, 0.00, 0.80, 0.38]),
    of(REVERSE, "Lamps Coming On", "a second and a half of rising light: for the bar that leads into a chorus",
        [0.89, 0.50, 0.00, 0.85, 0.50, 0.70, 0.40, 0.50, 0.50, 0.65, 0.20, 0.00, 0.00, 1.00, 0.42]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_fx::{spec_for, VERB_PATH};
    use crate::units::verb::VerbParams;

    /// **Law 2: a fresh bay, an Init and "Sitting Room" are one sound.** The
    /// panel's defaults, the kernel's and the first preset, all sixteen.
    ///
    /// Undone (one default of the panel's moved), it names the dial.
    #[test]
    fn the_verb_starts_on_the_sitting_room_whichever_way_it_starts() {
        let spec = spec_for(VERB_PATH).expect("the Verb is registered");
        let first = &FACTORY[0];
        assert_eq!((first.name, first.category()), (START, "Room"));
        let mut kernel = VerbParams::default();
        assert_eq!(spec.params.len(), first.set.len());
        for (p, set) in spec.params.iter().zip(first.set) {
            assert_eq!(p.default, set, "{}: the panel and the preset", p.symbol);
            assert_eq!(kernel.dial_mut(p.id).copied(), Some(set), "{}: the kernel and the preset", p.symbol);
        }
        assert_eq!(VerbParams::from_values(&first.set), kernel);
    }

    /// **The table is one a menu can show**: thirty-three, the categories in
    /// the order of the keys and each with more than one, every name its own
    /// and short enough, every line in plain letters, every dial on its
    /// travel and the category on a step.
    ///
    /// Undone (a preset put among another category's), it names it.
    #[test]
    fn the_presets_stand_in_the_order_of_the_keys_and_say_what_they_are() {
        let kinds: Vec<usize> = FACTORY.iter().map(|f| kind_of(f.set[0])).collect();
        for (pair, two) in kinds.windows(2).zip(FACTORY.windows(2)) {
            assert!(pair[0] <= pair[1], "{} stands after {}", two[1].name, two[0].name);
        }
        let of_each = [6, 5, 4, 5, 5, 4, 4];
        for (kind, want) in of_each.into_iter().enumerate() {
            let n = kinds.iter().filter(|k| **k == kind).count();
            assert_eq!(n, want, "{}", KIND_LABELS[kind]);
        }
        for (i, f) in FACTORY.iter().enumerate() {
            assert!(f.name.len() <= 24 && f.about.len() <= 100, "{}: too long for the menu", f.name);
            let plain = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || " ,:.'".contains(c));
            assert!(plain(f.name) && plain(f.about) && !f.about.is_empty(), "{}: {}", f.name, f.about);
            assert!(FACTORY[..i].iter().all(|g| g.name != f.name), "two called {}", f.name);
            assert_eq!(f.set[0], kinds[i] as f32 / 6.0, "{}: between two keys", f.name);
            assert!(f.set.iter().all(|v| (0.0..=1.0).contains(v)), "{}: a dial past its end", f.name);
        }
    }

    /// **A line that names a time tells the truth**: the seconds in it are
    /// the seconds TIME reads, to a tenth.
    ///
    /// Undone (Winter Cistern's TIME at noon), it lasts 5 s and not thirteen.
    #[test]
    fn the_seconds_in_a_line_are_the_seconds_on_the_dial() {
        use crate::units::verb::time_s;
        for (name, words, secs) in [
            ("Town Hall at Ten", "two seconds", 2.0),
            ("House Lights Down", "three seconds", 3.0),
            ("Winter Cistern", "thirteen seconds", 13.0),
            ("Shop Window", "one second", 1.0),
            ("Power Cut", "four seconds", 4.0),
            ("Shutter at Eight", "a tenth of a second", 0.1),
            ("Swing Door", "a quarter of a second", 0.25),
            ("Lamps Coming On", "a second and a half", 1.5),
        ] {
            let f = FACTORY.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{name} is gone"));
            assert!(f.about.contains(words), "{name} no longer says {words:?}");
            let reads = time_s(kind_of(f.set[0]), f.set[1]);
            assert!((reads / secs - 1.0f32).abs() < 0.1, "{name} says {words:?} and lasts {reads:.2} s");
        }
    }

    /// **Stepping through them is no jump in level, and every one is heard.**
    /// A guitar's chords, four seconds and a little of what follows: with any
    /// of them in, it is between 1 dB quieter and 3 dB louder than without, by
    /// the meter's own weighting; and what the reverb adds stands no more than
    /// 16 dB under it. Measured: -0.1 (Fog off the Field) to 2.6 (Concrete
    /// Underpass), and 14 under it at the most (Sitting Room).
    ///
    /// Undone (Concrete Underpass as it was first drawn, DRIVE 80% and MIX at
    /// 0.40), it is 5.5 dB louder.
    #[test]
    fn no_preset_is_a_jump_in_level_and_none_is_silent() {
        use crate::audition::{guitar, mono, Phrase, Pickup, RATE};
        use crate::units::verb::{mix_gains, Verb};
        let (long, rest) = ((4.0 * RATE) as usize, (0.3 * RATE) as usize);
        let mut dry = mono(&guitar(Phrase::Verse, Pickup::Neck));
        dry.resize(long, 0.0);
        dry.resize(long + rest, 0.0);
        let top = dry.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        dry.iter_mut().for_each(|v| *v *= 0.5 / top);
        // Energy as the loudness meter weighs it, without its gate, which
        // would leave out the rests this is about.
        let weighed = |x: &[f32]| -> f64 {
            let shelf = [1.535_124_86, -2.691_696_19, 1.198_392_81, -1.690_659_29, 0.732_480_77];
            let high = [1.0, -2.0, 1.0, -1.990_047_45, 0.990_072_25];
            let mut z = [[0.0f64; 2]; 2];
            let mut sum = 0.0;
            for v in x {
                let mut y = f64::from(*v);
                for (c, z) in [shelf, high].iter().zip(&mut z) {
                    let o = c[0] * y + z[0];
                    *z = [c[1] * y - c[3] * o + z[1], c[2] * y - c[4] * o];
                    y = o;
                }
                sum += y * y;
            }
            sum
        };
        let db = |x: f64| 10.0 * x.max(1e-30).log10();
        let was = weighed(&dry);
        for f in &FACTORY {
            let set = VerbParams::from_values(&f.set);
            let mut verb = Verb::new(RATE);
            verb.set(&set);
            let (mut l, mut r) = (dry.clone(), dry.clone());
            for (l, r) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                verb.process(l, r);
            }
            let adds = db(0.5 * (weighed(&l) + weighed(&r)) / was);
            assert!((-1.0..3.0).contains(&adds), "{} is {adds:+.1} dB against none", f.name);
            let kept = mix_gains(set.mix).0;
            for ear in [&mut l, &mut r] {
                ear.iter_mut().zip(&dry).for_each(|(e, d)| *e -= kept * d);
            }
            let wet = db(0.5 * (weighed(&l) + weighed(&r)) / was);
            assert!(wet > -16.0, "{} is {wet:.1} dB under what goes in", f.name);
        }
    }
}
