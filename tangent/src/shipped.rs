//! **What Tangent ships onto the user's shelves, and how it gets there.**
//!
//! Two packs, both the owner's own work: three impulse responses captured
//! with the IR unit's wizard from his Alesis Quadraverb on 2026-09-05
//! (`assets/irs/README.md`), and two drum kits built on the pad strip
//! (`assets/kits/README.md`). They exist so that a fresh install is not an
//! empty IR browser and an empty Load Kit panel. The owner: "make sure a user
//! can see them immediately after installing and opening IR (Experimental)"
//! and "make my 2 kits available as well OOB to load from the default loading
//! Tangent media presets drums".
//!
//! **Compiled in with `include_bytes!`**, the way the click and the DX7 bank
//! are, and for the same reason: one road on all three platforms, with
//! nothing for a packaging script to forget — the Linux tarballs have already
//! shipped once without a library nothing declared, and an asset copied at
//! package time is the same shape of fault. Four megabytes on the binary,
//! once.
//!
//! **Written to a shelf once, ever.** [`seed`] puts each file into its folder
//! when it is not there and writes its name to a stamp beside it; a file that
//! is later deleted stays deleted, because a shelf that resurrects what
//! somebody threw away is a shelf nobody trusts. A file the user already has
//! under the same name — the owner's own folders, for one — is left exactly
//! as it is, and stamped as accounted for.
//!
//! The stamp is a [`Ledger`], and the units' factory presets are handed over
//! through the same one (`crate::factory`): what they ship is written in the
//! source rather than in files, and the rule about once each is this rule.

use std::io::Write;
use std::path::{Path, PathBuf};

/// A pack: files by the name they ship under.
pub type Pack = &'static [(&'static str, &'static [u8])];

/// The impulse responses, for the `IRs` shelf.
///
/// The names are the owner's own, verbatim — unit and program in the name,
/// the way the wizard's field had them — so a shelf that already holds his
/// captures gains nothing twice.
pub const IRS: Pack = &[
    (
        "HOLMES'PLATE (ALESIS QUADRAVERB).wav",
        include_bytes!("../../assets/irs/HOLMES'PLATE (ALESIS QUADRAVERB).wav"),
    ),
    (
        "KINGS CHAMBER (ALESIS QUADRAVERB).wav",
        include_bytes!("../../assets/irs/KINGS CHAMBER (ALESIS QUADRAVERB).wav"),
    ),
    (
        "TAJ MAHAL modw (ALESIS QUADRAVERB).wav",
        include_bytes!("../../assets/irs/TAJ MAHAL modw (ALESIS QUADRAVERB).wav"),
    ),
];

/// The drum kits, for the `Presets/Tangent Drums` drawer — the folder Load
/// Kit opens on (`DRUM_PRESET_FOLDER`). Self-contained: every sample is
/// embedded in the `.kit`.
pub const KITS: Pack = &[
    ("CR78.kit", include_bytes!("../../assets/kits/CR78.kit")),
    ("LinnDrum.kit", include_bytes!("../../assets/kits/LinnDrum.kit")),
];

/// The stamp beside the files: one shipped name per line. Hidden, and
/// neither a WAV nor a `.kit`, so no shelf's scan or panel filter lists it
/// and no browser verb touches it.
pub const STAMP: &str = ".shipped";

/// Put a pack on a shelf, each file once. Answers how many were written.
/// The rules are [`Ledger`]'s.
pub fn seed(root: &Path, pack: Pack) -> usize {
    let mut ledger = Ledger::of(root, Vec::new());
    pack.iter().filter(|(name, bytes)| ledger.owes(name) && ledger.hand(name, bytes)).count()
}

/// **What one folder has been handed, by file name**: the [`STAMP`] beside
/// the files, read, and the one way anything is written into the folder and
/// noted there.
///
/// A name in it is never handed over again, whatever has become of the file:
/// that is the "stays deleted" half. A name not in it is written only when
/// nothing stands under it, and noted either way. A file that could not be
/// written is not noted, so a folder that was full or locked gets another
/// try next time rather than a line saying it was done.
pub struct Ledger {
    root: PathBuf,
    done: Vec<String>,
    /// Names the folder had been given before it kept a stamp, to be written
    /// down with the first new one.
    unsaid: Vec<String>,
    /// The stamp, open to be added to, once something has been due.
    stamp: Option<std::fs::File>,
    /// The stamp is there and cannot be read or added to. What it says is
    /// not known, so nothing is owed: a preset less is a smaller fault than
    /// one that was thrown away coming back.
    shut: bool,
}

impl Ledger {
    /// The ledger of `root`. `before` is what a folder with NO stamp is taken
    /// to have been given already, for a folder an older build filled by
    /// another rule; a folder that is not there has been given nothing.
    pub fn of(root: &Path, before: Vec<String>) -> Self {
        let mut ledger =
            Ledger { root: root.to_owned(), done: Vec::new(), unsaid: Vec::new(), stamp: None, shut: false };
        match std::fs::read(root.join(STAMP)) {
            Ok(text) => ledger.done = String::from_utf8_lossy(&text).lines().map(str::to_owned).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if root.is_dir() {
                    ledger.done.clone_from(&before);
                    ledger.unsaid = before;
                }
            }
            Err(_) => ledger.shut = true,
        }
        ledger
    }

    /// Whether `name` has never been handed over here.
    pub fn owes(&self, name: &str) -> bool {
        !self.shut && !self.done.iter().any(|d| d == name)
    }

    /// Hand `name` over: write it if nothing stands under it, and note it.
    /// Answers whether it was written.
    ///
    /// The folder is made on the way: it is the app's own, exactly as
    /// `panel_start` treats it, and a fresh install has no other reason to
    /// have made it yet. The file is written beside and renamed, so a disk
    /// that fills half way leaves nothing under the name that the next try
    /// would take for the user's.
    pub fn hand(&mut self, name: &str, bytes: &[u8]) -> bool {
        if !self.open() {
            return false;
        }
        let target = self.root.join(name);
        // Not `exists`, which follows a link: a link of the user's to a disk
        // that is not mounted is still theirs.
        if target.symlink_metadata().is_ok() {
            self.note(name);
            return false;
        }
        if self.put(name, bytes).is_err() {
            return false;
        }
        self.note(name);
        true
    }

    /// **Write `name` again where it is still, to the byte, one of `was`**:
    /// what an earlier build put there and nobody has touched. Answers whether
    /// it did. Anything else under the name is somebody's, a link among it,
    /// and so is a name that is not there; those are no error. One is a file
    /// that could not be read or written, which is then as it was.
    pub fn renew(&self, name: &str, was: &[&[u8]], bytes: &[u8]) -> std::io::Result<bool> {
        let target = self.root.join(name);
        match target.symlink_metadata() {
            Ok(m) if m.is_file() => {}
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        }
        if !was.contains(&std::fs::read(&target)?.as_slice()) {
            return Ok(false);
        }
        self.put(name, bytes).map(|()| true)
    }

    /// Written beside and renamed, so that what stands under `name` is always
    /// a whole file.
    fn put(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let part = self.root.join(format!(".{name}.part"));
        let done = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, self.root.join(name)));
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        done
    }

    /// Write `name` down as accounted for, and nothing else.
    pub fn note(&mut self, name: &str) {
        if self.open() {
            if let Some(stamp) = self.stamp.as_mut() {
                let _ = writeln!(stamp, "{name}");
            }
            self.done.push(name.to_owned());
        }
    }

    /// **The stamp is opened before anything is written into the folder**, so
    /// a folder that cannot be noted in is given nothing it would be given
    /// again; and it is there from the first file on, so a folder filled only
    /// half way is not taken for one from before stamps.
    fn open(&mut self) -> bool {
        if self.shut {
            return false;
        }
        if self.stamp.is_none() {
            let opened = std::fs::create_dir_all(&self.root).and_then(|()| {
                std::fs::OpenOptions::new().create(true).append(true).open(self.root.join(STAMP))
            });
            let Ok(mut stamp) = opened else {
                self.shut = true;
                return false;
            };
            for name in self.unsaid.drain(..) {
                let _ = writeln!(stamp, "{name}");
            }
            self.stamp = Some(stamp);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{seed, Ledger, IRS, KITS, STAMP};

    fn shelf(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "tangent-shipped-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    /// **A fresh shelf gets the whole IR pack, the scan lists every file
    /// with a real length, and what is deleted stays deleted.**
    ///
    /// Revert-check performed: drop the stamp read from `seed` and the
    /// deleted file comes back on the third call, which the last assert
    /// names.
    #[test]
    fn the_irs_land_once_and_a_deleted_one_stays_deleted() {
        let root = shelf("irs");
        assert_eq!(seed(&root, IRS), IRS.len(), "a fresh shelf did not get the pack");
        for (name, bytes) in IRS {
            let on_disk = std::fs::read(root.join(name)).expect("the file was written");
            assert_eq!(on_disk.len(), bytes.len(), "{name} landed short");
        }
        // The shelf's own scanner sees them, as WAVs with a duration — which
        // is what the browser lists and what the unit loads.
        let rows = crate::desktop::scan_ir_rows(&root);
        assert_eq!(rows.len(), IRS.len(), "the scan does not list the pack");
        for row in &rows {
            assert!(row.seconds > 1.0, "{} scans as {} s", row.name, row.seconds);
            assert!(
                IRS.iter().any(|(n, _)| n.trim_end_matches(".wav") == row.name),
                "the scan lists a name the pack does not ship: {}",
                row.name
            );
        }
        // Nothing twice.
        assert_eq!(seed(&root, IRS), 0, "a second launch wrote the pack again");
        // Thrown away is thrown away.
        let gone = root.join(IRS[0].0);
        std::fs::remove_file(&gone).expect("delete one");
        assert_eq!(seed(&root, IRS), 0);
        assert!(!gone.exists(), "a deleted impulse response came back");
        assert!(root.join(STAMP).is_file(), "no stamp was left");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **The kits land as kits Load Kit can open**: every one reads back
    /// through the same reader the LOAD chip uses, with pads and with the
    /// samples embedded — a kit shipped as paths alone would be a kit that
    /// plays nothing on any machine but the owner's.
    #[test]
    fn the_kits_land_and_read_back_whole() {
        let root = shelf("kits");
        assert_eq!(seed(&root, KITS), KITS.len(), "a fresh drawer did not get the kits");
        for (name, _) in KITS {
            let kit = tangent_ui::drumpad::KitPreset::load(&root.join(name))
                .unwrap_or_else(|e| panic!("{name} does not read back: {e}"));
            assert!(!kit.pads.is_empty(), "{name} has no pads");
            assert!(!kit.media.is_empty(), "{name} carries no samples");
            assert!(
                kit.pads.iter().all(|p| p.blob.is_some()),
                "{name} has a pad that points at a file instead of embedded audio"
            );
        }
        assert_eq!(seed(&root, KITS), 0, "a second launch wrote the kits again");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A file the user already has under a shipped name is left alone.**
    /// The owner's own shelves hold these files under these names; the seed
    /// must not write over his captures with the copy of them it carries.
    #[test]
    fn a_file_already_on_the_shelf_is_not_written_over() {
        let root = shelf("theirs");
        std::fs::create_dir_all(&root).expect("the shelf");
        let mine = root.join(IRS[1].0);
        std::fs::write(&mine, b"the user's own capture").expect("write");
        assert_eq!(seed(&root, IRS), IRS.len() - 1, "the pack counted the user's file as its own");
        assert_eq!(
            std::fs::read(&mine).expect("read"),
            b"the user's own capture",
            "the user's file was written over"
        );
        assert!(
            std::fs::read_to_string(root.join(STAMP))
                .expect("stamp")
                .lines()
                .any(|l| l == IRS[1].0),
            "the user's file was not stamped as accounted for"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **A folder whose first filling was cut off is not taken for one from
    /// before stamps.** The stamp is there before the first file is, so the
    /// names an old folder would be credited with are still owed to it; and
    /// an old folder, which has files and no stamp, is credited with them.
    ///
    /// Seen to fail with the stamp opened after the file is written: "the
    /// folder was made and left without its stamp".
    #[test]
    fn a_first_filling_cut_off_is_finished_and_not_taken_for_an_old_folder() {
        let root = shelf("cut-off");
        let _ = std::fs::remove_dir_all(&root);
        let before = || vec!["Old.txt".to_owned()];
        let mut ledger = Ledger::of(&root, before());
        assert!(ledger.owes("Old.txt"), "a folder that is not there has been given nothing");
        // A name inside a folder that does not exist cannot be written, which
        // is the disk filling up on the first file.
        assert!(!ledger.hand("nowhere/First.txt", b"1"));
        drop(ledger);
        assert!(root.join(STAMP).is_file(), "the folder was made and left without its stamp");
        assert!(Ledger::of(&root, before()).owes("Old.txt"), "a cut-off folder was taken for an old one");
        std::fs::remove_file(root.join(STAMP)).expect("the stamp goes");
        assert!(!Ledger::of(&root, before()).owes("Old.txt"), "an old folder was not credited with its files");
        let _ = std::fs::remove_dir_all(&root);
    }
}
