//! **The factory presets of every unit that ships some, and how they reach
//! the unit's folder.**
//!
//! A unit's sounds are written in the source, beside the unit, in the words
//! of its own panel (`keys::presets`, `analog::presets`,
//! `units::amp_presets`, `units::phaser_presets`, `units::verb_presets`, and
//! `units::unit_presets_a` and `_b` for the effects with a handful each). This
//! is the one place that turns them into what a preset is everywhere else: an
//! ordinary `.tangentpreset` file with every knob in it, a `factory` line so a
//! reader can tell it from the user's own, and the `about` line the menu shows.
//! Once it has landed it is the user's, to rename, delete or save over.
//!
//! **Once each, by name.** The folder's ledger (`shipped::Ledger`) holds what
//! it has been handed, so a preset an update adds arrives in a folder that
//! has been there for months, and one that was deleted stays deleted. Asked
//! for each time a unit's list is (`desktop::push_preset_rows`), and when
//! nothing is owed that is one small file read.
//!
//! **Adding a unit is adding a [`Table`]** to [`TABLES`].

use std::path::Path;

/// The one time a preset already in a folder is written again.
mod renew;
#[cfg(test)]
pub(crate) use renew::as_it_was;

use crate::units::unit_presets::CATEGORIES as BY_PLACE;
use crate::units::{unit_presets_a as first_six, unit_presets_b as second_six};
use tangent_ui::preset::{
    board_key, keys_sound, keys_unit, keys_values, BoardSeat, Preset, CATEGORY_LINE, PRESET_EXT, PRESET_VERSION,
};

/// One preset as it ships.
pub struct Sound {
    /// The unit identity the file carries, which is whose list it is on.
    pub unit: String,
    pub name: &'static str,
    /// The group its menu shows it in, one of its table's
    /// ([`Table::categories`]).
    pub category: &'static str,
    /// The line that says what it is.
    pub about: &'static str,
    /// Every knob, by the symbol the unit's presets spell it with.
    pub values: Vec<(String, f64)>,
    /// What it holds that is not a knob of its own, as [`Preset::state`]
    /// does: the pedals in front of the amp. Neither keyboard has any.
    pub state: Vec<(String, String)>,
    /// Whether it is the one a fresh unit opens on ([`Table::start`]).
    pub start: bool,
}

/// **The line in a preset's file that says a fresh unit opens on it**, which
/// is what puts it at the top of its menu (`desktop::presets_in`), by that
/// line and not by its name, so it is there under a name of the user's too.
pub const START_LINE: &str = "start";

impl Sound {
    fn file(&self) -> String {
        file_of(self.name)
    }

    fn preset(&self) -> Preset {
        let mut extra = serde_json::Map::new();
        extra.insert("factory".to_owned(), true.into());
        extra.insert("about".to_owned(), self.about.into());
        extra.insert(CATEGORY_LINE.to_owned(), self.category.into());
        if self.start {
            extra.insert(START_LINE.to_owned(), true.into());
        }
        Preset {
            version: PRESET_VERSION,
            unit: self.unit.clone(),
            name: self.name.to_owned(),
            values: self.values.clone(),
            state: self.state.clone(),
            extra,
        }
    }
}

/// The file a factory preset lands as. The names are chosen so that they
/// are their own stems (a test holds them to it).
fn file_of(name: &str) -> String {
    format!("{name}.{PRESET_EXT}")
}

/// One folder's worth of factory presets.
pub struct Table {
    /// Whether a unit's presets live in this table's folder.
    owns: fn(&str) -> bool,
    /// **What a folder with no stamp is taken to have had already**, by name.
    /// Only for a unit that shipped presets before the stamp was kept.
    before_the_stamp: &'static [&'static str],
    /// **The preset a fresh unit opens on**, by name, for a unit that has one.
    ///
    /// It has to BE the unit's defaults, every knob of it, and that is the
    /// whole of how a unit starts on it: a bay opens on its defaults wherever
    /// it came from, with nothing loaded and nothing for an undo to know
    /// about. What naming it here buys is the rest: the top of the menu, its
    /// name on the strip while the panel stands on it
    /// (`TangentApp::preset_standing`), and an Init that goes back to it,
    /// whatever has become of the file. A test holds every start to its
    /// unit's defaults and to the first place in its table.
    start: Option<&'static str>,
    /// **The categories its menu has, in the order it has them.** The order
    /// is the unit's and not the alphabet's. One that only a file names comes
    /// after these, by name (`desktop::presets_in`). A test holds every sound
    /// to one of them.
    categories: &'static [&'static str],
    sounds: fn() -> Vec<Sound>,
}

/// The table of an effect with a handful of presets: it shipped none before
/// these, so a folder with no stamp in it is owed all of them, and a fresh one
/// opens on its own defaults and on none of them.
const fn small(owns: fn(&str) -> bool, sounds: fn() -> Vec<Sound>) -> Table {
    Table { owns, before_the_stamp: &[], start: None, categories: &BY_PLACE, sounds }
}

pub const TABLES: &[Table] = &[
    // The ten Keys sounds keep one drawer, so any of them brings the whole
    // set: the drawer is filled once, not a sound at a time.
    Table {
        owns: |unit| keys_sound(unit).is_some(),
        before_the_stamp: &[],
        start: None,
        categories: &crate::keys::presets::CATEGORIES,
        sounds: keys_sounds,
    },
    Table {
        owns: |unit| unit == crate::builtin_fx::ANALOG_PATH,
        before_the_stamp: &crate::analog::presets::BEFORE_THE_STAMP,
        start: None,
        categories: &crate::analog::presets::CATEGORIES,
        sounds: analog_sounds,
    },
    // The effects with a handful each: a fresh EQ is flat and a fresh Echo
    // stands where it always has, whatever presets lie beside it.
    small(|unit| unit == first_six::EQ.path, || first_six::EQ.sounds()),
    small(|unit| unit == first_six::IMAGER.path, || first_six::IMAGER.sounds()),
    small(|unit| unit == first_six::TAPE.path, || first_six::TAPE.sounds()),
    small(|unit| unit == first_six::COMP.path, || first_six::COMP.sounds()),
    small(|unit| unit == first_six::DENOISE.path, || first_six::DENOISE.sounds()),
    small(|unit| unit == first_six::DRIVE.path, || first_six::DRIVE.sounds()),
    small(|unit| unit == second_six::TREM.path, || second_six::TREM.sounds()),
    small(|unit| unit == second_six::CHORUS.path, || second_six::CHORUS.sounds()),
    small(|unit| unit == second_six::ECHO.path, || second_six::ECHO.sounds()),
    small(|unit| unit == second_six::PLATE.path, || second_six::PLATE.sounds()),
    small(|unit| unit == second_six::WAH.path, || second_six::WAH.sounds()),
    small(|unit| unit == second_six::BITCRUSH.path, || second_six::BITCRUSH.sounds()),
    // The amp shipped none before these, so a folder with no stamp in it is
    // the user's own saves and is owed all of them.
    Table {
        owns: |unit| unit == crate::builtin_fx::AMP_PATH,
        before_the_stamp: &[],
        start: Some(crate::units::amp_presets::START),
        categories: &crate::units::amp_presets::CATEGORIES,
        sounds: amp_sounds,
    },
    Table {
        owns: |unit| unit == crate::builtin_fx::PHASER_PATH,
        before_the_stamp: &[],
        start: Some(crate::units::phaser_presets::START),
        categories: &crate::units::phaser_presets::CATEGORIES,
        sounds: phaser_sounds,
    },
    // The panel's own seven keys, in their order.
    Table {
        owns: |unit| unit == crate::builtin_fx::VERB_PATH,
        before_the_stamp: &[],
        start: Some(crate::units::verb_presets::START),
        categories: &crate::units::verb::KIND_LABELS,
        sounds: verb_sounds,
    },
];

/// The preset a fresh `unit` opens on, as its file ships, or nothing for a
/// unit that has none.
pub(crate) fn start(unit: &str) -> Option<Preset> {
    let table = TABLES.iter().find(|t| (t.owns)(unit) && t.start.is_some())?;
    (table.sounds)().iter().find(|s| s.start).map(Sound::preset)
}

/// **The categories of one unit's menu, and which of them each preset is
/// in**: read off the table once a scan, for every file of the folder.
#[derive(Default)]
pub(crate) struct Shelf {
    order: &'static [&'static str],
    /// `(name, category)` of what ships for the unit.
    ships: Vec<(&'static str, &'static str)>,
}

impl Shelf {
    pub(crate) fn of(unit: &str) -> Self {
        let Some(table) = TABLES.iter().find(|t| (t.owns)(unit)) else {
            return Self::default();
        };
        let ships = (table.sounds)().iter().filter(|s| s.unit == unit).map(|s| (s.name, s.category)).collect();
        Self { order: table.categories, ships }
    }

    /// **The category of the preset at `path`**: what its file says, and the
    /// table's for one of the build's own that says nothing.
    ///
    /// Everybody's folder holds such files. A preset is handed over once and
    /// is never written again, so those that arrived before there were
    /// categories have no such line and will not get one. Which one it is goes
    /// by the name in the menu, or, for one that still says it is a factory
    /// preset, by the file's when it was given another name. Empty when
    /// neither knows, which is the user's own group.
    pub(crate) fn category(&self, path: &Path, p: &Preset) -> String {
        let said = p.category();
        if !said.is_empty() {
            // Written by hand in other letters, it is still the unit's own.
            return self.order.iter().find(|c| c.eq_ignore_ascii_case(&said)).map_or(said, |c| (*c).to_owned());
        }
        let ours = |name: &str| self.ships.iter().find(|(n, _)| *n == name).map(|(_, c)| (*c).to_owned());
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let name = if p.name.trim().is_empty() { stem } else { p.name.trim() };
        let factory = p.extra.get("factory") == Some(&true.into());
        ours(name).or_else(|| ours(stem).filter(|_| factory)).unwrap_or_default()
    }

    /// Where `category` stands in the menu: the unit's own in the unit's
    /// order, then any other by name, then none.
    pub(crate) fn place(&self, category: &str) -> (usize, String) {
        let none = category.is_empty();
        let known = self.order.iter().position(|c| *c == category);
        let at = known.unwrap_or(self.order.len() + usize::from(none));
        (at, if known.is_some() { String::new() } else { category.to_lowercase() })
    }
}

/// Everything that ships, for whichever unit.
#[cfg(test)]
pub(crate) fn everything() -> Vec<Sound> {
    TABLES.iter().flat_map(|t| (t.sounds)()).collect()
}

fn keys_sounds() -> Vec<Sound> {
    crate::keys::presets::FACTORY
        .iter()
        .map(|f| Sound {
            unit: keys_unit(f.slot()),
            name: f.name,
            category: f.category,
            about: f.about,
            values: keys_values(&f.knobs()),
            state: Vec::new(),
            start: false,
        })
        .collect()
}

fn analog_sounds() -> Vec<Sound> {
    crate::analog::presets::FACTORY
        .iter()
        .map(|f| Sound {
            unit: crate::builtin_fx::ANALOG_PATH.to_owned(),
            name: f.name,
            category: f.category,
            about: f.about,
            values: f.values().into_iter().map(|(s, v)| (s.to_owned(), f64::from(v))).collect(),
            state: Vec::new(),
            start: false,
        })
        .collect()
}

fn phaser_sounds() -> Vec<Sound> {
    let spec = crate::builtin_fx::spec_for(crate::builtin_fx::PHASER_PATH).map_or(&[][..], |spec| spec.params);
    crate::units::phaser_presets::FACTORY
        .iter()
        .map(|f| {
            let d = &f.dials;
            let dials = [d.rate, d.depth, d.feedback, d.stages, d.stereo, d.mix];
            Sound {
                unit: crate::builtin_fx::PHASER_PATH.to_owned(),
                name: f.name,
                category: f.category,
                about: f.about,
                values: spec.iter().zip(dials).map(|(p, v)| (p.symbol.to_owned(), f64::from(v))).collect(),
                state: Vec::new(),
                start: f.name == crate::units::phaser_presets::START,
            }
        })
        .collect()
}

/// The amp's, with the board in front of each. Every knob of the amp and of
/// every pedal is written, the ones at rest too: a preset is what it was the
/// day it shipped, whatever a later build makes a knob's default. A pedal's
/// knob at rest is at its default and the amp's is where `AT_REST` has it,
/// because the amp's defaults are the first of these.
pub(crate) fn amp_sounds() -> Vec<Sound> {
    use crate::units::amp_presets::{at_rest, START};
    let whole = |path: &str, set: &[(&str, f32)]| -> Vec<(String, f32)> {
        let params = crate::builtin_fx::spec_for(path).map_or(&[][..], |spec| spec.params);
        let amps = path == crate::builtin_fx::AMP_PATH;
        let rest = |p: &crate::builtin_fx::ParamSpec| at_rest(p.symbol).filter(|_| amps).unwrap_or(p.default);
        params
            .iter()
            .map(|p| (p.symbol.to_owned(), set.iter().find(|(s, _)| *s == p.symbol).map_or_else(|| rest(p), |(_, v)| *v)))
            .collect()
    };
    crate::units::amp_presets::FACTORY
        .iter()
        .map(|f| Sound {
            unit: crate::builtin_fx::AMP_PATH.to_owned(),
            name: f.name,
            category: f.category,
            about: f.about,
            values: whole(crate::builtin_fx::AMP_PATH, f.amp).into_iter().map(|(s, v)| (s, f64::from(v))).collect(),
            state: f
                .board
                .iter()
                .enumerate()
                .map(|(place, seat)| {
                    let lines = whole(seat.path, seat.set).into_iter().map(|(s, v)| (s, v.to_string())).collect();
                    (board_key(place), BoardSeat { path: seat.path.to_owned(), on: seat.on, lines }.text())
                })
                .collect(),
            start: f.name == START,
        })
        .collect()
}

/// The Verb's: sixteen dials each, all of them said, so that a preset is
/// what it was the day it shipped whatever a later build adds.
fn verb_sounds() -> Vec<Sound> {
    use crate::units::verb_presets::{FACTORY, START};
    let dials = crate::builtin_fx::spec_for(crate::builtin_fx::VERB_PATH).map_or(&[][..], |spec| spec.params);
    FACTORY
        .iter()
        .map(|f| Sound {
            unit: crate::builtin_fx::VERB_PATH.to_owned(),
            name: f.name,
            category: f.category(),
            about: f.about,
            values: dials.iter().zip(f.set).map(|(p, v)| (p.symbol.to_owned(), f64::from(v))).collect(),
            state: Vec::new(),
            start: f.name == START,
        })
        .collect()
}

/// **Hand `unit`'s folder `dir` the factory presets it has never had.**
/// Answers how many were written: none for a unit that ships none, and none,
/// quietly, for a folder that cannot be written, which the menu then shows
/// as it is.
///
/// A preset of the user's own by the same name is left alone and the factory
/// one counts as handed over, whether the name is the file's or the one
/// inside a file called something else: the menu lists the name inside, and
/// two rows of one name are a question nobody can answer.
///
/// What it handed over in an earlier build and nobody has touched since is
/// brought up to date first ([`renew`]), and is not counted.
pub fn seed(unit: &str, dir: &Path) -> usize {
    let Some(table) = TABLES.iter().find(|t| (t.owns)(unit)) else {
        return 0;
    };
    let mut ledger = crate::shipped::Ledger::of(dir, table.before_the_stamp.iter().map(|n| file_of(n)).collect());
    let mut due = (table.sounds)();
    renew::go_through(&due, &mut ledger);
    due.retain(|s| ledger.owes(&s.file()));
    if due.is_empty() {
        return 0;
    }
    let theirs = crate::desktop::presets_named_in(dir);
    due.iter()
        .filter(|s| {
            if theirs.iter().any(|(unit, name)| *unit == s.unit && name == s.name) {
                ledger.note(&s.file());
                return false;
            }
            ledger.hand(&s.file(), s.preset().to_json().as_bytes())
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::presets_named_in;
    use crate::shipped::STAMP;
    use std::path::PathBuf;

    const ANALOG: &str = crate::builtin_fx::ANALOG_PATH;
    const AMP: &str = crate::builtin_fx::AMP_PATH;
    const PHASER: &str = crate::builtin_fx::PHASER_PATH;
    const VERB: &str = crate::builtin_fx::VERB_PATH;

    /// The amp's first seventeen, in the order their table had them.
    pub(super) const FIRST: [&str; 17] = [
        "Room Twelve", "Morning Downbeat", "Seventeenth Floor", "Ticket Gate", "Parking Level Two",
        "Saturday Market", "Afternoon Shade", "Downstairs Bar", "Ceiling Fan", "Cabin Lights", "Outer Loop",
        "Arcade Floor", "Dry Lake", "Gravel Turnout", "Hillside Drive", "Long Shadows", "Standing Room",
    ];

    /// A folder of this test's own, not made yet.
    pub(super) fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tangent-factory-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    pub(super) fn file_text(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    pub(super) fn preset_files(dir: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("the folder")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(PRESET_EXT))
            .collect();
        out.sort();
        out
    }

    pub(super) fn all(unit: &str) -> Vec<Sound> {
        (TABLES.iter().find(|t| (t.owns)(unit)).expect("a table").sounds)()
    }

    /// Every unit there is that ships presets, and every one that ships none:
    /// read off the tables, so neither list is kept by hand.
    fn by_whether_it_ships() -> (Vec<&'static str>, Vec<&'static str>) {
        crate::builtin_fx::UNITS.iter().map(|u| u.path).partition(|unit| TABLES.iter().any(|t| (t.owns)(unit)))
    }

    /// The Analog's folder as a build before the stamp left it: the first
    /// twenty-four, as files, and nothing else.
    fn before_the_stamp(tag: &str) -> PathBuf {
        let dir = scratch(tag);
        std::fs::create_dir_all(&dir).expect("the folder");
        for s in all(ANALOG).iter().filter(|s| crate::analog::presets::BEFORE_THE_STAMP.contains(&s.name)) {
            std::fs::write(dir.join(s.file()), s.preset().to_json()).expect("an old preset");
        }
        assert_eq!(preset_files(&dir).len(), 24);
        dir
    }

    /// **A fresh folder gets the whole set, as presets a panel can load.**
    /// Every unit that ships some, each unit's in one go, under the names they
    /// ship by, with every knob of the unit spelled by its own symbol, tagged
    /// `factory` and carrying its line, and an amp's with its whole board; a
    /// second asking writes
    /// nothing; and a unit that ships none has no folder made for it. The
    /// Insert is one of those and stays one: its jacks are a studio's own.
    ///
    /// Seen to fail with a folder made before the table was looked for.
    #[test]
    fn a_fresh_folder_gets_every_preset_whole_and_once() {
        let (some, none) = by_whether_it_ships();
        assert!([ANALOG, AMP, PHASER, VERB].iter().all(|unit| some.contains(unit)), "{some:?}");
        for unit in some.into_iter().chain(["keys:3"]) {
            let dir = scratch(&format!("fresh-{}", unit.trim_start_matches('@').replace(':', "-")));
            let ships = all(unit);
            assert_eq!(seed(unit, &dir), ships.len());
            assert_eq!(preset_files(&dir).len(), ships.len());
            for s in &ships {
                let text = std::fs::read_to_string(dir.join(s.file())).expect(s.name);
                let p = Preset::from_json(&text).expect("a preset");
                assert_eq!((p.unit.as_str(), p.name.as_str()), (s.unit.as_str(), s.name));
                assert_eq!(p.extra.get("factory"), Some(&true.into()));
                assert_eq!(p.extra.get("about"), Some(&s.about.into()), "{} lost its line", s.name);
                assert_eq!(p.category(), s.category, "{} lost its category", s.name);
                let mut symbols: Vec<String> = match keys_sound(&s.unit) {
                    Some(_) => (0..tangent_ui::dialogs::KEYS_PARAMS).map(tangent_ui::preset::keys_symbol).collect(),
                    None => {
                        let spec = crate::builtin_fx::spec_for(&s.unit).expect("the unit");
                        spec.params.iter().map(|q| q.symbol.to_owned()).collect()
                    }
                };
                let mut spelled: Vec<String> = p.values.iter().map(|(s, _)| s.clone()).collect();
                symbols.sort();
                spelled.sort();
                assert_eq!(spelled, symbols, "{}: not every knob, or one that is not there", s.name);
                assert_eq!(tangent_ui::preset::safe_stem(s.name), s.name, "a name that is not its own file name");
                assert_eq!(p.state, s.state, "{} lost what is not a knob", s.name);
                assert_eq!(tangent_ui::preset::board_of(&p.state).is_some(), unit == AMP, "{}: its board", s.name);
            }
            assert_eq!(seed(unit, &dir), 0, "a second asking wrote the set again");
            let _ = std::fs::remove_dir_all(&dir);
        }
        assert!(none.contains(&crate::builtin_fx::HWINSERT_PATH), "the Insert ships somebody's jacks");
        for unit in none {
            let dir = scratch("none");
            assert_eq!(seed(unit, &dir), 0);
            assert!(!dir.exists(), "{unit} ships nothing and had a folder made for it");
        }
    }

    /// **A unit that opens on a preset is on it with nothing loaded**: the
    /// preset is the first in its table and the only one there is, it is
    /// every one of the unit's defaults, and an amp's board is the seven
    /// pedals a new amp arrives with, each as it ships and none in circuit
    /// (`recorder::AMP_DEFAULT_BOARD`, `TangentApp::seed_amp_board`). Any
    /// unit given a start is held to it here, and there are three, the amp, the
    /// phaser and the Verb: every other opens on its own defaults, a flat EQ among them,
    /// whether it ships presets or not, and none of their presets says in its
    /// file that it is a start, which would put it over every category.
    ///
    /// Undone (one default back where it was), it names the knob; with one of
    /// the Comp's marked as a start and its table saying nothing of it, it
    /// names the preset.
    #[test]
    fn a_fresh_unit_stands_on_the_preset_it_opens_on() {
        let mut held = 0;
        for table in TABLES {
            let sounds = (table.sounds)();
            let starts: Vec<usize> = (0..sounds.len()).filter(|i| sounds[*i].start).collect();
            if table.start.is_none() {
                assert!(starts.is_empty(), "{}: nothing opens on it, and its file says so", sounds[starts[0]].name);
                continue;
            }
            assert_eq!(starts, [0], "the start is not the first of its table, or not alone");
            let s = &sounds[0];
            assert_eq!(Some(s.name), table.start);
            assert_eq!(start(&s.unit).map(|p| p.name).as_deref(), table.start);
            let spec = crate::builtin_fx::spec_for(&s.unit).expect("the unit");
            for p in spec.params {
                let v = s.values.iter().find(|(k, _)| k == p.symbol).map(|(_, v)| *v as f32);
                assert_eq!(v, Some(p.default), "{}: {} is not where a fresh one has it", s.name, p.symbol);
            }
            if s.unit == AMP {
                let (board, missing) = crate::board::preset_board(&s.state, |_| false).expect("a board");
                assert_eq!(missing, Vec::<String>::new());
                for (seat, path) in board.iter().zip(tangent_ui::recorder::AMP_DEFAULT_BOARD) {
                    assert_eq!((seat.path.as_str(), seat.on), (path, false), "the board a new amp arrives with");
                    for p in crate::builtin_fx::spec_for(path).expect("a pedal").params {
                        let v = seat.values.iter().find(|(k, _)| k == p.symbol).map(|(_, v)| *v as f32);
                        assert_eq!(v, Some(p.default), "{path}: {}", p.symbol);
                    }
                }
            }
            held += 1;
        }
        assert!(held > 0, "no unit opens on a preset");
        let opens_on_one: Vec<&str> = crate::builtin_fx::UNITS.iter().map(|u| u.path).filter(|u| start(u).is_some()).collect();
        assert_eq!(opens_on_one, [AMP, PHASER, VERB]);
    }

    /// **A folder that has the seventeen gets the new one, once**, at the top
    /// of its menu, over every category, with nothing already there touched;
    /// and whoever renames it, inside the file or on the disk, or throws it
    /// away is not given it again. Renamed, it is still the first on the menu.
    /// The user's own stands last, though its file is the first by name.
    ///
    /// Undone (the start's line left out of its file), the first by file of
    /// the first category heads the menu.
    #[test]
    fn a_folder_that_has_the_seventeen_gets_the_start_once() {
        let menu = |dir: &Path| -> Vec<String> {
            crate::desktop::preset_rows_in(dir, AMP).into_iter().map(|r| r.name).collect()
        };
        let had = |tag: &str| {
            let dir = scratch(tag);
            std::fs::create_dir_all(&dir).expect("the folder");
            let mut ledger = crate::shipped::Ledger::of(&dir, Vec::new());
            for s in all(AMP).iter().filter(|s| !s.start) {
                assert!(ledger.hand(&s.file(), s.preset().to_json().as_bytes()));
            }
            // Theirs since: one deleted, one saved over, one of their own.
            std::fs::remove_file(dir.join(file_of("Dry Lake"))).expect("deleted");
            std::fs::write(dir.join(file_of("Outer Loop")), "{}").expect("saved over");
            let own = Preset { unit: AMP.to_owned(), name: "A Mine".to_owned(), ..Default::default() };
            std::fs::write(dir.join(file_of("A Mine")), own.to_json()).expect("their own");
            dir
        };
        let read = |dir: &Path| -> Vec<(PathBuf, String)> {
            preset_files(dir).into_iter().map(|p| (p.clone(), std::fs::read_to_string(p).expect("a file"))).collect()
        };
        let clean = crate::units::amp_presets::CATEGORIES[0];
        let next = all(AMP).iter().filter(|s| s.category == clean && !s.start).map(|s| s.name).min().expect("a clean one");
        for (tag, theirs) in [("start-deleted", 0), ("start-renamed", 1), ("start-moved", 2)] {
            let dir = had(tag);
            let before = read(&dir);
            assert_eq!(seed(AMP, &dir), 1, "the new preset did not arrive, or did not come alone");
            let file = dir.join(file_of("Front Door"));
            let after = read(&dir);
            assert!(before.iter().all(|f| after.contains(f)) && after.len() == before.len() + 1, "something else moved");
            assert_eq!(menu(&dir)[..2], ["Front Door", next]);
            assert_eq!(menu(&dir).last().map(String::as_str), Some("A Mine"));
            assert_eq!(seed(AMP, &dir), 0, "it arrived twice");
            match theirs {
                0 => std::fs::remove_file(&file).expect("they delete it"),
                1 => {
                    let mut p = Preset::from_json(&std::fs::read_to_string(&file).expect("it")).expect("a preset");
                    p.name = "Zebra".to_owned();
                    std::fs::write(&file, p.to_json()).expect("they rename it");
                }
                _ => std::fs::rename(&file, dir.join(file_of("Zebra"))).expect("they rename the file"),
            }
            assert_eq!(seed(AMP, &dir), 0, "it came back");
            let first = [next, "Zebra", "Front Door"][theirs];
            assert_eq!(menu(&dir)[0], first, "{tag}");
            assert_eq!(menu(&dir).iter().filter(|n| *n == "Front Door").count(), usize::from(theirs == 2), "{tag}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// **The amp's first seventeen are what they were the day they shipped**,
    /// every knob, line and pedal of them: the figure is their files read off
    /// the build before a fresh amp had a preset of its own to open on. By
    /// name and in the order they had, so it goes on guarding their sound
    /// wherever a later one is put among them, and with the category left
    /// out, which is a line about the menu they did not have that day. Those
    /// with no reverb pedal on had a Plate at the end of the board, switched
    /// off, where the Verb is now, and are read in those words
    /// (`renew::as_it_was`, which has a test of its own).
    ///
    /// Undone (`at_rest` left out of `amp_sounds`, so that a knob a preset
    /// does not name follows the amp's defaults to the new one), it fails.
    #[test]
    fn the_amps_first_seventeen_are_what_they_were() {
        let ships = all(AMP);
        let mut print = 0xcbf2_9ce4_8422_2325_u64;
        for name in FIRST {
            let s = ships.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name} is gone"));
            let mut p = s.preset();
            assert!(p.extra.remove(CATEGORY_LINE).is_some(), "{name} has no category to leave out");
            for b in renew::as_it_was(s).into_iter().next().unwrap_or_else(|| p.to_json()).bytes() {
                print = (print ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(format!("{print:016x}"), "076405dde9904ad9");
    }

    /// **Every preset that ships is in one of its unit's categories**, spelled
    /// as a file can say it back. A table added for another unit is held to it
    /// here, and the Keys to the amp's words.
    ///
    /// Undone (one preset's category spelled another way), it names it.
    #[test]
    fn every_factory_preset_is_in_one_of_its_units_categories() {
        for table in TABLES {
            for s in (table.sounds)() {
                assert!(table.categories.contains(&s.category), "{}: {:?} is no category of its unit", s.name, s.category);
                assert_eq!(s.preset().category(), s.category, "{}: a file cannot say {:?}", s.name, s.category);
            }
        }
        assert_eq!(crate::keys::presets::CATEGORIES, crate::units::amp_presets::CATEGORIES);
    }

    /// **The strip keeps room for the longest name that ships**, and that is the
    /// name it says it is: a longer one would be cut in a window dragged small,
    /// under a hand that is stepping through them.
    ///
    /// Undone (the strip asking for the room "One Microphone Wide" takes), it
    /// names the amp's.
    #[test]
    fn the_strip_has_room_for_the_longest_name_that_ships() {
        let longest = tangent_ui::faces::LONGEST_SHIPPED;
        let names: Vec<_> = TABLES.iter().flat_map(|t| (t.sounds)()).map(|s| s.name).collect();
        let over: Vec<_> = names.iter().filter(|n| n.chars().count() > longest.chars().count()).collect();
        assert!(over.is_empty(), "longer than {longest:?}: {over:?}");
        assert!(names.iter().any(|n| *n == longest), "{longest:?} does not ship");
    }

    /// **And fifteen letters is the most for a unit whose window goes down to
    /// 400 points**, which is what its strip has room for in the widest of the
    /// three fonts (`the_names_that_ship_are_whole_in_the_smallest_windows` in
    /// `tangent-ui`). The Imager's is narrower and has two lines for it.
    ///
    /// Undone ("Between the Words" and "Twelve Bit Drums", as they were), it
    /// names those two.
    #[test]
    fn a_name_is_whole_on_a_strip_of_400_points() {
        let mut over = Vec::new();
        let mut units = 0;
        for unit in crate::builtin_fx::UNITS.iter().map(|u| u.path) {
            let Some(table) = TABLES.iter().find(|t| (t.owns)(unit)) else { continue };
            if tangent_ui::dialogs::face_window_size(unit, None).x != 400.0 {
                continue;
            }
            units += 1;
            over.extend((table.sounds)().iter().map(|s| s.name).filter(|n| n.chars().count() > 15));
        }
        assert!(units >= 8, "only {units} units have a window of 400 points");
        assert!(over.is_empty(), "cut on a strip of 400 points: {over:?}");
    }

    /// **A menu's order is the unit's categories, then a stranger's, then the
    /// user's own**, and a file from before there were categories stands where
    /// its table has it without being written.
    ///
    /// The folder is one from that time: the start and the first seventeen,
    /// none with a category. One of them is saved over, so that its name is
    /// all it has left, one is renamed inside its file, and one is the user's
    /// under a name of the build's in other letters. Two more arrive with
    /// categories nobody knows, and one with a known one in capitals.
    ///
    /// Undone (the table not asked for a file that says nothing), all of the
    /// build's own are in no category and stand by file name.
    #[test]
    fn a_menu_stands_in_the_units_order_with_old_files_where_the_table_has_them() {
        let dir = scratch("shelf");
        std::fs::create_dir_all(&dir).expect("the folder");
        let put = |file: &str, p: &Preset| std::fs::write(dir.join(file_of(file)), p.to_json()).expect("a file");
        for s in all(AMP).iter().filter(|s| s.start || FIRST.contains(&s.name)) {
            let mut p = s.preset();
            p.extra.remove(CATEGORY_LINE);
            put(s.name, &p);
        }
        let own = |name: &str, category: &str| {
            let mut p = Preset { unit: AMP.to_owned(), name: name.to_owned(), ..Default::default() };
            if !category.is_empty() {
                p.extra.insert(CATEGORY_LINE.to_owned(), category.into());
            }
            p
        };
        put("Dry Lake", &own("Dry Lake", ""));
        let mut renamed = all(AMP).iter().find(|s| s.name == "Ceiling Fan").expect("it").preset();
        renamed.extra.remove(CATEGORY_LINE);
        renamed.name = "Slow Fan".to_owned();
        put("Ceiling Fan", &renamed);
        put("A Mine", &own("A Mine", ""));
        put("room twelve mine", &own("room twelve", ""));
        put("Z", &own("Z", "Fuzz"));
        put("B", &own("B", "zither"));
        put("Y", &own("Y", "DRIVEN"));

        let before = preset_files(&dir).iter().map(|p| std::fs::read(p).expect("it")).collect::<Vec<_>>();
        let rows = crate::desktop::preset_rows_in(&dir, AMP);
        let said: Vec<(&str, &str)> = rows.iter().map(|r| (r.category.as_str(), r.name.as_str())).collect();
        let warm = "Warm/Classic";
        assert_eq!(
            said,
            [
                ("Clean", "Front Door"),
                ("Clean", "Morning Downbeat"),
                ("Clean", "Parking Level Two"),
                ("Clean", "Room Twelve"),
                ("Clean", "Ticket Gate"),
                ("Driven", "Gravel Turnout"),
                ("Driven", "Hillside Drive"),
                ("Driven", "Long Shadows"),
                ("Driven", "Standing Room"),
                ("Driven", "Y"),
                (warm, "Afternoon Shade"),
                (warm, "Downstairs Bar"),
                (warm, "Saturday Market"),
                ("Ambient", "Cabin Lights"),
                ("Ambient", "Dry Lake"),
                ("Ambient", "Outer Loop"),
                ("Modulated", "Slow Fan"),
                ("Modulated", "Seventeenth Floor"),
                ("Experimental", "Arcade Floor"),
                ("Fuzz", "Z"),
                ("zither", "B"),
                ("", "A Mine"),
                ("", "room twelve"),
            ]
        );
        // What a step loads is what the row it lands on says.
        let sounds = crate::desktop::preset_sounds_in(&dir, AMP, &|_| false);
        let names: Vec<&str> = sounds.saved.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>());
        let after = preset_files(&dir).iter().map(|p| std::fs::read(p).expect("it")).collect::<Vec<_>>();
        assert_eq!(before, after, "a file was written by looking at it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The phaser's menu and the Verb's are the ones their tables say**, as
    /// a hand meets them the first time: the one a fresh unit opens on, over
    /// everything, and then the unit's own categories in the unit's own order,
    /// each with every preset of its own under it and each preset with its
    /// line. The Verb's are its seven keys, so its thirty-three are cut into
    /// seven lists; the phaser's eight are few enough to be one list until
    /// somebody saves a ninth, and stand in their four groups in it.
    ///
    /// Undone (the Verb's table with its keys the other way about), what comes
    /// under Sitting Room is Reverse.
    #[test]
    fn the_phasers_menu_and_the_verbs_stand_as_their_tables_have_them() {
        use crate::units::{phaser_presets, verb};
        for (unit, order, holds) in
            [(VERB, &verb::KIND_LABELS[..], &[6, 5, 4, 5, 5, 4, 4][..]), (PHASER, &phaser_presets::CATEGORIES[..], &[2, 2, 2, 2][..])]
        {
            let dir = scratch(&format!("menu-{}", unit.trim_start_matches('@')));
            seed(unit, &dir);
            let rows = crate::desktop::preset_rows_in(&dir, unit);
            let mut groups: Vec<(&str, usize)> = Vec::new();
            for row in &rows {
                let ships = all(unit).into_iter().find(|s| s.name == row.name).expect("one of its own");
                assert_eq!((row.category.as_str(), row.about.as_str()), (ships.category, ships.about), "{}", row.name);
                match groups.last_mut() {
                    Some((category, n)) if *category == row.category => *n += 1,
                    _ => groups.push((&row.category, 1)),
                }
            }
            let want: Vec<(&str, usize)> = order.iter().copied().zip(holds.iter().copied()).collect();
            assert_eq!(groups, want, "{unit}");
            assert_eq!(Some(rows[0].name.clone()), start(unit).map(|p| p.name), "{unit}: what a fresh one opens on is not on top");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// **One sound's window brings every sound its presets.** The ten share
    /// a drawer and each lists its own, so whichever is opened first, all
    /// ten have something in the menu, and each row says what it is.
    #[test]
    fn whichever_keys_sound_is_opened_first_every_sound_has_a_list() {
        let dir = scratch("every-sound");
        seed("keys:9", &dir);
        for slot in 0..tangent_ui::dialogs::KEYS_PATCHES {
            let rows = crate::desktop::preset_rows_in(&dir, &keys_unit(slot));
            assert!(rows.len() >= 2, "sound {slot} lists {rows:?}");
            assert!(rows.iter().all(|r| !r.about.is_empty()), "sound {slot}: a row says nothing about itself");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A folder the user has been saving into gets the factory's beside
    /// theirs**, their files to the byte as they were.
    ///
    /// Seen to fail with the old rule, seed only when the folder is absent:
    /// 0 of 30 arrived.
    #[test]
    fn a_folder_with_the_users_own_presets_gets_the_new_ones() {
        let dir = scratch("theirs");
        std::fs::create_dir_all(&dir).expect("the folder");
        let mine = Preset { unit: "keys:1".to_owned(), name: "Mine".to_owned(), ..Default::default() }.to_json();
        std::fs::write(dir.join("Mine.tangentpreset"), &mine).expect("their preset");
        std::fs::write(dir.join("Notes.tangentpreset"), "not a preset at all").expect("junk");
        assert_eq!(seed("keys:1", &dir), all("keys:1").len());
        assert_eq!(std::fs::read_to_string(dir.join("Mine.tangentpreset")).unwrap(), mine);
        assert_eq!(std::fs::read_to_string(dir.join("Notes.tangentpreset")).unwrap(), "not a preset at all");
        let rows = crate::desktop::preset_rows_in(&dir, "keys:1");
        assert!(rows.iter().any(|r| r.name == "Mine") && rows.iter().any(|r| r.name == "Quick Hands"), "{rows:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **An Analog folder from before the stamp gets the second set and
    /// nothing it once had.** One of the first twenty-four was deleted and
    /// one saved over; the thirteen new ones arrive, the deleted one does
    /// not, the changed one is as the user left it, and the same again the
    /// next time.
    ///
    /// Seen to fail with the folder's twenty-four not taken as handed over
    /// (`before` dropped in `Ledger::of`): 14 written, the deleted one with
    /// the thirteen.
    #[test]
    fn an_analog_folder_with_no_stamp_has_had_its_first_twenty_four() {
        let dir = before_the_stamp("old-analog");
        let gone = dir.join(file_of("Acid Bass"));
        std::fs::remove_file(&gone).expect("the user deletes one");
        let theirs = dir.join(file_of("Warm Pad"));
        std::fs::write(&theirs, "saved over").expect("and changes one");
        assert_eq!(seed(ANALOG, &dir), all(ANALOG).len() - 24, "the new ones did not all arrive");
        assert!(!gone.exists(), "Acid Bass came back");
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "saved over");
        assert_eq!(seed(ANALOG, &dir), 0);
        assert!(!gone.exists(), "Acid Bass came back the second time");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Deleted stays deleted, for a preset that came through the stamp**,
    /// and deleting the folder whole, the stamp with it, brings the set
    /// back.
    ///
    /// Seen to fail with `Ledger::note` writing nothing: 1 written, the one
    /// that was deleted.
    #[test]
    fn a_deleted_factory_preset_stays_deleted() {
        let dir = scratch("deleted");
        let ships = seed("keys:7", &dir);
        let gone = dir.join(file_of("Low Lamp"));
        std::fs::remove_file(&gone).expect("the user deletes one");
        assert_eq!(seed("keys:7", &dir), 0);
        assert!(!gone.exists(), "Low Lamp came back");
        assert!(dir.join(STAMP).is_file());
        std::fs::remove_dir_all(&dir).expect("the whole folder");
        assert_eq!(seed("keys:7", &dir), ships, "a folder deleted whole did not get the set again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The user's own preset of a factory name is the one that stays**,
    /// whether the file wears the name (here another sound's preset, which
    /// shares the drawer) or only what is written in it does, and the
    /// factory's never comes in beside it, not even once theirs is deleted.
    ///
    /// Seen to fail with the check for a file taken out of `Ledger::hand`,
    /// and again with the check for a name taken out of [`seed`]: 29 written
    /// each time, where 28 were free.
    #[test]
    fn a_preset_of_the_users_own_by_a_factory_name_is_never_touched() {
        let dir = scratch("same-name");
        std::fs::create_dir_all(&dir).expect("the folder");
        let own = |unit: &str, name: &str| {
            Preset { unit: unit.to_owned(), name: name.to_owned(), ..Default::default() }.to_json()
        };
        let by_file = dir.join(file_of("Tight Alley"));
        std::fs::write(&by_file, own("keys:5", "Tight Alley")).expect("their preset");
        let by_name = dir.join(file_of("Neon Stairs 2"));
        std::fs::write(&by_name, own("keys:4", "Neon Stairs")).expect("their other one");
        assert_eq!(seed("keys:4", &dir), all("keys:4").len() - 2);
        assert_eq!(std::fs::read_to_string(&by_file).unwrap(), own("keys:5", "Tight Alley"), "their Tight Alley was written over");
        assert_eq!(std::fs::read_to_string(&by_name).unwrap(), own("keys:4", "Neon Stairs"));
        let named = presets_named_in(&dir);
        for name in ["Tight Alley", "Neon Stairs"] {
            assert_eq!(named.iter().filter(|(_, n)| n == name).count(), 1, "two rows called {name}");
        }
        std::fs::remove_file(&by_file).expect("they delete it");
        assert_eq!(seed("keys:4", &dir), 0, "a name accounted for was handed over again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The same for a unit whose presets are new in this build**: whoever has
    /// been saving compressor settings has a folder with no stamp in it, gets
    /// the set beside their own, and keeps their "Vocal Level" to the byte,
    /// the one row of that name there is.
    ///
    /// Seen to fail with the check for a name taken out of [`seed`] and the one
    /// for a file out of `Ledger::hand`: it gets all six, over their one.
    #[test]
    fn a_new_set_leaves_a_preset_of_the_same_name_as_it_was() {
        const COMP: &str = crate::builtin_fx::COMP_PATH;
        let dir = scratch("their-comp");
        std::fs::create_dir_all(&dir).expect("the folder");
        let values = vec![("threshold".to_owned(), 0.25), ("ratio".to_owned(), 0.9)];
        let mine = Preset { unit: COMP.to_owned(), name: "Vocal Level".to_owned(), values, ..Default::default() }.to_json();
        let file = dir.join(file_of("Vocal Level"));
        std::fs::write(&file, &mine).expect("their preset");
        assert_eq!(seed(COMP, &dir), all(COMP).len() - 1, "all but the one they have a name for");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), mine, "their Vocal Level was written over");
        assert_eq!(presets_named_in(&dir).iter().filter(|(_, n)| n == "Vocal Level").count(), 1);
        assert_eq!(seed(COMP, &dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A folder that cannot be written is quiet, and gets its presets once
    /// it can be.** A file standing where the folder would be, and a folder
    /// that is read only: nothing written, nothing left behind, nothing said.
    /// And one preset out of the set that could not be written is still owed
    /// the next time, and is the only one that is.
    ///
    /// Seen to fail with a failed write noted like any other: 0 written the
    /// second time where 1 was owed.
    #[test]
    fn a_folder_that_cannot_be_written_is_quiet_and_gets_them_later() {
        let blocked = scratch("blocked");
        std::fs::write(&blocked, "a file where the folder would be").expect("the blocker");
        assert_eq!(seed(ANALOG, &blocked), 0);
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), "a file where the folder would be");
        std::fs::remove_file(&blocked).expect("the blocker goes");
        assert_eq!(seed(ANALOG, &blocked), all(ANALOG).len(), "nothing arrived once the folder could be made");
        let _ = std::fs::remove_dir_all(&blocked);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = scratch("locked");
            std::fs::create_dir_all(&locked).expect("the folder");
            let may = |mode| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).expect("chmod");
            may(0o555);
            let wrote = seed("keys:0", &locked);
            let left = std::fs::read_dir(&locked).expect("readable").count();
            may(0o755);
            assert_eq!((wrote, left), (0, 0), "a read-only folder was written into");
            assert_eq!(seed("keys:0", &locked), all("keys:0").len(), "nothing arrived once it was unlocked");
            let _ = std::fs::remove_dir_all(&locked);
        }

        // Cut off: a directory stands under the first file's part name, so
        // its write fails, as a disk that has just filled would make it.
        let cut = scratch("cut-off");
        let first = all(ANALOG)[0].file();
        std::fs::create_dir_all(cut.join(format!(".{first}.part"))).expect("in the way");
        std::fs::write(cut.join(STAMP), "").expect("a folder of this build's");
        assert_eq!(seed(ANALOG, &cut), all(ANALOG).len() - 1);
        std::fs::remove_dir_all(cut.join(format!(".{first}.part"))).expect("out of the way");
        assert_eq!(seed(ANALOG, &cut), 1, "the one that could not be written was noted as handed over");
        let _ = std::fs::remove_dir_all(&cut);
    }
}
