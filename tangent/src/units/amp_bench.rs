//! **The bench the amp's presets are voiced on**, out of a file and with no
//! build between two tries.
//!
//! Tests only. It plays through the app's own units ([`crate::builtin_fx`]),
//! any of them in any order in front of the amp, so what is heard and read
//! here is what a loaded preset is, a phaser, a Verb or a tape on the board
//! as well as the usual seven.
//!
//! # How it is run
//!
//! From the `tangent` folder, on a test binary that is built already:
//!
//! ```text
//! PATCHES=<file.json> [ONLY="One Name, Another"] [EVERY=1] [SHOW=shipped] \
//!   <binary> hear_the_patches --ignored --nocapture
//! ```
//!
//! Beside the file it makes a folder of the file's own name: one WAV a patch
//! on its own part, rung out to the end (with `EVERY`, on the six common
//! parts too), `numbers.tsv` with a line a patch, `distances.tsv` with every
//! pair, and `rows.txt`, the patches as `amp_presets.rs` spells them. What is
//! read is printed as well, a few lines a patch.
//!
//! **Every other `.json` in the same folder is a neighbour's.** Its patches
//! are read, compared with and counted, and not printed, so several people can
//! work at once and see one another. One that cannot be read just then is
//! passed over with a word. `PATCHES=<folder>` prints everybody's.
//!
//! # The file
//!
//! ```json
//! [{ "name": "A Name", "category": "Ambient", "about": "what it is for",
//!    "part": "arpeggio",
//!    "amp": { "volume": 0.6, "treble": "45 %", "output": "auto" },
//!    "board": [ { "pedal": "drive", "drive": 0.3 },
//!               { "pedal": "phaser", "rate": "0.30 Hz", "stages": "6" },
//!               { "pedal": "verb", "kind": "Hall", "time": "4 s", "mix": "30 %" } ] }]
//! ```
//!
//! - **`board` is the order the signal meets them in**, at most seven. One
//!   with `"on": false` stands there and is not heard.
//! - A value is a knob's place from 0 to 1, or in quotes what its panel would
//!   read there. A knob that is left out stands where the pedal ships it, and
//!   one of the amp's where `amp_presets::AT_REST` has it, **but for the
//!   amp's own spring, which is out unless `reverb` is named**.
//! - `"output": "auto"` finds the amp's Output that puts the patch in the
//!   middle of the room the others leave on all three parts the test asks
//!   about, and says what it found.
//! - `part` is one of [`COMMON`]'s words, or any `audition::Phrase` and a
//!   pickup: `"Pairs Bridge"`.
//! - **Two entries of one name are two tries at one patch.** Each is printed
//!   and neither is compared with the other; the last is the one that counts.

use std::path::{Path, PathBuf};

use super::amp_presets::{AT_REST, CATEGORIES, FACTORY};
use super::preset_rig::{octaves, width, write_wav};
use crate::audition::{
    apart_db, centroid, db, guitar, loudness, low_guitar, mono, picture, still_chord, stray, true_peak, Phrase, Pickup,
    Picture, AMP_PARTS, BLOCK, RATE,
};
use crate::builtin_fx::{choices, describe, spec_for, value_for_reading, BuiltinUnit, UnitSpec, AMP_PATH};

/// The parts everything can be asked to be heard on, by a player's word.
pub const COMMON: [(&str, Phrase, Pickup); 6] = [
    ("chords", Phrase::Stand, Pickup::Neck),
    ("arpeggio", Phrase::Rolling, Pickup::Neck),
    ("line", Phrase::Solo, Pickup::Neck),
    ("funk", Phrase::Chop, Pickup::Bridge),
    ("riff", Phrase::Riff, Pickup::Bridge),
    ("swell", Phrase::Swell, Pickup::Neck),
];

const PHRASES: [Phrase; 28] = [
    Phrase::Ballad,
    Phrase::Bossa,
    Phrase::Eighths,
    Phrase::Anthem,
    Phrase::Comp,
    Phrase::Lean,
    Phrase::Hold,
    Phrase::Bells,
    Phrase::Funk,
    Phrase::Pulse,
    Phrase::Thumb,
    Phrase::Picked,
    Phrase::Hits,
    Phrase::Under,
    Phrase::High,
    Phrase::Solo,
    Phrase::Bass,
    Phrase::Slap,
    Phrase::Double,
    Phrase::Verse,
    Phrase::Chop,
    Phrase::Rolling,
    Phrase::Box,
    Phrase::Brush,
    Phrase::Pairs,
    Phrase::Stand,
    Phrase::Riff,
    Phrase::Swell,
];

/// How many of the table's first are there to stay, and so what a new one is
/// measured against. `STAND` in the environment says another number.
const STAY: usize = 18;

// ── a patch ─────────────────────────────────────────────────────────────────

/// A pedal on the board, every dial of it in its unit's order.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Pedal {
    pub(super) path: &'static str,
    pub(super) on: bool,
    pub(super) values: Vec<f32>,
}

/// Where a patch came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Whose {
    /// One of the table's that stays.
    Ships,
    /// Out of the file this run was asked for.
    Mine,
    /// Out of another file in the same folder.
    Neighbour,
}

#[derive(Clone, Debug)]
pub(super) struct Patch {
    pub(super) name: String,
    /// Which try at its name it is, from 1.
    try_no: usize,
    pub(super) category: String,
    pub(super) about: String,
    part: (Phrase, Pickup),
    /// Every dial of the amp in its own order.
    pub(super) amp: Vec<f32>,
    /// The amp's Output is to be found and not read.
    find_output: bool,
    pub(super) board: Vec<Pedal>,
    whose: Whose,
}

fn amp_spec() -> &'static UnitSpec {
    spec_for(AMP_PATH).expect("the amp")
}

fn at(spec: &UnitSpec, symbol: &str) -> usize {
    spec.params.iter().position(|p| p.symbol == symbol).unwrap_or_else(|| panic!("{} has no {symbol}", spec.path))
}

pub(super) fn word(path: &str) -> &str {
    path.trim_start_matches("@tangent-")
}

impl Patch {
    pub(super) fn amp_at(&self, symbol: &str) -> f32 {
        self.amp[at(amp_spec(), symbol)]
    }

    pub(super) fn heard(&self) -> impl Iterator<Item = &Pedal> {
        self.board.iter().filter(|p| p.on)
    }

    pub(super) fn title(&self) -> String {
        if self.try_no == 1 { self.name.clone() } else { format!("{} ({})", self.name, self.try_no) }
    }

    /// The pedals that are on and the amp behind them, its Output in the
    /// middle: that knob comes after everything and is a number added to what
    /// is read ([`output_db`]).
    ///
    /// `still` leaves out what sways and what rings on, as the test of how
    /// clean an amp stays does.
    fn chain(&self, still: bool) -> Vec<BuiltinUnit> {
        const MOVES: [&str; 7] = ["chorus", "trem", "echo", "plate", "phaser", "verb", "imager"];
        let mut out: Vec<BuiltinUnit> = self
            .heard()
            .filter(|p| !(still && MOVES.contains(&word(p.path))))
            .map(|p| {
                let spec = spec_for(p.path).expect("a pedal");
                let mut values = p.values.clone();
                if still && word(p.path) == "tape" {
                    ["wobble", "flutter", "hiss"].iter().for_each(|s| values[at(spec, s)] = 0.0);
                }
                spec.create(RATE, &values)
            })
            .collect();
        let mut amp = self.amp.clone();
        amp[at(amp_spec(), "output")] = 0.5;
        if still {
            ["vib_on", "reverb"].iter().for_each(|s| amp[at(amp_spec(), s)] = 0.0);
        }
        out.push(amp_spec().create(RATE, &amp));
        out
    }

    /// A part through it, and `tail` seconds of what comes after.
    pub(super) fn play(&self, dry: &[f32], tail: f32, still: bool) -> Vec<f32> {
        let mut chain = self.chain(still);
        let frames = dry.len() / 2 + (tail * RATE) as usize;
        let mut out = Vec::with_capacity(frames * 2);
        let (mut a, mut b) = (vec![vec![0.0f32; BLOCK]; 2], vec![vec![0.0f32; BLOCK]; 2]);
        for from in (0..frames).step_by(BLOCK) {
            let n = BLOCK.min(frames - from);
            for (c, side) in a.iter_mut().enumerate() {
                side.resize(n, 0.0);
                side.iter_mut().enumerate().for_each(|(i, v)| *v = dry.get((from + i) * 2 + c).copied().unwrap_or(0.0));
            }
            b.iter_mut().for_each(|side| side.resize(n, 0.0));
            for unit in &mut chain {
                unit.process(&a, n, &mut b);
                std::mem::swap(&mut a, &mut b);
            }
            out.extend((0..n).flat_map(|f| [a[0][f], a[1][f]]));
        }
        out
    }
}

/// What the amp's Output adds where it stands.
fn output_db(output: f32) -> f32 {
    super::amp::OUTPUT_DB * (2.0 * output - 1.0)
}

// ── the files ───────────────────────────────────────────────────────────────

/// The table's own, as a load reads them out of their files, and the part
/// each is for.
pub(super) fn shipped() -> Vec<Patch> {
    let sounds = crate::factory::amp_sounds();
    let in_order = |spec: &'static UnitSpec, values: &[(String, f64)]| -> Vec<f32> {
        let named = |s: &str| values.iter().find(|(k, _)| k == s).map(|(_, v)| *v as f32);
        spec.params.iter().map(|p| named(p.symbol).unwrap_or_else(|| panic!("{}: no {}", spec.path, p.symbol))).collect()
    };
    sounds
        .iter()
        .zip(&AMP_PARTS)
        .map(|(s, (name, phrase, pickup))| {
            assert_eq!(s.name, *name, "the parts are not in the presets' order");
            let (seats, _) = crate::board::preset_board(&s.state, |_| false).expect("a board");
            let seated = seats.iter().filter_map(|seat| Some((spec_for(&seat.path)?, seat)));
            Patch {
                name: s.name.to_owned(),
                try_no: 1,
                category: s.category.to_owned(),
                about: s.about.to_owned(),
                part: (*phrase, *pickup),
                amp: in_order(amp_spec(), &s.values),
                find_output: false,
                board: seated
                    .map(|(spec, seat)| Pedal { path: spec.path, on: seat.on, values: in_order(spec, &seat.values) })
                    .collect(),
                whose: Whose::Ships,
            }
        })
        .collect()
}

fn part_called(said: &str) -> Result<(Phrase, Pickup), String> {
    if let Some((_, phrase, pickup)) = COMMON.iter().find(|(w, ..)| *w == said) {
        return Ok((*phrase, *pickup));
    }
    let (phrase, pickup) = said.split_once([' ', '/']).unwrap_or((said, "Neck"));
    let phrase = PHRASES.iter().find(|p| format!("{p:?}") == phrase).ok_or_else(|| format!("there is no part called {said:?}"))?;
    match pickup {
        "Neck" => Ok((*phrase, Pickup::Neck)),
        "Bridge" => Ok((*phrase, Pickup::Bridge)),
        _ => Err(format!("there is no pickup called {pickup:?}")),
    }
}

/// A unit's dials: `rest`, and over it what the file says. Twice through,
/// because what one dial reads can hang on another.
fn dials(spec: &'static UnitSpec, mut values: Vec<f32>, said: &serde_json::Value, aside: &[&str]) -> Result<Vec<f32>, String> {
    let said = said.as_object().ok_or("its knobs are not a list of names and values")?;
    for _ in 0..2 {
        for (symbol, v) in said.iter().filter(|(k, _)| !aside.contains(&k.as_str())) {
            let i = spec.params.iter().position(|p| p.symbol == symbol);
            let i = i.ok_or_else(|| {
                let there: Vec<&str> = spec.params.iter().map(|p| p.symbol).collect();
                format!("the {} has no knob called {symbol}; it has {}", word(spec.path), there.join(", "))
            })?;
            let id = spec.params[i].id;
            let mut to = match v.as_str() {
                Some(words) => {
                    // A reading says as much as it has figures for: "5 Hz" is
                    // all there is from 4.5 to 5.5, and its middle is meant.
                    let says = |i: &usize| describe(spec.path, id, *i as f32 / 256.0, &values).trim().eq_ignore_ascii_case(words.trim());
                    let first = (0..=256).find(says);
                    let last = first.map(|f| (f..=256).take_while(says).last().unwrap_or(f));
                    let span = first.zip(last).map(|(a, b)| (a + b) as f32 / 512.0);
                    let to = span.or_else(|| value_for_reading(spec.path, id, words, &values)).ok_or_else(|| {
                        let there = choices(spec.path, id).join(", ");
                        format!("nothing on the {}'s {symbol} reads {words:?} ({there})", word(spec.path))
                    })?;
                    (to * 1000.0).round() / 1000.0
                }
                None => v.as_f64().ok_or_else(|| format!("the {}'s {symbol} is neither a number nor a reading", word(spec.path)))? as f32,
            };
            if !(0.0..=1.0).contains(&to) {
                return Err(format!("the {}'s {symbol} = {to} is off the dial", word(spec.path)));
            }
            if spec.params[i].steps > 1 {
                let last = (spec.params[i].steps - 1) as f32;
                to = (to * last).round() / last;
            }
            values[i] = to;
        }
    }
    Ok(values)
}

fn patches_in(text: &str, whose: Whose) -> Result<Vec<Patch>, String> {
    let list: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut out: Vec<Patch> = Vec::new();
    for c in list.as_array().ok_or("not a list of patches")? {
        let word_at = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
        let name = word_at("name");
        let slip = |e: String| format!("{name}: {e}");
        let category = word_at("category");
        if !CATEGORIES.contains(&category.as_str()) {
            return Err(slip(format!("there is no category called {category:?}")));
        }
        let mut rest: Vec<f32> = amp_spec()
            .params
            .iter()
            .map(|p| AT_REST.iter().find(|(s, _)| *s == p.symbol).expect("every knob has a rest").1)
            .collect();
        rest[at(amp_spec(), "reverb")] = 0.0;
        let find_output = c["amp"]["output"].as_str() == Some("auto");
        let aside: &[&str] = if find_output { &["output"] } else { &[] };
        let empty = serde_json::json!({});
        let amp = dials(amp_spec(), rest, if c["amp"].is_null() { &empty } else { &c["amp"] }, aside).map_err(slip)?;
        let mut board = Vec::new();
        for p in c["board"].as_array().into_iter().flatten() {
            let called = p["pedal"].as_str().ok_or_else(|| slip("a pedal without a name".to_owned()))?;
            let spec = spec_for(&format!("@tangent-{called}")).filter(|s| s.path != AMP_PATH);
            let spec = spec.ok_or_else(|| slip(format!("there is no pedal called {called:?}")))?;
            board.push(Pedal {
                path: spec.path,
                on: p["on"].as_bool().unwrap_or(true),
                values: dials(spec, spec.defaults(), p, &["pedal", "on"]).map_err(slip)?,
            });
        }
        if board.len() > 7 {
            return Err(slip(format!("{} pedals, and there are seven places", board.len())));
        }
        out.push(Patch {
            try_no: 1 + out.iter().filter(|p| p.name == name).count(),
            category,
            about: word_at("about"),
            part: part_called(c["part"].as_str().unwrap_or("Verse")).map_err(slip)?,
            amp,
            find_output,
            board,
            whose,
            name,
        });
    }
    Ok(out)
}

/// Candidates out of a file's text, for whoever plays them another way.
pub(super) fn candidates(text: &str) -> Result<Vec<Patch>, String> {
    patches_in(text, Whose::Mine)
}

/// The patch as a candidate file has it, every knob as a number.
fn as_json(p: &Patch) -> serde_json::Value {
    let knobs = |spec: &UnitSpec, values: &[f32], into: &mut serde_json::Map<String, serde_json::Value>, whole: bool| {
        for (k, v) in spec.params.iter().zip(values) {
            if whole || (*v - k.default).abs() > 0.0005 {
                into.insert(k.symbol.to_owned(), f64::from(*v).into());
            }
        }
    };
    let mut amp = serde_json::Map::new();
    knobs(amp_spec(), &p.amp, &mut amp, true);
    let board: Vec<serde_json::Value> = p
        .board
        .iter()
        .map(|b| {
            let mut one = serde_json::Map::new();
            one.insert("pedal".to_owned(), word(b.path).into());
            if !b.on {
                one.insert("on".to_owned(), false.into());
            }
            knobs(spec_for(b.path).expect("a pedal"), &b.values, &mut one, false);
            one.into()
        })
        .collect();
    serde_json::json!({
        "name": p.name, "category": p.category, "about": p.about,
        "part": format!("{:?} {:?}", p.part.0, p.part.1), "amp": amp, "board": board,
    })
}

/// **The row `amp_presets.rs` would have**: the knobs that are moved, and the
/// places that are left filled with the usual pedals, switched off. A pedal
/// that is not one of the usual ones stands where the one it is nearest to
/// would have, and that one makes way for it.
fn as_row(p: &Patch, output: f32) -> String {
    // The usual board, and after each what may stand in its place.
    const USUAL: [(&str, &[&str]); 7] = [
        ("comp", &[]),
        ("wah", &["eq"]),
        ("drive", &["bitcrush"]),
        ("chorus", &["phaser"]),
        ("trem", &["imager"]),
        ("echo", &["tape"]),
        ("verb", &["plate"]),
    ];
    let place = |w: &str| USUAL.iter().position(|(u, kin)| *u == w || kin.contains(&w)).unwrap_or(6);
    let named: Vec<&str> = p.board.iter().map(|b| word(b.path)).collect();
    let mut seats: Vec<(usize, String)> = p
        .board
        .iter()
        .map(|b| {
            let spec = spec_for(b.path).expect("a pedal");
            let set: Vec<String> = spec
                .params
                .iter()
                .zip(&b.values)
                .filter(|(k, v)| b.on && (**v - k.default).abs() > 0.004)
                .map(|(k, v)| format!("(\"{}\", {})", k.symbol, spelled(*v)))
                .collect();
            let seat = word(b.path).to_uppercase();
            (place(word(b.path)), if b.on { format!("on({seat}, &[{}])", set.join(", ")) } else { format!("off({seat})") })
        })
        .collect();
    // First those whose place nobody has taken, then any until it is full.
    for spare in [false, true] {
        for (i, (usual, kin)) in USUAL.iter().enumerate() {
            let taken = kin.iter().any(|k| named.contains(k));
            if seats.len() < 7 && !named.contains(usual) && taken == spare && !(spare && i == 6) {
                let before = seats.iter().position(|(r, _)| *r > i).unwrap_or(seats.len());
                seats.insert(before, (i, format!("off({})", usual.to_uppercase())));
            }
        }
    }
    let amp: Vec<String> = amp_spec()
        .params
        .iter()
        .zip(&p.amp)
        .map(|(k, v)| (k.symbol, if k.symbol == "output" { output } else { *v }))
        .filter(|(s, v)| (v - AT_REST.iter().find(|(k, _)| k == s).expect("a rest").1).abs() > 0.004)
        .map(|(s, v)| format!("(\"{s}\", {})", spelled(v)))
        .collect();
    let seats: Vec<String> = seats.into_iter().map(|(_, s)| s).collect();
    format!(
        "    Factory {{\n        name: {:?},\n        category: {:?},\n        about: {:?},\n        amp: &[{}],\n        board: [{}],\n    }},\n    // its part: ({:?}, Phrase::{:?}, Pickup::{:?}),\n",
        p.name, p.category, p.about, amp.join(", "), seats.join(", "), p.name, p.part.0, p.part.1
    )
}

/// A knob's place in as few figures as say it, and always with a point.
fn spelled(v: f32) -> String {
    let short = format!("{:.4}", v);
    let short = short.trim_end_matches('0');
    if short.ends_with('.') { format!("{short}0") } else { short.to_owned() }
}

// ── what is read off one ────────────────────────────────────────────────────

/// Seconds after the hand has stopped the chord at which it is asked how much
/// is left.
const AFTER_S: [f32; 7] = [0.1, 0.2, 0.5, 1.0, 2.0, 4.0, 19.0];
/// And from when, for half a second, how bright that is.
const LEFT_S: [f32; 3] = [0.1, 1.0, 2.0];

struct Read {
    /// On its own part, on the verse and on the low guitar, the three the
    /// test asks about.
    lufs: [f32; 3],
    peak: [f32; 3],
    /// Per cent of a held chord that comes back as other notes.
    stray: f32,
    /// Each octave from 31 Hz to 16 kHz on its own part, against its loudness.
    octaves: [f32; 10],
    /// The middle of its spectrum on its own part, Hz.
    bright: f32,
    /// The same a moment at a time, where a tenth of the part is under it and
    /// where nine tenths are: how far a filter opens, over what the hand does.
    opens: [f32; 2],
    /// The side against the middle on its own part, dB.
    side: f32,
    /// The own part picked 9 dB softer: how much quieter it is, and how bright
    /// against before.
    soft: [f32; 2],
    motion: Motion,
    /// Its level [`AFTER_S`] a stopped chord, under the loudest, dB; and how
    /// long until it is 40 dB down for good.
    after: [f32; 7],
    rings: f32,
    /// The middle of the spectrum of what is left, Hz, over half a second from
    /// [`LEFT_S`] a stopped chord, and nothing once it is 60 dB down: whether
    /// a tail or a row of repeats goes dark as it goes.
    left: [f32; 3],
    verse: Picture,
}

/// Trough to crest and times a second, of each thing that can move.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Motion {
    /// Both sides together, dB, the mean over the same places as `colour`.
    pub(super) level: [f32; 2],
    /// The left over the right, dB.
    pub(super) across: [f32; 2],
    /// One part of the spectrum against the rest of it, dB, on the mean of
    /// eighteen places from 100 Hz to 6 kHz: what a phaser does and a tremolo
    /// does not.
    pub(super) colour: [f32; 2],
    /// Cents.
    pub(super) pitch: [f32; 2],
}

/// The dry things every patch is read on.
struct Bench {
    verse: Vec<f32>,
    low: Vec<f32>,
    chord: Vec<f32>,
    tones: Vec<f32>,
    strum: Vec<f32>,
}

/// Eighteen steady tones, every one a whole number of times 20 Hz, so that
/// whatever a drive makes of them comes round every 50 ms and stands still
/// too: what moves under them is moved.
const TONES_HZ: [usize; 18] = [100, 140, 180, 240, 300, 400, 500, 640, 800, 1000, 1260, 1600, 2000, 2520, 3200, 4000, 5040, 6340];
/// How long they sound, and when what built up has settled: a slow phaser
/// goes round in ten seconds.
const TONES_S: f32 = 26.0;
const SETTLED_S: f32 = 3.0;

pub(super) fn tones() -> Vec<f32> {
    let mut one = [0.0f32; 2_400];
    for (k, hz) in TONES_HZ.iter().enumerate() {
        let level = (400.0 / *hz as f32).min(1.0).sqrt();
        let phase = (k * k) as f32 / TONES_HZ.len() as f32 * std::f32::consts::PI;
        for (i, v) in one.iter_mut().enumerate() {
            let turn = (i * hz / 20 % 2_400) as f32 / 2_400.0;
            *v += level * (std::f32::consts::TAU * turn + phase).sin();
        }
    }
    let rms = (one.iter().map(|v| v * v).sum::<f32>() / 2_400.0).sqrt();
    // As strong as the guitar's parts are on average.
    let gain = 10.0_f32.powf(-20.0 / 20.0) / rms;
    (0..(TONES_S * RATE) as usize).flat_map(|i| [one[i % 2_400] * gain; 2]).collect()
}

fn swing(v: &[f32]) -> f32 {
    let mut v = v.to_vec();
    v.sort_by(f32::total_cmp);
    v[v.len() * 19 / 20] - v[v.len() / 20]
}

/// How often a hundredth of a second's rows come round, times a second: the
/// top of their spectra added up, or its half where that is nearly as strong,
/// because a notch that passes a place on the way up and on the way down
/// passes it twice a turn.
fn often(rows: &[Vec<f32>]) -> f32 {
    let n = rows[0].len();
    let power = |hz: f32| -> f64 {
        let step = std::f64::consts::TAU * f64::from(hz) / 100.0;
        let (c, s) = (step.cos(), step.sin());
        let mut sum = 0.0;
        for row in rows {
            let mean = f64::from(row.iter().sum::<f32>()) / n as f64;
            let (mut x, mut y, mut re, mut im) = (1.0_f64, 0.0_f64, 0.0, 0.0);
            for (i, v) in row.iter().enumerate() {
                let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
                let v = (f64::from(*v) - mean) * hann;
                re += v * x;
                im += v * y;
                (x, y) = (x * c - y * s, x * s + y * c);
            }
            sum += re * re + im * im;
        }
        sum
    };
    // As fine as so many seconds can tell apart, and then finer round the top.
    let apart = 0.7 * 100.0 / n as f32;
    let row = |from: f32, step: f32, k: usize| {
        let all = (0..k).map(|i| from + step * i as f32).filter(|f| *f > 0.0).map(|f| (power(f), f));
        all.max_by(|a, b| a.0.total_cmp(&b.0)).expect("a row")
    };
    let fine = |hz: f32| row(hz - apart, apart / 8.0, 17);
    let (strong, hz) = fine(row(0.05, apart, (12.0 / apart) as usize).1);
    let (half, half_hz) = fine(hz / 2.0);
    if half > 0.3 * strong && half_hz > 0.045 { half_hz } else { hz }
}

/// What moves in a render of [`tones`].
pub(super) fn motion(stereo: &[f32]) -> Motion {
    const HOP: usize = 480;
    let from = (SETTLED_S * RATE) as usize;
    let hops = stereo.len() / 2 / HOP - from / HOP;
    let turn: Vec<(f64, f64)> = (0..2_400).map(|j| (std::f64::consts::TAU * j as f64 / 2_400.0).sin_cos()).collect();
    // One place of the spectrum over 50 ms, a hundredth of a second apart.
    let line = |c: usize, bin: usize| -> Vec<(f64, f64)> {
        let parts: Vec<(f64, f64)> = (0..hops)
            .map(|h| {
                let start = from + h * HOP;
                (start..start + HOP).fold((0.0, 0.0), |(re, im), i| {
                    let (s, co) = turn[bin * i % 2_400];
                    let v = f64::from(stereo[i * 2 + c]);
                    (re + v * co, im - v * s)
                })
            })
            .collect();
        parts.windows(5).map(|w| w.iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))).collect()
    };
    let mut bent: Vec<Vec<f32>> = Vec::new();
    let power: [Vec<Vec<f64>>; 2] = std::array::from_fn(|c| {
        TONES_HZ
            .iter()
            .map(|hz| {
                // A pitch that sways carries a tone off its place, so its
                // neighbours are read with it.
                let (bin, wide) = (hz / 20, if *hz < 400 { 0 } else { 1usize.max((*hz as f32 * 0.015 / 20.0).round() as usize) });
                let mut sum = vec![0.0f64; hops - 4];
                for b in bin - wide..=bin + wide {
                    let l = line(c, b);
                    if b == bin && c == 0 && (640..=1_260).contains(hz) {
                        let cents = |w: &[(f64, f64)]| {
                            let turned = (w[1].1 * w[0].0 - w[1].0 * w[0].1).atan2(w[1].0 * w[0].0 + w[1].1 * w[0].1);
                            (1_200.0 * (1.0 + turned / std::f64::consts::TAU * 100.0 / *hz as f64).max(0.5).log2()) as f32
                        };
                        bent.push(l.windows(2).map(cents).collect());
                    }
                    sum.iter_mut().zip(&l).for_each(|(s, v)| *s += v.0 * v.0 + v.1 * v.1);
                }
                sum
            })
            .collect()
    });
    // The places that are there at all, in dB, and a side's level is their
    // mean: one strong tone in a notch is colour and not level.
    let mean = |p: &[f64]| p.iter().sum::<f64>() / p.len() as f64;
    let top = power.iter().flatten().map(|p| mean(p)).fold(0.0, f64::max);
    let there: Vec<usize> = (0..TONES_HZ.len()).filter(|k| mean(&power[0][*k]) + mean(&power[1][*k]) > top * 1.0e-4).collect();
    let floor = top * 1.0e-7;
    let places = power.each_ref().map(|side| {
        let of = |k: &usize| side[*k].iter().map(|v| (10.0 * v.max(floor).log10()) as f32).collect::<Vec<f32>>();
        there.iter().map(of).collect::<Vec<_>>()
    });
    let sides = places.each_ref().map(|side| {
        let at = |t: usize| side.iter().map(|p| p[t]).sum::<f32>() / side.len() as f32;
        (0..hops - 4).map(at).collect::<Vec<f32>>()
    });
    let level: Vec<f32> = sides[0].iter().zip(&sides[1]).map(|(l, r)| 0.5 * (l + r)).collect();
    let across: Vec<f32> = sides[0].iter().zip(&sides[1]).map(|(l, r)| l - r).collect();
    let mut colours: Vec<Vec<f32>> = Vec::new();
    for (side, whole) in places.iter().zip(&sides) {
        colours.extend(side.iter().map(|p| p.iter().zip(whole).map(|(p, w)| p - w).collect::<Vec<f32>>()));
    }
    let pitch: Vec<f32> = (0..hops - 5)
        .map(|t| {
            let mut v: Vec<f32> = bent.iter().map(|b| b[t]).collect();
            v.sort_by(f32::total_cmp);
            0.5 * (v[1] + v[2])
        })
        .collect();
    let one = |v: Vec<f32>, least: f32| {
        let far = swing(&v);
        [far, if far > least { often(&[v]) } else { 0.0 }]
    };
    let colour = colours.iter().map(|v| swing(v)).sum::<f32>() / colours.len() as f32;
    Motion {
        level: one(level, 0.5),
        across: one(across, 0.5),
        colour: [colour, if colour > 0.5 { often(&colours) } else { 0.0 }],
        pitch: one(pitch, 2.0),
    }
}

pub(super) fn rms_db(x: &[f32]) -> f32 {
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1.0e-18).log10()
}

impl Bench {
    fn new() -> Self {
        let mut strum = guitar(Phrase::Stand, Pickup::Neck);
        strum.truncate(RATE as usize);
        let last = strum.len() - 960;
        strum[last..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 960.0);
        Self { verse: guitar(Phrase::Verse, Pickup::Neck), low: low_guitar(), chord: still_chord(), tones: tones(), strum }
    }

    fn read(&self, p: &Patch) -> Read {
        let own = guitar(p.part.0, p.part.1);
        let heard = [p.play(&own, 0.0, false), p.play(&self.verse, 0.0, false), p.play(&self.low, 0.0, false)];
        let softer: Vec<f32> = own.iter().map(|v| v * 0.355).collect();
        let softer = p.play(&softer, 0.0, false);
        let loud = heard.each_ref().map(|x| loudness(x));
        let bright = centroid(&mono(&heard[0]));
        let rung = p.play(&self.strum, 20.5, false);
        let step = RATE as usize / 5;
        let tenths: Vec<f32> = rung.chunks_exact(step).map(rms_db).collect();
        let top = tenths.iter().fold(f32::MIN, |m, v| m.max(*v));
        let last = tenths.iter().rposition(|v| *v > top - 40.0).map_or(0, |i| i + 1);
        Read {
            peak: heard.each_ref().map(|x| db(true_peak(x))),
            stray: 100.0 * stray(&p.play(&self.chord, 0.0, true)),
            octaves: octaves(&heard[0]).map(|v| v - loud[0]),
            bright,
            opens: opens(&picture(&heard[0])),
            side: width(&heard[0]),
            soft: [loudness(&softer) - loud[0], centroid(&mono(&softer)) / bright],
            motion: motion(&p.play(&self.tones, 0.0, false)),
            after: AFTER_S.map(|s| tenths[((0.5 + s) * 10.0) as usize] - top),
            rings: (last as f32 / 10.0 - 0.5).max(0.0),
            left: LEFT_S.map(|s| {
                let from = ((0.5 + s) * RATE) as usize * 2;
                let half = &rung[from..from + RATE as usize];
                if rms_db(half) > top - 60.0 { centroid(&mono(half)) } else { 0.0 }
            }),
            verse: picture(&heard[1]),
            lufs: loud,
        }
    }
}

/// How many numbers a [`Read`] is, before its picture.
const READS: usize = 42;

impl Read {
    fn numbers(&self) -> Vec<f32> {
        let m = self.motion;
        let mut out = [&self.lufs[..], &self.peak, &[self.stray], &self.octaves, &[self.bright], &self.opens, &[self.side], &self.soft].concat();
        out.extend([m.level, m.across, m.colour, m.pitch].concat());
        out.extend(self.after);
        out.push(self.rings);
        out.extend(self.left);
        out
    }

    fn of(numbers: &[f32]) -> Self {
        let mut v = numbers.iter().copied();
        let mut next = || v.next().expect("a whole reading");
        Read {
            lufs: std::array::from_fn(|_| next()),
            peak: std::array::from_fn(|_| next()),
            stray: next(),
            octaves: std::array::from_fn(|_| next()),
            bright: next(),
            opens: std::array::from_fn(|_| next()),
            side: next(),
            soft: std::array::from_fn(|_| next()),
            motion: Motion {
                level: std::array::from_fn(|_| next()),
                across: std::array::from_fn(|_| next()),
                colour: std::array::from_fn(|_| next()),
                pitch: std::array::from_fn(|_| next()),
            },
            after: std::array::from_fn(|_| next()),
            rings: next(),
            left: std::array::from_fn(|_| next()),
            verse: Picture(numbers[READS..].chunks_exact(25).map(|c| std::array::from_fn(|i| c[i])).collect()),
        }
    }
}

/// A reading already made, by what the patch is set to and which build made
/// it. Written aside and moved into place, so that two runs at once never
/// read half of one.
fn kept(dir: &Path, bench: &Bench, p: &Patch) -> Read {
    let build = std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).ok();
    let mut amp = p.amp.clone();
    amp[at(amp_spec(), "output")] = 0.5;
    let on: Vec<&Pedal> = p.heard().collect();
    let print = format!("{build:?} {amp:?} {on:?} {:?}", p.part)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    let file = dir.join(format!("{print:016x}.read"));
    if let Ok(bytes) = std::fs::read(&file) {
        let v: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        return Read::of(&v);
    }
    let r = bench.read(p);
    let head = r.numbers();
    assert_eq!(head.len(), READS, "the picture is read from the wrong place");
    let bytes: Vec<u8> = head.iter().chain(r.verse.0.iter().flatten()).flat_map(|v| v.to_le_bytes()).collect();
    std::fs::create_dir_all(dir).expect("the folder of readings");
    let part = dir.join(format!("{print:016x}.{}", std::process::id()));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &file)).expect("a reading kept");
    r
}

/// `work` over every one of `items`, in order, on a few threads (`THREADS`).
pub(super) fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::env::var("THREADS").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(4).max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new((0..items.len()).map(|_| None).collect::<Vec<Option<R>>>());
    std::thread::scope(|scope| {
        for _ in 0..threads.min(items.len()) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(i) else { return };
                let r = work(item);
                done.lock().expect("a render failed")[i] = Some(r);
            });
        }
    });
    done.into_inner().expect("a render failed").into_iter().map(|r| r.expect("every one was rendered")).collect()
}

/// **How far apart two are in tone alone**, dB: their spectra over the whole
/// verse, third by third, what happens when left out. Against `apart_db`,
/// which has both, it says whether a difference is one of colour or of time.
fn tone_apart(a: &Picture, b: &Picture) -> f32 {
    let mean = |p: &Picture| -> [f32; 25] {
        std::array::from_fn(|k| {
            let sum: f64 = p.0.iter().map(|f| 10.0_f64.powf(f64::from(f[k]) / 10.0)).sum();
            (10.0 * (sum / p.0.len() as f64).max(1.0e-12).log10()) as f32
        })
    };
    let (a, b) = (mean(a), mean(b));
    let floor = a.iter().chain(&b).fold(f32::MIN, |m, v| m.max(*v)) - 50.0;
    let there: Vec<f32> =
        a.iter().zip(&b).filter(|(a, b)| a.max(**b) > floor).map(|(a, b)| (a.max(floor) - b.max(floor)).powi(2)).collect();
    (there.iter().sum::<f32>() / there.len().max(1) as f32).sqrt()
}

/// The middle of a render's spectrum by the third, a moment at a time, while
/// it is within 30 dB of its loudest: where a tenth of them are under it and
/// where nine tenths are, Hz.
fn opens(p: &Picture) -> [f32; 2] {
    let loud = |f: &[f32; 25]| f.iter().fold(f32::MIN, |m, v| m.max(*v));
    let top = p.0.iter().map(loud).fold(f32::MIN, f32::max);
    let middle = |f: &[f32; 25]| {
        let a: Vec<f32> = f.iter().map(|v| 10.0_f32.powf(v / 20.0)).collect();
        let hz = |i: usize| 50.0 * 2.0_f32.powf(i as f32 / 3.0);
        a.iter().enumerate().map(|(i, a)| a * hz(i)).sum::<f32>() / a.iter().sum::<f32>()
    };
    let mut v: Vec<f32> = p.0.iter().filter(|f| loud(f) > top - 30.0).map(middle).collect();
    v.sort_by(f32::total_cmp);
    [v[v.len() / 10], v[v.len() * 9 / 10]]
}

// ── the tool ────────────────────────────────────────────────────────────────

/// The highest each of the three parts may reach, dBFS, as the test has it.
const CEILING: [f32; 3] = [-3.0, -3.0, -1.0];

/// The room those that stay leave on each part: from the loudest of them less
/// 3 dB to the quietest and 3 more.
fn room(all: &[Patch], got: &[Read]) -> [[f32; 2]; 3] {
    std::array::from_fn(|k| {
        let stay = all.iter().zip(got).filter(|(p, _)| p.whose == Whose::Ships);
        let (lo, hi) = stay.map(|(p, r)| r.lufs[k] + output_db(p.amp_at("output"))).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        [hi - 3.0, lo + 3.0]
    })
}

/// The Output that leaves the most room at both ends on every part, and how
/// much that is: under nothing, there is none that fits.
fn best_output(r: &Read, room: [[f32; 2]; 3]) -> (f32, f32) {
    let up = (0..3).map(|k| (room[k][1] - r.lufs[k]).min(CEILING[k] - r.peak[k])).fold(f32::MAX, f32::min);
    let down = (0..3).map(|k| room[k][0] - r.lufs[k]).fold(f32::MIN, f32::max);
    let v = 0.5 + 0.5 * (up + down) / (2.0 * super::amp::OUTPUT_DB);
    (((v * 200.0).round() / 200.0).clamp(0.0, 1.0), 0.5 * (up - down))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Who is on the bench: those that stay, and every patch of the folder's
/// files.
fn everybody(asked: &Path) -> Vec<Patch> {
    let stay = env("STAND").and_then(|v| v.parse().ok()).unwrap_or(STAY);
    let mut all = shipped();
    all.truncate(stay);
    let whole = asked.is_dir();
    let folder = if whole { asked } else { asked.parent().expect("a file in a folder") };
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("the folder of patches")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(whole || files.iter().any(|f| f.file_name() == asked.file_name()), "there is no {}", asked.display());
    for file in files {
        let mine = whole || file.file_name() == asked.file_name();
        let whose = if mine { Whose::Mine } else { Whose::Neighbour };
        match std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| patches_in(&t, whose)) {
            Ok(new) => {
                // One by a shipped name is tried in its place.
                all.retain(|p| p.whose != Whose::Ships || new.iter().all(|n| n.name != p.name));
                all.extend(new);
            }
            Err(e) if mine => panic!("{}: {e}", file.display()),
            Err(e) => println!("({} is passed over: {e})", file.display()),
        }
    }
    all
}

/// **Hears every patch of a file**, and says how it stands beside the others.
/// See the head of this file.
#[test]
#[ignore = "a tool: PATCHES names a file of candidates"]
fn hear_the_patches() {
    let asked = PathBuf::from(env("PATCHES").expect("PATCHES names a file of candidates, or their folder"));
    let folder = if asked.is_dir() { asked.clone() } else { asked.parent().expect("a folder").to_owned() };
    let out = asked.with_extension("");
    let out = if asked.is_dir() { folder.join("everybody") } else { out };
    std::fs::create_dir_all(&out).expect("the folder for what is heard");
    let mut all = everybody(&asked);
    let (bench, started) = (Bench::new(), std::time::Instant::now());
    let got = each(&all, |p| kept(&folder.join(".readings"), &bench, p));
    let room = room(&all, &got);
    let mut fits = Vec::new();
    for (p, r) in all.iter_mut().zip(&got) {
        let (best, slack) = best_output(r, room);
        if p.find_output {
            let i = at(amp_spec(), "output");
            p.amp[i] = best;
        }
        fits.push((best, slack));
    }
    let all = all;
    // The last try at a name is the one that others stand beside.
    let last = |i: usize| all[i + 1..].iter().all(|p| p.name != all[i].name);
    let only: Option<Vec<String>> = env("ONLY").map(|v| v.split(',').map(|n| n.trim().to_owned()).collect());
    let shown = |p: &Patch| {
        let asked = p.whose == Whose::Mine || (p.whose == Whose::Ships && env("SHOW").as_deref() == Some("shipped"));
        asked && only.as_ref().is_none_or(|names| names.contains(&p.name))
    };
    println!("{} patches read in {:.1} s", all.len(), started.elapsed().as_secs_f32());
    println!("the room on its own part, the verse, the low guitar: {room:.1?} LUFS");

    let mut table = String::from("name\ttry\tcategory\tpart\tpedals\town LUFS\tverse LUFS\tlow LUFS\town peak\tverse peak\tlow peak\tslack\tstray %\tbright Hz\tfrom Hz\tto Hz\tside dB\tsofter dB\tsofter bright\tlevel dB\tlevel Hz\tacross dB\tacross Hz\tcolour dB\tcolour Hz\tpitch cents\tpitch Hz\t0.1 s\t0.2 s\t0.5 s\t1 s\t2 s\t4 s\t19 s\trings s\tleft Hz 0.1 s\tleft Hz 1 s\tleft Hz 2 s\t31\t63\t125\t250\t500\t1k\t2k\t4k\t8k\t16k\tnearest\n");
    let mut pairs = String::from("one\tother\tapart dB\tin tone alone dB\n");
    let mut rows = String::new();
    for (i, (p, r)) in all.iter().zip(&got).enumerate().filter(|(_, (p, _))| shown(p)) {
        let mut near: Vec<(f32, f32, &str)> = (0..all.len())
            .filter(|j| all[*j].name != p.name && last(*j))
            .map(|j| (apart_db(&r.verse, &got[j].verse), tone_apart(&r.verse, &got[j].verse), all[j].name.as_str()))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d, tone, other) in &near {
            pairs += &format!("{}\t{other}\t{d:.2}\t{tone:.2}\n", p.title());
        }
        let (output, (best, slack)) = (p.amp_at("output"), fits[i]);
        let add = output_db(output);
        let pedals: Vec<&str> = p.heard().map(|b| word(b.path)).collect();
        println!("\n== {} == {}, {:?} {:?}: {}", p.title(), p.category, p.part.0, p.part.1, p.about);
        let says = |spec: &UnitSpec, values: &[f32], rests: &dyn Fn(&crate::builtin_fx::ParamSpec) -> f32| {
            let moved = spec.params.iter().zip(values).filter(|(k, v)| (**v - rests(k)).abs() > 0.004);
            let one = |(k, v): (&crate::builtin_fx::ParamSpec, &f32)| match describe(spec.path, k.id, *v, values) {
                says if k.steps > 1 => format!("{} {says}", k.symbol),
                says => format!("{} {says} ({})", k.symbol, spelled(*v)),
            };
            moved.map(one).collect::<Vec<_>>().join(", ")
        };
        for b in p.heard() {
            println!("   {:<8} {}", word(b.path), says(spec_for(b.path).expect("a pedal"), &b.values, &|k| k.default));
        }
        println!("   {:<8} {}", "amp", says(amp_spec(), &p.amp, &|_| -1.0));
        println!(
            "   loud     {:.1} {:.1} {:.1} LUFS, peaks {:.1} {:.1} {:.1}; output {output:.3}, best {best:.3} with {slack:+.1} dB to spare{}",
            r.lufs[0] + add,
            r.lufs[1] + add,
            r.lufs[2] + add,
            r.peak[0] + add,
            r.peak[1] + add,
            r.peak[2] + add,
            if slack < 0.0 { ": NO OUTPUT FITS" } else { "" }
        );
        let bands: Vec<String> = r.octaves[1..9].iter().map(|v| format!("{v:.0}")).collect();
        println!(
            "   tone     63 to 8k: {}; middle {:.0} Hz, from {:.0} to {:.0} over the part, side {:.0} dB",
            bands.join(" "), r.bright, r.opens[0], r.opens[1], r.side
        );
        println!("   hand     9 dB softer is {:.1} dB, {:.2}x as bright; {:.1} % of a chord is other notes", r.soft[0], r.soft[1], r.stray);
        let m = r.motion;
        println!(
            "   moves    level {:.1} dB {:.2}/s, across {:.1} dB {:.2}/s, colour {:.1} dB {:.2}/s, pitch {:.0} cents {:.2}/s",
            m.level[0], m.level[1], m.across[0], m.across[1], m.colour[0], m.colour[1], m.pitch[0], m.pitch[1]
        );
        let left: Vec<String> = r.after.iter().map(|v| format!("{v:.0}")).collect();
        println!(
            "   rings    {} dB at {AFTER_S:?} s after a stopped chord; 40 down in {:.1} s; its middle {:.0?} Hz from {LEFT_S:?} s",
            left.join(" "), r.rings, r.left
        );
        let nearest: Vec<String> = near.iter().take(4).map(|(d, t, n)| format!("{d:.1} {n} (tone {t:.1})")).collect();
        println!("   nearest  {}{}", nearest.join(", "), if near[0].0 < 2.5 { ": TOO NEAR" } else { "" });
        let mut cells = vec![p.name.clone(), p.try_no.to_string(), p.category.clone(), format!("{:?} {:?}", p.part.0, p.part.1), pedals.join("+")];
        cells.extend(r.lufs.iter().chain(&r.peak).map(|v| format!("{:.1}", v + add)));
        cells.push(format!("{slack:.1}"));
        let numbers = r.numbers();
        cells.extend([r.stray, r.bright, r.opens[0], r.opens[1], r.side, r.soft[0], r.soft[1]].map(|v| format!("{v:.2}")));
        cells.extend(numbers[23..READS].iter().map(|v| format!("{v:.2}")));
        cells.extend(r.octaves.map(|v| format!("{v:.1}")));
        cells.push(nearest[..2.min(nearest.len())].join(", "));
        table += &(cells.join("\t") + "\n");
        if last(i) {
            rows += &as_row(p, output);
        }
    }
    for (file, text) in [("numbers.tsv", &table), ("distances.tsv", &pairs), ("rows.txt", &rows)] {
        std::fs::write(out.join(file), text).expect("a list");
    }
    let shelf = folder.join("shipped");
    if !shelf.exists() {
        std::fs::create_dir_all(&shelf).expect("a folder");
        let list: Vec<String> = shipped().iter().map(|p| as_json(p).to_string()).collect();
        std::fs::write(shelf.join("every shipped preset.json"), format!("[\n{}\n]\n", list.join(",\n"))).expect("the list");
        for (called, phrase, pickup) in COMMON {
            write_wav(&shelf.join(format!("dry {called}.wav")), &guitar(phrase, pickup));
        }
    }
    let heard: Vec<&Patch> = all.iter().filter(|p| shown(p)).collect();
    each(&heard, |p| {
        let every = env("EVERY").is_some();
        let own = std::iter::once((String::new(), p.part));
        let common = COMMON.iter().filter(|_| every).map(|(w, phrase, pickup)| (format!(" on {w}"), (*phrase, *pickup)));
        for (called, (phrase, pickup)) in own.chain(common) {
            write_wav(&out.join(format!("{}{called}.wav", p.title())), &rung_out(p, &guitar(phrase, pickup), 20.0));
        }
    });
    let counted: Vec<&Patch> = (0..all.len()).filter(|i| last(*i) && all[*i].whose != Whose::Ships).map(|i| &all[i]).collect();
    count(&counted);
    println!("\nthe sounds and the lists are in {}", out.display());
}

/// A part, and what is left ringing until it is under -60 dBFS or `most` seconds
/// have gone by.
fn rung_out(p: &Patch, dry: &[f32], most: f32) -> Vec<f32> {
    let mut x = p.play(dry, most, false);
    let gain = 10.0_f32.powf(output_db(p.amp_at("output")) / 20.0);
    x.iter_mut().for_each(|v| *v *= gain);
    let step = RATE as usize / 5 * 2;
    while x.len() > dry.len() + step && rms_db(&x[x.len() - step..]) < -60.0 {
        x.truncate(x.len() - step);
    }
    let last = x.len() - 9_600;
    x[last..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 9_600.0);
    x
}

/// The order's counts, over the last try at every name in the folder.
fn count(patches: &[&Patch]) {
    let has = |p: &Patch, w: &str| p.heard().any(|b| word(b.path) == w);
    let with = |w: &str| patches.iter().filter(|p| has(p, w)).count();
    let kind = |p: &Patch| p.heard().find(|b| word(b.path) == "verb").map(|b| describe(b.path, 0, b.values[0], &b.values));
    let springs = patches.iter().filter(|p| p.amp_at("reverb") > 0.004).count();
    let dry = |p: &&&Patch| p.amp_at("reverb") <= 0.004 && !["verb", "plate", "echo"].iter().any(|w| has(p, w));
    let each: Vec<String> =
        CATEGORIES.iter().map(|c| format!("{c} {}", patches.iter().filter(|p| p.category == *c).count())).collect();
    println!("\n-- the {} so far -- {}", patches.len(), each.join(", "));
    let kinds: Vec<String> = super::verb::KIND_LABELS
        .iter()
        .map(|k| (k, patches.iter().filter(|p| kind(p).as_deref() == Some(*k)).count()))
        .map(|(k, n)| format!("{k} {n}{}", if n > 3 { " TOO MANY" } else { "" }))
        .collect();
    let most = |n: usize, top: usize| if n > top { " TOO MANY" } else { "" };
    println!("   Verb {} (ten or more): {}", with("verb"), kinds.join(", "));
    println!("   the amp's spring {springs} (at most 3){}, Plate {} (at most 2){}, comp {} (at most 7){}", most(springs, 3), with("plate"), most(with("plate"), 2), with("comp"), most(with("comp"), 7));
    let phasers: Vec<&str> = patches.iter().filter(|p| has(p, "phaser")).map(|p| p.category.as_str()).collect();
    println!("   phaser {} (five or more, not all Modulated): {}", phasers.len(), phasers.join(", "));
    println!("   tape {}, EQ {}, Imager {}, Bitcrush {} (one or more each)", with("tape"), with("eq"), with("imager"), with("bitcrush"));
    let cabs = [0.0, 0.5, 1.0].map(|c| patches.iter().filter(|p| (p.amp_at("cab") - c).abs() < 0.1).count());
    let mics = patches.iter().map(|p| p.amp_at("mic_dist"));
    println!("   no cabinet {}, one twelve {}, two twelves {}; near {} (0.1 or less), far {} (0.6 or more)", cabs[0], cabs[1], cabs[2], mics.clone().filter(|v| *v <= 0.1).count(), mics.filter(|v| *v >= 0.6).count());
    println!("   no space at all {} (five or more)", patches.iter().filter(dry).count());
    let set = |p: &Patch| {
        let mut v: Vec<&str> = p.heard().map(|b| word(b.path)).collect();
        v.sort_unstable();
        v.join("+")
    };
    for (i, p) in patches.iter().enumerate() {
        for q in &patches[..i] {
            if set(p) == set(q) {
                println!("   THE SAME PEDALS: {} and {} ({})", q.name, p.name, set(p));
            }
        }
    }
}

/// **The table as sound files**, a folder a category: its own part and the
/// three every preset is played on, each rung out.
#[test]
#[ignore = "a tool: LISTEN names a folder"]
fn write_the_listening_files() {
    let to = PathBuf::from(env("LISTEN").expect("LISTEN names the folder"));
    let common = [
        ("2 a verse", guitar(Phrase::Verse, Pickup::Neck)),
        ("3 a picked line", guitar(Phrase::Solo, Pickup::Neck)),
        ("4 low strings played hard", low_guitar()),
    ];
    for (what, x) in &common {
        write_wav(&to.join("0 the guitar alone").join(format!("{what}.wav")), x);
    }
    let all = shipped();
    each(&all, |p| {
        let i = CATEGORIES.iter().position(|c| *c == p.category).expect("a category");
        let folder = to.join(format!("{} {}", i + 1, p.category.replace('/', " and ")));
        let own = [("1 its own part", guitar(p.part.0, p.part.1))];
        for (what, dry) in own.iter().chain(&common) {
            write_wav(&folder.join(format!("{}, {what}.wav", p.name)), &rung_out(p, dry, 20.0));
        }
    });
    let mut said = String::new();
    for category in CATEGORIES {
        said += &format!("{category}\n");
        for p in all.iter().filter(|p| p.category == category) {
            said += &format!("    {:<22} {}\n", p.name, p.about);
        }
    }
    std::fs::write(to.join("what each one is for.txt"), said).expect("the list");
}

// ── the bench held to what it says ──────────────────────────────────────────

/// **A preset spelled into a file is that preset**: every shipped one written
/// out as a candidate and read back has every knob of every pedal and of the
/// amp where it was, in the order it had. And a slip of the pen is an error
/// and not a default: a knob there is not, a pedal there is not, a dial past
/// its end. A stepped knob and a reading land where the panel says.
///
/// Undone (the off pedals left out of `as_json`), Front Door comes back with
/// no board.
#[test]
fn a_preset_spelled_into_a_file_is_that_preset() {
    let all = shipped();
    assert_eq!(all.len(), FACTORY.len());
    for p in &all {
        let back = patches_in(&serde_json::json!([as_json(p)]).to_string(), Whose::Mine).expect("a file").swap_remove(0);
        assert_eq!((&back.name, &back.category, back.part), (&p.name, &p.category, p.part));
        assert_eq!(back.amp, p.amp, "{}: the amp", p.name);
        assert_eq!(back.board, p.board, "{}: the board", p.name);
    }
    let one = |amp: &str, board: &str| patches_in(&format!(r#"[{{"name":"A","category":"Clean","amp":{amp},"board":{board}}}]"#), Whose::Mine);
    for (amp, board) in [(r#"{"loudness":1}"#, "[]"), ("{}", r#"[{"pedal":"flanger"}]"#), (r#"{"volume":1.2}"#, "[]"), ("{}", r#"[{"pedal":"drive","fuzz":1}]"#)] {
        assert!(one(amp, board).is_err(), "{amp} {board} was let through");
    }
    let p = one("{}", r#"[{"pedal":"verb","kind":"Dome","time":"5 s"},{"pedal":"phaser","stages":"6"}]"#).expect("a patch").swap_remove(0);
    assert_eq!(p.amp_at("reverb"), 0.0, "the spring is there without being asked for");
    assert_eq!((word(p.board[0].path), word(p.board[1].path)), ("verb", "phaser"));
    assert!((p.board[0].values[0] - 2.0 / 6.0).abs() < 1.0e-6 && (p.board[0].values[1] - 0.5).abs() < 0.01);
    assert!((p.board[1].values[3] - 2.0 / 3.0).abs() < 1.0e-6);
}

/// **The bench sees what moves, and how often**: a phaser moves the colour at
/// the speed on its dial and hardly the level; a tremolo the level and not
/// the colour, thrown between the speakers the sides and not the sum; a tape's
/// wow the pitch alone; and an amp by itself, or a drive that breaks the tones
/// up, moves nothing.
///
/// Undone (the tones at places that are no whole number of times 20 Hz), the
/// amp by itself reads as movement, 3.7 cents of it.
#[test]
fn the_bench_reads_what_moves_and_how_often() {
    let bench = tones();
    let hear = |board: &str| {
        let text = format!(r#"[{{"name":"A","category":"Clean","board":{board}}}]"#);
        motion(&patches_in(&text, Whose::Mine).expect("a patch")[0].play(&bench, 0.0, false))
    };
    let near = |a: f32, b: f32| (a / b - 1.0).abs() < 0.06;
    let still = |m: Motion| m.level[0] < 0.3 && m.across[0] < 0.3 && m.colour[0] < 0.5 && m.pitch[0] < 2.0;
    let (amp, drive) = (hear("[]"), hear(r#"[{"pedal":"drive","drive":0.8}]"#));
    println!("alone {amp:.2?}\ndriven {drive:.2?}");
    assert!(still(amp) && still(drive), "an amp moves by itself: {amp:.2?}, {drive:.2?}");
    let phaser = hear(r#"[{"pedal":"phaser","rate":"0.40 Hz","stages":"6"}]"#);
    println!("phaser {phaser:.2?}");
    assert!(phaser.colour[0] > 4.0 && near(phaser.colour[1], 0.40), "{phaser:.2?}");
    let trem = hear(r#"[{"pedal":"trem","speed":"5 Hz","depth":0.7}]"#);
    println!("tremolo {trem:.2?}");
    assert!(trem.level[0] > 4.0 && near(trem.level[1], 5.0) && trem.colour[0] < 0.4 * trem.level[0] && trem.across[0] < 0.3, "{trem:.2?}");
    let thrown = hear(r#"[{"pedal":"trem","speed":"3 Hz","depth":0.7,"stereo":1}]"#);
    println!("thrown {thrown:.2?}");
    assert!(thrown.across[0] > 4.0 && near(thrown.across[1], 3.0) && thrown.level[0] < 0.6 * thrown.across[0], "{thrown:.2?}");
    let tape = hear(r#"[{"pedal":"tape","wobble":1,"flutter":0,"hiss":0}]"#);
    println!("tape {tape:.2?}");
    assert!(tape.pitch[0] > 4.0 && tape.level[0] < 0.5, "{tape:.2?}");
}
