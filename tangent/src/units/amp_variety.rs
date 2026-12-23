//! **What keeps the amp's last twenty-two presets apart**: which pedals each
//! has in circuit, counted, and that each does what its line says, heard with
//! the pedal it is about and without.
//!
//! The count is the owner's order for them: no two on the same pedals, every
//! kind of space and no kind everywhere, a phaser four ways. A patch changed
//! or a new one put in the table has to keep to it.

use super::amp_bench::{motion, rms_db, shipped, tones, word, Motion, Patch, Pedal};
use super::phaser::{rate_hz, stages_at};
use crate::audition::{apart_db, centroid, guitar, mono, picture, Phrase, Pickup, RATE};
use crate::builtin_fx::{spec_for, AMP_PATH};

/// How many of the table's first were there before the order.
const BEFORE: usize = 18;

/// One dial of a pedal, or of the amp.
fn dial(path: &str, values: &[f32], symbol: &str) -> f32 {
    let spec = spec_for(path).expect("a unit");
    values[spec.params.iter().position(|p| p.symbol == symbol).unwrap_or_else(|| panic!("{path} has no {symbol}"))]
}

fn on<'a>(p: &'a Patch, name: &str) -> Option<&'a Pedal> {
    p.heard().find(|b| word(b.path) == name)
}

fn at(p: &Patch, name: &str, symbol: &str) -> Option<f32> {
    on(p, name).map(|b| dial(b.path, &b.values, symbol))
}

fn turn(p: &mut Patch, name: &str, symbol: &str, v: f32) {
    let (path, values) = if name == "amp" {
        (AMP_PATH, &mut p.amp)
    } else {
        let b = p.board.iter_mut().find(|b| word(b.path) == name).unwrap_or_else(|| panic!("no {name}"));
        (b.path, &mut b.values)
    };
    let spec = spec_for(path).expect("a unit");
    values[spec.params.iter().position(|p| p.symbol == symbol).expect("a dial")] = v;
}

fn switch(p: &mut Patch, name: &str, to: bool) {
    p.board.iter_mut().find(|b| word(b.path) == name).unwrap_or_else(|| panic!("no {name}")).on = to;
}

/// Where a pedal usually stands: a new amp's order, and what no new amp has
/// beside what it is nearest to.
fn usual(path: &str) -> usize {
    match word(path) {
        "comp" => 0,
        "wah" | "eq" | "bitcrush" => 1,
        "drive" => 2,
        "chorus" | "phaser" => 3,
        "trem" | "imager" => 4,
        "echo" | "tape" => 5,
        _ => 6,
    }
}

/// The Verb's key, by its place on the row.
fn key(p: &Patch) -> Option<usize> {
    at(p, "verb", "kind").map(|v| (v * 6.0).round() as usize)
}

/// How the phaser is used, if it is.
fn sweeps(p: &Patch) -> [bool; 4] {
    let Some(ph) = on(p, "phaser") else { return [false; 4] };
    let of = |s: &str| dial(ph.path, &ph.values, s);
    let hz = rate_hz(of("rate"));
    let place = |name: &str| p.heard().position(|b| word(b.path) == name);
    let after = |first: &str, then: &str| place(first).is_some_and(|a| place(then).is_some_and(|b| a < b));
    let clean = on(p, "drive").is_none() && p.amp_at("volume") < 0.75;
    let long = [1, 2].contains(&key(p).unwrap_or(9)) && at(p, "verb", "time").is_some_and(|t| t > 0.7);
    [
        clean && hz < 0.6 && of("stereo") == 0.0,
        after("drive", "phaser") && hz < 0.6 && of("feedback") > 0.4 && stages_at(of("stages")).count() > 4,
        hz > 2.5 && of("depth") < 0.3,
        of("stereo") > 0.9 && long && after("phaser", "verb"),
    ]
}

/// **What of the order for the twenty-two does not hold**, each by its word.
/// `all` is the whole table: the groups are counted over all of it, and the
/// rest over those after the first eighteen.
fn broken(all: &[Patch]) -> Vec<&'static str> {
    let new = &all[BEFORE..];
    let count = |f: &dyn Fn(&Patch) -> bool| new.iter().filter(|p| f(p)).count();
    let has = |name: &'static str| new.iter().filter(|p| on(p, name).is_some()).count();
    let pedals = |p: &Patch| {
        let mut v: Vec<&str> = p.heard().map(|b| b.path).collect();
        v.sort_unstable();
        v
    };
    let keys: [usize; 7] = std::array::from_fn(|k| count(&|p| key(p) == Some(k)));
    let ways = |w: usize| count(&|p| sweeps(p)[w]);
    let still = |p: &Patch| ["verb", "plate", "echo"].iter().all(|b| on(p, b).is_none()) && p.amp_at("reverb") == 0.0;
    let turned = |p: &Patch| p.heard().map(|b| usual(b.path)).collect::<Vec<_>>().windows(2).any(|w| w[0] > w[1]);
    let groups = super::amp_presets::CATEGORIES.map(|c| all.iter().filter(|p| p.category == c).count());
    let rules = [
        ("two on the same pedals", (0..new.len()).any(|i| new[..i].iter().any(|p| pedals(p) == pedals(&new[i])))),
        ("under ten with the Verb", has("verb") < 10),
        ("a kind of the Verb's that nobody has", keys.contains(&0)),
        ("a kind of the Verb's four times", keys.iter().any(|k| *k > 3)),
        ("the amp's own spring four times", count(&|p| p.amp_at("reverb") > 0.0) > 3),
        ("a Plate three times", has("plate") > 2),
        ("under five phasers", has("phaser") < 5),
        ("no phaser but in Modulated", count(&|p| on(p, "phaser").is_some() && p.category != "Modulated") == 0),
        ("no slow phaser under a clean chord", ways(0) == 0),
        ("no thick phaser behind a drive", ways(1) == 0),
        ("no quick and shallow phaser", ways(2) == 0),
        ("no phaser in stereo into a long space", ways(3) == 0),
        ("the compressor eight times", has("comp") > 7),
        ("no tape", has("tape") == 0),
        ("no EQ", has("eq") == 0),
        ("no imager", has("imager") == 0),
        ("no crusher", has("bitcrush") == 0),
        ("a cabinet nobody has", [0.0, 0.5, 1.0].iter().any(|c| count(&|p| p.amp_at("cab") == *c) == 0)),
        ("nobody's microphone is near", count(&|p| p.amp_at("mic_dist") <= 0.05) == 0),
        ("nobody's microphone is far", count(&|p| p.amp_at("mic_dist") >= 0.6) == 0),
        ("under five with no space at all", count(&still) < 5),
        ("under four in an order of their own", count(&turned) < 4),
        ("the groups", groups != [7, 7, 6, 7, 7, 6]),
    ];
    rules.into_iter().filter(|(_, bad)| *bad).map(|(what, _)| what).collect()
}

/// **The twenty-two keep to the order, and each count of it is a count**:
/// for every line of [`broken`] the table is changed so that that much is
/// wrong with it, and the line says so.
#[test]
fn the_last_twenty_two_are_as_many_kinds_of_sound_as_were_asked_for() {
    let all = shipped();
    assert_eq!(all.len(), BEFORE + 22);
    assert_eq!(broken(&all), Vec::<&str>::new());
    let mut said: Vec<&str> = Vec::new();
    let mut wrong = |what: &'static str, change: &dyn Fn(&mut Vec<Patch>)| {
        let mut all = shipped();
        change(&mut all);
        assert!(broken(&all).contains(&what), "{what}: it was not seen, only {:?}", broken(&all));
        said.push(what);
    };
    // Each of the last twenty-two whose pedal of this name is on.
    fn each<'a>(all: &'a mut [Patch], name: &'static str) -> impl Iterator<Item = &'a mut Patch> {
        all[BEFORE..].iter_mut().filter(move |p| on(p, name).is_some())
    }
    // A pedal put on in every one, as it comes.
    let give = |all: &mut [Patch], path: &'static str| {
        for p in &mut all[BEFORE..] {
            p.board.retain(|b| b.path != path);
            p.board.push(Pedal { path, on: true, values: spec_for(path).expect("a unit").defaults() });
        }
    };
    let without = |name: &'static str| move |all: &mut Vec<Patch>| each(all, name).for_each(|p| switch(p, name, false));
    let every = |name: &'static str, symbol: &'static str, v: f32| {
        move |all: &mut Vec<Patch>| {
            if name == "amp" {
                all[BEFORE..].iter_mut().for_each(|p| turn(p, name, symbol, v));
            } else {
                each(all, name).for_each(|p| turn(p, name, symbol, v));
            }
        }
    };
    wrong("two on the same pedals", &|all| all[BEFORE + 1].board = all[BEFORE].board.clone());
    wrong("under ten with the Verb", &|all| each(all, "verb").skip(9).for_each(|p| switch(p, "verb", false)));
    wrong("a kind of the Verb's that nobody has", &|all| {
        each(all, "verb").filter(|p| key(p) == Some(2)).for_each(|p| turn(p, "verb", "kind", 0.0));
    });
    wrong("a kind of the Verb's four times", &|all| each(all, "verb").take(4).for_each(|p| turn(p, "verb", "kind", 0.0)));
    wrong("the amp's own spring four times", &|all| all[BEFORE..].iter_mut().take(4).for_each(|p| turn(p, "amp", "reverb", 0.2)));
    wrong("a Plate three times", &|all| give(&mut all[..BEFORE + 3], crate::builtin_fx::PLATE_PATH));
    wrong("under five phasers", &|all| each(all, "phaser").skip(4).for_each(|p| switch(p, "phaser", false)));
    wrong("no phaser but in Modulated", &|all| each(all, "phaser").for_each(|p| p.category = "Modulated".to_owned()));
    wrong("no slow phaser under a clean chord", &every("amp", "volume", 0.9));
    wrong("no thick phaser behind a drive", &every("phaser", "feedback", 0.2));
    wrong("no quick and shallow phaser", &every("phaser", "depth", 0.5));
    wrong("no phaser in stereo into a long space", &every("phaser", "stereo", 0.0));
    wrong("the compressor eight times", &|all| give(&mut all[..BEFORE + 8], crate::builtin_fx::COMP_PATH));
    wrong("no tape", &without("tape"));
    wrong("no EQ", &without("eq"));
    wrong("no imager", &without("imager"));
    wrong("no crusher", &without("bitcrush"));
    wrong("a cabinet nobody has", &every("amp", "cab", 1.0));
    wrong("nobody's microphone is near", &every("amp", "mic_dist", 0.3));
    wrong("nobody's microphone is far", &every("amp", "mic_dist", 0.3));
    wrong("under five with no space at all", &every("amp", "reverb", 0.1));
    wrong("under four in an order of their own", &|all| all.iter_mut().for_each(|p| p.board.sort_by_key(|b| usual(b.path))));
    wrong("the groups", &|all| all[0].category = "Driven".to_owned());
    assert_eq!(said.len(), 23, "a count nobody has broken");
}

/// **The page has the twenty-two as they are**: the group, what is on in the
/// order the signal runs, the space and the line, a row for each.
///
/// Undone (the page as it was first written), Boiler House's row has a phaser
/// and a tape that the preset does not.
#[test]
fn the_page_has_the_table_as_it_is() {
    let page = include_str!("../../../docs/design/presets-1979.md");
    let spelled = |path: &str| match word(path) {
        "trem" => "tremolo",
        "eq" => "EQ",
        w => w,
    }
    .to_owned();
    let mut missing = Vec::new();
    for p in &shipped()[BEFORE..] {
        let on: Vec<String> = p.heard().map(|b| spelled(b.path)).collect();
        let on = if on.is_empty() { "nothing on".to_owned() } else { on.join(", ") };
        let space = key(p).map_or("none", |k| ["room", "hall", "dome", "plate", "spring", "gated", "reverse"][k]);
        let row = format!("| {} | {} | {on} | {space} | {} |", p.category, p.name, p.about);
        if !page.lines().any(|l| l == row) {
            missing.push(row);
        }
    }
    assert!(missing.is_empty(), "the page has not got:\n{}", missing.join("\n"));
}

/// The table, by name, and the same patch with something undone.
struct Rig {
    all: Vec<Patch>,
    tones: Vec<f32>,
    /// A chord struck once and stopped after half a second.
    stab: Vec<f32>,
}

impl Rig {
    fn new() -> Self {
        let mut stab = guitar(Phrase::Stand, Pickup::Neck);
        stab.truncate(RATE as usize);
        let last = stab.len() - 960;
        stab[last..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 960.0);
        Self { all: shipped(), tones: tones(), stab }
    }

    fn patch(&self, name: &str) -> &Patch {
        self.all.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    fn but(&self, name: &str, change: impl Fn(&mut Patch)) -> Patch {
        let mut p = self.patch(name).clone();
        change(&mut p);
        p
    }

    fn moves(&self, p: &Patch) -> Motion {
        motion(&p.play(&self.tones, 0.0, false))
    }

    /// What comes back of the stab, `secs` of it from where it was stopped, in
    /// hops of a hundredth of a second, dB under the loudest of all of it.
    fn tail(&self, p: &Patch, secs: f32) -> Vec<f32> {
        let heard = p.play(&self.stab, secs, false);
        let hops: Vec<f32> = heard.chunks_exact(960).map(rms_db).collect();
        let top = hops.iter().fold(f32::MIN, |m, v| m.max(*v));
        hops[50..].iter().map(|v| v - top).collect()
    }
}

/// How far a row of levels goes up and down about its own slope, dB.
fn throb(levels: &[f32]) -> f32 {
    let smooth: Vec<f32> = levels.windows(61).map(|w| w.iter().sum::<f32>() / 61.0).collect();
    let mut off: Vec<f32> = levels[30..].iter().zip(&smooth).map(|(v, s)| v - s).collect();
    off.sort_by(f32::total_cmp);
    off[off.len() * 19 / 20] - off[off.len() / 20]
}

/// How much of a render is in a band, dB against all of it.
fn band_db(stereo: &[f32], low: f32, high: f32) -> f32 {
    let mut out = mono(stereo);
    // Four poles each way.
    for (hz, below) in [(low, true), (low, true), (high, false), (high, false)] {
        let w = std::f32::consts::TAU * hz / RATE;
        let (c, alpha) = (w.cos(), w.sin() / std::f32::consts::SQRT_2);
        let (b0, b1) = if below { ((1.0 + c) / 2.0, -(1.0 + c)) } else { ((1.0 - c) / 2.0, 1.0 - c) };
        let mut z = [0.0f32; 2];
        for v in &mut out {
            let x = *v;
            let y = (b0 * x + z[0]) / (1.0 + alpha);
            z = [b1 * x + 2.0 * c * y + z[1], b0 * x - (1.0 - alpha) * y];
            *v = y;
        }
    }
    rms_db(&out) - rms_db(&mono(stereo))
}

/// What an ear is asked: a figure read off a patch, and between what it has
/// to lie.
fn holds(bad: &mut Vec<String>, what: &str, v: f32, room: std::ops::RangeInclusive<f32>) {
    println!("{what:<62} {v:.1}");
    if !room.contains(&v) {
        bad.push(format!("{what}: {v:.1}, not in {room:?}"));
    }
}

const ANY: f32 = f32::INFINITY;

/// **Where the order of the pedals is not the usual one, it is the sound**:
/// the same pedals in the usual order are another patch, by the measure that
/// keeps two presets apart.
///
/// Measured: Motel Pool 3.1 dB, Passing Carriages 3.8, Storm Behind Glass 5.5,
/// Coin Down a Well 3.7, Level Crossing 6.9. Seen to fail with Level
/// Crossing's Tremolo back in front of its hall: it is not in the list.
#[test]
fn an_order_of_its_own_is_heard() {
    let rig = Rig::new();
    let verse = guitar(Phrase::Verse, Pickup::Neck);
    let mut held = Vec::new();
    for p in &rig.all[BEFORE..] {
        let mut plain = p.clone();
        plain.board.sort_by_key(|b| usual(b.path));
        let order = |p: &Patch| p.heard().map(|b| b.path).collect::<Vec<_>>();
        if order(&plain) == order(p) {
            continue;
        }
        let far = apart_db(&picture(&p.play(&verse, 0.0, false)), &picture(&plain.play(&verse, 0.0, false)));
        println!("{:<24} {far:.1} dB from its pedals in the usual order", p.name);
        assert!(far > 2.5, "{}: the order is nothing to hear, {far:.1} dB", p.name);
        held.push(p.name.as_str());
    }
    assert_eq!(held, ["Motel Pool in October", "Passing Carriages", "Storm Behind Glass", "Coin Down a Well", "Level Crossing"]);
}

/// **What moves does so as its line says**, on a steady sound: how far in dB
/// or cents and how often in a second; and with the thing that moves it
/// undone, it does not.
///
/// Each is held beside itself with the pedal or the dial undone that moves it,
/// which is how each is seen to fail: Rope Bridge goes 11.3 dB across and 0.0
/// in one place, Net Curtains' notches 10.3 dB and 0 without its Phaser,
/// Houseboat Lounge leans 39 cents, Storm Behind Glass 56 and Airing Cupboard
/// 22, and none of the three on a steady tape.
#[test]
fn what_a_line_says_of_the_movement_is_heard() {
    let rig = Rig::new();
    let bad = &mut Vec::new();
    let read = |name: &str| rig.moves(rig.patch(name));
    let but = |name: &str, change: &dyn Fn(&mut Patch)| rig.moves(&rig.but(name, change));

    let m = read("Rope Bridge");
    holds(bad, "Rope Bridge, from one speaker to the other, dB", m.across[0], 8.0..=ANY);
    holds(bad, "Rope Bridge, a steady level all the while, dB", m.level[0], 0.0..=2.0);
    let m = but("Rope Bridge", &|p| turn(p, "amp", "vib_stereo", 0.0));
    holds(bad, "  its vibrato in one place, dB across", m.across[0], 0.0..=1.0);

    // A bar at 80 beats a minute is three seconds.
    let m = read("Net Curtains");
    holds(bad, "Net Curtains, the notches, dB", m.colour[0], 7.0..=13.0);
    holds(bad, "Net Curtains, one turn, s", 1.0 / m.colour[1], 2.5..=3.5);
    let m = but("Net Curtains", &|p| switch(p, "phaser", false));
    holds(bad, "  without the phaser, dB", m.colour[0], 0.0..=0.5);

    let m = read("Heat off the Road");
    holds(bad, "Heat off the Road, the notches, dB", m.colour[0], 12.0..=ANY);
    holds(bad, "Heat off the Road, one turn, s", 1.0 / m.colour[1], 4.0..=ANY);

    let m = read("Poplars in the Wind");
    holds(bad, "Poplars in the Wind, the notches, dB", m.colour[0], 3.0..=7.0);
    holds(bad, "Poplars in the Wind, turns a second", m.colour[1], 3.5..=ANY);

    // The hall is on both sides and hides which one is up.
    let m = but("Lighthouse Road", &|p| switch(p, "verb", false));
    holds(bad, "Lighthouse Road before the hall, one side over the other, dB", m.across[0], 3.0..=ANY);
    let m = but("Lighthouse Road", &|p| {
        switch(p, "verb", false);
        turn(p, "phaser", "stereo", 0.0);
    });
    holds(bad, "  both sides together, dB", m.across[0], 0.0..=0.5);

    let m = read("Fairground in the Rain");
    holds(bad, "Fairground in the Rain, side to side, dB", m.across[0], 6.0..=ANY);
    holds(bad, "Fairground in the Rain, turns a second", m.across[1], 5.5..=6.5);
    holds(bad, "Fairground in the Rain, the pitch of the horn, cents", m.pitch[0], 6.0..=ANY);
    let m = but("Fairground in the Rain", &|p| switch(p, "trem", false));
    holds(bad, "  without the tremolo, dB across", m.across[0], 0.0..=2.0);
    let m = but("Fairground in the Rain", &|p| switch(p, "phaser", false));
    holds(bad, "  without the phaser, cents", m.pitch[0], 0.0..=2.0);

    let steady = |p: &mut Patch| ["wobble", "flutter"].iter().for_each(|s| turn(p, "tape", s, 0.0));
    for (name, far) in [("Houseboat Lounge", 30.0..=50.0), ("Storm Behind Glass", 45.0..=ANY), ("Airing Cupboard", 12.0..=28.0)] {
        holds(bad, &format!("{name}, the pitch leans, cents"), read(name).pitch[0], far);
        holds(bad, "  a steady tape, cents", but(name, &steady).pitch[0], 0.0..=2.0);
    }

    let m = read("Slow Thaw");
    holds(bad, "Slow Thaw, it shimmers, dB", m.colour[0], 6.0..=ANY);
    holds(bad, "  without the chorus, dB", but("Slow Thaw", &|p| switch(p, "chorus", false)).colour[0], 0.0..=1.0);

    // An eighth at 100 beats a minute is three tenths of a second.
    let m = read("Level Crossing");
    holds(bad, "Level Crossing, on and off, dB", m.level[0], 10.0..=ANY);
    holds(bad, "Level Crossing, times in ten seconds", 10.0 * m.level[1], 32.5..=34.2);

    let m = read("Motel Pool in October");
    holds(bad, "Motel Pool in October, the tremolo, dB", m.level[0], 5.0..=ANY);
    assert!(bad.is_empty(), "what moves:\n  {}", bad.join("\n  "));
}

/// **What comes after the hand has stopped is what the line says**: a chord
/// struck once and stopped after half a second, and how loud what is left is,
/// in dB under the loudest of it.
///
/// Measured beside the same with the pedal moved or out, which is how each is
/// seen to fail: Quarry Gate's slab is at -12 dB and then at -152, where a hall
/// is still at -25; Slow Thaw comes up 9.9 dB in the first second, where a hall
/// has gone down 8.5; Level Crossing's hall goes on and off by 16 dB, and by 4
/// with the Tremolo in front of it. Boiler House's wall puts 2.4 dB on its pipe
/// right behind a hit; with the Verb's Mix at 0.36, as it was first voiced on a
/// pipe that was not yet at its note, it took 1.5 dB away.
#[test]
fn what_a_line_says_of_the_tail_is_heard() {
    let rig = Rig::new();
    let bad = &mut Vec::new();
    // The loudest of a stretch of a tail, seconds after the hand.
    let from_to = |t: &[f32], a: f32, b: f32| t[(a * 100.0) as usize..(b * 100.0) as usize].iter().fold(f32::MIN, |m, v| m.max(*v));
    let tail = |name: &str, secs: f32| rig.tail(rig.patch(name), secs);
    let but = |name: &str, secs: f32, change: &dyn Fn(&mut Patch)| rig.tail(&rig.but(name, change), secs);
    let hall = |p: &mut Patch| turn(p, "verb", "kind", 1.0 / 6.0);
    let plain = |p: &mut Patch| p.board.sort_by_key(|b| usual(b.path));

    let t = tail("Quarry Gate", 1.0);
    holds(bad, "Quarry Gate, the slab, dB", from_to(&t, 0.05, 0.15), -20.0..=0.0);
    holds(bad, "Quarry Gate, then nothing, dB", from_to(&t, 0.35, 0.9), -200.0..=-60.0);
    holds(bad, "  a hall there, dB", from_to(&but("Quarry Gate", 1.0, &hall), 0.35, 0.9), -40.0..=0.0);

    let t = tail("Slow Thaw", 4.0);
    let top = t.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).expect("a tail").0 as f32 / 100.0;
    holds(bad, "Slow Thaw, how long after the hand it is loudest, s", top, 0.8..=2.0);
    holds(bad, "Slow Thaw, how far it comes up, dB", from_to(&t, 0.8, 1.4) - from_to(&t, 0.0, 0.2), 6.0..=ANY);
    let h = but("Slow Thaw", 4.0, &hall);
    holds(bad, "  a hall there, dB", from_to(&h, 0.8, 1.4) - from_to(&h, 0.0, 0.2), -ANY..=-3.0);

    holds(bad, "Storm Behind Glass, one wall for half a second, dB", from_to(&tail("Storm Behind Glass", 1.0), 0.3, 0.5), -6.0..=0.0);

    holds(bad, "Level Crossing, the room on and off, dB", throb(&tail("Level Crossing", 3.0)[..290]), 12.0..=ANY);
    holds(bad, "  the tremolo in front of the hall, dB", throb(&but("Level Crossing", 3.0, &plain)[..290]), 0.0..=6.0);
    holds(bad, "Motel Pool in October, the splash throbs, dB", throb(&tail("Motel Pool in October", 2.0)[..190]), 8.0..=ANY);
    holds(bad, "  the tremolo in front of the spring, dB", throb(&but("Motel Pool in October", 2.0, &plain)[..190]), 0.0..=6.0);

    // Down 60 dB in as long as the line says, read over the first 40.
    let t = tail("Empty Planetarium", 12.0);
    holds(bad, "Empty Planetarium, how deep, s", t.iter().rposition(|v| *v > -60.0).map_or(0.0, |i| i as f32 / 100.0), 9.0..=13.0);

    holds(bad, "Radio in the Shed, a spring in a tin box, dB", from_to(&tail("Radio in the Shed", 2.0), 0.2, 0.4), -30.0..=-10.0);
    let t = but("Radio in the Shed", 2.0, &|p| switch(p, "verb", false));
    holds(bad, "  without the spring, dB", from_to(&t, 0.2, 0.4), -200.0..=-60.0);

    // One short hit, the wall behind it, and the pipe that goes on.
    let mut hit = rig.stab.clone();
    hit.truncate(2 * 9_600);
    let last = hit.len() - 480;
    hit[last..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 480.0);
    let after = |p: &Patch, a: f32, b: f32| {
        let heard = p.play(&hit, 2.0, false);
        heard[2 * (a * RATE) as usize..2 * (b * RATE) as usize].to_vec()
    };
    // How much of a sound comes again 30 ms later, which is the pipe's note.
    let again = |x: &[f32]| {
        let x = mono(x);
        let at = |lag: usize| x[lag..].iter().zip(&x).map(|(a, b)| a * b).sum::<f32>();
        100.0 * (1_430..1_450).map(at).fold(f32::MIN, f32::max) / at(0)
    };
    let (p, no_pipe) = (rig.patch("Boiler House"), rig.but("Boiler House", |p| switch(p, "echo", false)));
    holds(bad, "Boiler House, the pipe's note, % of it", again(&after(p, 0.45, 0.85)), 60.0..=100.0);
    holds(bad, "Boiler House, the pipe goes on, dB", rms_db(&after(p, 0.45, 0.65)) - rms_db(&after(&no_pipe, 0.45, 0.65)), 20.0..=ANY);
    let no_wall = rig.but("Boiler House", |p| switch(p, "verb", false));
    let clap = |a: f32, b: f32| rms_db(&after(p, a, b)) - rms_db(&after(&no_wall, a, b));
    holds(bad, "Boiler House, the wall behind the hit, dB", clap(0.21, 0.31), 1.0..=ANY);
    holds(bad, "Boiler House, and a second later, dB", clap(1.0, 1.4), -3.0..=3.0);

    // The repeats of a hit, one at a time: where the middle of each is, and
    // how far its colour is from the first one's.
    let repeats = |p: &Patch, gap: f32| -> Vec<Vec<f32>> {
        let heard = p.play(&hit, 5.0, false);
        let from = |k: usize| 2 * ((k as f32 * gap * RATE) as usize + 960);
        (1..5).map(|k| heard[from(k)..from(k) + 2 * 9_600].to_vec()).collect()
    };
    let middle = |x: &[f32]| centroid(&mono(x));
    for (what, p, room) in [
        ("Coin Down a Well, the fourth repeat's middle, % of the first's", rig.patch("Coin Down a Well").clone(), 0.0..=55.0),
        ("  the wah in front of the echo", rig.but("Coin Down a Well", plain), 75.0..=100.0),
        ("Across the Reservoir, the same", rig.patch("Across the Reservoir").clone(), 0.0..=75.0),
    ] {
        let gap = if what.starts_with("Across") { 0.0 } else { 0.314 };
        let r = if gap > 0.0 { repeats(&p, gap) } else { repeats(&p, 0.4) };
        holds(bad, what, 100.0 * middle(&r[3]) / middle(&r[0]), room);
    }
    let bands = |x: &[f32]| [250.0, 500.0, 1_000.0, 2_000.0].map(|hz| band_db(x, hz * 0.71, hz * 1.41));
    let changes = |p: &Patch| {
        let each: Vec<[f32; 4]> = repeats(p, 0.36).iter().map(|x| bands(x)).collect();
        let far = |b: usize| each.iter().map(|e| e[b]).fold(f32::MIN, f32::max) - each.iter().map(|e| e[b]).fold(f32::MAX, f32::min);
        (0..4).map(far).fold(f32::MIN, f32::max)
    };
    holds(bad, "Passing Carriages, a band of the repeats, dB apart", changes(rig.patch("Passing Carriages")), 6.0..=ANY);
    holds(bad, "  the phaser in front of the echo", changes(&rig.but("Passing Carriages", plain)), 0.0..=4.0);
    assert!(bad.is_empty(), "what is left:\n  {}", bad.join("\n  "));
}

/// **What the line says of the tone is there**, on the part it is for, and is
/// not without the pedal or the knob that does it.
///
/// Measured beside the same without it: Sunday Kitchen's sides are 2.6 dB
/// under its middle and 15 with no Imager; what Upstairs Window has of a nose
/// is 17 dB over its bottom and 8 with no EQ; Radio in the Shed's band 23 dB over the rest and 13 with
/// no EQ; the tape takes 5.9 dB off Airing Cupboard's top.
#[test]
fn what_a_line_says_of_the_tone_is_heard() {
    let rig = Rig::new();
    let bad = &mut Vec::new();
    let part = |p: &Patch| {
        let (_, phrase, pickup) = crate::audition::AMP_PARTS.iter().find(|(n, ..)| *n == p.name).expect("its part");
        p.play(&guitar(*phrase, *pickup), 0.0, false)
    };
    let without = |name: &'static str, pedal: &'static str| part(&rig.but(name, |p| switch(p, pedal, false)));
    // The side of it over its middle, in one band.
    let wide = |x: &[f32], low: f32, high: f32| {
        let side: Vec<f32> = x.chunks_exact(2).flat_map(|f| [(f[0] - f[1]) / 2.0; 2]).collect();
        band_db(&side, low, high) + rms_db(&side) - band_db(x, low, high) - rms_db(&mono(x))
    };

    let (two, one) = (part(rig.patch("Sunday Kitchen")), without("Sunday Kitchen", "imager"));
    holds(bad, "Sunday Kitchen, the sides over the middle, dB", wide(&two, 355.0, 2_800.0), -6.0..=3.0);
    holds(bad, "Sunday Kitchen, its bottom in the middle, dB", wide(&two, 30.0, 90.0), -ANY..=-12.0);
    holds(bad, "  without the Imager, dB", wide(&one, 355.0, 2_800.0), -ANY..=-10.0);

    let (x, bottom) = (part(rig.patch("Upstairs Window")), without("Upstairs Window", "eq"));
    let nose = |x: &[f32]| band_db(x, 710.0, 2_800.0) - band_db(x, 30.0, 355.0);
    holds(bad, "Upstairs Window, nasal, over its bottom, dB", nose(&x), 14.0..=ANY);
    holds(bad, "  without the EQ, dB", nose(&bottom), -ANY..=10.0);

    let (x, open) = (part(rig.patch("Radio in the Shed")), without("Radio in the Shed", "eq"));
    let speaker = |x: &[f32]| band_db(x, 300.0, 3_000.0) - band_db(x, 30.0, 180.0).max(band_db(x, 5_000.0, 12_000.0));
    holds(bad, "Radio in the Shed, a cheap speaker's band over the rest, dB", speaker(&x), 18.0..=ANY);
    holds(bad, "  without the EQ, dB", speaker(&open), -ANY..=14.0);

    let (x, new) = (part(rig.patch("Airing Cupboard")), without("Airing Cupboard", "tape"));
    let top = |x: &[f32]| band_db(x, 4_000.0, 12_000.0) - band_db(x, 355.0, 1_400.0);
    holds(bad, "Airing Cupboard, its top, dB", top(&x), -ANY..=-22.0);
    holds(bad, "  without the tape, dB over that", top(&new) - top(&x), 3.0..=ANY);

    let (x, boxed) = (part(rig.patch("Drafting Room")), part(&rig.but("Drafting Room", |p| turn(p, "amp", "cab", 1.0))));
    let flat = |x: &[f32]| band_db(x, 355.0, 1_000.0) - band_db(x, 1_400.0, 4_000.0);
    holds(bad, "Drafting Room, its middle over its top, dB", flat(&x), -6.0..=3.0);
    holds(bad, "  with a cabinet, dB", flat(&boxed), -ANY..=-8.0);

    holds(bad, "Across the Reservoir, its top, dB", top(&part(rig.patch("Across the Reservoir"))), -ANY..=-15.0);
    holds(bad, "  Hillside Drive's, dB", top(&part(rig.patch("Hillside Drive"))), -14.0..=ANY);
    assert!(bad.is_empty(), "the tone:\n  {}", bad.join("\n  "));
}
