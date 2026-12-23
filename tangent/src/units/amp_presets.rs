//! **The amp's factory presets**: forty tones, each one the amp and the
//! seven pedals in front of it, written in the words on their panels.
//!
//! **The first is the one a fresh amp opens on** ([`START`]): the amp clean
//! and a little warm, a breath of its own spring, every pedal there and off.
//! It is the panel's own defaults (`builtin_fx::AMP_FACE_PARAMS`), so an amp
//! is on it however it arrives and nothing has to be loaded to put it there.
//! `factory::TABLES` names it, and a test there holds the two together.
//!
//! What a session guitarist carried in the 1970s and 80s, from three places:
//! the slick band records of Japan, the samba and bossa ballads of Brazil,
//! the American radio of the same years. Clean first, because the amp is: a
//! big tube combo with its volume where the notes stay clear, and what makes
//! one of these different from the next is mostly the pedals, the microphone
//! and the room. Ten of them push it, and only those break up on a chord.
//!
//! **The first eighteen use the seven pedals a new amp has, in their usual
//! places, and the twenty-two after them use whatever the sound asks for**:
//! an EQ, a tape, a phaser, an imager, a crusher, the Verb by any of its seven
//! keys, and in a few of them another order, because there the order is the
//! sound. No two of those have the same pedals in circuit, and
//! `amp_variety.rs` counts the rest of what keeps them apart.
//!
//! **A place that nothing stands in is still filled**, with one of the usual
//! pedals switched off, so that stepping from one to the next never leaves a
//! hole in the board; the reverb that stands there is the Verb, as on a new
//! amp's board. What a file says of a pedal is whether it is on. Of the amp it
//! says no such thing: an amp switched off takes its board out with it, and
//! loading a preset does not turn it back on.
//!
//! **A new one goes at the end of the table**, whatever its group: the menu
//! sorts, and a test that walks the table loads each at a moment of a held
//! chord that must not move. Voice it with the bench in `amp_bench.rs`, which
//! reads a candidate from a file, any pedals in any order, and says in seconds
//! what the tests below will.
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

/// **The menu's categories, in the order it has them**, which is the owner's.
/// Every preset below is in one of them, the start as well.
pub const CATEGORIES: [&str; 6] = ["Clean", "Driven", "Warm/Classic", "Ambient", "Modulated", "Experimental"];

/// The preset a fresh amp is on.
pub const START: &str = "Front Door";

/// **The panel these are written from**, and what an amp that says nothing
/// about a knob has at it: where every knob stood on a fresh amp until it
/// began to open on [`START`].
///
/// Not the knobs' defaults, which are where a fresh amp stands today. A bay
/// or a preset from before a knob had a line of its own was heard with the
/// knob here, and goes on being (`builtin_fx::absent_reads_as`, which alone
/// knows about the two an old amp did not have at all); and each preset below
/// names only the knobs it moves from here, so a fresh amp can be voiced
/// again without one of them changing.
pub const AT_REST: [(&str, f32); 14] = [
    ("bright", 0.0),
    ("volume", 0.7),
    ("treble", 0.5),
    ("middle", 0.5),
    ("bass", 0.5),
    ("vib_on", 0.0),
    ("vib_speed", 0.35),
    ("vib_depth", 0.0),
    ("vib_stereo", 0.0),
    ("reverb", 0.22),
    ("cab", 1.0),
    ("mic_pos", 0.35),
    ("mic_dist", 0.15),
    ("output", 0.5),
];

/// Where `symbol` stands on that panel.
pub fn at_rest(symbol: &str) -> Option<f32> {
    AT_REST.iter().find(|(s, _)| *s == symbol).map(|(_, v)| *v)
}

/// One shipped tone.
pub struct Factory {
    pub name: &'static str,
    /// Its group in the menu, one of [`CATEGORIES`].
    pub category: &'static str,
    pub about: &'static str,
    /// `(symbol, value)` for every one of the amp's dials that is not where
    /// [`AT_REST`] has it.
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
const EQ: &str = "@tangent-eq";
const TAPE: &str = "@tangent-tape";
const PHASER: &str = "@tangent-phaser";
const IMAGER: &str = "@tangent-imager";
const BITCRUSH: &str = "@tangent-bitcrush";
const VERB: &str = "@tangent-verb";

/// The cabinet knob's middle position; its last is two twelves.
const ONE_TWELVE: f32 = 0.5;

/// The Verb's keys, as its first dial has them. A Room is where it rests.
const KIND_HALL: f32 = 1.0 / 6.0;
const KIND_DOME: f32 = 2.0 / 6.0;
const KIND_PLATE: f32 = 3.0 / 6.0;
const KIND_SPRING: f32 = 4.0 / 6.0;
const KIND_GATED: f32 = 5.0 / 6.0;
const KIND_REVERSE: f32 = 1.0;

/// Six stages of a phaser, which is three notches.
const SIX_STAGES: f32 = 2.0 / 3.0;

pub const FACTORY: [Factory; 40] = [
    // Three decisions, all against the panel at noon, which hands the middle
    // of a guitar on about 20 dB under its top. The middle nearly up and the
    // other two nearly down is where this tone stack passes the most even
    // copy; the microphone off to the side and back from one speaker takes
    // off the edge that leaves; and the spring stands a good way behind the
    // note, there when the hand stops.
    Factory {
        name: START,
        category: "Clean",
        about: "the amp as it comes, clean and a little warm, a breath of spring: turn it from here",
        amp: &[("volume", 0.75), ("treble", 0.15), ("middle", 0.9), ("bass", 0.08), ("reverb", 0.1), ("cab", ONE_TWELVE), ("mic_pos", 0.85), ("mic_dist", 0.6), ("output", 0.625)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Room Twelve",
        category: "Clean",
        about: "the amp and nothing else, a little spring behind it: for any part that wants to be plain",
        amp: &[("volume", 0.81), ("bass", 0.44), ("reverb", 0.26), ("output", 0.355)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Morning Downbeat",
        category: "Clean",
        about: "compressed, close and dry, as if into the desk: for the take at ten in the morning",
        amp: &[("bright", 1.0), ("volume", 0.55), ("treble", 0.47), ("middle", 0.7), ("bass", 0.4), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_dist", 0.05), ("output", 0.585)],
        board: [on(COMP, &[("threshold", 0.62), ("release", 0.45), ("makeup", 0.62), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Seventeenth Floor",
        category: "Modulated",
        about: "a slow chorus thrown wide and a bright plate: for ninths picked a string at a time over the lights",
        amp: &[("bright", 1.0), ("volume", 0.55), ("treble", 0.6), ("middle", 0.35), ("bass", 0.35), ("reverb", 0.1), ("output", 0.44)],
        board: [on(COMP, &[("threshold", 0.68), ("ratio", 0.35), ("makeup", 0.58), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.2), ("depth", 0.75), ("width", 1.0), ("tone", 0.8), ("mix", 0.95)]), off(TREM), off(ECHO), on(PLATE, &[("decay", 0.3), ("predelay", 0.15), ("width", 1.0), ("mix", 0.35)])],
    },
    Factory {
        name: "Ticket Gate",
        category: "Clean",
        about: "short, bright and held tight: for sixteenths high on the neck, on time to the second",
        amp: &[("bright", 1.0), ("volume", 0.58), ("treble", 0.65), ("middle", 0.35), ("bass", 0.52), ("reverb", 0.05), ("cab", ONE_TWELVE), ("mic_pos", 0.12), ("mic_dist", 0.08), ("output", 0.37)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.65), ("attack", 0.25), ("release", 0.3), ("makeup", 0.7), ("key_hpf", 1.0)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Parking Level Two",
        category: "Clean",
        about: "one hard repeat off a concrete wall: for a muted line that doubles the bass",
        amp: &[("volume", 0.6), ("treble", 0.6), ("middle", 0.65), ("bass", 0.4), ("reverb", 0.0), ("mic_pos", 0.3), ("output", 0.455)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.5), ("attack", 0.4), ("release", 0.35), ("makeup", 0.66), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.34), ("feedback", 0.08), ("tone", 0.7), ("mix", 0.6)]), off(VERB)],
    },
    Factory {
        name: "Saturday Market",
        category: "Warm/Classic",
        about: "dry, woody and forward, the middle up: for a samba with the thumb on the bass strings",
        amp: &[("volume", 0.65), ("treble", 0.35), ("middle", 0.95), ("bass", 0.15), ("reverb", 0.12), ("cab", ONE_TWELVE), ("mic_pos", 0.45), ("mic_dist", 0.3), ("output", 0.63)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Afternoon Shade",
        category: "Warm/Classic",
        about: "round and soft, the top taken off: for a bossa chord melody played with the fingers",
        amp: &[("volume", 0.63), ("treble", 0.2), ("middle", 0.64), ("reverb", 0.15), ("mic_pos", 0.74), ("mic_dist", 0.35), ("output", 0.605)],
        board: [on(COMP, &[("threshold", 0.62), ("ratio", 0.39), ("attack", 0.5), ("release", 0.6), ("makeup", 0.57), ("key_hpf", 0.35)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), on(PLATE, &[("decay", 0.12), ("width", 0.7), ("mix", 0.3)])],
    },
    Factory {
        name: "Downstairs Bar",
        category: "Warm/Classic",
        about: "a small combo in a low room, dark, the microphone at the edge: for walking under a singer",
        amp: &[("volume", 0.87), ("treble", 0.06), ("middle", 0.91), ("bass", 0.12), ("reverb", 0.18), ("cab", ONE_TWELVE), ("mic_pos", 1.0), ("mic_dist", 0.55), ("output", 0.45)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Ceiling Fan",
        category: "Modulated",
        about: "the amp's own vibrato, slow and deep, and the spring up: for a ballad with room in it",
        amp: &[("volume", 0.66), ("treble", 0.47), ("bass", 0.13), ("vib_on", 1.0), ("vib_speed", 0.1), ("vib_depth", 0.55), ("reverb", 0.35), ("mic_pos", 0.36), ("mic_dist", 0.19), ("output", 0.775)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Cabin Lights",
        category: "Ambient",
        about: "chords that sway from speaker to speaker and hang: for the last flight, everyone asleep",
        amp: &[("volume", 0.68), ("treble", 0.54), ("middle", 0.45), ("bass", 0.18), ("reverb", 0.0), ("mic_pos", 0.29), ("mic_dist", 0.11), ("output", 0.605)],
        board: [off(COMP), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.08), ("depth", 0.6), ("tone", 0.5), ("mix", 0.6)]), on(TREM, &[("speed", 0.0), ("depth", 0.42), ("stereo", 1.0)]), off(ECHO), on(PLATE, &[("decay", 0.7), ("predelay", 0.3), ("width", 1.0), ("mix", 0.6)])],
    },
    Factory {
        name: "Outer Loop",
        category: "Ambient",
        about: "clean and wide, the echo a dotted eighth behind: for a line that drives itself at night",
        amp: &[("bright", 1.0), ("volume", 0.6), ("middle", 0.45), ("bass", 0.35), ("reverb", 0.1), ("output", 0.42)],
        board: [on(COMP, &[("threshold", 0.65), ("ratio", 0.4), ("makeup", 0.62), ("key_hpf", 0.8)]), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.15), ("depth", 0.5), ("width", 1.0), ("tone", 0.6), ("mix", 0.6)]), off(TREM), on(ECHO, &[("time", 0.663), ("feedback", 0.4), ("tone", 0.45), ("mix", 0.6)]), off(VERB)],
    },
    // The compressor here holds the filter's follower down as well as the
    // peaks: the wah stands wide open from a level of about -15 dBFS, so with
    // any makeup in front of it there is nothing left for the pick to open.
    // What that costs is put back at the amp.
    Factory {
        name: "Arcade Floor",
        category: "Experimental",
        about: "a filter that opens as hard as you pick: for a funk part that talks back",
        amp: &[("volume", 0.82), ("treble", 0.36), ("middle", 0.62), ("bass", 0.41), ("reverb", 0.05), ("cab", ONE_TWELVE), ("mic_pos", 0.3), ("mic_dist", 0.13), ("output", 0.725)],
        board: [on(COMP, &[("threshold", 0.8), ("release", 0.45), ("makeup", 0.42)]), on(WAH, &[("sens", 0.85), ("base", 0.36), ("q", 0.58), ("mix", 0.7)]), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Dry Lake",
        category: "Ambient",
        about: "the spring turned well up and nothing in a hurry: for a slide, or two strings held to the horizon",
        amp: &[("treble", 0.6), ("middle", 0.6), ("bass", 0.25), ("reverb", 0.55), ("mic_pos", 0.2), ("mic_dist", 0.4), ("output", 0.495)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.4), ("release", 0.6), ("makeup", 0.62), ("key_hpf", 0.7)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Gravel Turnout",
        category: "Driven",
        about: "the amp up to where it starts to answer back: for eighths with the windows down",
        amp: &[("bright", 1.0), ("volume", 0.88), ("treble", 0.69), ("middle", 0.55), ("bass", 0.25), ("mic_pos", 0.29), ("output", 0.205)],
        board: [on(COMP, &[("threshold", 0.68), ("ratio", 0.31), ("attack", 0.65), ("release", 0.45), ("makeup", 0.61), ("key_hpf", 0.89)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Hillside Drive",
        category: "Driven",
        about: "a little gain into an amp that is already full, one echo behind: for a solo that sings",
        amp: &[("volume", 0.86), ("treble", 0.49), ("middle", 0.7), ("bass", 0.35), ("reverb", 0.15), ("output", 0.345)],
        board: [off(COMP), off(WAH), on(DRIVE, &[("drive", 0.12), ("tone", 0.55), ("level", 0.5)]), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.62), ("feedback", 0.3), ("tone", 0.4), ("mix", 0.35)]), off(VERB)],
    },
    Factory {
        name: "Long Shadows",
        category: "Driven",
        about: "smooth, all middle, the notes held up by the pedal and a plate: for the chorus out",
        amp: &[("volume", 0.6), ("treble", 0.4), ("middle", 0.9), ("bass", 0.35), ("reverb", 0.0), ("mic_pos", 0.5), ("output", 0.375)],
        board: [on(COMP, &[("threshold", 0.6), ("makeup", 0.58), ("key_hpf", 0.8)]), off(WAH), on(DRIVE, &[("drive", 0.6), ("tone", 0.35), ("level", 0.6), ("symmetry", 1.0)]), off(CHORUS), off(TREM), off(ECHO), on(PLATE, &[("decay", 0.45), ("predelay", 0.2), ("width", 1.0), ("mix", 0.4)])],
    },
    Factory {
        name: "Standing Room",
        category: "Driven",
        about: "the volume all the way round and a clean push into it: for whole chords, late, with the drummer",
        amp: &[("volume", 1.0), ("middle", 0.7), ("bass", 0.27), ("reverb", 0.1), ("mic_dist", 0.24), ("output", 0.14)],
        board: [on(COMP, &[("threshold", 1.0), ("ratio", 0.0), ("makeup", 0.69)]), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    // ── the twenty-two after them, group by group ──
    // With no cabinet there is no speaker to take the edge off the strings, so
    // the EQ does what little of that is wanted.
    Factory {
        name: "Drafting Room",
        category: "Clean",
        about: "no speaker at all, straight into the desk, flat and quick: for sixteenths that have to be neat",
        amp: &[("volume", 0.56), ("treble", 0.2), ("middle", 1.0), ("bass", 0.2), ("reverb", 0.0), ("cab", 0.0), ("output", 0.825)],
        board: [on(COMP, &[("threshold", 0.63), ("ratio", 0.45), ("attack", 0.32), ("release", 0.36), ("makeup", 0.61), ("key_hpf", 0.6)]), on(EQ, &[("b2_on", 1.0), ("b2_freq", 0.434), ("b2_gain", 0.436), ("b4_on", 1.0), ("b4_freq", 0.727), ("b4_gain", 0.561), ("b5_on", 1.0), ("b5_kind", 0.8), ("b5_freq", 0.813)]), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Both Ends of the Sofa",
        category: "Clean",
        about: "one guitar that sits on both sides of you, in a small room: for open chords strummed under a voice",
        amp: &[("volume", 0.62), ("middle", 0.62), ("bass", 0.14), ("reverb", 0.0), ("mic_dist", 0.85), ("output", 0.67)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), on(IMAGER, &[("ensemble", 0.75), ("mono_below", 0.4)]), off(ECHO), on(VERB, &[("time", 0.456), ("size", 0.42), ("predelay", 0.1), ("tone", 0.48), ("low_cut", 0.55), ("distance", 0.42), ("mix", 0.31)])],
    },
    // The Verb's gate, shut again before the next stroke.
    Factory {
        name: "Quarry Gate",
        category: "Driven",
        about: "a slab of stone behind every stroke, then nothing: for a riff on the low strings with gaps in it",
        amp: &[("volume", 0.6), ("middle", 0.6), ("bass", 0.75), ("reverb", 0.0), ("mic_pos", 0.25), ("mic_dist", 0.05), ("output", 0.45)],
        board: [off(COMP), off(WAH), on(DRIVE, &[("drive", 0.2), ("tone", 0.55), ("level", 0.55), ("symmetry", 1.0)]), off(CHORUS), off(TREM), off(ECHO), on(VERB, &[("kind", KIND_GATED), ("time", 0.38), ("size", 0.25), ("predelay", 0.0), ("tone", 0.42), ("low_cut", 0.7), ("shape", 0.6), ("edge", 0.1), ("drive", 0.25), ("width", 1.0), ("mix", 0.4)])],
    },
    Factory {
        name: "Heat off the Road",
        category: "Driven",
        about: "a thick pedal and a slow phaser after it, three notches that ring: for whole chords held down",
        amp: &[("volume", 0.62), ("middle", 0.7), ("bass", 0.55), ("reverb", 0.0), ("mic_pos", 0.42), ("output", 0.54)],
        board: [off(COMP), off(WAH), on(DRIVE, &[("drive", 0.28), ("tone", 0.6), ("level", 0.5)]), on(PHASER, &[("rate", 0.283), ("depth", 0.78), ("feedback", 0.55), ("stages", SIX_STAGES), ("mix", 0.9)]), off(TREM), off(ECHO), off(VERB)],
    },
    // The EQ stands in front of the drive: it takes the floor out before the
    // pedal can thicken it, and what is left is what breaks up. The amp's Bass
    // is down as well, for the low notes the pedal makes out of a chord.
    Factory {
        name: "Upstairs Window",
        category: "Driven",
        about: "the middle pushed hard into the pedal, all nose and no floor: for a lead that cuts through a band",
        amp: &[("volume", 0.92), ("treble", 0.1), ("bass", 0.1), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_dist", 0.0), ("output", 0.22)],
        board: [off(COMP), on(EQ, &[("b1_on", 1.0), ("b1_kind", 0.6), ("b1_freq", 0.333), ("b1_q", 0.481), ("b3_on", 1.0), ("b3_freq", 0.58), ("b3_gain", 0.645), ("b3_q", 0.527)]), on(DRIVE, &[("drive", 0.95), ("level", 0.8), ("symmetry", 1.0)]), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Airing Cupboard",
        category: "Warm/Classic",
        about: "off a slow reel, soft at both ends and a little unsteady: for close chords in the evening",
        amp: &[("volume", 0.62), ("treble", 0.35), ("middle", 1.0), ("bass", 0.07), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_pos", 0.7), ("mic_dist", 0.45), ("output", 0.805)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), on(TAPE, &[("drive", 0.55), ("bump", 0.2), ("roll", 0.45), ("hiss", 0.0), ("speed", 0.0), ("flutter", 0.42), ("rate", 0.6), ("wow_range", 1.0), ("age", 0.14)]), off(VERB)],
    },
    // The tremolo stands behind the spring, so the splash is chopped with the
    // note. The other way about, the spring goes on ringing through the gaps.
    Factory {
        name: "Motel Pool in October",
        category: "Warm/Classic",
        about: "a long spring and then a tremolo, so that the splash throbs as well: for two strings and a slow song",
        amp: &[("middle", 0.62), ("bass", 0.3), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_pos", 0.32), ("mic_dist", 0.25), ("output", 0.64)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(ECHO), on(VERB, &[("kind", KIND_SPRING), ("time", 0.63), ("size", 0.66), ("predelay", 0.0), ("tone", 0.62), ("low_cut", 0.65), ("chirp", 0.85), ("drive", 0.3), ("width", 0.7), ("mix", 0.45)]), on(TREM, &[("speed", 0.45)])],
    },
    Factory {
        name: "Net Curtains",
        category: "Warm/Classic",
        about: "round chords with two soft notches going by under them, once in a bar: for sevenths and a singer",
        amp: &[("treble", 0.42), ("middle", 0.75), ("bass", 0.18), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_pos", 0.5), ("mic_dist", 0.3), ("output", 0.73)],
        board: [on(COMP, &[("threshold", 0.62), ("ratio", 0.4), ("attack", 0.45), ("makeup", 0.57), ("key_hpf", 0.4)]), off(WAH), off(DRIVE), on(PHASER, &[("rate", 0.375), ("feedback", 0.08), ("mix", 0.8)]), off(TREM), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Lighthouse Road",
        category: "Ambient",
        about: "a phaser, one side up as the other goes down, and four seconds of hall: for a chord every two bars",
        amp: &[("volume", 0.62), ("treble", 0.55), ("middle", 0.7), ("bass", 0.08), ("reverb", 0.0), ("output", 0.655)],
        board: [off(COMP), off(WAH), off(DRIVE), on(PHASER, &[("rate", 0.273), ("depth", 0.66), ("feedback", 0.18), ("stereo", 1.0)]), off(TREM), off(ECHO), on(VERB, &[("kind", KIND_HALL), ("time", 0.75), ("size", 0.62), ("predelay", 0.4), ("bass", 0.4), ("low_cut", 0.62), ("distance", 0.7), ("width", 1.0), ("mix", 0.46)])],
    },
    Factory {
        name: "Empty Planetarium",
        category: "Ambient",
        about: "a dome ten seconds deep that hands the note back: turn the guitar's volume up behind each chord",
        amp: &[("volume", 0.62), ("treble", 0.35), ("middle", 1.0), ("bass", 0.03), ("reverb", 0.0), ("mic_pos", 0.4), ("output", 0.71)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), on(VERB, &[("kind", KIND_DOME), ("time", 0.84), ("size", 0.62), ("predelay", 0.25), ("bass", 0.25), ("low_cut", 0.68), ("distance", 0.6), ("echo", 0.75), ("motion", 0.35), ("width", 1.0), ("mix", 0.47)])],
    },
    Factory {
        name: "Slow Thaw",
        category: "Ambient",
        about: "each chord comes up out of nothing after the hand has gone, and shimmers: a pad with no pick in it",
        amp: &[("volume", 0.62), ("treble", 0.45), ("middle", 0.7), ("bass", 0.12), ("reverb", 0.0), ("output", 0.695)],
        board: [off(COMP), off(WAH), off(DRIVE), on(CHORUS, &[("rate", 0.07), ("depth", 0.85), ("width", 1.0), ("tone", 0.5), ("mix", 0.85)]), off(TREM), off(ECHO), on(VERB, &[("kind", KIND_REVERSE), ("time", 0.907), ("size", 0.88), ("tone", 0.45), ("low_cut", 0.54), ("shape", 0.16), ("edge", 0.92), ("width", 1.0), ("mix", 0.88)])],
    },
    Factory {
        name: "Across the Reservoir",
        category: "Ambient",
        about: "a lead that has come a long way over water, dark, late and singing: for the end of the song",
        amp: &[("volume", 0.62), ("treble", 0.4), ("middle", 0.85), ("bass", 0.25), ("reverb", 0.0), ("mic_pos", 0.6), ("output", 0.625)],
        board: [on(COMP, &[("threshold", 0.67), ("ratio", 0.37), ("attack", 0.38), ("release", 0.55), ("makeup", 0.53), ("key_hpf", 0.7)]), off(WAH), on(DRIVE, &[("drive", 0.25), ("tone", 0.28), ("level", 0.52)]), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.692), ("feedback", 0.36), ("tone", 0.11), ("mix", 0.38)]), on(VERB, &[("kind", KIND_PLATE), ("time", 0.75), ("size", 0.65), ("predelay", 0.65), ("tone", 0.18), ("bass", 0.38), ("low_cut", 0.62), ("width", 1.0), ("mix", 0.3)])],
    },
    Factory {
        name: "Poplars in the Wind",
        category: "Modulated",
        about: "a phaser too quick and too shallow to follow, all shimmer: for chords picked apart high on the neck",
        amp: &[("bright", 1.0), ("volume", 0.58), ("treble", 0.58), ("bass", 0.2), ("reverb", 0.0), ("mic_pos", 0.2), ("mic_dist", 0.65), ("output", 0.63)],
        board: [off(COMP), off(WAH), off(DRIVE), on(PHASER, &[("rate", 0.885), ("depth", 0.24), ("feedback", 0.2), ("stages", 1.0), ("mix", 0.7)]), off(TREM), off(ECHO), off(VERB)],
    },
    // The phaser stands behind the echo: each repeat meets the notches
    // somewhere else on their way.
    Factory {
        name: "Passing Carriages",
        category: "Modulated",
        about: "an echo into a phaser, so every repeat comes back another colour: for a muted line that drives",
        amp: &[("volume", 0.65), ("treble", 0.55), ("middle", 0.6), ("bass", 0.15), ("reverb", 0.0), ("output", 0.58)],
        board: [off(COMP), off(WAH), off(DRIVE), off(TREM), on(ECHO, &[("time", 0.6634), ("feedback", 0.5), ("tone", 0.65), ("mix", 0.66)]), on(PHASER, &[("rate", 0.36), ("depth", 0.65), ("feedback", 0.42), ("stages", SIX_STAGES), ("stereo", 0.28), ("mix", 0.88)]), off(VERB)],
    },
    // The phaser at two stages is the lean in pitch and tone of a horn going
    // round, and the tremolo, thrown from side to side, is where it points.
    Factory {
        name: "Fairground in the Rain",
        category: "Modulated",
        about: "a horn that turns six times a second, with some growl in it: for an organ's part on a guitar",
        amp: &[("volume", 0.84), ("treble", 0.45), ("middle", 0.8), ("bass", 0.36), ("reverb", 0.0), ("mic_pos", 0.4), ("mic_dist", 0.65), ("output", 0.365)],
        board: [off(COMP), off(WAH), on(DRIVE, &[("drive", 0.04), ("level", 0.56)]), on(PHASER, &[("rate", 0.9402), ("feedback", 0.0), ("stages", 0.0), ("stereo", 0.5), ("mix", 0.8)]), on(TREM, &[("speed", 0.62), ("depth", 0.46), ("stereo", 1.0)]), off(ECHO), off(VERB)],
    },
    Factory {
        name: "Houseboat Lounge",
        category: "Modulated",
        about: "the pitch itself leans over and comes back, in a low wooden room: for chords broken slowly",
        amp: &[("volume", 0.68), ("middle", 0.7), ("bass", 0.2), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_pos", 0.45), ("mic_dist", 0.3), ("output", 0.585)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), on(TAPE, &[("drive", 0.42), ("wobble", 0.56), ("hiss", 0.0), ("flutter", 0.1), ("rate", 0.57), ("wow_range", 1.0)]), on(VERB, &[("time", 0.62), ("size", 0.45), ("predelay", 0.15), ("tone", 0.3), ("bass", 0.42), ("low_cut", 0.66), ("distance", 0.6), ("mix", 0.37)])],
    },
    // No pedal at all: this one is the amp's own vibrato.
    Factory {
        name: "Rope Bridge",
        category: "Modulated",
        about: "the amp's vibrato thrown from one speaker to the other: for chords with nothing else on",
        amp: &[("volume", 0.72), ("middle", 0.6), ("bass", 0.15), ("vib_on", 1.0), ("vib_speed", 0.22), ("vib_depth", 0.5), ("vib_stereo", 1.0), ("reverb", 0.0), ("output", 0.675)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), off(ECHO), off(VERB)],
    },
    // The Verb stands in front of the drive, so what gives way is the swell
    // and not the pick, and the tape leans on the whole of it.
    Factory {
        name: "Storm Behind Glass",
        category: "Experimental",
        about: "a backwards swell driven until it is one wall, and the wall leans: for slow chords, played loud",
        amp: &[("treble", 0.45), ("middle", 0.7), ("bass", 0.35), ("reverb", 0.0), ("mic_pos", 0.45), ("output", 0.44)],
        board: [off(COMP), off(WAH), off(CHORUS), off(TREM), on(VERB, &[("kind", KIND_REVERSE), ("time", 0.566), ("size", 0.7), ("predelay", 0.0), ("tone", 0.6), ("low_cut", 0.68), ("shape", 0.4), ("edge", 0.3), ("width", 1.0), ("mix", 0.58)]), on(DRIVE, &[("drive", 0.18), ("tone", 0.55), ("level", 0.55)]), on(TAPE, &[("drive", 0.4), ("wobble", 0.85), ("hiss", 0.0), ("flutter", 0.0), ("rate", 0.35), ("wow_range", 1.0)])],
    },
    // The spring is the last pedal and the amp a small one played close, so the
    // box is around the crushed note and not crushed with it.
    Factory {
        name: "Radio in the Shed",
        category: "Experimental",
        about: "four bits, a cheap speaker and a spring in a small tin box: for a hook of four notes, or the intro",
        amp: &[("volume", 0.8), ("treble", 0.15), ("bass", 0.3), ("reverb", 0.0), ("cab", ONE_TWELVE), ("mic_pos", 0.4), ("mic_dist", 0.05), ("output", 0.645)],
        board: [off(COMP), on(BITCRUSH, &[("bits", 0.128), ("rate", 0.713), ("drive", 0.48), ("mix", 0.72), ("output", 0.62), ("aa", 1.0)]), on(EQ, &[("b1_on", 1.0), ("b1_kind", 0.6), ("b1_freq", 0.406), ("b1_q", 0.419), ("b3_on", 1.0), ("b3_freq", 0.625), ("b3_gain", 0.582), ("b5_on", 1.0), ("b5_kind", 0.8), ("b5_freq", 0.746)]), off(CHORUS), off(TREM), off(ECHO), on(VERB, &[("kind", KIND_SPRING), ("time", 0.28), ("size", 0.12), ("predelay", 0.0), ("tone", 0.35), ("low_cut", 0.8), ("chirp", 0.35), ("drive", 0.4), ("width", 0.15), ("mix", 0.42)])],
    },
    // The wah stands behind the echo and listens to it: each repeat is quieter
    // than the last, and opens it less.
    Factory {
        name: "Coin Down a Well",
        category: "Experimental",
        about: "an echo into a filter that listens, so each repeat is darker than the last: for a stab, then wait",
        amp: &[("volume", 0.8), ("treble", 0.45), ("middle", 0.65), ("bass", 0.45), ("reverb", 0.0), ("mic_pos", 0.3), ("output", 0.505)],
        board: [off(COMP), off(DRIVE), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.6), ("feedback", 0.5), ("tone", 0.6), ("mix", 0.85)]), on(WAH, &[("sens", 0.52), ("base", 0.33), ("q", 0.6), ("mix", 0.8)]), off(VERB)],
    },
    // The tremolo stands behind the hall, so it is the hall that goes on and off.
    Factory {
        name: "Level Crossing",
        category: "Experimental",
        about: "a hall with a tremolo behind it, so the room goes on and off in eighths at 100: hold one chord",
        amp: &[("volume", 0.85), ("middle", 0.6), ("bass", 0.2), ("reverb", 0.0), ("output", 0.785)],
        board: [on(COMP, &[("threshold", 0.6), ("ratio", 0.35), ("attack", 0.1), ("release", 0.55), ("makeup", 0.6), ("key_hpf", 0.3)]), off(WAH), off(DRIVE), off(CHORUS), off(ECHO), on(VERB, &[("kind", KIND_HALL), ("time", 0.8), ("size", 0.7), ("predelay", 0.0), ("tone", 0.55), ("low_cut", 0.55), ("distance", 0.8), ("width", 1.0), ("mix", 0.72)]), on(TREM, &[("speed", 0.2075), ("depth", 1.0)])],
    },
    // The shortest echo there is, feeding itself, is a note of its own. From a
    // Feedback of 0.678 on, its loop gives back all it is given and goes on by
    // itself: see `every_echo_that_ships_dies_away_by_itself`.
    Factory {
        name: "Boiler House",
        category: "Experimental",
        about: "an echo so short that it rings like a pipe, with a clap of bare wall behind it: for muted notes",
        amp: &[("volume", 0.65), ("middle", 0.6), ("bass", 0.4), ("reverb", 0.0), ("mic_dist", 0.05), ("output", 0.38)],
        board: [off(COMP), off(WAH), off(DRIVE), off(CHORUS), off(TREM), on(ECHO, &[("time", 0.0), ("feedback", 0.65), ("tone", 0.7), ("mix", 0.7)]), on(VERB, &[("kind", KIND_GATED), ("time", 0.35), ("size", 0.3), ("predelay", 0.0), ("tone", 0.6), ("low_cut", 0.6), ("shape", 0.35), ("edge", 0.15), ("drive", 0.3), ("width", 1.0), ("mix", 0.36)])],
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
    const PUSHED: [&str; 10] = [
        "Hillside Drive", "Long Shadows", "Standing Room", "Quarry Gate", "Heat off the Road", "Upstairs Window", "Across the Reservoir",
        "Fairground in the Rain", "Storm Behind Glass", "Radio in the Shed",
    ];

    /// How many of them were there first, and are what they were.
    const FIRST: usize = 18;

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
            let sways = |knob: &str| still && ["vib_on", "reverb", "wobble", "flutter", "hiss"].contains(&knob);
            let values: Vec<f32> = values.iter().map(|(s, v)| if sways(s) { 0.0 } else { *v as f32 }).collect();
            spec_for(path).expect("a unit").create(RATE, &values)
        };
        let mut chain: Vec<BuiltinUnit> = board
            .iter()
            .filter(|s| s.on && !(still && [CHORUS, PHASER, TREM, IMAGER, ECHO, PLATE, VERB].contains(&s.path.as_str())))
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
    /// them; a part of its own to be judged on; and a name for the menu that
    /// is nobody else's, not another unit's preset, not a maker, not a
    /// player. And no group of the menu is a corner: each has five or more to
    /// step through. Seen to fail on that with the first eighteen alone:
    /// "Driven has only 4".
    ///
    /// **And the board is a board**: seven pedals, no two of a kind; those
    /// that are off are the ones a new amp has, in the order it has them, so
    /// nothing is there that is neither heard nor expected; the first
    /// eighteen have all of them in the usual places. A Plate is there only
    /// where it is on, because the reverb at the end of a new amp's board is
    /// the Verb. Seen to fail with the Plate back in Front Door ("a Plate is
    /// switched off").
    #[test]
    fn the_factory_turns_real_knobs_and_wears_nobodys_name() {
        let knobs = |name: &str, path: &str, set: &[(&str, f32)]| {
            let spec = spec_for(path).unwrap_or_else(|| panic!("{name}: no unit {path}"));
            let rests = |p: &crate::builtin_fx::ParamSpec| if path == AMP_PATH { at_rest(p.symbol).expect(p.symbol) } else { p.default };
            for (i, (knob, v)) in set.iter().enumerate() {
                let at = spec.params.iter().find(|p| p.symbol == *knob);
                let at = at.unwrap_or_else(|| panic!("{name}: {path} has no knob called {knob}"));
                assert!((0.0..=1.0).contains(v), "{name}: {path} {knob} = {v} is off the dial");
                assert!((v - rests(at)).abs() > 0.004, "{name}: {path} {knob} is named and not moved");
                assert!(set[..i].iter().all(|(k, _)| k != knob), "{name}: {path} sets {knob} twice");
            }
        };
        let everything = crate::factory::everything();
        let theirs: Vec<&str> = everything.iter().filter(|s| s.unit != AMP_PATH).map(|s| s.name).collect();
        assert!(theirs.len() > 100 && theirs.contains(&crate::keys::presets::FACTORY[0].name));
        let usual = tangent_ui::recorder::AMP_DEFAULT_BOARD;
        for (i, f) in FACTORY.iter().enumerate() {
            knobs(f.name, AMP_PATH, f.amp);
            let mut out: Vec<usize> = Vec::new();
            for (n, seat) in f.board.iter().enumerate() {
                assert!(seat.on || seat.set.is_empty(), "{}: {} is set and switched off", f.name, seat.path);
                assert!(f.board[..n].iter().all(|s| s.path != seat.path), "{}: {} is there twice", f.name, seat.path);
                knobs(f.name, seat.path, seat.set);
                if !seat.on {
                    assert_ne!(seat.path, PLATE, "{}: a Plate is switched off", f.name);
                    let place = usual.iter().position(|p| *p == seat.path);
                    out.push(place.unwrap_or_else(|| panic!("{}: {} is off and no new amp has it", f.name, seat.path)));
                }
                if i < FIRST {
                    let end = seat.on && seat.path == PLATE && n == 6;
                    assert!(seat.path == usual[n] || end, "{}: {} out of its place", f.name, seat.path);
                }
            }
            assert!(out.windows(2).all(|w| w[0] < w[1]), "{}: the pedals that are off are out of order", f.name);
            assert_eq!(AMP_PARTS[i].0, f.name, "the parts are not in the presets' order");
            assert!(f.name.chars().count() <= 24, "{} is too long for the menu", f.name);
            assert!((1..=100).contains(&f.about.chars().count()), "{}: a line of {}", f.name, f.about.chars().count());
            assert!(!f.about.contains('\u{2014}'), "{}: a long dash in its line", f.name);
            assert!(!theirs.contains(&f.name), "{} is another unit's preset", f.name);
            assert!(FACTORY[..i].iter().all(|g| g.name != f.name), "{} is there twice", f.name);
        }
        for category in CATEGORIES {
            let held = FACTORY.iter().filter(|f| f.category == category).count();
            assert!(held >= 5, "{category} has only {held}");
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
    /// Measured: 2.8 dB on their own parts, 2.7 on the verse and 2.9 on the low
    /// guitar; the highest peaks are Level Crossing's at -5.1 dBFS and, on the
    /// hot guitar, Ceiling Fan's at -1.4; the nearest pair is Front Door and
    /// Saturday Market, 2.6 dB apart, and with one of the last twenty-two in it
    /// Rope Bridge and Morning Downbeat, 3.9. Seen to fail with the presets as they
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

    /// The level of each octave from 63 Hz to 8 kHz, in dB: a band of its own
    /// width about the octave's middle, run twice.
    fn octaves(stereo: &[f32]) -> [f32; 8] {
        let x = crate::audition::mono(stereo);
        std::array::from_fn(|k| {
            let w = std::f64::consts::TAU * 62.5 * f64::from(1 << k) / f64::from(RATE);
            let alpha = w.sin() / (2.0 * std::f64::consts::SQRT_2);
            let mut y: Vec<f64> = x.iter().map(|v| f64::from(*v)).collect();
            for _ in 0..2 {
                let mut z = [0.0f64; 4];
                for v in &mut y {
                    let out = (alpha * (*v - z[1]) + 2.0 * w.cos() * z[2] - (1.0 - alpha) * z[3]) / (1.0 + alpha);
                    z = [*v, z[0], out, z[2]];
                    *v = out;
                }
            }
            (10.0 * (y.iter().map(|v| v * v).sum::<f64>() / y.len() as f64).log10()) as f32
        })
    }

    /// What the first of these is, in figures: see the test under it.
    #[derive(Debug)]
    struct Figures {
        /// Louder than the guitar that went in, in dB: a picked line, a part
        /// strummed hard, the verse.
        louder: [f32; 3],
        /// Each octave from 125 Hz to 4 kHz against the same octave of the
        /// guitar, in dB, on the part strummed hard.
        tone: [f32; 6],
        /// How much of a chord held hard comes back as other notes, and of
        /// one played 6 dB harder, per cent.
        stray: [f32; 2],
        /// The spring against everything else, in dB, on the same three.
        spring: [f32; 3],
        /// The middle of the spectrum in Hz, over the guitar's, on the verse.
        bright: f32,
    }

    fn figures(s: &Sound) -> Figures {
        let parts = [(Phrase::Solo, Pickup::Neck), (Phrase::Stand, Pickup::Bridge), (Phrase::Verse, Pickup::Neck)]
            .map(|(phrase, pickup)| guitar(phrase, pickup));
        let wet = parts.each_ref().map(|dry| play(s, dry));
        let mut plain = Sound { unit: s.unit.clone(), values: s.values.clone(), state: s.state.clone(), ..*s };
        plain.values.iter_mut().find(|(k, _)| k == "reverb").expect("the spring").1 = 0.0;
        let rms = |x: &[f32]| 10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10();
        let hard = (octaves(&parts[1]), octaves(&wet[1]));
        let chord = still_chord();
        let harder: Vec<f32> = chord.iter().map(|v| v * 2.0).collect();
        Figures {
            louder: std::array::from_fn(|i| loudness(&wet[i]) - loudness(&parts[i])),
            tone: std::array::from_fn(|i| hard.1[i + 1] - hard.0[i + 1]),
            stray: [&chord, &harder].map(|x| 100.0 * stray(&through(rig(s, true), x))),
            spring: std::array::from_fn(|i| {
                let dry = play(&plain, &parts[i]);
                let only: Vec<f32> = wet[i].iter().zip(&dry).map(|(w, d)| w - d).collect();
                rms(&only) - rms(&dry)
            }),
            bright: crate::audition::centroid(&crate::audition::mono(&wet[2]))
                / crate::audition::centroid(&crate::audition::mono(&parts[2])),
        }
    }

    /// **What a fresh amp opens on is the sound of the amp and nothing
    /// louder than that**: within 5 dB of the guitar that went in, no octave
    /// of it more than 10 dB from where the others are, the top under
    /// the bottom and not far under, clean on a hard chord and on one played
    /// twice as hard, and the spring a good way behind the note.
    ///
    /// Printed beside the panel at rest, which is what a fresh amp was, and
    /// Room Twelve, the plain preset there already was. Neither will do for
    /// it: both hand the middle of the guitar on 20 dB and more under its
    /// top, which is a voice of its own and not a neutral one, and their
    /// spring stands 8 to 10 dB behind a hard chord. Both are held to failing
    /// here, so what this asks is more than an amp being an amp.
    #[test]
    fn a_fresh_amp_is_clean_and_even_and_near_the_guitars_level() {
        let sounds = amp_sounds();
        let start = &sounds[0];
        assert_eq!(start.name, START);
        let mut rest = amp_sounds().swap_remove(0);
        rest.name = "at rest";
        for (symbol, v) in &mut rest.values {
            *v = f64::from(at_rest(symbol).expect("a knob"));
        }
        let twelve = sounds.iter().find(|s| s.name == "Room Twelve").expect("the preset");
        let spread = |f: &Figures| {
            let (low, high) = f.tone.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            high - low
        };
        let behind = |f: &Figures| f.spring.iter().all(|s| (-24.0..-15.0).contains(s));
        for s in [&rest, twelve] {
            let f = figures(s);
            println!("{:<12} {f:.1?}", s.name);
            assert!(spread(&f) > 15.0 && !behind(&f), "{} would have done", s.name);
        }
        let f = figures(start);
        println!("{:<12} {f:.1?}", start.name);
        assert!(f.louder.iter().all(|l| (-5.0..=1.0).contains(l)), "how loud: {:.1?} dB", f.louder);
        assert!(spread(&f) < 10.0, "it has a voice of its own: {:.1?} dB", f.tone);
        let top = f.tone[5] - f.tone[0];
        assert!((-6.0..=0.0).contains(&top), "the top stands {top:.1} dB over the bottom");
        assert!((0.9..1.15).contains(&f.bright), "the middle of it is {:.2} of the guitar's", f.bright);
        assert!(f.stray[0] < 1.5 && f.stray[1] < 5.0, "a chord breaks up: {:.1?} %", f.stray);
        assert!(behind(&f), "the spring: {:.1?} dB", f.spring);
    }

    /// The value of a pedal's knob in a shipped file.
    fn knob(sound: &Sound, path: &str, symbol: &str) -> f32 {
        let (board, _) = crate::board::preset_board(&sound.state, |_| false).expect("a board");
        let seat = board.iter().find(|s| s.path == path).expect("the pedal");
        seat.values.iter().find(|(k, _)| k == symbol).expect("its knob").1 as f32
    }

    /// Where the wah of a preset stands while something sounds, a millisecond
    /// at a time behind the preset's own compressor, Hz: the tenth, the half
    /// and the ninetieth hundredth of it.
    fn wah_stands(sounds: &[Sound], name: &str, dry: &[f32]) -> [f32; 3] {
        let s = sounds.iter().find(|s| s.name == name).expect("the preset");
        let at = |symbol: &str| knob(s, WAH, symbol);
        let dials = WahParams { sens: at("sens"), base: at("base"), q: at("q"), mix: at("mix") };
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
        [1, 5, 9].map(|tenth| hz[hz.len() * tenth / 10])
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
        let opened = |dry: &[f32]| {
            let [low, _, high] = wah_stands(&sounds, "Arcade Floor", dry);
            (low, high)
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

    /// Each side's level under a steady noise eight seconds long, over
    /// `window` samples, a hundredth of a second apart, once the first second
    /// has gone by.
    fn sides(s: &Sound, window: usize) -> [Vec<f32>; 2] {
        let mut seed = 1u32;
        let steady: Vec<f32> = (0..(8.0 * RATE) as usize)
            .flat_map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let v = ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.12;
                [v, v]
            })
            .collect();
        let heard = play(s, &steady);
        std::array::from_fn(|c| {
            let x: Vec<f32> = heard.chunks_exact(2).skip(RATE as usize).map(|f| f[c]).collect();
            x.windows(window).step_by(480).map(|w| 10.0 * (w.iter().map(|v| v * v).sum::<f32>() / window as f32).log10()).collect()
        })
    }

    /// The left over the right.
    fn across([left, right]: &[Vec<f32>; 2]) -> Vec<f32> {
        left.iter().zip(right).map(|(l, r)| l - r).collect()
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
        let (deep, times) = swing(&sides(named("Ceiling Fan"), 4_800)[0]);
        let mut plain = amp_sounds().into_iter().find(|s| s.name == "Ceiling Fan").expect("the preset");
        let rest = spec_for(AMP_PATH).expect("the amp").params.iter().find(|p| p.symbol == "vib_speed").expect("it");
        plain.values.iter_mut().find(|(k, _)| k == "vib_speed").expect("it").1 = f64::from(rest.default);
        let (_, amps_own) = swing(&sides(&plain, 4_800)[0]);
        println!("Ceiling Fan: {deep:.1} dB, {times:.2} times a second; at the amp's own speed {amps_own:.2}");
        assert!(deep > 6.0, "Ceiling Fan is not deep: {deep:.1} dB");
        assert!(times < 0.8 * amps_own, "Ceiling Fan is not slow: {times:.2} times a second against {amps_own:.2}");

        let (far, times) = swing(&across(&sides(named("Cabin Lights"), 4_800)));
        println!("Cabin Lights: {far:.1} dB from side to side, {times:.2} times a second");
        assert!(far > 5.0, "Cabin Lights barely leaves the middle: {far:.1} dB");
    }

    /// What is left of a chord struck once and stopped after half a second:
    /// the level of each fifth of a second for twenty of them after it, in dB
    /// under the loudest.
    fn after_a_strum(s: &Sound) -> Vec<f32> {
        let mut strum = guitar(Phrase::Stand, Pickup::Neck);
        strum.truncate(RATE as usize);
        let last = strum.len() - 960;
        strum[last..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 960.0);
        strum.resize(41 * RATE as usize, 0.0);
        let heard = play(s, &strum);
        let fifth = |x: &[f32]| 10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1.0e-18).log10();
        let levels: Vec<f32> = heard.chunks_exact(RATE as usize * 2 / 5).map(fifth).collect();
        let top = levels.iter().fold(f32::MIN, |m, v| m.max(*v));
        levels.iter().map(|v| v - top).collect()
    }

    /// **A long tail is long and always ends**: every preset with an echo, a
    /// plate or the Verb in it is quieter in each four seconds after a chord
    /// than in the four before, and after nineteen it is as good as gone.
    /// Empty Planetarium, whose line says how deep it is, goes on longest, and
    /// by a good way; nothing else hangs for as long as eight seconds.
    /// This listens after the amp, which does not pass on everything an echo
    /// can be stuck at: the test after it listens to the echo.
    ///
    /// Measured, until it is 40 dB down: Empty Planetarium 6.5 s, Coin Down a
    /// Well 3.9, Passing Carriages 3.3, Level Crossing 3.1, the rest under 2.5.
    /// Seen to fail with the Dome's Time at 10 s and not at 13: it rang 5.3 s,
    /// no more than 1.4 over the next.
    #[test]
    fn a_long_tail_is_long_and_always_ends() {
        let sounds = amp_sounds();
        let on = |s: &Sound, path: &str| s.state.iter().any(|(_, text)| text.starts_with(path) && text.contains("\non\n"));
        // Until it is 40 dB down for good.
        let rings = |levels: &[f32]| (levels.iter().rposition(|v| *v > -40.0).map_or(0, |i| i + 1) as f32 / 5.0 - 0.5).max(0.0);
        let rung: Vec<(&Sound, Vec<f32>)> = std::thread::scope(|scope| {
            let these = sounds.iter().filter(|s| [ECHO, PLATE, VERB].iter().any(|path| on(s, path)));
            let hands: Vec<_> = these.map(|s| (s, scope.spawn(move || after_a_strum(s)))).collect();
            hands.into_iter().map(|(s, h)| (s, h.join().expect("a preset"))).collect()
        });
        assert!(rung.len() > 15, "only {} have a tail", rung.len());
        let mut long: Vec<(f32, &str)> = Vec::new();
        for (s, left) in rung.iter().map(|(s, left)| (*s, left)) {
            let (secs, end) = (rings(left), left[95..100].iter().fold(f32::MIN, |m, v| m.max(*v)));
            println!("{:<22} rings {secs:.1} s, {end:.0} dB after nineteen", s.name);
            let fours: Vec<f32> = left[5..].chunks_exact(20).map(|f| f.iter().fold(f32::MIN, |m, v| m.max(*v))).collect();
            assert!(fours.windows(2).all(|w| w[1] < w[0] - 3.0 || w[1] < -70.0), "{} does not die away: {fours:.0?}", s.name);
            assert!(end < -50.0, "{} is still there after nineteen seconds: {end:.0} dB", s.name);
            long.push((secs, s.name));
        }
        long.sort_by(|a, b| b.0.total_cmp(&a.0));
        assert_eq!(long[0].1, "Empty Planetarium", "{long:?}");
        assert!(long[0].0 > long[1].0 + 2.0, "it goes on no longer than the next: {long:?}");
        assert!(long[1].0 < 8.0, "{} hangs for {:.1} s", long[1].1, long[1].0);
    }

    /// Every echo that ships, alone, at the values its preset has: the amp's
    /// boards' and the Echo's own.
    fn echoes() -> Vec<(String, Vec<f32>)> {
        let spec = spec_for(ECHO).expect("the echo");
        let on_a_board = amp_sounds().into_iter().filter_map(|s| {
            let (board, _) = crate::board::preset_board(&s.state, |_| false)?;
            let seat = board.into_iter().find(|b| b.on && b.path == ECHO)?;
            let values = crate::builtin_fx::preset_values(ECHO, &seat.values)?;
            Some((s.name.to_owned(), values.iter().map(|(_, v)| *v as f32).collect()))
        });
        let shelf = &crate::units::unit_presets_b::ECHO;
        let its_own = shelf.presets.iter().map(|p| (p.name.to_owned(), shelf.values(p).into_iter().map(|(_, v)| v).collect()));
        let all: Vec<(String, Vec<f32>)> = on_a_board.chain(its_own).collect();
        assert!(all.iter().all(|(_, v)| v.len() == spec.params.len()));
        all
    }

    /// **Every echo that ships dies away by itself**, however it was set
    /// going, after one tick of five milliseconds as after a strum: it is
    /// 20 dB down after ten seconds and as good as gone after forty, and the
    /// tape is back in the middle. The bottom of a sound goes round this loop
    /// with the least loss, so it is what runs away first, as a rumble or as a
    /// tape stuck to one side. The amp lets neither through, and the notes
    /// played into such a tape come out changed.
    ///
    /// Measured from 36 s to 41 s: the longest, Near Runaway, at -103 dBFS, the
    /// rest at the tape's own hiss, -106 at the most. Seen to fail with
    /// the Feedback of one that shipped before at 0.72, as it was: -12 dBFS from the
    /// first second to the last, and the tape at 0.25 of its reach.
    #[test]
    fn every_echo_that_ships_dies_away_by_itself() {
        let secs = |s: f32| (s * RATE) as usize;
        let mut strum = guitar(Phrase::Stand, Pickup::Neck);
        strum.truncate(secs(1.0) * 2);
        for (name, values) in echoes() {
            for (what, struck) in [("a tick", vec![0.5; secs(0.005) * 2]), ("a strum", strum.clone())] {
                let mut unit = spec_for(ECHO).expect("the echo").create(RATE, &values);
                let mut wet = Vec::new();
                for at in (0..secs(41.0)).step_by(BLOCK) {
                    let ch: Vec<f32> = (at..at + BLOCK).map(|i| struck.get(i * 2).copied().unwrap_or(0.0)).collect();
                    let mut out = vec![vec![0.0_f32; BLOCK]; 2];
                    unit.process(&[ch.clone(), ch], BLOCK, &mut out);
                    wet.extend_from_slice(&out[0]);
                }
                let level = |r: std::ops::Range<usize>| {
                    let x = &wet[r];
                    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1e-18).log10()
                };
                let mean = |r: std::ops::Range<usize>| wet[r.clone()].iter().sum::<f32>() / r.len() as f32;
                let fives: Vec<f32> = (0..8).map(|n| level(secs(5.0 * n as f32 + 1.0)..secs(5.0 * n as f32 + 6.0))).collect();
                let off = mean(secs(36.0)..secs(41.0));
                println!("{name:<20} {what:<8} {fives:.0?} dBFS, off the middle by {off:+.5}");
                assert!(fives[2] < fives[0] - 15.0 || fives[2] < -100.0, "{name}, after {what}: it does not die away: {fives:.0?} dBFS");
                assert!(fives[7] < -80.0, "{name}, after {what}: still there after forty seconds: {fives:.0?} dBFS");
                assert!(off.abs() < 1.0e-4, "{name}, after {what}: the tape is stuck at {off:+.3}");
            }
        }
    }

    /// **The amp stays clean**: a chord held hard comes back as itself, with
    /// less than a twentieth of it turned into other notes, from every
    /// preset but the ten that are meant to give way, and those do, Upstairs
    /// Window the most, which says it is pushed hard.
    ///
    /// Measured: Gravel Turnout 4.2 % at the most of those that stay clean;
    /// Standing Room 18 % at the least of the ten, Upstairs Window 64 %.
    #[test]
    fn only_the_pushed_ones_break_up_on_a_chord() {
        let chord = still_chord();
        let mut most = (0.0, "");
        for s in amp_sounds() {
            let share = stray(&through(rig(&s, true), &chord));
            println!("{:<20} {:.1} %", s.name, share * 100.0);
            if PUSHED.contains(&s.name) {
                assert!(share > 0.15, "{} is as clean as the rest: {:.1} %", s.name, share * 100.0);
            } else {
                assert!(share < 0.05, "{} breaks up: {:.1} %", s.name, share * 100.0);
            }
            if share > most.0 {
                most = (share, s.name);
            }
        }
        assert_eq!(most.1, "Upstairs Window", "the heaviest is another: {:.1} %", most.0 * 100.0);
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
                let rest = at_rest(p.symbol).expect("every knob has a rest");
                let meant = f.amp.iter().find(|(k, _)| *k == p.symbol).map_or(rest, |(_, v)| *v);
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
