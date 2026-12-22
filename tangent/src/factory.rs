//! **The factory presets of every unit that ships some, and how they reach
//! the unit's folder.**
//!
//! A unit's sounds are written in the source, beside the unit, in the words
//! of its own panel (`keys::presets`, `analog::presets`,
//! `units::amp_presets`). This is the one place that turns them into what a preset is everywhere else: an ordinary
//! `.tangentpreset` file with every knob in it, a `factory` line so a reader
//! can tell it from the user's own, and the `about` line the menu shows.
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

use tangent_ui::preset::{board_key, keys_sound, keys_unit, keys_values, BoardSeat, Preset, PRESET_EXT, PRESET_VERSION};

/// One preset as it ships.
pub struct Sound {
    /// The unit identity the file carries, which is whose list it is on.
    pub unit: String,
    pub name: &'static str,
    /// The line that says what it is.
    pub about: &'static str,
    /// Every knob, by the symbol the unit's presets spell it with.
    pub values: Vec<(String, f64)>,
    /// What it holds that is not a knob of its own, as [`Preset::state`]
    /// does: the pedals in front of the amp. Neither keyboard has any.
    pub state: Vec<(String, String)>,
}

impl Sound {
    fn file(&self) -> String {
        file_of(self.name)
    }

    fn preset(&self) -> Preset {
        let mut extra = serde_json::Map::new();
        extra.insert("factory".to_owned(), true.into());
        extra.insert("about".to_owned(), self.about.into());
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
    sounds: fn() -> Vec<Sound>,
}

pub const TABLES: &[Table] = &[
    // The ten Keys sounds keep one drawer, so any of them brings the whole
    // set: the drawer is filled once, not a sound at a time.
    Table { owns: |unit| keys_sound(unit).is_some(), before_the_stamp: &[], sounds: keys_sounds },
    Table {
        owns: |unit| unit == crate::builtin_fx::ANALOG_PATH,
        before_the_stamp: &crate::analog::presets::BEFORE_THE_STAMP,
        sounds: analog_sounds,
    },
    // The amp shipped none before these, so a folder with no stamp in it is
    // the user's own saves and is owed all of them.
    Table { owns: |unit| unit == crate::builtin_fx::AMP_PATH, before_the_stamp: &[], sounds: amp_sounds },
];

fn keys_sounds() -> Vec<Sound> {
    crate::keys::presets::FACTORY
        .iter()
        .map(|f| Sound {
            unit: keys_unit(f.slot()),
            name: f.name,
            about: f.about,
            values: keys_values(&f.knobs()),
            state: Vec::new(),
        })
        .collect()
}

fn analog_sounds() -> Vec<Sound> {
    crate::analog::presets::FACTORY
        .iter()
        .map(|f| Sound {
            unit: crate::builtin_fx::ANALOG_PATH.to_owned(),
            name: f.name,
            about: f.about,
            values: f.values().into_iter().map(|(s, v)| (s.to_owned(), f64::from(v))).collect(),
            state: Vec::new(),
        })
        .collect()
}

/// The amp's, with the board in front of each. Every knob of the amp and of
/// every pedal is written, the ones at rest too: a preset is what it was the
/// day it shipped, whatever a later build makes a knob's default.
pub(crate) fn amp_sounds() -> Vec<Sound> {
    let whole = |path: &str, set: &[(&str, f32)]| -> Vec<(String, f32)> {
        let params = crate::builtin_fx::spec_for(path).map_or(&[][..], |spec| spec.params);
        params
            .iter()
            .map(|p| (p.symbol.to_owned(), set.iter().find(|(s, _)| *s == p.symbol).map_or(p.default, |(_, v)| *v)))
            .collect()
    };
    crate::units::amp_presets::FACTORY
        .iter()
        .map(|f| Sound {
            unit: crate::builtin_fx::AMP_PATH.to_owned(),
            name: f.name,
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
pub fn seed(unit: &str, dir: &Path) -> usize {
    let Some(table) = TABLES.iter().find(|t| (t.owns)(unit)) else {
        return 0;
    };
    let mut ledger = crate::shipped::Ledger::of(dir, table.before_the_stamp.iter().map(|n| file_of(n)).collect());
    let mut due = (table.sounds)();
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

    /// A folder of this test's own, not made yet.
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tangent-factory-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn preset_files(dir: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("the folder")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(PRESET_EXT))
            .collect();
        out.sort();
        out
    }

    fn all(unit: &str) -> Vec<Sound> {
        (TABLES.iter().find(|t| (t.owns)(unit)).expect("a table").sounds)()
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
    /// Each unit's in one go, under the names they ship by, with every knob
    /// of the unit spelled by its own symbol, tagged `factory` and carrying
    /// its line, and an amp's with its whole board; a second asking writes
    /// nothing; and a unit that ships none has no folder made for it.
    #[test]
    fn a_fresh_folder_gets_every_preset_whole_and_once() {
        for unit in [ANALOG, AMP, "keys:3"] {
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
        let none = scratch("none");
        assert_eq!(seed("@tangent-eq", &none), 0);
        assert!(!none.exists(), "a unit that ships nothing had a folder made for it");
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
