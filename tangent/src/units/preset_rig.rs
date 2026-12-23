//! **The bench the small sets are voiced on, and the law they are held to.**
//!
//! Tests only. Three things, for `unit_presets_a` and `unit_presets_b` alike:
//!
//! - [`Take`]: what a preset is heard on. A sung line, a bass, a guitar, drums,
//!   a piano, a pad, all of them together, and the sung line with a noisy room
//!   under it. Every one peaks at -6 dBFS, so a figure read on one says
//!   something about another.
//! - [`voice_the_candidates`]: a tool, ignored like every tool that is a test.
//!   It reads presets out of a JSON file, plays each and prints what it did to
//!   the sound, so that trying a value costs a render and not a build.
//! - [`Law`]: the names, the levels, the peaks and the distances every shipped
//!   set answers for.
//!
//! **The tool**, from the `tangent` folder, on a test binary that is built:
//!
//! ```text
//! UNIT_PRESETS=<file.json> ONLY=<part of a path> \
//!   taskpolicy -c utility <binary> voice_the_candidates --ignored --nocapture
//! ```
//!
//! ```json
//! { "wavs": "/a/folder/for/wavs, or leave the line out",
//!   "units": { "@tangent-comp": { "common": "mix", "presets": [
//!     { "name": "Bus Glue", "take": "mix", "also": ["drums"],
//!       "set": { "threshold": "-14 dB", "ratio": "2:1", "attack": 0.83 } }
//!   ] } } }
//! ```
//!
//! A value is a knob's place from 0 to 1, or in quotes what its panel would
//! read there. A knob left out stands at the plugin's default. `common` is the
//! take every preset of the plugin is compared on. `FILE=<48 kHz wav>` puts a
//! recording in the place of the take called "file".

use std::sync::OnceLock;

use crate::audition::{self, apart_db, db, loudness, mono, picture, true_peak, Ev, Phrase, Pickup, Picture, BLOCK, RATE};
use crate::builtin_fx::{describe, spec_for, value_for_reading, BuiltinUnit, DENOISE_PATH};
use crate::units::unit_presets::{Place, Shelf};
use tangent_melody::synth::{sing, Event, Formants, Lcg, Onset, Phonation, SynthNote, Vibrato, VoiceSpec};

/// Where every take peaks, dBFS.
pub const DRY_PEAK: f32 = -6.0;

/// What a preset is played on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// A sung line, soft and then loud, with its consonants and a breath.
    Voice,
    Bass,
    /// An electric guitar's verse, straight in.
    Guitar,
    /// The same guitar's line, a note at a time.
    Lead,
    Drums,
    Piano,
    /// Held chords on a synthesiser, already wide.
    Pad,
    /// Voice, bass, drums, piano and pad, balanced as a rough mix.
    Mix,
    /// The voice in a room with a hiss and a mains hum.
    Noisy,
    /// The recording `FILE` names. For the tool alone.
    File,
}

impl Take {
    pub const ALL: [Take; 10] = [
        Take::Voice,
        Take::Bass,
        Take::Guitar,
        Take::Lead,
        Take::Drums,
        Take::Piano,
        Take::Pad,
        Take::Mix,
        Take::Noisy,
        Take::File,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Take::Voice => "voice",
            Take::Bass => "bass",
            Take::Guitar => "guitar",
            Take::Lead => "lead",
            Take::Drums => "drums",
            Take::Piano => "piano",
            Take::Pad => "pad",
            Take::Mix => "mix",
            Take::Noisy => "noisy",
            Take::File => "file",
        }
    }

    pub fn of(word: &str) -> Take {
        Take::ALL.into_iter().find(|t| t.word() == word).unwrap_or_else(|| panic!("no take called {word}"))
    }

    /// The take, interleaved stereo at [`RATE`], made once a process.
    pub fn dry(self) -> &'static [f32] {
        static MADE: [OnceLock<Vec<f32>>; 10] = [const { OnceLock::new() }; 10];
        MADE[self as usize].get_or_init(|| {
            let mut x = match self {
                Take::Voice => voice(),
                Take::Bass => audition::bass_guitar(),
                Take::Guitar => audition::guitar(Phrase::Verse, Pickup::Bridge),
                Take::Lead => audition::guitar(Phrase::Solo, Pickup::Neck),
                Take::Drums => audition::drums(),
                Take::Piano => piano(),
                Take::Pad => pad(),
                Take::Mix => rough_mix(),
                Take::Noisy => {
                    let voice = Take::Voice.dry();
                    voice.iter().zip(room_noise(voice.len() / 2, 1)).map(|(v, n)| v + n).collect()
                }
                Take::File => {
                    let path = std::env::var("FILE").expect("FILE names the recording");
                    let wav = crate::wavread::read(std::path::Path::new(&path)).expect("a wav");
                    assert_eq!(wav.rate, RATE as u32, "the recording is not at 48 kHz");
                    let right = wav.channels.get(1).unwrap_or(&wav.channels[0]);
                    wav.channels[0].iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect()
                }
            };
            let gain = 10.0_f32.powf((DRY_PEAK - db(true_peak(&x))) / 20.0);
            x.iter_mut().for_each(|v| *v *= gain);
            x
        })
    }
}

/// Beats of [`audition::DRUMS_BPM`], as seconds.
fn beats(n: f32) -> f32 {
    n * 60.0 / audition::DRUMS_BPM
}

/// **A sung line over the four chords the piano plays**: half of it soft, the
/// top note 9 dB over it, three vowels, an "s" before three of the notes, a
/// breath before the last, and the air over 5 kHz a vocal tract of three
/// resonances has none of. One microphone, so the same on both sides.
fn voice() -> Vec<f32> {
    // Beat, key, beats long, level in dB, an "s" in front.
    let line: [(f32, f32, f32, f32, bool); 12] = [
        (0.2, 60.0, 0.3, -9.0, false),
        (0.5, 62.0, 0.45, -9.0, false),
        (1.0, 64.0, 0.9, -7.0, false),
        (2.0, 62.0, 0.45, -9.0, true),
        (2.5, 59.0, 0.45, -10.0, false),
        (3.0, 62.0, 0.8, -7.0, false),
        (4.0, 67.0, 0.95, 0.0, true),
        (5.0, 64.0, 0.9, -2.0, false),
        (6.0, 60.0, 0.45, -4.0, false),
        (6.5, 59.0, 0.45, -5.0, true),
        (7.0, 57.0, 0.5, -6.0, false),
        (8.0, 60.0, 2.4, -3.0, false),
    ];
    let frames = (beats(12.0) * RATE) as usize;
    let mut out = vec![0.0_f32; frames];
    let mut lay = |at: f32, x: &[f32], level: f32| {
        let from = (at * RATE) as usize;
        for (o, v) in out[from.min(frames)..].iter_mut().zip(x) {
            *o += v * 10.0_f32.powf(level / 20.0);
        }
    };
    let blank = |seed: u64| VoiceSpec { lead_in_s: 0.0, tail_s: 0.08, seed, ..VoiceSpec::new(RATE as u32) };
    for (i, (at, key, long, level, sharp)) in line.into_iter().enumerate() {
        let sways = Vibrato { delay_s: 0.35, ramp_s: 0.3, ..Vibrato::new(5.4, 45.0) };
        let mut note = SynthNote::new(key * 100.0, f64::from(beats(long))).scoop(45.0).vibrato(sways);
        if i % 4 == 0 {
            note = note.onset(Onset::Plosive);
        }
        let mut spec = blank(i as u64 + 1).phonation(Phonation::Chest).note(note);
        spec.formants = [Formants::A, Formants::I, Formants::A, Formants::U][i % 4];
        spec.jitter_c = 5.0;
        lay(beats(at), &sing(&spec).0, level);
        if sharp {
            let s = blank(40 + i as u64).event(Event::Sibilant { dur_s: 0.11, level_db: -22.0 });
            lay(beats(at) - 0.11, &sing(&s).0, 0.0);
        }
    }
    let breath = blank(77).event(Event::Breath { dur_s: 0.24, level_db: -34.0 });
    lay(beats(7.55), &sing(&breath).0, 0.0);
    // The air: noise over 5 kHz, as loud as the voice under it says.
    let mut hiss = Lcg::new(5);
    let (mut over, mut a, mut b) = (0.0_f32, 0.0_f32, 0.0_f32);
    out.iter_mut()
        .flat_map(|v| {
            over += if v.abs() > over { 0.05 } else { 0.001 } * (v.abs() - over);
            let n = hiss.uniform();
            a += 0.48 * (n - a);
            b += 0.48 * ((n - a) - b);
            let y = *v + 0.09 * over * (n - a - b);
            [y, y]
        })
        .collect()
}

/// [`Phrase::Comp`] on the grand.
fn piano() -> Vec<f32> {
    let mut synth = crate::keys::Keys::new(RATE);
    synth.set_patch(crate::keys::Patch::Piano1);
    Phrase::Comp.score().render(|events, block| {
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

/// Two held chords on the Analog's Sea Air Pad.
fn pad() -> Vec<f32> {
    use crate::analog::{arp::Transport, presets::FACTORY, Analog, Event as Note};
    let mut synth = Analog::new(RATE);
    synth.set_all(&FACTORY.iter().find(|f| f.name == "Sea Air Pad").expect("the pad").by_id());
    Phrase::Hold.score().render(|events, block| {
        let events: Vec<Note> = events
            .iter()
            .map(|&(at, ev)| match ev {
                Ev::On(key, v) => Note::NoteOn { at, key, vel: f32::from(v) / 127.0 },
                Ev::Off(key) => Note::NoteOff { at, key },
                Ev::Pedal(down) => Note::Sustain { at, down },
            })
            .collect();
        synth.render(block, BLOCK, 2, &events, Transport::default());
    })
}

/// The voice in front, the drums and the bass under it, the piano and the pad
/// under those. The bass plays 2 % faster than the piano and is slowed to it.
fn rough_mix() -> Vec<f32> {
    let bass = Take::Bass.dry();
    let slow = 106.0 / audition::DRUMS_BPM;
    let slowed: Vec<f32> = (0..(bass.len() as f32 / 2.0 * slow) as usize - 2)
        .flat_map(|i| {
            let at = i as f32 / slow;
            let (k, part) = (at as usize, at.fract());
            let v = bass[2 * k] * (1.0 - part) + bass.get(2 * k + 2).unwrap_or(&0.0) * part;
            [v, v]
        })
        .collect();
    let parts: [(&[f32], f32); 5] = [
        (Take::Voice.dry(), -19.0),
        (Take::Drums.dry(), -20.0),
        (&slowed, -21.5),
        (Take::Piano.dry(), -25.0),
        (Take::Pad.dry(), -29.0),
    ];
    let mut out = vec![0.0_f32; Take::Voice.dry().len()];
    for (x, lufs) in parts {
        let gain = 10.0_f32.powf((lufs - loudness(x)) / 20.0);
        for (o, v) in out.iter_mut().zip(x) {
            *o += gain * v;
        }
    }
    out
}

/// **A room nobody is singing in**: a hiss at -56 dBFS and a mains hum with
/// its harmonics under it, each side its own hiss.
pub fn room_noise(frames: usize, seed: u64) -> Vec<f32> {
    let mut hiss = Lcg::new(seed);
    (0..frames)
        .flat_map(|i| {
            let t = i as f32 / RATE;
            let hum: f32 = [(50.0, 0.0016), (100.0, 0.0011), (150.0, 0.0008), (250.0, 0.0004), (350.0, 0.0003)]
                .iter()
                .map(|(hz, a)| a * (std::f32::consts::TAU * hz * t).sin())
                .sum();
            [hum + 0.0028 * hiss.uniform(), hum + 0.0028 * hiss.uniform()]
        })
        .collect()
}

/// **One take through one plugin**, in time with the take that went in: what
/// the plugin says it is late by is taken off the front.
pub struct Heard {
    pub wet: Vec<f32>,
    /// How far a compressor was down, dB, a figure a block.
    pub down: Vec<f32>,
    /// Where the take ended, in frames. The rest is what rang on.
    pub ended: usize,
}

/// `values` in the plugin's own order; `tail` is how long to go on listening.
///
/// **A denoiser is taught first**, on two seconds of [`room_noise`] that are
/// not the ones the take has: with nothing learned it is a wire, whatever its
/// knobs say, and its presets would all be one.
pub fn hear(path: &str, values: &[f32], dry: &[f32], tail: f32) -> Heard {
    let spec = spec_for(path).unwrap_or_else(|| panic!("no plugin {path}"));
    let mut unit = spec.create(RATE, values);
    if path == DENOISE_PATH {
        let learn = spec.params.iter().find(|p| p.symbol == "learn").expect("the switch").id;
        let room = room_noise((2.5 * RATE) as usize, 99);
        let (taught, settled) = room.split_at((2.0 * RATE) as usize * 2);
        unit.set_param(learn, 1.0);
        through(&mut unit, taught);
        unit.set_param(learn, 0.0);
        through(&mut unit, settled);
    }
    let late = unit.latency() as usize;
    let (mut wet, mut down) = through(&mut unit, dry);
    let (rest, more) = through(&mut unit, &vec![0.0_f32; (late + (tail * RATE) as usize) * 2]);
    wet.extend(rest);
    down.extend(more);
    wet.drain(..late * 2);
    Heard { wet, down, ended: dry.len() / 2 }
}

/// Interleaved in, interleaved out, a callback's block at a time, and how far
/// a compressor was down after each.
fn through(unit: &mut BuiltinUnit, dry: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut wet, mut down) = (Vec::with_capacity(dry.len()), Vec::new());
    for block in dry.chunks(BLOCK * 2) {
        let n = block.len() / 2;
        let io: Vec<Vec<f32>> = (0..2).map(|c| block.iter().skip(c).step_by(2).copied().collect()).collect();
        let mut out = vec![vec![0.0_f32; n]; 2];
        unit.process(&io, n, &mut out);
        down.extend(unit.gain_reduction_db());
        wet.extend((0..n).flat_map(|f| [out[0][f], out[1][f]]));
    }
    (wet, down)
}

impl Heard {
    /// How much louder than the take that went in, dB, over the take's own
    /// length: a tail is not loudness.
    pub fn louder(&self, dry: &[f32]) -> f32 {
        loudness(&self.wet[..dry.len()]) - loudness(dry)
    }

    /// The highest it reaches between its samples, dBFS.
    pub fn peak(&self) -> f32 {
        db(true_peak(&self.wet))
    }

    /// How long after the take ended it is still within 60 dB of the loudest
    /// it was, seconds, by the RMS of 50 ms. As long as it was listened to
    /// means it did not end.
    pub fn rings(&self) -> f32 {
        let step = (0.05 * RATE) as usize * 2;
        let level = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let top = self.wet.chunks_exact(step).map(level).fold(0.0, f32::max);
        let last = self.wet[self.ended * 2..].chunks_exact(step).rposition(|x| level(x) > top * 1e-3);
        last.map_or(0.0, |i| (i + 1) as f32 * 0.05)
    }
}

/// **How far a sound's peaks stand over its loudness**, dB. A compressor and
/// a tape bring it down, and a slow attack brings it up.
pub fn crest(x: &[f32]) -> f32 {
    db(true_peak(x)) - loudness(x)
}

/// The side against the middle, dB: nothing at all is -99, and as much as the
/// middle is 0.
pub fn width(stereo: &[f32]) -> f32 {
    let (mut side, mut middle) = (0.0_f64, 0.0_f64);
    for f in stereo.chunks_exact(2) {
        side += f64::from(f[0] - f[1]).powi(2);
        middle += f64::from(f[0] + f[1]).powi(2);
    }
    ((10.0 * (side / middle.max(1e-30)).max(1e-20).log10()) as f32).max(-99.0)
}

/// The level of each octave from 31 Hz to 16 kHz, dB, both sides together: a
/// band of its own width about the octave's middle, run twice.
pub fn octaves(stereo: &[f32]) -> [f32; 10] {
    std::array::from_fn(|k| {
        let w = std::f64::consts::TAU * 31.25 * f64::from(1 << k) / f64::from(RATE);
        let alpha = w.sin() / (2.0 * std::f64::consts::SQRT_2);
        let mut power = 0.0;
        for ch in 0..2 {
            let mut z = [[0.0_f64; 4]; 2];
            for v in stereo.iter().skip(ch).step_by(2) {
                let mut x = f64::from(*v);
                for z in &mut z {
                    let y = (alpha * (x - z[1]) + 2.0 * w.cos() * z[2] - (1.0 - alpha) * z[3]) / (1.0 + alpha);
                    *z = [x, z[0], y, z[2]];
                    x = y;
                }
                power += x * x;
            }
        }
        (10.0 * (power / stereo.len() as f64).max(1e-20).log10()) as f32
    })
}

/// 24-bit stereo at [`RATE`].
pub fn write_wav(path: &std::path::Path, stereo: &[f32]) {
    let data: Vec<u8> = stereo
        .iter()
        .flat_map(|v| ((v.clamp(-1.0, 1.0) * 8_388_607.0) as i32).to_le_bytes().into_iter().take(3))
        .collect();
    let (rate, long) = (RATE as u32, data.len() as u32);
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend((36 + long).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1u16, 2].into_iter().flat_map(u16::to_le_bytes));
    out.extend(rate.to_le_bytes());
    out.extend((rate * 6).to_le_bytes());
    out.extend([6u16, 24].into_iter().flat_map(u16::to_le_bytes));
    out.extend(b"data");
    out.extend(long.to_le_bytes());
    out.extend(data);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).expect("a folder for it");
    }
    std::fs::write(path, out).expect("a file for it");
}

// ── the tool ────────────────────────────────────────────────────────────────

/// A preset as the tool plays it, from the file or from a shelf.
struct Tried {
    name: String,
    take: Take,
    also: Vec<Take>,
    values: Vec<f32>,
}

/// One value out of the file: a number is the knob's place, words are what
/// its panel would read there.
fn place_of(path: &str, id: u32, said: &serde_json::Value, siblings: &[f32]) -> f32 {
    match said {
        serde_json::Value::String(words) => {
            let v = value_for_reading(path, id, words, siblings)
                .unwrap_or_else(|| panic!("{path} {id}: nothing reads {words}"));
            (v * 1000.0).round() / 1000.0
        }
        n => n.as_f64().unwrap_or_else(|| panic!("{path} {id}: {n} is neither a number nor a reading")) as f32,
    }
}

fn tried(path: &str, said: &serde_json::Value) -> Tried {
    let spec = spec_for(path).unwrap_or_else(|| panic!("no plugin {path}"));
    let name = said["name"].as_str().expect("a name").to_owned();
    let mut values = spec.defaults();
    let set = said["set"].as_object().expect("its knobs");
    // Twice, because what one knob reads can hang on another.
    for _ in 0..2 {
        for (symbol, v) in set {
            let at = spec.params.iter().position(|p| p.symbol == symbol);
            let at = at.unwrap_or_else(|| panic!("{name}: {path} has no knob called {symbol}"));
            let p = &spec.params[at];
            values[at] = place_of(path, p.id, v, &values);
            if p.steps > 1 {
                let last = (p.steps - 1) as f32;
                values[at] = (values[at] * last).round() / last;
            }
        }
    }
    Tried {
        name,
        take: Take::of(said["take"].as_str().unwrap_or("mix")),
        also: said["also"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(Take::of).collect(),
        values,
    }
}

/// Plays every preset of one plugin, prints what each did and how far each
/// pair is apart, and writes the sound out when there is a folder for it.
fn read_out(path: &str, presets: &[Tried], common: Take, wavs: Option<&std::path::Path>) {
    let spec = spec_for(path).expect("the plugin");
    println!("\n== {} ==", spec.class);
    let mut dry_written: Vec<Take> = Vec::new();
    let mut pictures: Vec<Picture> = Vec::new();
    for (i, t) in presets.iter().enumerate() {
        let reads: Vec<String> = spec
            .params
            .iter()
            .zip(&t.values)
            .filter(|(p, v)| (p.default - **v).abs() > 0.0005)
            .map(|(p, v)| format!("{} {}", p.symbol, describe(path, p.id, *v, &t.values)))
            .collect();
        println!("{}. {}: {}", i + 1, t.name, reads.join(", "));
        for (k, take) in std::iter::once(&t.take).chain(&t.also).enumerate() {
            let dry = take.dry();
            let h = hear(path, &t.values, dry, 6.0);
            let wet = &h.wet[..dry.len()];
            let (was, is) = (octaves(dry), octaves(wet));
            let moved: Vec<String> = was.iter().zip(is).map(|(a, b)| format!("{:+.1}", b - a)).collect();
            let down = if h.down.is_empty() {
                String::new()
            } else {
                let playing = &h.down[..h.down.len().min(h.ended / BLOCK)];
                let mean = playing.iter().sum::<f32>() / playing.len() as f32;
                format!(" down {mean:.1} most {:.1}", playing.iter().fold(0.0_f32, |m, v| m.max(*v)))
            };
            println!(
                "   {:<7} {:+.1} dB, peak {:.1}, crest {:+.1}, side {:.1} from {:.1}, middle {:.2}x, rings {:.2} s{down}\n           octaves {}",
                take.word(),
                h.louder(dry),
                h.peak(),
                crest(wet) - crest(dry),
                width(wet),
                width(dry),
                audition::centroid(&mono(wet)) / audition::centroid(&mono(dry)),
                h.rings(),
                moved.join(" "),
            );
            if let Some(dir) = wavs {
                let dir = dir.join(spec.class.trim_start_matches("Tangent "));
                if !dry_written.contains(take) {
                    dry_written.push(*take);
                    write_wav(&dir.join(format!("0 dry {}.wav", take.word())), dry);
                }
                let end = h.ended + ((h.rings() + 0.3) * RATE) as usize;
                let which = if k == 0 { String::new() } else { format!(" on {}", take.word()) };
                let file = format!("{} {}{which}.wav", i + 1, t.name);
                write_wav(&dir.join(file), &h.wet[..(end * 2).min(h.wet.len())]);
            }
        }
        pictures.push(picture(&hear(path, &t.values, common.dry(), 0.0).wet));
    }
    println!("apart on the {}, dB:", common.word());
    let plain = picture(common.dry());
    for (i, a) in pictures.iter().enumerate() {
        let row: Vec<String> = pictures[..i].iter().map(|b| format!("{:5.1}", apart_db(a, b))).collect();
        println!("   {:<22} dry {:5.1} | {}", presets[i].name, apart_db(a, &plain), row.join(""));
    }
    println!("as a table:");
    for t in presets {
        let set: Vec<String> = spec
            .params
            .iter()
            .zip(&t.values)
            .filter(|(p, v)| (p.default - **v).abs() > 0.0005)
            .map(|(p, v)| format!("(\"{}\", {:?})", p.symbol, (v * 1000.0).round() / 1000.0))
            .collect();
        println!("   {}: &[{}]", t.name, set.join(", "));
    }
}

/// The bench. See the top of this file. The laws below read the same file,
/// so a candidate that has a name in a shelf can be held to them as well.
#[test]
#[ignore = "a tool: it reads UNIT_PRESETS and prints, and holds nothing"]
fn voice_the_candidates() {
    let file = std::env::var("UNIT_PRESETS").expect("UNIT_PRESETS names the file of candidates");
    let only = std::env::var("ONLY").unwrap_or_default();
    let text = std::fs::read_to_string(&file).expect("the file of candidates");
    let said: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let wavs = said["wavs"].as_str().map(std::path::PathBuf::from);
    for (path, unit) in said["units"].as_object().expect("units") {
        if !path.contains(&only) {
            continue;
        }
        let presets: Vec<Tried> = unit["presets"].as_array().expect("presets").iter().map(|p| tried(path, p)).collect();
        read_out(path, &presets, Take::of(unit["common"].as_str().unwrap_or("mix")), wavs.as_deref());
    }
}

// ── the law ─────────────────────────────────────────────────────────────────

/// **What one set answers for.** The figures belong to the set and stand
/// beside it; what is asked is the same for every set.
pub struct Law {
    pub shelf: &'static Shelf,
    /// What each preset is played on, by its name, in the shelf's order.
    pub parts: &'static [(&'static str, Take)],
    /// **The ones whose job is to change the level**, and the two figures
    /// against the dry take they then have to stand between, dB. Everything
    /// else stays within [`LEVEL_ROOM`] of it.
    pub meant: &'static [(&'static str, f32, f32)],
    /// The take all of them are compared on.
    pub common: Take,
    /// How far apart two of them are, in the plugin's own measure, and how far
    /// apart they have to be.
    pub apart: fn(&Compared, &Compared) -> f32,
    pub least: f32,
}

/// How far from the dry take a preset may stand, dB.
pub const LEVEL_ROOM: f32 = 3.0;
/// How high one may reach, dBFS, on a take that peaks at [`DRY_PEAK`].
pub const CEILING: f32 = -1.0;

/// One preset on the set's common take.
pub struct Compared {
    pub values: Vec<f32>,
    pub heard: Heard,
    pub seen: Picture,
}

/// Tone, ring and motion with the level taken out ([`apart_db`]): the measure
/// for a plugin that has none of its own.
pub fn by_ear(a: &Compared, b: &Compared) -> f32 {
    apart_db(&a.seen, &b.seen)
}

/// Every preset of a set, played on `take` at once, one to a thread.
fn all_on(law: &Law, take: impl Fn(usize) -> Take + Sync, tail: f32) -> Vec<(Vec<f32>, Heard)> {
    std::thread::scope(|scope| {
        let hands: Vec<_> = law
            .shelf
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let values = law.values(p.name);
                let dry = take(i).dry();
                scope.spawn(move || {
                    let heard = hear(law.shelf.path, &values, dry, tail);
                    (values, heard)
                })
            })
            .collect();
        hands.into_iter().map(|h| h.join().expect("a preset")).collect()
    })
}

impl Law {
    /// Every knob of the preset called `name`, in the plugin's order: the
    /// shelf's, or, while a set is being voiced, what the file `UNIT_PRESETS`
    /// names has under that name. So a value that is being tried is held to
    /// the whole of the law, and to what its line promises, without a build.
    pub fn values(&self, name: &str) -> Vec<f32> {
        static TRIED: OnceLock<Option<serde_json::Value>> = OnceLock::new();
        let file = TRIED.get_or_init(|| {
            let text = std::fs::read_to_string(std::env::var("UNIT_PRESETS").ok()?).expect("the file of candidates");
            Some(serde_json::from_str(&text).expect("JSON"))
        });
        let said = file.as_ref().and_then(|f| f["units"][self.shelf.path]["presets"].as_array());
        if let Some(said) = said.into_iter().flatten().find(|p| p["name"] == name) {
            return tried(self.shelf.path, said).values;
        }
        let preset = self.shelf.presets.iter().find(|p| p.name == name);
        let preset = preset.unwrap_or_else(|| panic!("{} ships no {name}", self.shelf.path));
        self.shelf.values(preset).into_iter().map(|(_, v)| v).collect()
    }

    /// **Every preset is spelled in the panel's own words**: the shelf has a
    /// place for every knob there is and for no other; what a preset names is
    /// one of them, once, on the dial and on a position where there are
    /// positions. A name that is its own file's name, short enough for the
    /// menu and nobody else's; a line of up to a hundred characters that says
    /// where the preset goes; and for a send a mix all the way up.
    pub fn is_spelled_right(&self) {
        let shelf = self.shelf;
        let spec = spec_for(shelf.path).expect("the plugin");
        let there: Vec<&str> = spec.params.iter().map(|p| p.symbol).collect();
        let placed: Vec<&str> = shelf.rest.iter().map(|(s, _)| *s).collect();
        assert_eq!(placed, there, "{}: a knob has no place of its own", shelf.path);
        let on_dial = |who: &str, symbol: &str, v: f32| {
            let p = spec.params.iter().find(|p| p.symbol == symbol);
            let p = p.unwrap_or_else(|| panic!("{who}: {} has no knob called {symbol}", shelf.path));
            assert!((0.0..=1.0).contains(&v), "{who}: {symbol} = {v} is off the dial");
            if p.steps > 1 {
                let last = (p.steps - 1) as f32;
                assert!(((v * last).round() / last - v).abs() < 1e-5, "{who}: {symbol} = {v} is between two positions");
            }
        };
        for (symbol, v) in shelf.rest {
            on_dial("at rest", symbol, *v);
        }
        assert!((4..=6).contains(&shelf.presets.len()), "{} ships {}", shelf.path, shelf.presets.len());
        let parts: Vec<&str> = self.parts.iter().map(|(n, _)| *n).collect();
        let names: Vec<&str> = shelf.presets.iter().map(|p| p.name).collect();
        assert_eq!(parts, names, "the parts are not in the presets' order");
        for (name, ..) in self.meant {
            assert!(names.contains(name), "{name} is excused and not there");
        }
        for (i, p) in shelf.presets.iter().enumerate() {
            for (k, (symbol, v)) in p.set.iter().enumerate() {
                on_dial(p.name, symbol, *v);
                assert!(p.set[..k].iter().all(|(s, _)| s != symbol), "{} sets {symbol} twice", p.name);
            }
            assert!(names[..i].iter().all(|n| !n.eq_ignore_ascii_case(p.name)), "{} is there twice", p.name);
            assert_eq!(tangent_ui::preset::safe_stem(p.name), p.name, "a name that is not its own file name");
            assert!((1..=24).contains(&p.name.chars().count()), "{} is too long for the menu", p.name);
            let long = p.about.chars().count();
            assert!((1..=100).contains(&long), "{}: a line of {long}", p.name);
            assert!(!p.about.contains(['\u{2013}', '\u{2014}']), "{}: a long dash in its line", p.name);
            for word in MAKERS {
                let said = format!(" {} {} ", p.name, p.about).to_lowercase();
                assert!(!said.contains(&word.to_lowercase()), "{} wears a maker's name: {word}", p.name);
            }
            assert!(p.about.contains(p.place.word()), "{}: its line does not say it is for a {}", p.name, p.place.word());
            if p.place == Place::Send {
                let mix = shelf.values(p).into_iter().find(|(s, _)| *s == "mix").map(|(_, v)| v);
                assert_eq!(mix, Some(1.0), "{} is for a send and not all wet", p.name);
            }
        }
    }

    /// **Loading one is a change of sound and not of level.** Each preset on
    /// the part it is for: within [`LEVEL_ROOM`] of the take that went in by
    /// the desk's own loudness, but for the ones that are meant to change it,
    /// which have two figures of their own to stand between; and never over
    /// [`CEILING`] between the samples.
    pub fn is_level(&self) {
        let mut bad = Vec::new();
        let played = all_on(self, |i| self.parts[i].1, 0.5);
        for (((name, take), (_, h)), p) in self.parts.iter().zip(&played).zip(self.shelf.presets) {
            let (by, top) = (h.louder(take.dry()), h.peak());
            let meant = self.meant.iter().find(|(n, ..)| n == name);
            let (low, high) = meant.map_or((-LEVEL_ROOM, LEVEL_ROOM), |(_, low, high)| (*low, *high));
            println!("{:<16} {name:<20} {:<6} on {:<6} {by:+.1} dB, peak {top:.1} dBFS", self.shelf.path, p.place.word(), take.word());
            if !(low..=high).contains(&by) {
                bad.push(format!("{name} is {by:+.1} dB against the dry {}, and may be {low:+} to {high:+}", take.word()));
            }
            if !h.wet.iter().all(|v| v.is_finite()) || top > CEILING {
                bad.push(format!("{name} reaches {top:.1} dBFS"));
            }
        }
        assert!(bad.is_empty(), "{}:\n  {}", self.shelf.path, bad.join("\n  "));
    }

    /// **No two are one sound**, in the plugin's own measure, and none of
    /// them is the plugin as it opens, which nobody needs a preset for.
    pub fn has_no_two_alike(&self) {
        let spec = spec_for(self.shelf.path).expect("the plugin");
        let compared = |values: Vec<f32>, heard: Heard| {
            let seen = picture(&heard.wet);
            Compared { values, heard, seen }
        };
        let played: Vec<Compared> = all_on(self, |_| self.common, 0.0).into_iter().map(|(v, h)| compared(v, h)).collect();
        let fresh = compared(spec.defaults(), hear(self.shelf.path, &spec.defaults(), self.common.dry(), 0.0));
        let named = |i: usize| self.shelf.presets.get(i).map_or("a fresh one", |p| p.name);
        let mut bad = Vec::new();
        let mut near = (f32::MAX, "", "");
        let all: Vec<&Compared> = played.iter().chain([&fresh]).collect();
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all[..i].iter().enumerate() {
                let d = (self.apart)(a, b);
                if d < near.0 {
                    near = (d, named(j), named(i));
                }
                if d < self.least {
                    bad.push(format!("{} and {} are {d:.2} apart", named(j), named(i)));
                }
            }
        }
        println!("{:<16} nearest: {} and {}, {:.2} where {} is asked", self.shelf.path, near.1, near.2, near.0, self.least);
        assert!(bad.is_empty(), "{}, at least {}:\n  {}", self.shelf.path, self.least, bad.join("\n  "));
    }

    /// **Every step a hand can take in the set while a note is held**: from
    /// each preset to each other, a fresh plugin among them, put on in one
    /// edit as an arrow does it. For each, the sharpest corner in the wave
    /// while it goes over, against the sharpest one the note has under either
    /// of the two. A preset that jumps has a tick in it, and a tick is a
    /// corner tens to thousands of times the note's own.
    ///
    /// The note is 220 Hz at 0.2, a quarter of a turn apart on the two sides,
    /// so that there is a middle and a side to move. It swells in: where a
    /// note starts there is a corner as well, and an echo brings it back.
    fn steps(&self) -> Vec<(f32, &'static str, &'static str)> {
        const HELD: usize = 64;
        let spec = spec_for(self.shelf.path).expect("the plugin");
        let mut all: Vec<(&'static str, Vec<f32>)> = self.shelf.presets.iter().map(|p| (p.name, self.values(p.name))).collect();
        all.push(("a fresh one", spec.defaults()));
        let corner = |x: &[f32]| x.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0_f32, f32::max);
        let mut out = Vec::new();
        for (from, was) in &all {
            for (to, is) in all.iter().filter(|(to, _)| to != from) {
                let mut unit = spec.create(RATE, was);
                let mut got = [Vec::new(), Vec::new()];
                for n in 0..2 * HELD {
                    if n == HELD {
                        for (p, v) in spec.params.iter().zip(is) {
                            unit.set_param(p.id, *v);
                        }
                    }
                    let note: Vec<Vec<f32>> = [0.0, 0.25]
                        .map(|turn| {
                            let at = |f: usize| 220.0 * (n * BLOCK + f) as f64 / f64::from(RATE) + turn;
                            let swell = |f: usize| ((n * BLOCK + f) as f32 / (HELD * BLOCK / 2) as f32).min(1.0);
                            (0..BLOCK).map(|f| 0.2 * swell(f) * (std::f64::consts::TAU * at(f)).sin() as f32).collect()
                        })
                        .to_vec();
                    let mut heard = vec![vec![0.0_f32; BLOCK]; 2];
                    unit.process(&note, BLOCK, &mut heard);
                    got.iter_mut().zip(&heard).for_each(|(g, h)| g.extend_from_slice(h));
                }
                let (jump, end) = (HELD * BLOCK, 2 * HELD * BLOCK);
                let most = |r: std::ops::Range<usize>| corner(&got[0][r.clone()]).max(corner(&got[1][r]));
                let rest = most(jump / 2..jump - 8).max(most(end - jump / 4..end));
                out.push((most(jump - 8..jump + 1920) / rest, *from, *to));
            }
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out
    }

    /// **None of those steps ticks**, by the limit the pedals' own knobs are
    /// held to (`a_pedals_knob_jumps_under_a_held_note_without_a_tick`): eight
    /// times the note's own corner.
    pub fn steps_without_a_tick(&self) {
        let steps = self.steps();
        let said: Vec<String> = steps.iter().filter(|s| s.0 >= 8.0).map(|(by, from, to)| format!("{by:.0} times, from {from} to {to}")).collect();
        let (most, from, to) = steps[0];
        println!("{:<16} {most:.1} times the note's own corner at most, from {from} to {to}", self.shelf.path);
        assert!(said.is_empty(), "{}: {} of {} steps tick:\n  {}", self.shelf.path, said.len(), steps.len(), said.join("\n  "));
    }

    /// The set as it ships, over its own parts, into a folder of WAVs and as
    /// the table the tool prints.
    pub fn write_out(&self, wavs: &std::path::Path) {
        let presets: Vec<Tried> = self
            .shelf
            .presets
            .iter()
            .zip(self.parts)
            .map(|(p, (_, take))| Tried {
                name: p.name.to_owned(),
                take: *take,
                also: Vec::new(),
                values: self.values(p.name),
            })
            .collect();
        read_out(self.shelf.path, &presets, self.common, Some(wavs));
    }
}

/// Names nobody here may wear, in a name or in the line under it.
const MAKERS: [&str; 24] = [
    "Fender", "Marshall", "Boss ", "Ibanez", "Electro-Harmonix", "MXR", "Dunlop", "Roland", "Korg", "Yamaha", "Lexicon",
    "Eventide", "Neve", "SSL", "Urei", "Teletronix", "Fairchild", "Pultec", "Studer", "Ampex", "Revox", "Dolby", "Binson",
    "Maestro",
];
