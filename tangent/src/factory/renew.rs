//! **A preset that is still in the folder exactly as an earlier build wrote
//! it, brought up to what this build writes.**
//!
//! A preset is handed over once and is the user's from then on, so nothing in
//! a folder is ever written again. The one thing that may be is a file nobody
//! has touched since: it is not theirs yet, it is ours, and what is in it is
//! known to the byte. So this asks for the bytes. A file that has been saved
//! over, renamed inside, edited by one letter or swapped for a link is not one
//! of the texts below and is left as it is, and so is a file that is not there.
//!
//! **There is one such change so far, the reverb at the end of the amp's
//! board.** It was the Plate and is the Verb (the owner's ruling), and the
//! presets that have it switched off held a Plate in their files. Nothing of
//! how they sound is different: it is out of circuit before and after. What is
//! different is which reverb is under the hand when somebody switches it in.

use super::{Sound, CATEGORY_LINE};
use crate::builtin_fx::{spec_for, AMP_PATH, PLATE_PATH, VERB_PATH};
use tangent_ui::preset::{board_key, BoardSeat};
use tangent_ui::recorder::AMP_PEDALS;

/// The line in the folder's ledger that says it has been gone through. A
/// build that does not know it reads the name of a file it never shipped.
const DONE: &str = "(the Verb on the amp's board)";

/// The board's last place in `sound`, when a Verb stands there switched off.
fn verb_waits(sound: &Sound) -> Option<usize> {
    let last = board_key(AMP_PEDALS - 1);
    let at = sound.state.iter().position(|(key, _)| *key == last)?;
    let seat = &sound.state[at].1;
    (sound.unit == AMP_PATH && *seat == out_of_circuit(VERB_PATH)).then_some(at)
}

/// A pedal as it ships and switched off, in the words of a preset's file.
fn out_of_circuit(path: &str) -> String {
    let params = spec_for(path).map_or(&[][..], |spec| spec.params);
    let lines = params.iter().map(|p| (p.symbol.to_owned(), p.default.to_string())).collect();
    BoardSeat { path: path.to_owned(), on: false, lines }.text()
}

/// **What the file of `sound` said before the Verb**, word for word: as the
/// first builds with presets wrote it, and as those did that knew categories.
/// Nothing for one whose file has not changed.
pub(crate) fn as_it_was(sound: &Sound) -> Vec<String> {
    let Some(at) = verb_waits(sound) else {
        return Vec::new();
    };
    let mut was = sound.preset();
    was.state[at].1 = out_of_circuit(PLATE_PATH);
    let named = was.to_json();
    was.extra.remove(CATEGORY_LINE);
    vec![was.to_json(), named]
}

/// **Go through a folder once**, and write what this build ships over every
/// file that is still what an earlier one wrote. Answers how many that was.
///
/// Noted only when nothing went wrong, so a folder on a full or a locked disk
/// is gone through again; what was written the first time is by then none of
/// the old texts, and is passed over.
pub(super) fn go_through(sounds: &[Sound], ledger: &mut crate::shipped::Ledger) -> usize {
    if !ledger.owes(DONE) || !sounds.iter().any(|s| verb_waits(s).is_some()) {
        return 0;
    }
    let (mut wrote, mut whole) = (0, true);
    for sound in sounds {
        let was = as_it_was(sound);
        if was.is_empty() {
            continue;
        }
        let was: Vec<&[u8]> = was.iter().map(String::as_bytes).collect();
        match ledger.renew(&sound.file(), &was, sound.preset().to_json().as_bytes()) {
            Ok(renewed) => wrote += usize::from(renewed),
            Err(_) => whole = false,
        }
    }
    if whole {
        ledger.note(DONE);
    }
    wrote
}

#[cfg(test)]
mod tests {
    use super::super::tests::{all, file_text, preset_files, scratch, FIRST};
    use super::super::{file_of, seed};
    use super::*;
    use crate::shipped::{Ledger, STAMP};
    use std::path::{Path, PathBuf};

    /// Those of the first eighteen that have no reverb pedal on, and so had a
    /// Plate switched off.
    fn waited() -> Vec<Sound> {
        let first = |s: &Sound| s.start || FIRST.contains(&s.name);
        all(AMP_PATH).into_iter().filter(|s| first(s) && verb_waits(s).is_some()).collect()
    }

    fn print(texts: impl Iterator<Item = String>) -> String {
        let mut print = 0xcbf2_9ce4_8422_2325_u64;
        for b in texts.flat_map(String::into_bytes) {
            print = (print ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("{print:016x}")
    }

    /// A folder as an earlier build left it: the first eighteen in their old
    /// words, `category` said or not, and its stamp.
    fn an_older_folder(tag: &str, category: bool) -> PathBuf {
        let dir = scratch(tag);
        let mut ledger = Ledger::of(&dir, Vec::new());
        for s in all(AMP_PATH).iter().filter(|s| s.start || FIRST.contains(&s.name)) {
            let text = as_it_was(s).into_iter().nth(usize::from(category)).unwrap_or_else(|| {
                let mut p = s.preset();
                if !category {
                    p.extra.remove(CATEGORY_LINE);
                }
                p.to_json()
            });
            assert!(ledger.hand(&s.file(), text.as_bytes()));
        }
        dir
    }

    fn read(dir: &Path) -> Vec<(PathBuf, String)> {
        preset_files(dir).into_iter().map(|p| (p.clone(), file_text(&p))).collect()
    }

    /// **The old words are the ones that were written**, and the new ones are
    /// those with one pedal for another: read off the files two builds put in
    /// a folder, the first seventeen by the figure they have had since the day
    /// they shipped (`the_amps_first_seventeen_are_what_they_were`) and Front
    /// Door by its own here. Fourteen of the eighteen have the pedal, and
    /// nothing else in them is different, a knob or a line or its place.
    ///
    /// Undone (the seat spelled "on"), Front Door's figure is another.
    #[test]
    fn what_an_older_file_said_is_known_to_the_byte() {
        let waited = waited();
        assert_eq!(waited.len(), 14, "{:?}", waited.iter().map(|s| s.name).collect::<Vec<_>>());
        assert_eq!(waited[0].name, "Front Door");
        assert_eq!(print(as_it_was(&waited[0]).into_iter().take(1)), "4b0bd3f237001421");
        for s in &waited {
            let (now, was) = (s.preset().to_json(), as_it_was(s));
            let (now, was): (Vec<&str>, Vec<&str>) = (now.lines().collect(), was[1].lines().collect());
            assert_eq!(now.len(), was.len(), "{}", s.name);
            let other: Vec<usize> = (0..now.len()).filter(|i| now[*i] != was[*i]).collect();
            assert_eq!(other.len(), 1, "{}: {other:?}", s.name);
            assert!(now[other[0]].contains("\"board:6\": \"@tangent-verb\\noff\\n"), "{}: {}", s.name, now[other[0]]);
            assert!(was[other[0]].contains("\"board:6\": \"@tangent-plate\\noff\\n"), "{}: {}", s.name, was[other[0]]);
        }
        // The Plates that are heard are not asked about.
        let stays = all(AMP_PATH).into_iter().filter(|s| s.state.iter().any(|(_, t)| t.starts_with(PLATE_PATH)));
        let stays: Vec<&str> = stays.map(|s| s.name).collect();
        assert_eq!(stays, ["Seventeenth Floor", "Afternoon Shade", "Cabin Lights", "Long Shadows"]);
    }

    /// **A preset nobody has touched gets the Verb, and one that somebody has
    /// is left alone.** A folder of the installed build's and one of a later
    /// one, in which one file was saved over, one renamed inside, one renamed
    /// on the disk, one edited by a space, one thrown away and one stands in
    /// for a file somewhere else: the other eight are this build's to the
    /// byte, all of those are what they were, nothing comes back, the four
    /// with a Plate that is on are not written to, and asking again changes
    /// nothing, not even a file put back in its old words since.
    ///
    /// Undone (`Ledger::renew` writing whatever stands there), the saved over
    /// one is lost first; undone (the old words without their category line
    /// left out), the installed build's folder keeps every Plate.
    #[test]
    #[cfg(unix)]
    fn an_untouched_preset_gets_the_verb_and_a_touched_one_is_left_alone() {
        for category in [false, true] {
            let dir = an_older_folder(&format!("renew-{category}"), category);
            let at = |name: &str| dir.join(file_of(name));
            let theirs = ["Room Twelve", "Ticket Gate", "Downstairs Bar", "Dry Lake", "Outer Loop", "Ceiling Fan"];
            std::fs::write(at(theirs[0]), "{}").expect("saved over");
            let renamed = file_text(&at(theirs[1])).replacen("Ticket Gate", "Turnstile", 1);
            std::fs::write(at(theirs[1]), renamed).expect("renamed inside");
            std::fs::rename(at(theirs[2]), at("Mine")).expect("renamed on the disk");
            std::fs::write(at(theirs[3]), file_text(&at(theirs[3])) + " ").expect("a space more");
            std::fs::remove_file(at(theirs[4])).expect("thrown away");
            let elsewhere = scratch(&format!("renew-elsewhere-{category}"));
            std::fs::rename(at(theirs[5]), &elsewhere).expect("moved");
            std::os::unix::fs::symlink(&elsewhere, at(theirs[5])).expect("a link to it");
            let before = read(&dir);
            let new = all(AMP_PATH).len() - 18;
            assert_eq!(seed(AMP_PATH, &dir), new, "what is new did not arrive, or not alone");
            let after = read(&dir);
            let mut renewed = 0;
            for (path, was) in &before {
                let now = &after.iter().find(|(p, _)| p == path).expect("a file is gone").1;
                let s = waited().into_iter().find(|s| at(s.name) == *path && !theirs.contains(&s.name));
                match s {
                    Some(s) => {
                        assert_eq!(*now, s.preset().to_json(), "{} is not this build's", s.name);
                        assert_ne!(now, was);
                        renewed += 1;
                    }
                    None => assert_eq!(now, was, "{} was written over", path.display()),
                }
            }
            assert_eq!(renewed, 8);
            assert!(at(theirs[5]).symlink_metadata().expect("the link").is_symlink(), "the link was swapped for a file");
            assert!(!at(theirs[4]).exists() && !at(theirs[2]).exists(), "one that was thrown away came back");
            let old = as_it_was(&waited()[0]).swap_remove(0);
            std::fs::write(at("Front Door"), &old).expect("put back as it was");
            assert_eq!(seed(AMP_PATH, &dir), 0);
            assert_eq!(file_text(&at("Front Door")), old, "a folder was gone through twice");
            assert!(std::fs::read_dir(&dir).expect("it").all(|e| !e.expect("it").file_name().to_string_lossy().ends_with(".part")));
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::remove_file(&elsewhere);
        }
    }

    /// **A folder that cannot be written keeps its files and is gone through
    /// when it can be**, and one whose ledger cannot be read is not touched.
    ///
    /// Undone (the folder noted whatever became of it), the second time leaves
    /// Front Door as it was.
    #[test]
    #[cfg(unix)]
    fn a_folder_that_could_not_be_brought_up_to_date_is_tried_again() {
        let dir = an_older_folder("renew-cut", false);
        let door = dir.join(file_of("Front Door"));
        let was = file_text(&door);
        // A folder stands where the file would be written first.
        let part = dir.join(format!(".{}.part", file_of("Front Door")));
        std::fs::create_dir_all(&part).expect("in the way");
        seed(AMP_PATH, &dir);
        assert_eq!(file_text(&door), was);
        assert_eq!(file_text(&dir.join(file_of("Room Twelve"))), all(AMP_PATH)[1].preset().to_json(), "one stopped the rest");
        std::fs::remove_dir(&part).expect("out of the way");
        assert_eq!(seed(AMP_PATH, &dir), 0);
        assert_eq!(file_text(&door), all(AMP_PATH)[0].preset().to_json());
        let _ = std::fs::remove_dir_all(&dir);

        let shut = an_older_folder("renew-shut", false);
        std::fs::remove_file(shut.join(STAMP)).expect("the stamp");
        std::fs::create_dir(shut.join(STAMP)).expect("a stamp that is no file");
        let before = read(&shut);
        assert_eq!(seed(AMP_PATH, &shut), 0);
        assert_eq!(read(&shut), before);
        let _ = std::fs::remove_dir_all(&shut);
    }

    /// **A folder that was handed one of the sixteen is a folder like any
    /// other.** Those never left a developer's machine: what is there of them
    /// stays and can be loaded, Rope Bridge as it was then among them, whose
    /// name one of this build's has too, and everything else arrives.
    #[test]
    fn a_folder_with_a_preset_that_no_longer_ships_is_whole() {
        let dir = an_older_folder("renew-sixteen", true);
        let mut ledger = Ledger::of(&dir, Vec::new());
        let mut old = all(AMP_PATH).into_iter().find(|s| s.name == "Rope Bridge").expect("it");
        old.values.iter_mut().find(|(k, _)| k == "vib_speed").expect("its speed").1 = 0.3;
        let bridge = as_it_was(&old).swap_remove(1);
        assert!(ledger.hand(&file_of("Rope Bridge"), bridge.as_bytes()));
        let mut gone = all(AMP_PATH).swap_remove(0);
        (gone.name, gone.category, gone.start) = ("Lost Property Office", "Experimental", false);
        assert!(ledger.hand(&file_of(gone.name), as_it_was(&gone)[1].as_bytes()));
        drop(ledger);
        assert_eq!(seed(AMP_PATH, &dir), all(AMP_PATH).len() - 19);
        assert_eq!(file_text(&dir.join(file_of("Rope Bridge"))), bridge, "a file this build did not write was written over");
        let sounds = crate::desktop::preset_sounds_in(&dir, AMP_PATH, &|_| false);
        assert_eq!(sounds.saved.len(), all(AMP_PATH).len() + 1);
        for name in ["Rope Bridge", "Lost Property Office"] {
            let p = sounds.saved.iter().find(|p| p.name == name).expect("it is on the menu");
            assert!(!p.values.is_empty() && p.board.as_ref().is_some_and(|b| b.len() == AMP_PEDALS), "{name}");
        }
        assert_eq!(seed(AMP_PATH, &dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
