//! **The ear for the amp's presets**: every one of them over a guitar, off
//! line, as sound files and as the figures its tests hold it to.
//!
//!     amprig presets <dir> [candidates.json] [name..]  each preset as WAVs
//!     amprig measure [candidates.json] [name..]        what the tests ask
//!
//! With names after it, only those.
//!
//! A candidate file is a list of presets in the words of the panels, each
//! knob it moves and no other, as `units/amp_presets.rs` has them:
//!
//!     [{"name": "Outer Loop", "category": "Ambient",
//!       "about": "what it is for", "part": ["Pairs", "Neck"],
//!       "amp": {"volume": 0.6, "output": 0.42},
//!       "board": {"echo": {"time": 0.8, "feedback": 0.7}}}]
//!
//! A candidate by a shipped preset's name takes its place. Everything runs on
//! one thread unless `AMPRIG_THREADS` says otherwise: this is run beside
//! somebody's music.

#[path = "../../../tangent/src/audition.rs"]
mod audition;
#[path = "../../../tangent/src/effects.rs"]
#[allow(dead_code)]
mod effects;
#[path = "../../../tangent/src/loudness.rs"]
#[allow(dead_code)]
mod loudness;
mod rig;
mod units;
#[path = "../../keysrig/src/wav.rs"]
#[allow(dead_code)]
mod wav;

use audition::{apart_db, db, guitar, loudness as lufs, low_guitar, mono, picture, still_chord, stray, true_peak};
use audition::{Phrase, Pickup, Picture, RATE};
use rig::{play, Tone, PEDALS};

/// What a part may be called in a candidate file.
const PARTS: [Phrase; 26] = [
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
];

fn candidates(path: &str) -> Vec<Tone> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let list: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    let knobs = |v: &serde_json::Value| -> Vec<(String, f32)> {
        v.as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_f64().expect("a knob is a number") as f32)).collect())
            .unwrap_or_default()
    };
    list.as_array()
        .expect("a list of presets")
        .iter()
        .map(|c| {
            let word = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
            let name = word("name");
            for (k, _) in c["board"].as_object().into_iter().flatten() {
                assert!(PEDALS.contains(&k.as_str()), "{name}: there is no pedal called {k}");
            }
            let phrase = c["part"][0].as_str().unwrap_or("Verse");
            let phrase = *PARTS.iter().find(|p| format!("{p:?}") == phrase).unwrap_or_else(|| panic!("{name}: no part {phrase}"));
            let pickup = if c["part"][1].as_str() == Some("Bridge") { Pickup::Bridge } else { Pickup::Neck };
            Tone {
                candidate: true,
                category: word("category"),
                about: word("about"),
                part: Some((phrase, pickup)),
                amp: knobs(&c["amp"]),
                board: std::array::from_fn(|i| c["board"].get(PEDALS[i]).map(&knobs)),
                name,
            }
        })
        .collect()
}

/// The shipped ones this rig can play, and the candidates over and after them.
/// It has [`PEDALS`] and those in that order; a preset with another one on, or
/// in another order, is the bench's (`units/amp_bench.rs`).
fn tones(file: Option<&str>) -> Vec<Tone> {
    let ours = |(i, s): (usize, &units::amp_presets::Seat)| !s.on || s.path.strip_prefix("@tangent-") == Some(PEDALS[i]);
    let mut all: Vec<Tone> = units::amp_presets::FACTORY
        .iter()
        .filter(|f| f.board.iter().enumerate().all(ours))
        .map(|f| {
            let mut t = Tone::shipped(f);
            t.part = audition::AMP_PARTS.iter().find(|(n, ..)| *n == f.name).map(|(_, phrase, pickup)| (*phrase, *pickup));
            t
        })
        .collect();
    for c in file.map(candidates).unwrap_or_default() {
        match all.iter_mut().find(|t| t.name == c.name) {
            Some(t) => *t = c,
            None => all.push(c),
        }
    }
    all
}

/// `work` over every one of `items`, in order, on as many threads as were
/// asked for.
fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::env::var("AMPRIG_THREADS").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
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

/// What the tests in `amp_presets.rs` read off a preset, and what its movers
/// and its tail do.
struct Read {
    lufs: [f32; 3],
    peak: [f32; 3],
    /// Per cent of a held chord that comes back as other notes.
    stray: f32,
    /// How far a steady noise swings on the left, and from side to side, dB.
    sway: [f32; 2],
    /// Seconds until a chord struck once is 40 dB down for good, and how far
    /// down it is at the end of twenty.
    ring: f32,
    left: f32,
    verse: Vec<f32>,
}

/// The dry things every preset is read on.
struct Bench {
    verse: Vec<f32>,
    low: Vec<f32>,
    chord: Vec<f32>,
    noise: Vec<f32>,
    strum: Vec<f32>,
}

impl Bench {
    fn new() -> Self {
        let mut seed = 1u32;
        let noise = (0..(5.0 * RATE) as usize)
            .flat_map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                [((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.12; 2]
            })
            .collect();
        let mut strum = guitar(Phrase::Stand, Pickup::Neck);
        strum.truncate(RATE as usize);
        let from = strum.len() - 960;
        strum[from..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 960.0);
        strum.resize(21 * 2 * RATE as usize, 0.0);
        Self { verse: guitar(Phrase::Verse, Pickup::Neck), low: low_guitar(), chord: still_chord(), noise, strum }
    }

    /// The preset with its Output in the middle: it comes after everything,
    /// so where it stands is a number added to these ([`output_db`]).
    fn read(&self, t: &Tone) -> Read {
        let (phrase, pickup) = t.part.expect("a part of its own");
        let mut t = t.clone();
        t.amp.retain(|(s, _)| s != "output");
        let heard = [play(&t, &guitar(phrase, pickup), false), play(&t, &self.verse, false), play(&t, &self.low, false)];
        let moves = t.amp_at("vib_on") > 0.5 || t.board[3].is_some() || t.board[4].is_some();
        let rings = t.board[5].is_some() || t.board[6].is_some();
        let sway = if moves { sway(&play(&t, &self.noise, false)) } else { [0.0; 2] };
        let (ring, left) = if rings { ring(&play(&t, &self.strum, false)) } else { (0.0, 0.0) };
        let [own, verse, low] = heard;
        Read {
            lufs: [&own, &verse, &low].map(|x| lufs(x)),
            peak: [&own, &verse, &low].map(|x| db(true_peak(x))),
            stray: 100.0 * stray(&play(&t, &self.chord, true)),
            sway,
            ring,
            left,
            verse,
        }
    }
}

fn output_db(t: &Tone) -> f32 {
    units::amp::OUTPUT_DB * (2.0 * t.amp_at("output") - 1.0)
}

fn rms_db(x: &[f32]) -> f32 {
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1.0e-18).log10()
}

/// Trough to crest without the last twentieth of either end, once the first
/// second is over: the left's level, and the left's over the right's.
fn sway(stereo: &[f32]) -> [f32; 2] {
    let side = |c: usize| -> Vec<f32> {
        let x: Vec<f32> = stereo.chunks_exact(2).skip(RATE as usize).map(|f| f[c]).collect();
        x.windows(2_400).step_by(240).map(rms_db).collect()
    };
    let (l, r) = (side(0), side(1));
    let across = l.iter().zip(&r).map(|(l, r)| l - r).collect::<Vec<_>>();
    [l, across].map(|mut v| {
        v.sort_by(f32::total_cmp);
        v[v.len() * 19 / 20] - v[v.len() / 20]
    })
}

fn ring(stereo: &[f32]) -> (f32, f32) {
    let step = RATE as usize / 5;
    let e: Vec<f32> = stereo.chunks(step * 2).map(rms_db).collect();
    let top = e.iter().fold(f32::MIN, |m, v| m.max(*v));
    let last = e.iter().rposition(|v| *v > top - 40.0).unwrap_or(0);
    (((last + 1) as f32 / 5.0 - 0.5).max(0.0), e[e.len() - 1] - top)
}

/// A render already made, kept in a folder beside the candidate file by what
/// the preset is set to and by which build of this made it: a run costs only
/// what was changed since the last.
fn kept(dir: Option<&std::path::Path>, bench: &Bench, t: &Tone) -> Read {
    let Some(dir) = dir else { return bench.read(t) };
    let build = std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).ok();
    let mut amp = t.amp.clone();
    amp.retain(|(s, _)| s != "output");
    let print = format!("{build:?} {amp:?} {:?} {:?}", t.board, t.part)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    let file = dir.join(format!("{print:016x}.f32"));
    if let Ok(bytes) = std::fs::read(&file) {
        let mut v = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let mut next = || v.next().expect("a whole render");
        return Read {
            lufs: std::array::from_fn(|_| next()),
            peak: std::array::from_fn(|_| next()),
            stray: next(),
            sway: std::array::from_fn(|_| next()),
            ring: next(),
            left: next(),
            verse: v.collect(),
        };
    }
    let r = bench.read(t);
    let head = [&r.lufs[..], &r.peak[..], &[r.stray], &r.sway[..], &[r.ring, r.left]].concat();
    let bytes: Vec<u8> = head.iter().chain(&r.verse).flat_map(|v| v.to_le_bytes()).collect();
    std::fs::create_dir_all(dir).expect("the folder of renders");
    let part = file.with_extension("part");
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &file)).expect("a render kept");
    r
}

/// The room the presets that are not on trial leave on each part: from the
/// loudest of them less 3 dB to the quietest plus 3.
fn room(all: &[Tone], got: &[Read]) -> [[f32; 2]; 3] {
    std::array::from_fn(|k| {
        let l = all.iter().zip(got).filter(|(t, _)| !t.candidate).map(|(t, r)| r.lufs[k] + output_db(t));
        let (lo, hi) = l.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        [hi - 3.0, lo + 3.0]
    })
}

/// The table, for every preset or for the named ones. Named ones are looked
/// at against the rest and not against each other, so ten versions of one
/// preset can stand in a file and each say who its neighbour would be.
fn measure(file: Option<&str>, only: &[String]) {
    let all = tones(file);
    let dir = file.map(|f| std::path::Path::new(f).with_extension("cache"));
    let bench = Bench::new();
    let started = std::time::Instant::now();
    let got = each(&all, |t| kept(dir.as_deref(), &bench, t));
    let seen: Vec<Picture> = got.iter().map(|r| picture(&r.verse)).collect();
    println!("{} presets in {:.1} s", all.len(), started.elapsed().as_secs_f32());
    let room = room(&all, &got);
    println!("room {room:.1?}");
    println!("{:<21} own LUFS peak| verse     peak| low       peak| stray |bright| sway  across| ring  left | best out | nearest", "");
    for (i, (t, r)) in all.iter().zip(&got).enumerate() {
        if !only.is_empty() && !only.contains(&t.name) {
            continue;
        }
        let mut near: Vec<(f32, &str)> =
            (0..all.len()).filter(|j| *j != i && !only.contains(&all[*j].name)).map(|j| (apart_db(&seen[i], &seen[j]), all[j].name.as_str())).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let out = output_db(t);
        let [a, b, c]: [String; 3] = std::array::from_fn(|k| format!("{:6.1} {:6.1}", r.lufs[k] + out, r.peak[k] + out));
        // The Output that leaves most room at both ends on every part.
        let up = (0..3).map(|k| (room[k][1] - r.lufs[k]).min([-3.0, -3.0, -1.0][k] - r.peak[k])).fold(f32::MAX, f32::min);
        let down = (0..3).map(|k| room[k][0] - r.lufs[k]).fold(f32::MIN, f32::max);
        let best = 0.5 + (up + down) / 2.0 / (2.0 * units::amp::OUTPUT_DB);
        println!(
            "{:<21} {a}|{b}|{c}| {:4.1} %|{:5.0}| {:4.1} {:4.1}  |{:5.1} {:6.1}| {best:.3} {:+.1}| {:.1} {}, {:.1} {}, {:.1} {}",
            t.name,
            r.stray,
            audition::centroid(&mono(&r.verse)),
            r.sway[0],
            r.sway[1],
            r.ring,
            r.left,
            (up - down) / 2.0,
            near[0].0,
            near[0].1,
            near[1].0,
            near[1].1,
            near[2].0,
            near[2].1
        );
    }
    for t in all.iter().filter(|t| t.board[1].is_some() && (only.is_empty() || only.contains(&t.name))) {
        let (phrase, pickup) = t.part.expect("a part of its own");
        let own = guitar(phrase, pickup);
        let soft: Vec<f32> = own.iter().map(|v| v * 0.355).collect();
        let [own, soft, low] = [&own, &soft, &bench.low].map(|x| rig::corner(t, x).unwrap_or_default());
        println!("{}: the wah at {own:.0?} Hz on its part, {soft:.0?} picked 9 dB softer, {low:.0?} on the low guitar", t.name);
    }
    for (k, what) in ["its own part", "the verse", "the low guitar"].iter().enumerate() {
        let mut l: Vec<(f32, &str)> = got.iter().zip(&all).map(|(r, t)| (r.lufs[k] + output_db(t), t.name.as_str())).collect();
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (lo, hi) = (l[0], l[l.len() - 1]);
        println!("on {what}: {:.2} dB from {} ({:.1}) to {} ({:.1})", hi.0 - lo.0, lo.1, lo.0, hi.1, hi.0);
    }
}

/// **Every preset as sound**, a folder a category: its own part, and the
/// same three for all of them, each let ring until it is gone (or eight
/// seconds of it).
fn presets(dir: &str, file: Option<&str>, only: &[String]) {
    let all = tones(file);
    let dry = [
        ("2 a verse", guitar(Phrase::Verse, Pickup::Neck)),
        ("3 a picked line", guitar(Phrase::Solo, Pickup::Neck)),
        ("4 low strings played hard", low_guitar()),
    ];
    let folder = |t: &Tone| {
        let at = units::amp_presets::CATEGORIES.iter().position(|c| *c == t.category);
        let at = at.unwrap_or_else(|| panic!("{}: there is no category called {:?}", t.name, t.category)) + 1;
        std::path::Path::new(dir).join(format!("{at} {}", t.category.replace('/', " and ")))
    };
    let guitars = std::path::Path::new(dir).join("0 the guitar alone");
    std::fs::create_dir_all(&guitars).expect("the folder");
    let write = |path: std::path::PathBuf, x: &[f32]| wav::write16(path, RATE as u32, 2, x).expect("a sound file");
    for (what, x) in &dry {
        write(guitars.join(format!("{what}.wav")), x);
    }
    let asked: Vec<&Tone> = all.iter().filter(|t| only.is_empty() || only.contains(&t.name)).collect();
    each(&asked, |t| {
        let to = folder(t);
        std::fs::create_dir_all(&to).expect("the folder");
        let (phrase, pickup) = t.part.expect("a part of its own");
        let own = guitar(phrase, pickup);
        for (what, x) in std::iter::once(("1 its own part", &own)).chain(dry.iter().map(|(w, x)| (*w, x))) {
            let mut x = x.clone();
            let played = x.len();
            x.resize(played + 8 * 2 * RATE as usize, 0.0);
            let mut heard = play(t, &x, false);
            let step = RATE as usize / 5 * 2;
            while heard.len() > played && rms_db(&heard[heard.len() - step..]) < -66.0 {
                heard.truncate(heard.len() - step);
            }
            let last = heard.len() - 9_600;
            heard[last..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - i as f32 / 9_600.0);
            write(to.join(format!("{}, {what}.wav", t.name)), &heard);
        }
    });
    let mut said = String::new();
    for category in units::amp_presets::CATEGORIES {
        said += &format!("{category}\n");
        for t in all.iter().filter(|t| t.category == category) {
            said += &format!("    {:<22} {}\n", t.name, t.about);
        }
    }
    std::fs::write(std::path::Path::new(dir).join("what each one is for.txt"), said).expect("the list");
    println!("{} presets in {dir}", asked.len());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // A candidate file, if there is one at `at`, and the names after it.
    let rest = |at: usize| {
        let file = args.get(at).map(String::as_str).filter(|w| w.ends_with(".json"));
        (file, args.get(at + usize::from(file.is_some())..).unwrap_or_default())
    };
    match args.first().map(String::as_str) {
        Some("measure") => {
            let (file, names) = rest(1);
            measure(file, names);
        }
        Some("presets") if args.len() > 1 => {
            let (file, names) = rest(2);
            presets(&args[1], file, names);
        }
        _ => eprintln!("amprig presets <dir> [candidates.json] [name..] | amprig measure [candidates.json] [name..]"),
    }
}
