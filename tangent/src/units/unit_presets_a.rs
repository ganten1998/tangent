//! **What the EQ, the Imager, the Tape, the Comp, the Denoise and the Drive
//! ship**: a handful of starting points each, named by the job.
//!
//! The shape is `unit_presets`', and so is what a line has to say. Voiced on
//! the bench in `preset_rig`, each on the take it is for, all of them peaking
//! at -6 dBFS, and read against a few seconds of real singing and a sampled
//! drum kit as well. Nobody's ear has been over them yet: they are where the
//! figures say a job is done, and a person is meant to turn them from there.
//!
//! **Levels.** A preset that is louder than what it replaces sounds better
//! than it is, so each stands within 3 dB of the dry take, with its makeup,
//! its trim or a lift in the middle doing the matching. One is meant to be
//! louder and says so: Push the Amp. That is on a take that peaks at -6 dBFS.
//! A compressor's makeup is one figure, and what it makes up for is less on a
//! quieter track, which never reaches the threshold: on one that peaks at -18,
//! Vocal Level comes out 5.6 dB over the voice and Bass Even 6.4 over the bass,
//! and the Threshold is what brings them back.
//! Telephone is the one that strays with the singer: a real voice leaves much
//! of itself under the line's 250 Hz, and came out 5 dB down where the bench's
//! own singer is 2 dB up.
//!
//! **A denoiser's preset is half a sound.** The other half is the noise it
//! has learned, which belongs to one recording and does not ship; every line
//! there says to press Learn first. And they are not all equally late: three
//! are on the Studio, 21 ms, two on the Bank, 3 ms and none. The one gives way
//! to the other without a hole (`builtin_fx::Handover`), but the desk lines
//! every other track up anew, and those skip once.

use super::unit_presets::{Place, Shelf, UnitPreset};
use crate::builtin_fx::{COMP_PATH, DENOISE_PATH, DRIVE_PATH, EQ_PATH, IMAGER_PATH, TAPE_PATH};
use crate::units::eq::EQ_Q_BUTTERWORTH;
use crate::units::tape::{TapeSpeed, WowRange};

// ── the EQ ──────────────────────────────────────────────────────────────────

// The band shapes, as places on their knob (`eq::NodeKind::ALL`, in order).
const BELL: f32 = 0.0;
const LOW_SHELF: f32 = 0.2;
const HIGH_SHELF: f32 = 0.4;
const HIGH_PASS: f32 = 0.6;
const LOW_PASS: f32 = 0.8;

/// At rest every band is out and flat, and stands where a fresh EQ has it, so
/// the ones a preset leaves alone are handles a person can pick up.
pub const EQ: Shelf = Shelf {
    path: EQ_PATH,
    rest: &[
        ("b1_on", 0.0), ("b1_kind", BELL), ("b1_freq", 0.166_666_67), ("b1_gain", 0.5), ("b1_q", EQ_Q_BUTTERWORTH),
        ("b2_on", 0.0), ("b2_kind", BELL), ("b2_freq", 0.333_333_34), ("b2_gain", 0.5), ("b2_q", EQ_Q_BUTTERWORTH),
        ("b3_on", 0.0), ("b3_kind", BELL), ("b3_freq", 0.5), ("b3_gain", 0.5), ("b3_q", EQ_Q_BUTTERWORTH),
        ("b4_on", 0.0), ("b4_kind", BELL), ("b4_freq", 0.666_666_7), ("b4_gain", 0.5), ("b4_q", EQ_Q_BUTTERWORTH),
        ("b5_on", 0.0), ("b5_kind", BELL), ("b5_freq", 0.833_333_3), ("b5_gain", 0.5), ("b5_q", EQ_Q_BUTTERWORTH),
    ],
    presets: &[
        UnitPreset {
            name: "Vocal Clear",
            about: "a voice on its own track: the rumble and a little mud out, some air on top",
            place: Place::Track,
            set: &[
                ("b1_on", 1.0), ("b1_kind", HIGH_PASS), ("b1_freq", 0.218),
                ("b2_on", 1.0), ("b2_kind", BELL), ("b2_freq", 0.392), ("b2_gain", 0.448), ("b2_q", 0.42),
                ("b4_on", 1.0), ("b4_kind", BELL), ("b4_freq", 0.748), ("b4_gain", 0.542), ("b4_q", 0.379),
                ("b5_on", 1.0), ("b5_kind", HIGH_SHELF), ("b5_freq", 0.9), ("b5_gain", 0.562),
            ],
        },
        UnitPreset {
            name: "Bass Room",
            about: "a bass on its track: a step aside for the bass drum, the fingers brought forward",
            place: Place::Track,
            set: &[
                ("b1_on", 1.0), ("b1_kind", HIGH_PASS), ("b1_freq", 0.068),
                ("b2_on", 1.0), ("b2_kind", BELL), ("b2_freq", 0.164), ("b2_gain", 0.438), ("b2_q", 0.453),
                ("b3_on", 1.0), ("b3_kind", BELL), ("b3_freq", 0.36), ("b3_gain", 0.458), ("b3_q", 0.42),
                ("b4_on", 1.0), ("b4_kind", BELL), ("b4_freq", 0.551), ("b4_gain", 0.573), ("b4_q", 0.379),
            ],
        },
        UnitPreset {
            name: "Guitar Seat",
            about: "an electric guitar on its track: both ends cut, so it sits between bass and voice",
            place: Place::Track,
            set: &[
                ("b1_on", 1.0), ("b1_kind", HIGH_PASS), ("b1_freq", 0.247),
                ("b2_on", 1.0), ("b2_kind", BELL), ("b2_freq", 0.441), ("b2_gain", 0.448), ("b2_q", 0.42),
                ("b4_on", 1.0), ("b4_kind", BELL), ("b4_freq", 0.68), ("b4_gain", 0.542), ("b4_q", 0.401),
                ("b5_on", 1.0), ("b5_kind", LOW_PASS), ("b5_freq", 0.858),
            ],
        },
        UnitPreset {
            name: "Mud Out",
            about: "any track that sounds boxed in: one wide dip in the low middle, to slide to where the box is",
            place: Place::Track,
            set: &[
                ("b3_on", 1.0), ("b3_kind", BELL), ("b3_freq", 0.401), ("b3_gain", 0.427), ("b3_q", 0.355),
            ],
        },
        UnitPreset {
            name: "Telephone",
            about: "a voice down a telephone line: an effect for a track, or for one line of it",
            place: Place::Track,
            set: &[
                ("b1_on", 1.0), ("b1_kind", HIGH_PASS), ("b1_freq", 0.366),
                ("b2_on", 1.0), ("b2_kind", HIGH_PASS), ("b2_freq", 0.366),
                ("b3_on", 1.0), ("b3_kind", BELL), ("b3_freq", 0.534), ("b3_gain", 0.604), ("b3_q", 0.253),
                ("b4_on", 1.0), ("b4_kind", LOW_PASS), ("b4_freq", 0.725),
                ("b5_on", 1.0), ("b5_kind", LOW_PASS), ("b5_freq", 0.725),
            ],
        },
        UnitPreset {
            name: "Brighter Tilt",
            about: "over a whole mix: the bottom down a little, the top up as much, the middle where it was",
            place: Place::Mix,
            set: &[
                ("b1_on", 1.0), ("b1_kind", LOW_SHELF), ("b1_freq", 0.347), ("b1_gain", 0.469),
                ("b5_on", 1.0), ("b5_kind", HIGH_SHELF), ("b5_freq", 0.767), ("b5_gain", 0.531),
            ],
        },
    ],
};

// ── the Imager ──────────────────────────────────────────────────────────────

pub const IMAGER: Shelf = Shelf {
    path: IMAGER_PATH,
    rest: &[("width", 0.5), ("ensemble", 0.0), ("mono_below", 0.0)],
    presets: &[
        UnitPreset {
            name: "Wide Pad",
            about: "a pad or a stereo synth on its track: half as wide again, all but its lows",
            place: Place::Track,
            set: &[("width", 0.75), ("mono_below", 0.568)],
        },
        UnitPreset {
            name: "One Microphone Wide",
            about: "a track from one microphone: sides made out of its middle, and gone again in mono",
            place: Place::Track,
            set: &[("ensemble", 0.4), ("mono_below", 0.518)],
        },
        UnitPreset {
            name: "Tucked In",
            about: "a stereo track that takes too much room: half as wide, and still stereo",
            place: Place::Track,
            set: &[("width", 0.25)],
        },
        UnitPreset {
            name: "Lows in the Middle",
            about: "over a mix: the lows drawn in to the middle, the rest left where it is",
            place: Place::Mix,
            set: &[("mono_below", 0.518)],
        },
        UnitPreset {
            name: "Gentle Mix Width",
            about: "over a mix: a fifth wider, but for the lows, for when it is nearly there",
            place: Place::Mix,
            set: &[("width", 0.6), ("mono_below", 0.241)],
        },
        UnitPreset {
            name: "Mono Check",
            about: "over a mix, to listen to and switch off again: what one loudspeaker plays",
            place: Place::Mix,
            set: &[("width", 0.0)],
        },
    ],
};

// ── the Tape ────────────────────────────────────────────────────────────────

const IPS_3_75: f32 = TapeSpeed::Ips3_75.dial();
const IPS_7_5: f32 = TapeSpeed::Ips7_5.dial();
const IPS_15: f32 = TapeSpeed::Ips15.dial();
const IPS_30: f32 = TapeSpeed::Ips30.dial();
const STUDIO: f32 = WowRange::Studio.dial();
const DEEP: f32 = WowRange::Deep.dial();

/// At rest it is a studio machine with a new tape: no roll, no age, no damage,
/// its bias where it is aligned.
pub const TAPE: Shelf = Shelf {
    path: TAPE_PATH,
    rest: &[
        ("drive", 0.5), ("bump", 0.5), ("roll", 0.0), ("wobble", 0.3), ("hiss", 0.25), ("trim", 0.5), ("speed", IPS_15),
        ("flutter", 0.3), ("rate", 0.5), ("wow_range", STUDIO), ("bias", 0.5), ("age", 0.0), ("damage", 0.0),
    ],
    presets: &[
        UnitPreset {
            name: "Drum Crush",
            about: "drums on their track: into the tape until the strokes round over",
            place: Place::Track,
            set: &[
                ("drive", 0.75), ("bump", 0.7), ("speed", IPS_7_5), ("hiss", 0.1), ("wobble", 0.1), ("flutter", 0.2),
                ("bias", 0.333), ("trim", 0.542),
            ],
        },
        UnitPreset {
            name: "Warped Keys",
            about: "keys on their track: a clean tape that will not run straight",
            place: Place::Track,
            set: &[
                ("drive", 0.4), ("speed", IPS_7_5), ("wow_range", DEEP), ("wobble", 0.35), ("flutter", 0.45),
                ("rate", 0.35), ("hiss", 0.15), ("roll", 0.3),
            ],
        },
        UnitPreset {
            name: "Tired Cassette",
            about: "any track on a worn cassette in a cheap machine: dull, unsteady, with holes in it",
            place: Place::Track,
            set: &[
                ("drive", 0.6), ("speed", IPS_3_75), ("wow_range", DEEP), ("wobble", 0.2), ("flutter", 0.5),
                ("age", 0.35), ("damage", 0.4), ("hiss", 0.4),
            ],
        },
        UnitPreset {
            name: "Mix Glue",
            about: "over a mix: 15 ips and a little into the tape, the edges rubbed off",
            place: Place::Mix,
            set: &[("drive", 0.7), ("wobble", 0.12), ("flutter", 0.15), ("hiss", 0.08)],
        },
        UnitPreset {
            name: "Warm 30",
            about: "over a mix: 30 ips, pushed, with a full bottom and the top laid back a little",
            place: Place::Mix,
            set: &[
                ("drive", 0.7), ("bump", 0.9), ("speed", IPS_30), ("wobble", 0.1), ("flutter", 0.12), ("hiss", 0.08),
                ("bias", 0.625),
            ],
        },
        UnitPreset {
            name: "Clean Transfer",
            about: "over a mix: only the machine, as quiet and as steady as it gets",
            place: Place::Mix,
            set: &[
                ("drive", 0.25), ("bump", 0.2), ("speed", IPS_30), ("wobble", 0.05), ("flutter", 0.05),
                ("hiss", 0.0),
            ],
        },
    ],
};

// ── the Comp ────────────────────────────────────────────────────────────────

pub const COMP: Shelf = Shelf {
    path: COMP_PATH,
    rest: &[
        ("threshold", 0.7), ("ratio", 0.463), ("attack", 0.6), ("release", 0.5), ("makeup", 0.5), ("mix", 1.0),
        ("key_hpf", 0.0),
    ],
    presets: &[
        UnitPreset {
            name: "Vocal Level",
            about: "a voice on its track: the soft words and the loud ones nearer each other",
            place: Place::Track,
            set: &[
                ("threshold", 0.533), ("ratio", 0.306), ("attack", 0.667), ("release", 0.661), ("makeup", 0.667),
                ("key_hpf", 0.5),
            ],
        },
        UnitPreset {
            name: "Bass Even",
            about: "a bass on its track: every note about as loud as the last",
            place: Place::Track,
            set: &[("threshold", 0.633), ("ratio", 0.598), ("attack", 0.159), ("release", 0.732), ("makeup", 0.646)],
        },
        UnitPreset {
            name: "Drum Snap",
            about: "drums on their track: the stroke let through, and what follows it held down",
            place: Place::Track,
            set: &[("threshold", 0.6), ("ratio", 0.463), ("attack", 0.826), ("release", 0.339), ("makeup", 0.583)],
        },
        UnitPreset {
            name: "Parallel Smash",
            about: "drums on their track: flattened, and put back under the untouched ones",
            place: Place::Track,
            set: &[
                ("threshold", 0.4), ("ratio", 0.829), ("attack", 0.0), ("release", 0.367), ("makeup", 0.875),
                ("mix", 0.5),
            ],
        },
        UnitPreset {
            name: "Peak Catcher",
            about: "any track: only the peaks that stick out, nothing else touched",
            place: Place::Track,
            set: &[("threshold", 0.8), ("ratio", 0.829), ("attack", 0.0), ("release", 0.224), ("makeup", 0.521)],
        },
        UnitPreset {
            name: "Bus Glue",
            about: "over a mix or a group of tracks: two or three dB, slowly, and deaf to the bass drum",
            place: Place::Mix,
            set: &[
                ("threshold", 0.633), ("ratio", 0.231), ("attack", 0.826), ("release", 0.661), ("makeup", 0.552),
                ("key_hpf", 0.557),
            ],
        },
    ],
};

// ── the Denoise ─────────────────────────────────────────────────────────────

// The engines, as places on their knob (`denoise::DenoiseKernel::ALL`).
const BANK: f32 = 0.0;
const STUDIO_FRAME: f32 = 0.5;

/// Learn is up in none of them, and none of them carries a learned level.
///
/// Three are on Spectral Studio, which is 21 ms late: Tangent makes up for
/// that when a song plays, and nothing can on a track being recorded. So While
/// Recording is on the Bank with its look-ahead off, the one way to have it
/// with no delay at all. What one engine has learned the other can use
/// (`Denoise::knees`), so going from one of these to another keeps the noise.
pub const DENOISE: Shelf = Shelf {
    path: DENOISE_PATH,
    rest: &[
        ("learn", 0.0), ("reduce", 0.5), ("smooth", 0.0), ("release", 0.197), ("sc_hpf", 0.0), ("lookahead", 1.0),
        ("kernel", BANK), ("attack", 0.5), ("treble", 0.0),
    ],
    presets: &[
        UnitPreset {
            name: "Hiss Light",
            about: "a hiss on a track, 8 dB down: press Learn over the noise alone first",
            place: Place::Track,
            set: &[
                ("kernel", STUDIO_FRAME), ("reduce", 0.333), ("release", 0.354), ("attack", 0.5), ("treble", 0.167),
            ],
        },
        UnitPreset {
            name: "Room Quiet",
            about: "a noisy room on a track, 14 dB down: press Learn over the empty room first",
            place: Place::Track,
            set: &[
                ("kernel", STUDIO_FRAME), ("reduce", 0.583), ("release", 0.551), ("attack", 0.5), ("treble", 0.333),
            ],
        },
        UnitPreset {
            name: "Hum and Buzz",
            about: "a mains hum on a track, 20 dB down: press Learn over the hum alone first",
            place: Place::Track,
            set: &[("kernel", STUDIO_FRAME), ("reduce", 0.833), ("release", 0.465), ("treble", 0.0)],
        },
        UnitPreset {
            name: "Between Words",
            about: "a spoken track, the gaps nearly shut: press Learn over a gap first",
            place: Place::Track,
            set: &[("kernel", BANK), ("reduce", 1.0), ("smooth", 0.85), ("release", 0.268)],
        },
        UnitPreset {
            name: "While Recording",
            about: "a track you are recording, with no delay: press Learn over the noise alone first",
            place: Place::Track,
            set: &[("kernel", BANK), ("reduce", 0.5), ("lookahead", 0.0), ("release", 0.354), ("smooth", 0.6)],
        },
    ],
};

// ── the Drive ───────────────────────────────────────────────────────────────

pub const DRIVE: Shelf = Shelf {
    path: DRIVE_PATH,
    rest: &[("drive", 0.35), ("tone", 0.5), ("level", 0.71), ("symmetry", 0.0)],
    presets: &[
        UnitPreset {
            name: "Edge",
            about: "a guitar on its track: just breaking up, and cleaner the softer you play",
            place: Place::Track,
            set: &[("drive", 0.2), ("tone", 0.45), ("level", 0.386)],
        },
        UnitPreset {
            name: "Push the Amp",
            about: "a guitar track with an amp after this: the least dirt it has, and louder, so the amp gives",
            place: Place::Track,
            set: &[("drive", 0.0), ("tone", 0.8), ("level", 0.501)],
        },
        UnitPreset {
            name: "Lead",
            about: "a guitar line on its track: long and smooth, the middle forward",
            place: Place::Track,
            set: &[("drive", 0.65), ("tone", 0.4), ("level", 0.398)],
        },
        UnitPreset {
            name: "Lopsided Fuzz",
            about: "a guitar track, all the way up and one side clipped later: thick and rough",
            place: Place::Track,
            set: &[("drive", 1.0), ("tone", 0.65), ("level", 0.307), ("symmetry", 1.0)],
        },
        UnitPreset {
            name: "Bass Grit",
            about: "a bass on its track: its lows kept, a growl over them",
            place: Place::Track,
            set: &[("drive", 0.3), ("tone", 0.15), ("level", 0.6)],
        },
    ],
};

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::audition::{db, mono, still_chord, stray, BLOCK, DRUMS_BPM, RATE};
    use crate::builtin_fx::{describe, spec_for};
    use crate::units::preset_rig::{by_ear, crest, hear, octaves, width, Compared, Heard, Law, Take};

    // ── each plugin's own measure ───────────────────────────────────────────

    /// What an EQ does to each of thirty-one tones from 20 Hz to 20 kHz, dB.
    fn curve(values: &[f32]) -> [f32; 31] {
        let mut click = vec![0.0_f32; 32_768];
        (click[0], click[1]) = (0.5, 0.5);
        let out = hear(EQ_PATH, values, &click, 0.0).wet;
        std::array::from_fn(|k| {
            let w = std::f64::consts::TAU * 20.0 * 1000.0_f64.powf(k as f64 / 30.0) / f64::from(RATE);
            let (mut re, mut im) = (0.0, 0.0);
            for (i, f) in out.chunks_exact(2).enumerate() {
                let (s, c) = (w * i as f64).sin_cos();
                re += f64::from(f[0]) * c;
                im += f64::from(f[0]) * s;
            }
            db((2.0 * (re * re + im * im).sqrt()) as f32)
        })
    }

    /// Two EQs by their curves: the RMS of the difference, dB, neither read
    /// under -30, where it is only silence against silence.
    fn by_curve(a: &Compared, b: &Compared) -> f32 {
        let (a, b) = (curve(&a.values), curve(&b.values));
        (a.iter().zip(&b).map(|(a, b)| (a.max(-30.0) - b.max(-30.0)).powi(2)).sum::<f32>() / 31.0).sqrt()
    }

    /// Two Imagers by how far their sides stand from the middle, dB, in
    /// whichever part of the spectrum parts them more. A side 40 dB down is no
    /// side.
    fn by_width(a: &Compared, b: &Compared) -> f32 {
        let (a, b) = (sides(&a.heard.wet), sides(&b.heard.wet));
        a.iter().zip(&b).map(|(a, b)| (a.max(-40.0) - b.max(-40.0)).abs()).fold(0.0, f32::max)
    }

    /// The side against the middle, dB: under about 90 Hz, over it, and from
    /// 700 Hz up, which no filter for the lows reaches.
    fn sides(stereo: &[f32]) -> [f32; 3] {
        let part = |x: &[f32]| x.chunks_exact(2).flat_map(|f| [f[0] + f[1], f[0] - f[1]]).collect::<Vec<f32>>();
        let ms = part(stereo);
        let only = |ch: usize| ms.chunks_exact(2).flat_map(|f| [f[ch], f[ch]]).collect::<Vec<f32>>();
        let (m, s) = (octaves(&only(0)), octaves(&only(1)));
        let sum = |x: &[f32]| 10.0 * x.iter().map(|v| 10.0_f32.powf(v / 10.0)).sum::<f32>().max(1e-12).log10();
        [0..2, 2..10, 5..10].map(|r| sum(&s[r.clone()]) - sum(&m[r]))
    }

    /// Two tape machines by their tone, by how far they round the peaks over,
    /// or by their hiss, whichever parts them most: dB, and a dB for every ten
    /// of the hiss, which is that much quieter than the music to begin with.
    fn by_tape(a: &Compared, b: &Compared) -> f32 {
        let hiss = |c: &Compared| {
            let out = hear(TAPE_PATH, &c.values, &vec![0.0; RATE as usize], 0.0).wet;
            10.0 * (out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32).max(1e-10).log10()
        };
        let peaks = (crest(&a.heard.wet) - crest(&b.heard.wet)).abs();
        by_ear(a, b).max(peaks).max((hiss(a) - hiss(b)).abs() / 10.0)
    }

    /// What was done to the level every 10 ms while the take is sounding, dB.
    fn ride(wet: &[f32], dry: &[f32]) -> Vec<f32> {
        let step = (0.01 * RATE) as usize * 2;
        let rms = |x: &[f32]| 10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1e-12).log10();
        dry.chunks_exact(step).zip(wet.chunks_exact(step)).filter(|(d, _)| rms(d) > -50.0).map(|(d, w)| rms(w) - rms(d)).collect()
    }

    /// What was done to the soft quarter of a take against its loud quarter,
    /// dB: over nothing, the soft came up or the loud went down.
    fn nearer(wet: &[f32], dry: &[f32]) -> f32 {
        let step = (0.01 * RATE) as usize * 2;
        let rms = |x: &[f32]| 10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1e-12).log10();
        let mut at: Vec<(f32, f32)> =
            dry.chunks_exact(step).zip(wet.chunks_exact(step)).map(|(d, w)| (rms(d), rms(w) - rms(d))).filter(|(d, _)| *d > -60.0).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mean = |x: &[(f32, f32)]| x.iter().map(|v| v.1).sum::<f32>() / x.len() as f32;
        let q = at.len() / 4;
        mean(&at[..q]) - mean(&at[at.len() - q..])
    }

    /// Two compressors by what they do to the level, moment by moment, with
    /// the makeup taken out: the RMS of the difference, dB, on whichever of a
    /// voice, a bass, a drum kit and a mix they differ on most. What a glue
    /// does to a mix and what a catcher does to a voice are two jobs, and on
    /// one take alone two of them can happen to agree.
    fn by_ride(a: &Compared, b: &Compared) -> f32 {
        rides(&a.values)
            .iter()
            .zip(&rides(&b.values))
            .map(|(a, b)| {
                let d: Vec<f32> = a.iter().zip(b).map(|(a, b)| a - b).collect();
                let mean = d.iter().sum::<f32>() / d.len() as f32;
                (d.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / d.len() as f32).sqrt()
            })
            .fold(0.0, f32::max)
    }

    /// One compressor's [`ride`] over each of the four takes, worked out once.
    fn rides(values: &[f32]) -> Vec<Vec<f32>> {
        static SEEN: Mutex<Vec<(Vec<f32>, Vec<Vec<f32>>)>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().expect("the rides");
        if let Some((_, r)) = seen.iter().find(|(v, _)| v == values) {
            return r.clone();
        }
        let r: Vec<Vec<f32>> = [Take::Voice, Take::Bass, Take::Drums, Take::Mix]
            .map(|t| ride(&hear(COMP_PATH, values, t.dry(), 0.0).wet, t.dry()))
            .to_vec();
        seen.push((values.to_vec(), r.clone()));
        r
    }

    /// Two denoisers by what they leave of the room when nobody sings, a third
    /// of the spectrum at a time, and by how late they are: dB, and a dB for
    /// every 3 ms.
    fn by_room(a: &Compared, b: &Compared) -> f32 {
        let late = |c: &Compared| spec_for(DENOISE_PATH).expect("it").create(RATE, &c.values).latency() as f32 / RATE * 1000.0;
        let (x, y) = (left_of_the_room(&a.heard), left_of_the_room(&b.heard));
        let apart = x.iter().zip(&y).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        apart.max((late(a) - late(b)).abs() / 3.0)
    }

    /// How far down the room is in the last beat of the noisy take, after the
    /// voice has ended: its bottom, its middle and its top, dB.
    fn left_of_the_room(h: &Heard) -> [f32; 3] {
        let dry = Take::Noisy.dry();
        let gap = beat(11.0)..beat(11.95);
        let (was, is) = (octaves(&dry[gap.clone()]), octaves(&h.wet[gap]));
        let sum = |x: &[f32]| 10.0 * x.iter().map(|v| 10.0_f32.powf(v / 10.0)).sum::<f32>().max(1e-12).log10();
        [0..4, 4..7, 7..10].map(|r| sum(&is[r.clone()]) - sum(&was[r]))
    }

    /// Where a beat of the drums' tempo stands in an interleaved take.
    fn beat(n: f32) -> usize {
        (n * 60.0 / DRUMS_BPM * RATE) as usize * 2
    }

    // ── the six ─────────────────────────────────────────────────────────────

    const EQ_LAW: Law = Law {
        shelf: &EQ,
        parts: &[
            ("Vocal Clear", Take::Voice),
            ("Bass Room", Take::Bass),
            ("Guitar Seat", Take::Guitar),
            ("Mud Out", Take::Piano),
            ("Telephone", Take::Voice),
            ("Brighter Tilt", Take::Mix),
        ],
        meant: &[],
        common: Take::Mix,
        apart: by_curve,
        least: 1.0,
    };
    const IMAGER_LAW: Law = Law {
        shelf: &IMAGER,
        parts: &[
            ("Wide Pad", Take::Pad),
            ("One Microphone Wide", Take::Voice),
            ("Tucked In", Take::Piano),
            ("Lows in the Middle", Take::Mix),
            ("Gentle Mix Width", Take::Mix),
            ("Mono Check", Take::Mix),
        ],
        meant: &[],
        common: Take::Mix,
        apart: by_width,
        least: 1.0,
    };
    const TAPE_LAW: Law = Law {
        shelf: &TAPE,
        parts: &[
            ("Drum Crush", Take::Drums),
            ("Warped Keys", Take::Piano),
            ("Tired Cassette", Take::Piano),
            ("Mix Glue", Take::Mix),
            ("Warm 30", Take::Mix),
            ("Clean Transfer", Take::Mix),
        ],
        meant: &[],
        common: Take::Mix,
        apart: by_tape,
        least: 1.0,
    };
    const COMP_LAW: Law = Law {
        shelf: &COMP,
        parts: &[
            ("Vocal Level", Take::Voice),
            ("Bass Even", Take::Bass),
            ("Drum Snap", Take::Drums),
            ("Parallel Smash", Take::Drums),
            ("Peak Catcher", Take::Voice),
            ("Bus Glue", Take::Mix),
        ],
        meant: &[],
        common: Take::Drums,
        apart: by_ride,
        // The two gentlest, the glue and the catcher, are 0.8 apart. Averaged
        // over a whole take, that is a dB and more wherever either works.
        least: 0.75,
    };
    const DENOISE_LAW: Law = Law {
        shelf: &DENOISE,
        parts: &[
            ("Hiss Light", Take::Noisy),
            ("Room Quiet", Take::Noisy),
            ("Hum and Buzz", Take::Noisy),
            ("Between Words", Take::Noisy),
            ("While Recording", Take::Noisy),
        ],
        meant: &[],
        common: Take::Noisy,
        apart: by_room,
        least: 2.0,
    };
    const DRIVE_LAW: Law = Law {
        shelf: &DRIVE,
        parts: &[
            ("Edge", Take::Guitar),
            ("Push the Amp", Take::Guitar),
            ("Lead", Take::Lead),
            ("Lopsided Fuzz", Take::Guitar),
            ("Bass Grit", Take::Bass),
        ],
        // It is there to hand an amp more than the guitar does.
        meant: &[("Push the Amp", 3.0, 6.0)],
        common: Take::Lead,
        apart: by_ear,
        least: 2.0,
    };
    const LAWS: [&Law; 6] = [&EQ_LAW, &IMAGER_LAW, &TAPE_LAW, &COMP_LAW, &DENOISE_LAW, &DRIVE_LAW];

    /// Every one's name, line and knobs, by [`Law::is_spelled_right`].
    ///
    /// Seen to fail on a name with a maker's in the middle of it, by chance.
    #[test]
    fn every_preset_is_spelled_in_the_panels_words() {
        for law in LAWS {
            law.is_spelled_right();
        }
    }

    /// Every one's loudness and peak on its take, by [`Law::is_level`].
    ///
    /// Seen to fail with Parallel Smash's makeup taken out: 5.4 dB down.
    #[test]
    fn no_preset_is_a_jump_in_level() {
        for law in LAWS {
            law.is_level();
        }
    }

    /// Every pair of a plugin's, a fresh one among them, by its own measure.
    ///
    /// Seen to fail with Edge set as Push the Amp is: 0.00 apart.
    #[test]
    fn no_two_presets_of_a_plugin_are_one_sound() {
        for law in LAWS {
            law.has_no_two_alike();
        }
    }

    /// **An arrow pressed under a held note does not tick**, from any preset
    /// of a set to any other and from a fresh one to each, by
    /// [`Law::steps_without_a_tick`].
    ///
    /// Measured: 1.1 times the note's own corner at most on the EQ and the
    /// Denoise, 2.7 on the Imager, 4.4 on any. Undone (the EQ there at once),
    /// all 42 of its steps tick, up to 2606 times; with the Imager's ring empty
    /// at rest, the one into One Microphone Wide does, 44 times; with no
    /// `Handover`, 22 of the Denoise's 30, up to 1613.
    #[test]
    fn a_step_between_two_presets_does_not_tick() {
        for law in LAWS {
            law.steps_without_a_tick();
        }
    }

    /// **And a step from one engine of the Denoise to another leaves no hole**:
    /// the Studio is 21 ms late, the Bank 3 or not at all, and each empties
    /// itself as it is chosen. From every preset to every other a held note is
    /// there in every 5 ms of the way, and 60 ms on it is what the preset plays
    /// that has stood there all along.
    ///
    /// Undone (no `Handover`), Between Words to Hiss Light is at -120 dBFS.
    #[test]
    fn a_step_between_two_denoisers_leaves_no_hole() {
        let spec = spec_for(DENOISE_PATH).expect("it");
        let note = |at: usize| 0.2 * (std::f32::consts::TAU * 220.0 * (at % 4_800) as f32 / RATE).sin();
        let run = |was: &[f32], is: &[f32]| {
            let mut unit = spec.create(RATE, was);
            let mut heard = Vec::new();
            for n in 0..80 {
                if n == 40 {
                    spec.params.iter().zip(is).for_each(|(p, v)| unit.set_param(p.id, *v));
                }
                let ch: Vec<f32> = (0..BLOCK).map(|f| note(n * BLOCK + f)).collect();
                let mut out = vec![vec![0.0_f32; BLOCK]; 2];
                unit.process(&[ch.clone(), ch], BLOCK, &mut out);
                heard.extend_from_slice(&out[0]);
            }
            heard
        };
        for from in DENOISE.presets {
            for to in DENOISE.presets.iter().filter(|p| p.name != from.name) {
                let (was, is) = (at(&DENOISE_LAW, from.name), at(&DENOISE_LAW, to.name));
                let (steps, stands) = (run(&was, &is), run(&is, &is));
                let after = 40 * BLOCK;
                let quiet = steps[after..after + 2_880].chunks_exact(240).map(rms).fold(f32::MAX, f32::min);
                assert!(quiet > rms(&stands[after..]) - 6.0, "{} to {}: {quiet:.0} dBFS on the way", from.name, to.name);
                let off = steps[after + 2_880..].iter().zip(&stands[after + 2_880..]).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                assert!(off < 1.0e-3, "{} to {}: it is {off} off where it was going", from.name, to.name);
            }
        }
    }

    /// The listening files, and the table of them. `WAVS` names the folder.
    #[test]
    #[ignore = "a tool: it writes WAVs, and holds nothing"]
    fn write_the_first_six_sets_out() {
        let dir = std::env::var("WAVS").expect("WAVS names a folder");
        let only = std::env::var("ONLY").unwrap_or_default();
        for law in LAWS.iter().filter(|l| l.shelf.path.contains(&only)) {
            law.write_out(std::path::Path::new(&dir));
        }
    }

    // ── what the lines promise ──────────────────────────────────────────────

    /// The values of one preset, by name.
    fn at(law: &Law, name: &str) -> Vec<f32> {
        law.values(name)
    }

    /// One preset on one take.
    fn on(law: &Law, name: &str, take: Take) -> Heard {
        hear(law.shelf.path, &at(law, name), take.dry(), 0.5)
    }

    fn rms(x: &[f32]) -> f32 {
        10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).max(1e-12).log10()
    }

    /// **The EQs' curves are what their names say**, in dB at the tones that
    /// matter to each, and the band shapes the table spells as numbers are the
    /// ones the panel prints.
    ///
    /// Seen to fail with Mud Out's one band out: +0.0 dB at 320 Hz.
    #[test]
    fn the_eqs_draw_what_their_names_say() {
        let place = |hz: f32| ((hz / 20.0).log10() * 10.0).round() as usize;
        let read = |name: &str, hz: f32| curve(&at(&EQ_LAW, name))[place(hz)];
        for (kind, word) in
            [(BELL, "bell"), (LOW_SHELF, "low shelf"), (HIGH_SHELF, "high shelf"), (HIGH_PASS, "high-pass"), (LOW_PASS, "low-pass")]
        {
            assert_eq!(describe(EQ_PATH, 1, kind, &[]), word);
        }
        let held = |what: &str, got: f32, low: f32, high: f32| {
            println!("{what}: {got:+.1} dB");
            assert!((low..=high).contains(&got), "{what}: {got:+.1} dB, and it says {low} to {high}");
        };
        held("Vocal Clear at 32 Hz", read("Vocal Clear", 32.0), -60.0, -12.0);
        held("Vocal Clear at 320 Hz", read("Vocal Clear", 320.0), -4.0, -1.5);
        held("Vocal Clear at 12.5 kHz", read("Vocal Clear", 12_500.0), 1.5, 5.0);
        held("Bass Room at 63 Hz", read("Bass Room", 63.0), -6.0, -2.0);
        held("Bass Room at 1 kHz", read("Bass Room", 1000.0), 2.0, 5.0);
        held("Guitar Seat at 40 Hz", read("Guitar Seat", 40.0), -60.0, -12.0);
        held("Guitar Seat at 16 kHz", read("Guitar Seat", 16_000.0), -60.0, -10.0);
        held("Mud Out at 320 Hz", read("Mud Out", 320.0), -6.0, -3.0);
        held("Mud Out at 5 kHz", read("Mud Out", 5000.0), -0.5, 0.5);
        held("Telephone at 100 Hz", read("Telephone", 100.0), -80.0, -20.0);
        held("Telephone at 1.6 kHz", read("Telephone", 1600.0), 0.0, 12.0);
        held("Telephone at 10 kHz", read("Telephone", 10_000.0), -80.0, -20.0);
        held("Brighter Tilt at 40 Hz", read("Brighter Tilt", 40.0), -2.5, -1.0);
        held("Brighter Tilt at 1 kHz", read("Brighter Tilt", 1000.0), -0.4, 0.4);
        held("Brighter Tilt at 16 kHz", read("Brighter Tilt", 16_000.0), 1.0, 2.5);
    }

    /// **The Imagers move the sides and never the middle.** Folded to one
    /// loudspeaker every one of them is the take that went in, to 0.1 dB of
    /// one gain; Lows in the Middle takes 8 dB and more off the side under
    /// 90 Hz and leaves it where it was from 700 up; one microphone comes out wide; and Mono Check has no
    /// side at all.
    ///
    /// Seen to fail with Lows in the Middle's filter off: as wide as before.
    #[test]
    fn the_imagers_move_the_sides_and_leave_the_middle() {
        for (name, take) in IMAGER_LAW.parts {
            let (dry, h) = (take.dry(), on(&IMAGER_LAW, name, *take));
            let (was, is) = (mono(dry), mono(&h.wet[..dry.len()]));
            let gain = was.iter().zip(&is).map(|(a, b)| a * b).sum::<f32>() / was.iter().map(|a| a * a).sum::<f32>();
            let off: Vec<f32> = was.iter().zip(&is).map(|(a, b)| b - gain * a).collect();
            println!("{name}: sides {:?} from {:?}, folded {:.1} dB off", sides(&h.wet), sides(dry), rms(&off) - rms(&is));
            assert!(rms(&off) - rms(&is) < -60.0, "{name}: folded to one loudspeaker it is not what went in");
        }
        let plain = sides(Take::Mix.dry());
        let lows = sides(&on(&IMAGER_LAW, "Lows in the Middle", Take::Mix).wet);
        assert!(lows[0] < plain[0] - 8.0, "the lows are still {:.1} dB wide", lows[0]);
        assert!((lows[2] - plain[2]).abs() < 0.3, "over them it moved from {:.1} to {:.1}", plain[2], lows[2]);
        let wide = sides(&on(&IMAGER_LAW, "Gentle Mix Width", Take::Mix).wet)[2] - plain[2];
        assert!((1.0..2.5).contains(&wide), "a mix is {wide:.1} dB wider");
        let pad = sides(&on(&IMAGER_LAW, "Wide Pad", Take::Pad).wet)[2] - sides(Take::Pad.dry())[2];
        assert!((2.5..5.0).contains(&pad), "a pad is {pad:.1} dB wider");
        assert!(width(Take::Voice.dry()) < -90.0, "the voice was not one microphone");
        let voice = width(&on(&IMAGER_LAW, "One Microphone Wide", Take::Voice).wet);
        assert!((-12.0..-3.0).contains(&voice), "one microphone is {voice:.1} dB wide");
        assert!(width(&on(&IMAGER_LAW, "Mono Check", Take::Pad).wet) < -90.0, "a side is left");
    }

    /// How unsteadily a machine runs: the pitch of a 1 kHz tone through it,
    /// every 20 ms, as the RMS of its straying, per cent.
    fn sway(values: &[f32]) -> f32 {
        let tone: Vec<f32> = (0..(8.0 * RATE) as usize)
            .flat_map(|i| {
                let v = 0.1 * (std::f32::consts::TAU * 1000.0 * i as f32 / RATE).sin();
                [v, v]
            })
            .collect();
        let x: Vec<f32> = hear(TAPE_PATH, values, &tone, 0.0).wet.iter().step_by(2).skip(RATE as usize).copied().collect();
        // Where it crosses nothing on the way up, between the samples.
        let up: Vec<f64> = x
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
            .map(|(i, w)| i as f64 + f64::from(w[0] / (w[0] - w[1])))
            .collect();
        let hz: Vec<f64> = up.windows(21).step_by(20).map(|w| 20.0 * f64::from(RATE) / (w[20] - w[0])).collect();
        let mean = hz.iter().sum::<f64>() / hz.len() as f64;
        (100.0 * (hz.iter().map(|v| (v / mean - 1.0).powi(2)).sum::<f64>() / hz.len() as f64).sqrt()) as f32
    }

    /// **The tapes do what they are called after.** Clean Transfer is nearest
    /// the dry mix and the steadiest, and leaves nothing behind when the music
    /// stops; the crushed drums lose their peaks and not their level; the
    /// warped one sways plainly and keeps its top, which the tired one does
    /// not.
    ///
    /// Seen to fail with a fresh machine's hiss on Clean Transfer: -64 dBFS.
    #[test]
    fn the_tapes_do_what_they_are_called_after() {
        let steady: Vec<(&str, f32)> = TAPE_LAW.parts.iter().map(|(n, _)| (*n, sway(&at(&TAPE_LAW, n)))).collect();
        println!("sway, per cent: {steady:?}");
        let sways = |name: &str| steady.iter().find(|(n, _)| *n == name).expect("it").1;
        assert!(steady.iter().all(|(n, s)| *n == "Clean Transfer" || *s > sways("Clean Transfer")), "{steady:?}");
        assert!(sways("Warped Keys") > 0.4, "{steady:?}");
        assert!(sways("Mix Glue") < 0.05 && sways("Warm 30") < 0.05, "a mix that sways: {steady:?}");

        let clean = on(&TAPE_LAW, "Clean Transfer", Take::Mix);
        let quiet = db(crate::audition::peak(&clean.wet[clean.ended * 2 + beat(0.5)..]));
        assert!(quiet < -90.0, "the clean machine hisses at {quiet:.1} dBFS");

        let drums = Take::Drums.dry();
        let crushed = on(&TAPE_LAW, "Drum Crush", Take::Drums);
        let less = crest(&crushed.wet[..drums.len()]) - crest(drums);
        println!("Drum Crush: peaks {less:+.1} dB against its loudness");
        assert!(less < -1.5, "the strokes are not rounded: {less:+.1} dB");

        let top = |name: &str| {
            let (dry, h) = (Take::Mix.dry(), on(&TAPE_LAW, name, Take::Mix));
            octaves(&h.wet[..dry.len()])[8] - octaves(dry)[8]
        };
        println!("8 kHz: Warped Keys {:+.1}, Tired Cassette {:+.1}", top("Warped Keys"), top("Tired Cassette"));
        assert!(top("Tired Cassette") < -8.0 && top("Warped Keys") > -5.0);
    }

    /// **The compressors do their jobs**, each on the take it is for: the soft
    /// half of the line comes nearer the loud one, the bass notes nearer each
    /// other, the drum strokes stand out further, the smash fills the room
    /// between them, the catcher leaves everything but the peaks alone, and
    /// the glue takes two to four dB and does not hear the bass drum.
    ///
    /// Seen to fail with Peak Catcher 2 dB lower: it is on the soft half too.
    #[test]
    fn the_compressors_do_their_jobs() {
        let halves = |x: &[f32]| rms(&x[beat(4.0)..beat(6.0)]) - rms(&x[beat(0.5)..beat(3.5)]);
        let voice = Take::Voice.dry();
        let level = on(&COMP_LAW, "Vocal Level", Take::Voice);
        println!("Vocal Level: loud over soft {:.1} dB, was {:.1}", halves(&level.wet), halves(voice));
        assert!(halves(&level.wet) < halves(voice) - 3.0, "the soft words are no nearer");

        // Each stroke's own level, by the tempo the bass is played at.
        let notes = |x: &[f32]| {
            let at = |b: f32| (b * 60.0 / 106.0 * RATE) as usize * 2;
            let l: Vec<f32> = (0..4)
                .flat_map(|bar| [0.0, 0.75, 1.0, 1.5, 1.75].map(|b| bar as f32 * 2.0 + b))
                .map(|b| rms(&x[at(b + 0.04)..at(b + 0.2)]))
                .collect();
            let mean = l.iter().sum::<f32>() / l.len() as f32;
            (l.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / l.len() as f32).sqrt()
        };
        let bass = on(&COMP_LAW, "Bass Even", Take::Bass);
        println!("Bass Even: notes {:.2} dB apart, were {:.2}", notes(&bass.wet), notes(Take::Bass.dry()));
        assert!(notes(&bass.wet) < 0.6 * notes(Take::Bass.dry()), "the notes are no nearer");

        let drums = Take::Drums.dry();
        let stands = |name: &str| crest(&on(&COMP_LAW, name, Take::Drums).wet[..drums.len()]) - crest(drums);
        let between = |name: &str| nearer(&on(&COMP_LAW, name, Take::Drums).wet, drums);
        println!("peaks over loudness: Drum Snap {:+.1}", stands("Drum Snap"));
        println!("between the strokes: Parallel Smash {:+.1}, Drum Snap {:+.1}", between("Parallel Smash"), between("Drum Snap"));
        assert!(stands("Drum Snap") > 1.0, "the stroke does not stand out");
        assert!(between("Parallel Smash") > 6.0, "nothing came up between the strokes");

        let caught = on(&COMP_LAW, "Peak Catcher", Take::Voice);
        let soft = &caught.down[beat(0.5) / 2 / BLOCK..beat(3.5) / 2 / BLOCK];
        let most = |x: &[f32]| x.iter().fold(0.0_f32, |m, v| m.max(*v));
        println!("Peak Catcher: {:.1} dB on the soft half, {:.1} at most", most(soft), most(&caught.down));
        assert!(most(soft) < 0.5 && most(&caught.down) > 2.0, "it is not the peaks it catches");

        let glue = on(&COMP_LAW, "Bus Glue", Take::Mix);
        let mut hears = at(&COMP_LAW, "Bus Glue");
        *hears.last_mut().expect("its key filter") = 0.0;
        let hears = hear(COMP_PATH, &hears, Take::Mix.dry(), 0.0);
        let mean = |h: &Heard| h.down.iter().take(h.ended / BLOCK).sum::<f32>() / (h.ended / BLOCK) as f32;
        println!("Bus Glue: {:.1} dB at most, {:.2} on average, {:.2} if it heard the bass drum", most(&glue.down), mean(&glue), mean(&hears));
        assert!((2.0..=4.5).contains(&most(&glue.down)), "it takes {:.1} dB", most(&glue.down));
        assert!(mean(&hears) > mean(&glue) + 0.2, "it hears the bass drum");
    }

    /// **The denoisers take what their lines say off the room and leave the
    /// voice**, once they have learned it; none ships with Learn up or with a
    /// learned level; and the one for recording is not late by a sample.
    ///
    /// Seen to fail with While Recording's look-ahead on: 144 samples late.
    #[test]
    fn the_denoisers_quiet_the_room_and_leave_the_voice() {
        let dry = Take::Noisy.dry();
        for (name, asked) in
            [("Hiss Light", 8.0), ("Room Quiet", 14.0), ("Hum and Buzz", 20.0), ("Between Words", 17.0), ("While Recording", 10.0)]
        {
            let h = on(&DENOISE_LAW, name, Take::Noisy);
            let (gap, sung) = (beat(11.0)..beat(11.95), beat(4.0)..beat(6.0));
            let (room, voice) =
                (rms(&h.wet[gap.clone()]) - rms(&dry[gap]), rms(&h.wet[sung.clone()]) - rms(&dry[sung]));
            println!("{name}: the room {room:+.1} dB where it says {asked}, {:?}, the voice {voice:+.1}", left_of_the_room(&h));
            assert!((-asked - 3.0..=-asked + 3.0).contains(&room), "{name}: the room went {room:+.1} dB");
            assert!(voice.abs() < 1.5, "{name}: the voice went {voice:+.1} dB");
        }
        for s in DENOISE.sounds() {
            assert!(s.state.is_empty(), "{} ships somebody's noise", s.name);
            assert!(s.values.iter().any(|(k, v)| k == "learn" && *v == 0.0), "{} arrives listening", s.name);
            assert!(s.about.contains("Learn"), "{} does not say what it needs", s.name);
        }
        let unit = spec_for(DENOISE_PATH).expect("it").create(RATE, &at(&DENOISE_LAW, "While Recording"));
        assert_eq!(unit.latency(), 0, "a track being recorded would be late");
        assert_eq!(describe(DENOISE_PATH, 6, STUDIO_FRAME, &[]), "Spectral Studio");
    }

    /// **The drives go from the least there is to all of it**, by how much of a
    /// guitar's chord comes back as notes nobody played; and Edge is cleaner
    /// under a softer hand, as its line says.
    ///
    /// Seen to fail with Edge's drive at 0.7: dirtier than Lead.
    #[test]
    fn the_drives_go_from_the_least_to_all_of_it() {
        let dirt = |name: &str, strum: f32| {
            let chord: Vec<f32> = still_chord().iter().map(|v| v * strum).collect();
            100.0 * stray(&hear(DRIVE_PATH, &at(&DRIVE_LAW, name), &chord, 0.0).wet[..chord.len()])
        };
        let all: Vec<(&str, f32)> = ["Push the Amp", "Edge", "Lead", "Lopsided Fuzz"].map(|n| (n, dirt(n, 1.0))).to_vec();
        println!("dirt, per cent: {all:?}, Bass Grit {:.1}", dirt("Bass Grit", 1.0));
        assert!(all.windows(2).all(|w| w[0].1 < w[1].1), "out of order: {all:?}");
        let soft = dirt("Edge", 0.1);
        println!("Edge, played 20 dB softer: {soft:.1}");
        assert!(soft < 0.5 * all[1].1, "it is as dirty under a soft hand: {soft:.1}");
    }
}
