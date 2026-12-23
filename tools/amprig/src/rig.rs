//! A preset as a chain of units: the pedals that are on, in the order the
//! signal meets them, and the amp behind them.

use crate::audition::{BLOCK, RATE};
use crate::units::amp::{Amp, AmpParams};
use crate::units::amp_presets::{Factory, AT_REST};
use crate::units::chorus::{Chorus, ChorusParams};
use crate::units::comp::{Comp, CompParams};
use crate::units::drive::{Drive, DriveParams};
use crate::units::echo::{Echo, EchoParams};
use crate::units::plate::{Plate, PlateParams};
use crate::units::trem::{Trem, TremParams};
use crate::units::wah::{Wah, WahParams};

/// The seven places, by the word a candidate file uses.
pub const PEDALS: [&str; 7] = ["comp", "wah", "drive", "chorus", "trem", "echo", "plate"];

/// A preset, shipped or a candidate: only what is not at rest.
#[derive(Clone, Default)]
pub struct Tone {
    pub name: String,
    /// It came out of a candidate file and not out of the app.
    pub candidate: bool,
    pub category: String,
    pub about: String,
    /// The part it is for, as `audition::AMP_PARTS` has it.
    pub part: Option<(crate::audition::Phrase, crate::audition::Pickup)>,
    pub amp: Vec<(String, f32)>,
    /// `None` is a pedal that is switched off.
    pub board: [Option<Vec<(String, f32)>>; 7],
}

impl Tone {
    pub fn shipped(f: &Factory) -> Self {
        let own = |set: &[(&str, f32)]| set.iter().map(|(s, v)| ((*s).to_owned(), *v)).collect::<Vec<_>>();
        Self {
            name: f.name.to_owned(),
            category: f.category.to_owned(),
            about: f.about.to_owned(),
            amp: own(f.amp),
            board: std::array::from_fn(|i| f.board[i].on.then(|| own(f.board[i].set))),
            ..Self::default()
        }
    }

    /// Where a knob of the amp stands.
    pub fn amp_at(&self, knob: &str) -> f32 {
        let rest = || AT_REST.iter().find(|(s, _)| *s == knob).map(|(_, v)| *v);
        self.amp.iter().find(|(s, _)| s == knob).map(|(_, v)| *v).or_else(rest).expect("a knob of the amp")
    }
}

/// One unit and where its dials stand.
enum Unit {
    Comp(Comp, CompParams),
    Wah(Wah, WahParams),
    Drive(Drive, DriveParams),
    Chorus(Chorus, ChorusParams),
    Trem(Trem, TremParams),
    Echo(Box<Echo>, EchoParams),
    Plate(Box<Plate>, PlateParams),
    Amp(Box<Amp>, AmpParams),
}

/// Writes the named dials into a unit's parameters. A name that is not there
/// stops the run: a candidate with a slip of the pen must not be measured.
macro_rules! dials {
    ($who:expr, $set:expr, $start:expr, $($knob:ident),+) => {{
        let mut p = $start;
        for (symbol, v) in $set {
            assert!((0.0..=1.0).contains(v), "{}: {symbol} = {v} is off the dial", $who);
            match symbol.as_str() {
                $(stringify!($knob) => p.$knob = *v,)+
                _ => panic!("{} has no knob called {symbol}", $who),
            }
        }
        p
    }};
}

/// The chain. `still` leaves out what sways and what rings on, as the test of
/// how clean an amp stays does.
fn chain(t: &Tone, still: bool) -> Vec<Unit> {
    let mut out = Vec::new();
    for (i, set) in t.board.iter().enumerate() {
        let Some(set) = set.as_deref().filter(|_| !(still && i > 2)) else { continue };
        let who = format!("{}: the {}", t.name, PEDALS[i]);
        out.push(match i {
            0 => Unit::Comp(Comp::new(RATE), dials!(who, set, CompParams::default(), threshold, ratio, attack, release, makeup, mix, key_hpf)),
            1 => Unit::Wah(Wah::new(RATE), dials!(who, set, WahParams::default(), sens, base, q, mix)),
            2 => Unit::Drive(Drive::new(RATE), dials!(who, set, DriveParams::default(), drive, tone, level, symmetry)),
            3 => Unit::Chorus(Chorus::new(RATE), dials!(who, set, ChorusParams::default(), rate, depth, width, tone, mix)),
            4 => Unit::Trem(Trem::new(RATE), dials!(who, set, TremParams::default(), speed, depth, stereo)),
            5 => Unit::Echo(Box::new(Echo::new(RATE)), dials!(who, set, EchoParams::default(), time, feedback, tone, mix)),
            _ => Unit::Plate(Box::new(Plate::new(RATE)), dials!(who, set, PlateParams::default(), decay, predelay, width, mix)),
        });
    }
    // The panel at rest, then the preset's own over it. The switch and the
    // depth are one number to the amp, as `builtin_fx::AmpUnit` has it.
    let mut set: Vec<(String, f32)> = AT_REST.iter().map(|(s, _)| ((*s).to_owned(), t.amp_at(s))).collect();
    for (s, _) in &t.amp {
        assert!(set.iter().any(|(k, _)| k == s), "{}: the amp has no knob called {s}", t.name);
    }
    if t.amp_at("vib_on") < 0.5 || still {
        set.iter_mut().find(|(s, _)| s == "vib_depth").expect("it").1 = 0.0;
    }
    if still {
        set.iter_mut().find(|(s, _)| s == "reverb").expect("it").1 = 0.0;
    }
    set.retain(|(s, _)| s != "vib_on");
    let who = format!("{}: the amp", t.name);
    let p = dials!(
        who, &set, AmpParams::default(), bright, volume, treble, middle, bass, vib_speed, vib_depth, vib_stereo, reverb, cab,
        mic_pos, mic_dist, output
    );
    out.push(Unit::Amp(Box::new(Amp::new(RATE)), p));
    out
}

/// A phrase through a preset, interleaved stereo.
pub fn play(t: &Tone, dry: &[f32], still: bool) -> Vec<f32> {
    let mut chain = chain(t, still);
    let mut out = dry.to_vec();
    for buf in out.chunks_mut(BLOCK * 2) {
        let n = buf.len() / 2;
        for unit in &mut chain {
            match unit {
                Unit::Comp(k, p) => k.process(buf, n, 2, p, None),
                Unit::Wah(k, p) => k.process(buf, n, 2, p),
                Unit::Drive(k, p) => k.process(buf, n, 2, p),
                Unit::Chorus(k, p) => k.process(buf, n, 2, p),
                Unit::Trem(k, p) => k.process(buf, n, 2, p),
                Unit::Echo(k, p) => k.process(buf, n, 2, p),
                Unit::Plate(k, p) => k.process(buf, n, 2, p),
                Unit::Amp(k, p) => k.process(buf, n, 2, p),
            }
        }
    }
    out
}

/// Where a preset's wah stands while something sounds, Hz: the tenth, the
/// half and the ninetieth hundredth of it, a millisecond at a time, as the
/// tests of the presets that have one read it.
pub fn corner(t: &Tone, dry: &[f32]) -> Option<[f32; 3]> {
    t.board[1].as_ref()?;
    let (mut hz, mut shut) = (Vec::new(), None);
    let mut chain = chain(t, false);
    let mut out = dry.to_vec();
    for buf in out.chunks_exact_mut(48 * 2) {
        for unit in &mut chain {
            match unit {
                Unit::Comp(k, p) => k.process(buf, 48, 2, p, None),
                Unit::Wah(k, p) => {
                    let rest = *shut.get_or_insert_with(|| k.corner_hz(p));
                    k.process(buf, 48, 2, p);
                    hz.extend(Some(k.corner_hz(p)).filter(|v| *v > rest * 1.05));
                    break;
                }
                _ => {}
            }
        }
    }
    hz.sort_by(f32::total_cmp);
    (!hz.is_empty()).then(|| [1, 5, 9].map(|tenth| hz[hz.len() * tenth / 10]))
}
