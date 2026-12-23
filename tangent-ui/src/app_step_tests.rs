//! **The arrows of the FM instrument, the drum pad and the IR's browser**
//! (`app_step.rs`): which one is next, what a run leaves in the undo history,
//! and what a run of kits leaves in the project's folder.

use super::step::{next_of, PATCH_STUCK};
use super::tests::{headless, headless_with, project_scratch};
use super::*;
use crate::desk_id::{SeatBay, TrackId};
use crate::ports::{BuiltinFace, BuiltinFaceParam, CartridgeInfo};
use crate::recorder::RecorderRequest as R;
use std::path::{Path, PathBuf};

/// **The next row, the one before it, and both ends.** From nowhere it is the
/// first or the last; from a row the filter hides, its neighbour on that side.
#[test]
fn a_step_goes_to_the_neighbour_and_wraps() {
    let rows = [2, 5, 9];
    assert_eq!(next_of(&rows, Some(2), 1), Some(5));
    assert_eq!(next_of(&rows, Some(5), -1), Some(2));
    assert_eq!(next_of(&rows, Some(9), 1), Some(2), "past the end");
    assert_eq!(next_of(&rows, Some(2), -1), Some(9), "past the beginning");
    assert_eq!(next_of(&rows, None, 1), Some(2), "from nowhere, forward");
    assert_eq!(next_of(&rows, None, -1), Some(9), "from nowhere, back");
    assert_eq!(next_of(&rows, Some(6), 1), Some(9), "from a hidden row, forward");
    assert_eq!(next_of(&rows, Some(6), -1), Some(5), "from a hidden row, back");
    assert_eq!(next_of(&[4], Some(4), 1), Some(4), "the only one");
    assert_eq!(next_of(&[], None, 1), None, "nothing to step");
}

// ── the FM instrument ───────────────────────────────────────────────────────

/// What the app has asked the host for since it was last looked at.
fn asked(app: &mut TangentApp) -> Vec<R> {
    std::iter::from_fn(|| app.take_recorder_request()).collect()
}

/// A bank whose fourth, fifth and last places hold nobody's patch.
fn a_bank() -> CartridgeInfo {
    CartridgeInfo {
        bank: "ROM1A".to_owned(),
        voices: (0..32).map(|i| format!("{} {i}", if i % 2 == 0 { "BRASS" } else { "PIANO" })).collect(),
        blank: vec![3, 4, 31],
        ..Default::default()
    }
}

/// The FM instrument on track 2 with its picker open on a bank.
fn a_picker() -> TangentApp {
    let (_, mut app) = headless(Caps::DESKTOP);
    app.set_insert(1, 0, Some(dialogs::BUILTIN_PATH));
    app.apply_dialog_action(DialogAction::ShowPatches { slot: 1 });
    app.set_cartridge(a_bank());
    asked(&mut app);
    app
}

fn lit(app: &TangentApp) -> (Option<usize>, Option<usize>) {
    match &app.dialog {
        Some(Dialog::PatchPicker { selected, staged_selected, .. }) => (*selected, *staged_selected),
        _ => panic!("the picker closed"),
    }
}

fn step(app: &mut TangentApp, by: i32) {
    app.apply_dialog_action(DialogAction::StepPatch { slot: 1, by });
}

/// **The arrows walk the rows the filter shows and pass over the blank
/// places**, light the row they land on, and ask for its sound.
///
/// Undone (`steppable_patches` answering `visible_patches` whole), the third
/// press lands on place 4, which holds nobody's patch.
#[test]
fn the_arrows_walk_what_the_picker_shows() {
    let mut app = a_picker();
    for want in [1, 2, 5] {
        step(&mut app, 1);
        assert_eq!(lit(&app), (Some(want), None));
        assert_eq!(app.settings.rows[1].dx7.patch, want, "the strip is not set to the row that is lit");
        assert_eq!(asked(&mut app), [R::ChoosePatch { slot: 1, index: want }]);
    }
    step(&mut app, -1);
    assert_eq!(lit(&app).0, Some(2), "back over the blanks");
    // The filter shows the odd ones, of which 31 is blank.
    if let Some(Dialog::PatchPicker { filter, .. }) = app.dialog.as_mut() {
        *filter = "piano".to_owned();
    }
    for (by, want) in [(1, 5), (-1, 1), (-1, 29), (1, 1)] {
        step(&mut app, by);
        assert_eq!(lit(&app).0, Some(want), "stepping {by} with the filter on");
    }
    if let Some(Dialog::PatchPicker { filter, .. }) = app.dialog.as_mut() {
        *filter = "no such patch".to_owned();
    }
    asked(&mut app);
    step(&mut app, 1);
    assert_eq!((lit(&app).0, asked(&mut app)), (Some(1), Vec::new()), "a step with nothing to step did something");
}

/// **From the patch in the binary, which is in no bank, the next is the first
/// and the previous is the last.**
#[test]
fn from_the_built_in_patch_a_step_goes_into_the_bank() {
    for (by, want) in [(1, 0), (-1, 30)] {
        let mut app = a_picker();
        if let Some(Dialog::PatchPicker { selected, .. }) = app.dialog.as_mut() {
            *selected = None;
        }
        step(&mut app, by);
        assert_eq!(lit(&app).0, Some(want), "stepping {by}");
    }
}

/// **A run of presses is one undo moment**, from where it began to where it
/// ended, and one Cmd+Z takes all of it. A hand that rested, or did something
/// else, has begun another; a run that is back where it began leaves none.
///
/// Undone (`step_ends` without the lines that take the run's moment away),
/// three presses are three moments.
#[test]
fn a_run_of_patches_is_one_moment() {
    let mut app = a_picker();
    app.undo_commit();
    let moments = app.history.len();
    let patch = |app: &TangentApp| app.settings.rows[1].dx7.patch;
    for _ in 0..3 {
        step(&mut app, 1);
    }
    assert_eq!((patch(&app), app.history.len()), (5, moments + 1), "a run of three");
    app.undo();
    assert_eq!(patch(&app), 0, "one undo took part of the run");
    app.redo();
    assert_eq!(patch(&app), 5, "one redo put part of the run back");

    // Rested.
    app.rest_the_run();
    step(&mut app, 1);
    assert_eq!((patch(&app), app.history.len()), (6, moments + 2), "after a rest");
    // Something else done in between, and the run after it stands alone.
    app.settings.rows[0].gain = 0.25;
    app.undo_commit();
    step(&mut app, 1);
    step(&mut app, 1);
    assert_eq!((patch(&app), app.history.len()), (8, moments + 4), "after another edit");
    // And an edit nobody committed is not swallowed by the step after it.
    app.settings.rows[0].gain = 0.5;
    step(&mut app, 1);
    assert_eq!(app.history.len(), moments + 6, "an edit went into the run");
    app.undo();
    assert_eq!((patch(&app), app.settings.rows[0].gain), (8, 0.5), "the undo of the step took the edit too");

    // There and back again.
    app.rest_the_run();
    let moments = app.history.len() - 1;
    step(&mut app, 1);
    step(&mut app, -1);
    assert_eq!((patch(&app), app.history.len()), (8, moments), "a run back to its beginning left a moment");
}

/// **While a slot of the bank being built plays, the arrows step that bank**:
/// the filled slots, and nothing is written down, as a click there writes
/// nothing.
#[test]
fn a_staged_patch_steps_the_staged_bank() {
    let mut app = a_picker();
    let mut slots = vec![None; 32];
    for i in [1, 6, 7] {
        slots[i] = Some(format!("MINE {i}"));
    }
    app.set_staged_bank(slots);
    if let Some(Dialog::PatchPicker { selected, staged_selected, .. }) = app.dialog.as_mut() {
        (*selected, *staged_selected) = (None, Some(6));
    }
    app.undo_commit();
    let (moments, patch) = (app.history.len(), app.settings.rows[1].dx7.patch);
    for want in [7, 1, 6] {
        step(&mut app, 1);
        assert_eq!(lit(&app), (None, Some(want)));
        assert_eq!(asked(&mut app), [R::ChooseStaged { slot: 1, index: want }]);
    }
    assert_eq!((app.history.len(), app.settings.rows[1].dx7.patch), (moments, patch), "a staged step was written down");
}

/// **The editor's arrows open it on the next patch**: the choice first, which
/// is when the host puts the edit it was on into the staged bank, and then
/// the new patch, its name with it. An edit with nowhere to go stops the step
/// and says so.
///
/// Undone (the `stuck` lines taken out), the strip plays the next patch while
/// the editor still holds the one before.
#[test]
fn the_editor_steps_and_never_leaves_an_edit_behind() {
    let mut app = a_picker();
    app.apply_dialog_action(DialogAction::EditPatch { slot: 1 });
    let edit = |name: &str, stuck: bool| crate::ports::PatchEdit { name: name.to_owned(), stuck, ..Default::default() };
    app.set_patch_edit(edit("BRASS 0", false), None);
    asked(&mut app);
    step(&mut app, 1);
    assert_eq!(asked(&mut app), [R::ChoosePatch { slot: 1, index: 1 }, R::EditPatch { slot: 1 }]);
    // The host's answers: where the edit went, then the patch.
    app.set_bank_note("Your edit was kept.".to_owned());
    app.set_patch_edit(edit("PIANO 1", false), None);
    let shows = |app: &TangentApp| match &app.dialog {
        Some(Dialog::PatchEditor { name, note, staged, .. }) => (name.clone(), note.clone(), *staged),
        _ => panic!("the editor closed"),
    };
    assert_eq!(shows(&app), ("PIANO 1".to_owned(), "Your edit was kept.".to_owned(), None));

    app.set_patch_edit(edit("PIANO 1", true), None);
    step(&mut app, 1);
    assert_eq!(asked(&mut app), [], "an edit with nowhere to go was left");
    assert_eq!(app.settings.rows[1].dx7.patch, 1);
    assert_eq!(shows(&app).1, PATCH_STUCK);

    // Opened from a staged slot, it steps that bank.
    let mut slots = vec![None; 32];
    slots[2] = Some("MINE".to_owned());
    slots[9] = Some("MINE TOO".to_owned());
    app.set_staged_bank(slots);
    app.apply_dialog_action(DialogAction::EditStaged { slot: 1, index: 2 });
    asked(&mut app);
    step(&mut app, 1);
    assert_eq!(asked(&mut app), [R::ChooseStaged { slot: 1, index: 9 }, R::EditStaged { slot: 1, index: 9 }]);
    assert_eq!(shows(&app).2, Some(9));
}

/// **An undo of a patch is heard and seen**: the host is asked for the voice
/// the setting is back on, and an open picker lights its row. Another track's
/// instrument is asked for nothing.
///
/// Undone (`fm_follows_the_desk` taken out of `undo_apply`), the setting goes
/// back and the instrument plays on with the patch that was undone.
#[test]
fn an_undo_of_a_patch_is_heard() {
    let mut app = a_picker();
    app.set_insert(0, 0, Some(dialogs::BUILTIN_PATH));
    app.apply_dialog_action(DialogAction::ChoosePatch { slot: 1, index: 7 });
    asked(&mut app);
    app.undo();
    assert_eq!(asked(&mut app), [R::ChoosePatch { slot: 1, index: 0 }]);
    assert_eq!(lit(&app).0, Some(0), "the picker lights the patch that was undone");
    app.redo();
    assert_eq!(asked(&mut app), [R::ChoosePatch { slot: 1, index: 7 }]);

    // Another bank: its names are asked for as well.
    app.set_dx7_cartridge_of(1, "/banks/ROM2B.syx".to_owned());
    asked(&mut app);
    app.undo();
    assert_eq!(asked(&mut app), [R::ChoosePatch { slot: 1, index: 7 }, R::LoadStripCartridge { strip: 1 }]);
    // An undo that moved no patch asks for none.
    app.settings.rows[0].gain = 0.25;
    app.undo_commit();
    app.undo();
    assert_eq!(asked(&mut app), []);
}

// ── the drum pad's kits ─────────────────────────────────────────────────────

/// A project with media, a drawer of kits, and an app with the drum panel on
/// its first track.
struct Pads {
    root: PathBuf,
    media: PathBuf,
    app: TangentApp,
}

impl Drop for Pads {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// `n` bytes nobody else's sample has.
fn sound(of: u8, n: usize) -> Vec<u8> {
    vec![of; n]
}

impl Pads {
    fn new(tag: &str) -> Self {
        let root = project_scratch(tag);
        let project = root.join("Projects").join("song");
        std::fs::create_dir_all(project.join("media")).expect("media");
        std::fs::create_dir_all(root.join("Presets").join(dialogs::DRUMPAD_NAME)).expect("the drawer");
        let settings =
            Settings { preset_dir: Some(root.join("Presets").to_string_lossy().into_owned()), ..Settings::default() };
        let (_ctx, mut app) = headless_with(Caps::DESKTOP, settings);
        let doc = crate::arrangement::doc_in(&project);
        crate::arrangement::Arrangement::default().save_to(&doc);
        app.open_project(&doc);
        Self { media: project.join("media"), root, app }
    }

    fn drawer(&self) -> PathBuf {
        self.root.join("Presets").join(dialogs::DRUMPAD_NAME)
    }

    /// A kit in the drawer that carries `samples`, from key 36 up.
    fn kit(&self, name: &str, samples: &[(&str, Vec<u8>)]) {
        let preset = crate::drumpad::KitPreset {
            name: name.to_owned(),
            master: 0.5,
            pads: samples
                .iter()
                .enumerate()
                .map(|(i, (file, _))| crate::drumpad::KitPad {
                    key: 36 + i,
                    file: PathBuf::from("/nowhere").join(file),
                    name: String::new(),
                    params: recorder::DrumPadParams { gain: 0.75, tune: -3.5, ..Default::default() },
                    blob: Some(i),
                })
                .collect(),
            media: samples
                .iter()
                .map(|(file, bytes)| crate::drumpad::KitBlob { name: (*file).to_owned(), bytes: bytes.clone() })
                .collect(),
        };
        preset.save(&self.drawer().join(name)).expect("a kit file");
    }

    /// Four kits, each with a `Kick.wav` of its own.
    fn four(tag: &str) -> Self {
        let p = Self::new(tag);
        for (i, name) in ["Alpha", "bravo", "Charlie", "delta"].iter().enumerate() {
            let own = format!("{name}.wav");
            p.kit(name, &[("Kick.wav", sound(1 + i as u8, 400)), (own.as_str(), sound(11 + i as u8, 300))]);
        }
        p
    }

    fn step(&mut self, by: i32) -> String {
        self.app.kit_step(by);
        assert_eq!(self.app.track.error, "", "the step complained");
        self.app.kit_name().to_owned()
    }

    /// What is in the project's media folder.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.media)
            .expect("the media folder")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// What the pad on `key` plays.
    fn plays(&self, key: usize) -> Vec<u8> {
        let path = &self.app.drumpad().pads[key].path;
        assert!(!path.is_empty(), "pad {key} is empty");
        std::fs::read(self.media.parent().expect("the project").join(path)).expect("the pad's file")
    }

    fn track(&self) -> TrackId {
        self.app.drumpad_track()
    }
}

/// **The kits by name, whatever the case, round and round**, and each plays
/// its own samples under a name the others use too. What is not a kit in the
/// drawer is not stepped to, and one that cannot be read is passed over and
/// named.
///
/// Undone (`kits_in` left unsorted, or the loop's `passed` arm returning), the
/// order is the disk's, or a broken file stops the hand there.
#[test]
fn the_kits_are_stepped_by_name() {
    let mut p = Pads::four("kitnames");
    std::fs::write(p.drawer().join("notes.txt"), "not a kit").expect("a file");
    std::fs::write(p.drawer().join("._Alpha.kit"), "a shadow").expect("a file");
    for (i, want) in ["Alpha", "bravo", "Charlie", "delta", "Alpha"].iter().enumerate() {
        assert_eq!(p.step(1), *want);
        assert_eq!(p.plays(36), sound(1 + (i % 4) as u8, 400), "{want} plays another kit's kick");
        assert_eq!(p.app.drumpad().pads[37].params.tune, -3.5);
        assert_eq!(p.app.drumpad().master, 0.5);
    }
    assert_eq!(p.step(-1), "delta", "back past the first");

    std::fs::write(p.drawer().join("beta.kit"), "TGKIT2\nnot a number\n").expect("a broken kit");
    assert_eq!(p.step(1), "Alpha");
    p.app.kit_step(1);
    assert_eq!(p.app.kit_name(), "bravo", "the broken kit was not passed over");
    assert!(p.app.track.error.contains("beta"), "it was not named: {}", p.app.track.error);
}

/// **From nowhere the next is the first and the previous the last**, and a
/// drawer with nothing in it says so and changes nothing.
#[test]
fn from_no_kit_a_step_takes_the_first_or_the_last() {
    let mut p = Pads::four("kitnone");
    assert_eq!(p.step(-1), "delta");
    let mut p = Pads::new("kitempty");
    p.app.kit_step(1);
    assert!(p.app.track.error.contains("no kits"), "said: {}", p.app.track.error);
    assert!(!p.app.kits_to_step(), "the arrows are lit over an empty drawer");
    assert!(p.files().is_empty());
}

/// **A run of steps leaves the samples of the last kit and no other**, and
/// the samples of the kit it began from, which its undo goes back to. One
/// Cmd+Z takes the whole run, and the pads it brings back have their files.
///
/// Undone (`clear_left_samples` taken out of `land_kit`), four kits' samples
/// are in the project. Undone (`step_ends` keeping every moment), the undo
/// lands on the kit before the last.
#[test]
fn a_run_leaves_the_last_kits_samples_and_one_moment() {
    let mut p = Pads::four("kitrun");
    p.kit("0 own", &[("Own.wav", sound(99, 200))]);
    assert_eq!(p.step(1), "0 own");
    p.app.rest_the_run();
    let (moments, began) = (p.app.history.len(), p.app.drumpad().clone());

    for want in ["Alpha", "bravo", "Charlie", "delta"] {
        assert_eq!(p.step(1), want);
        // At every step, not only at the end.
        let own = format!("{want}.wav");
        let files = p.files();
        assert_eq!(files.len(), 3, "after {want}: {files:?}");
        assert!(files.contains(&own) && files.contains(&"Own.wav".to_owned()), "after {want}: {files:?}");
        assert_eq!(p.plays(36), sound(want.to_lowercase().as_bytes()[0] - b'a' + 1, 400));
    }
    assert_eq!(p.app.history.len(), moments + 1, "a run of four is not one moment");

    p.app.undo();
    assert_eq!(*p.app.drumpad(), began, "one undo did not take the run back");
    assert_eq!(p.plays(36), sound(99, 200), "the kit it went back to has lost its sample");
    assert_eq!(p.app.kit_name(), "0 own", "the panel still names the kit that was undone");
    p.app.redo();
    assert_eq!(p.app.kit_name(), "delta");
    assert_eq!(p.plays(36), sound(4, 400), "the redo has lost its sample");

    // The next run begins where the pads are, and leaves what the undo of it
    // needs.
    p.app.rest_the_run();
    assert_eq!(p.step(-1), "Charlie");
    assert!(p.files().contains(&"delta.wav".to_owned()), "the undo of this step has nothing to play");
}

/// **There and back leaves nothing**: no moment, and no file.
#[test]
fn a_run_back_to_where_it_began_leaves_nothing() {
    let mut p = Pads::four("kitback");
    p.step(1);
    p.app.rest_the_run();
    let (moments, files) = (p.app.history.len(), p.files());
    p.step(1);
    p.step(1);
    p.step(-1);
    assert_eq!(p.step(-1), "Alpha");
    assert_eq!((p.app.history.len(), p.files()), (moments, files));
}

/// **A file the run did not make is never taken away**, however like one it
/// is: somebody's own sample with the kit's very name and bytes, which the
/// pads used while the kit was on them; and one of another name.
///
/// Undone (`lay_sample` answering that it made what it only found), the
/// person's own file is gone after the second step.
#[test]
fn a_file_of_somebodys_own_is_never_taken_away() {
    let mut p = Pads::four("kitown");
    std::fs::write(p.media.join("Kick.wav"), sound(1, 400)).expect("their kick, which is Alpha's too");
    std::fs::write(p.media.join("Vocal.wav"), sound(77, 900)).expect("their vocal");
    assert_eq!(p.step(1), "Alpha");
    assert_eq!(p.app.drumpad().pads[36].path, "media/Kick.wav", "the same sample was copied beside itself");
    for _ in 0..5 {
        p.step(1);
    }
    let have = |name: &str| std::fs::read(p.media.join(name)).ok();
    assert_eq!(have("Kick.wav"), Some(sound(1, 400)), "their kick");
    assert_eq!(have("Vocal.wav"), Some(sound(77, 900)), "their vocal");
}

/// **A file the run made is somebody's the moment they change it**, and the
/// moment anything else in the session names it: a sample waiting for a paste,
/// a sampler, an impulse, another track's pad, a moment an undo goes back to.
///
/// Undone (`untouched` answering yes, or `files_named` answering nothing),
/// each of them is a file gone.
#[test]
fn a_sample_somebody_took_up_stays() {
    // Changed since.
    let mut p = Pads::four("kitedited");
    p.step(1);
    let edited = p.media.join("Alpha.wav");
    std::fs::write(&edited, sound(200, 301)).expect("an edit");
    p.step(1);
    assert_eq!(std::fs::read(&edited).ok(), Some(sound(200, 301)), "a file somebody edited was taken away");
    assert!(!p.files().contains(&"Kick.wav".to_owned()), "and the one beside it, untouched, was kept");

    // Named by something else, one at a time.
    type Names = fn(&mut TangentApp, &Path);
    let ways: [(&str, Names); 5] = [
        ("a copied clip", |app, file| {
            app.clip_clipboard = vec![clip_at(&file.to_string_lossy(), 0, 0.0)];
        }),
        ("a sampler's file on its way", |app, file| {
            let bay = app.strip_slot_bay(recorder::StripRef::Row(1), 0).expect("a bay");
            app.sampler_load.push_back((bay, file.to_path_buf()));
        }),
        ("a bay's own", |app, file| {
            let bay = app.strip_slot_bay(recorder::StripRef::Row(1), 0).expect("a bay");
            let extra = vec![("ir_path".to_owned(), file.to_string_lossy().into_owned())];
            app.set_bay_face(bay, BuiltinFace { path: "@tangent-ir".to_owned(), extra, ..Default::default() });
        }),
        ("another case of the name", |app, _| {
            app.clip_clipboard = vec![clip_at("media/ALPHA.WAV", 0, 0.0)];
        }),
        ("a moment to go back to", |app, _| {
            // The run is over when something else is done, and what it left
            // is that moment's.
            app.settings.rows[0].gain = 0.25;
            app.undo_commit();
        }),
    ];
    for (i, (what, name)) in ways.into_iter().enumerate() {
        let mut p = Pads::four(&format!("kitnamed{i}"));
        p.step(1);
        let file = p.media.join("Alpha.wav");
        name(&mut p.app, &file);
        p.step(1);
        assert!(file.is_file(), "{what} has lost its file");
    }
}

/// **A sidecar that could not be written still has its samples**: what is on
/// the disk is the kit before, and a crash would open it.
///
/// Undone (`strings_in` taken out of `files_named`), the project on the disk
/// names a file that is gone.
#[cfg(unix)]
#[test]
fn a_kit_the_disk_still_has_keeps_its_samples() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut p = Pads::four("kitsidecar");
    p.step(1);
    let project = p.media.parent().expect("the project").to_path_buf();
    let lock = |to: u32| std::fs::set_permissions(&project, std::fs::Permissions::from_mode(to)).expect("permissions");
    lock(0o555);
    p.app.kit_step(1);
    lock(0o755);
    let sidecar = std::fs::read_to_string(crate::drumpad::DrumpadDoc::sidecar(&project.join("x"))).expect("a sidecar");
    assert!(sidecar.contains("Alpha.wav"), "the fixture wrote the sidecar after all");
    assert!(p.files().contains(&"Alpha.wav".to_owned()));
    // Written at the next step, it has nothing more to hold on to.
    p.step(1);
    assert!(!p.files().contains(&"Alpha.wav".to_owned()), "a sample nobody names was left: {:?}", p.files());
}

/// **A disk that will not take the samples leaves the kit that plays**, and
/// none of the part that arrived.
#[cfg(unix)]
#[test]
fn a_kit_that_cannot_be_written_changes_nothing() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut p = Pads::four("kitdisk");
    p.step(1);
    let (kit, files, moments) = (p.app.drumpad().clone(), p.files(), p.app.history.len());
    let lock = |to: u32| std::fs::set_permissions(&p.media, std::fs::Permissions::from_mode(to)).expect("permissions");
    lock(0o555);
    p.app.kit_step(1);
    lock(0o755);
    assert_eq!(*p.app.drumpad(), kit);
    assert_eq!((p.files(), p.app.history.len()), (files, moments));
    assert!(p.app.track.error.contains("could not be written"), "said: {}", p.app.track.error);
}

/// **Half a kit is taken away again**: one whose second sample the disk will
/// not have leaves none of the first in the project, is passed over, and is
/// named.
///
/// Undone (the clean-up of what was written left out), the first sample stays
/// for a kit that never landed.
#[test]
fn half_a_kit_leaves_nothing_behind() {
    let mut p = Pads::new("kithalf");
    p.kit("Alpha", &[("Kick.wav", sound(1, 400))]);
    // No file system here takes a name this long.
    let long = format!("{}.wav", "x".repeat(400));
    p.kit("bad", &[("Kick.wav", sound(2, 400)), (long.as_str(), sound(3, 50))]);
    assert_eq!(p.step(1), "Alpha");
    let (kit, files) = (p.app.drumpad().clone(), p.files());
    p.app.kit_step(1);
    assert!(p.app.track.error.contains("bad"), "the kit was not named: {}", p.app.track.error);
    assert_eq!(*p.app.drumpad(), kit);
    assert_eq!(p.files(), files);
}

/// **A project saved under another name in the middle of a run keeps the
/// samples it had**: it is a whole project on the disk, whoever is open now.
///
/// Two things hold it, each by itself, so undoing one alone does not show: the
/// history starts again with the save, which ends the run, and the run looks
/// at whose folder a file is in before it takes it away.
#[test]
fn a_project_left_behind_keeps_its_samples() {
    let mut p = Pads::four("kitsaveas");
    p.step(1);
    let (left, files) = (p.media.clone(), p.files());
    let target = p.root.join("Projects").join("copy");
    assert!(p.app.save_project_as(&target), "the copy was refused: {}", p.app.track.error);
    let media = p.app.project_doc().expect("a project").parent().expect("its folder").join("media");
    assert_ne!(media, left, "fixture: the project did not move");
    p.app.kit_step(1);
    assert_eq!(p.app.kit_name(), "bravo");
    p.media = left;
    assert_eq!(p.files(), files);
}

/// **A kit that carries no samples brings them from where they are**, and one
/// that is not there costs its own pad.
#[test]
fn a_kit_of_paths_brings_its_files_and_says_what_it_missed() {
    let mut p = Pads::new("kitpaths");
    let shelf = p.root.join("shelf");
    std::fs::create_dir_all(&shelf).expect("a shelf");
    std::fs::write(shelf.join("Tom.wav"), sound(5, 120)).expect("a tom");
    let pad = |key: usize, file: PathBuf| crate::drumpad::KitPad {
        key,
        file,
        name: "Tom".to_owned(),
        params: Default::default(),
        blob: None,
    };
    let preset = crate::drumpad::KitPreset {
        name: "Paths".to_owned(),
        master: 1.0,
        pads: vec![pad(36, shelf.join("Tom.wav")), pad(37, shelf.join("Gone.wav"))],
        media: Vec::new(),
    };
    preset.save(&p.drawer().join("Paths")).expect("a kit");
    p.app.kit_step(1);
    assert_eq!(p.plays(36), sound(5, 120));
    assert!(p.app.drumpad().pads[37].path.is_empty());
    assert_eq!(p.app.track.error, "1 of 2 samples could not be found");
    assert!(shelf.join("Tom.wav").is_file(), "the person's own sample was taken away");
}

/// **A name that comes free and is used again is told to the host**, which
/// keeps what it decoded by the path.
///
/// Undone (`spent` never filled), the third kit plays the first one's kick.
#[test]
fn a_name_used_again_is_told_to_the_host() {
    let mut p = Pads::four("kitagain");
    p.step(1);
    p.step(1);
    assert!(p.app.take_media_rewritten().is_empty(), "two kits, two names, and one was called rewritten");
    assert_eq!(p.app.drumpad().pads[36].path, "media/Kick 2.wav");
    p.step(1);
    assert_eq!(p.app.drumpad().pads[36].path, "media/Kick.wav", "the names climb for ever");
    assert_eq!(p.app.take_media_rewritten(), [p.media.join("Kick.wav")]);
    assert!(p.app.take_media_rewritten().is_empty(), "told twice");
    assert!(p.app.kits_name(&p.media.join("Kick.wav")));
    assert!(!p.app.kits_name(&p.media.join("Kick 2.wav")), "a kit that was left still names its file");
}

/// **A project opened again steps on from the kit that is on its pads**, which
/// it is not told and finds by looking at the drawer once; a pad somebody
/// turned makes it a kit of their own, and the first is next.
///
/// Undone (`kit_place` without its last arm), the first step from a reopened
/// project goes back to the first kit.
#[test]
fn a_reopened_project_steps_on_from_its_kit() {
    for (turned, want) in [(false, "delta"), (true, "Alpha")] {
        let mut p = Pads::four("kitreopen");
        for _ in 0..3 {
            p.step(1);
        }
        p.app.save_project_doc();
        let doc = p.app.project_doc().expect("a project").to_path_buf();
        let settings =
            Settings { preset_dir: Some(p.root.join("Presets").to_string_lossy().into_owned()), ..Settings::default() };
        let (_ctx, mut app) = headless_with(Caps::DESKTOP, settings);
        app.open_project(&doc);
        p.app = app;
        assert_eq!(p.plays(37), sound(13, 300), "the project came back with another kit");
        if turned {
            p.app.drumpad_mut().expect("a kit").pads[37].params.gain = 0.1;
        }
        assert_eq!(p.step(1), want, "turned: {turned}");
    }
}

/// **A kit put on by LOAD, or saved from the pads, is where the arrows step
/// from.**
#[test]
fn a_loaded_or_a_saved_kit_is_where_a_step_begins() {
    let mut p = Pads::four("kitload");
    p.app.apply_kit_preset(&p.drawer().join("bravo.kit"));
    assert_eq!(p.app.kit_name(), "bravo");
    assert_eq!(p.step(1), "Charlie");
    p.app.write_kit_preset(&p.drawer().join("cinder.kit"));
    assert_eq!(p.app.kit_name(), "cinder");
    assert_eq!(p.step(1), "delta");
    let track = p.track();
    assert_eq!(p.app.drumpad_kits[&track].pads[36].path, p.app.drumpad().pads[36].path);
}

/// **The drum panel's arrows under a hand**, whole frames of the app: a press
/// steps once, on the way down as LOAD beside it does, and letting go steps no
/// more; and in the pads' own window it is the same. The one the pointer is on
/// is lit, asked on the canvas only: a bare context lays the window over the
/// desk, whose ground takes the hover there and is not there in a real one.
///
/// Undone (`kit_arrows` answering a click of the mouse as well), the release
/// is a second step; and with the arrows sensing no drag, one held for a
/// second and a half goes dark.
#[test]
fn the_panels_arrows_step_once_a_press() {
    for windowed in [false, true] {
        let mut p = Pads::four(if windowed { "kitwindow" } else { "kitcanvas" });
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, crate::fonts::FontChoice::default(), None);
        // The card a first launch opens is a question over the panel.
        p.app.pending_welcome = None;
        p.app.settings.drumpad_window = windowed;
        p.app.dialog = None;
        p.app.open_drumpad();
        let mut clock = 0.0;
        let mut frame = |app: &mut TangentApp, events: Vec<egui::Event>| {
            clock += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1300.0, 720.0))),
                time: Some(clock),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| app.frame(ctx));
        };
        for _ in 0..3 {
            frame(&mut p.app, Vec::new());
        }
        assert_eq!(p.app.drumpad_windowed, windowed, "fixture: the pads are on the other surface");
        let panel = if windowed { p.app.drumpad_window_rect } else { p.app.drumpad_rect }.expect("the panel");
        let [back, on] = crate::drumpad_panel::Layout::new(panel).step_kit.map(|r| r.center());
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for (at, by, want) in [(on, 1, "Alpha"), (on, 1, "bravo"), (back, -1, "Alpha"), (back, -1, "delta")] {
            frame(&mut p.app, vec![egui::Event::PointerMoved(at)]);
            frame(&mut p.app, Vec::new());
            let lit = |down: bool| (!windowed).then_some((by, down));
            assert_eq!(p.app.drumpad_view().kit_hand, lit(false), "the arrow under the pointer is not lit");
            frame(&mut p.app, vec![button(at, true)]);
            assert_eq!(p.app.kit_name(), want, "windowed: {windowed}");
            frame(&mut p.app, Vec::new());
            assert_eq!(p.app.drumpad_view().kit_hand, lit(true), "a held arrow looks let go");
            if want == "delta" {
                // Longer than a click may last.
                (0..30).for_each(|_| frame(&mut p.app, Vec::new()));
                assert_eq!(p.app.drumpad_view().kit_hand, lit(true), "an arrow held for long looks let go");
                assert_eq!(p.app.kit_name(), want, "a held arrow steps by itself");
            }
            frame(&mut p.app, vec![button(at, false)]);
            frame(&mut p.app, Vec::new());
            assert_eq!(p.app.kit_name(), want, "letting go stepped again; windowed: {windowed}");
        }
        frame(&mut p.app, vec![egui::Event::PointerMoved(panel.center())]);
        frame(&mut p.app, Vec::new());
        assert_eq!(p.app.drumpad_view().kit_hand, None, "an arrow stays lit with the hand gone");
        // Only LOAD, SAVE and the arrows know there are kits at all.
        assert!(p.app.drumpad_view().kits);
    }
}

// ── the impulses ────────────────────────────────────────────────────────────

/// An IR on track 0 that plays `loaded`, and the folder its impulses are in.
fn an_ir(tag: &str, loaded: &str) -> (PathBuf, TangentApp, SeatBay) {
    let root = project_scratch(tag);
    for name in ["Hall.wav", "arena.wav", "Plate.wav", "notes.txt", ".hidden.wav"] {
        std::fs::write(root.join(name), "impulse").expect("a file");
    }
    std::fs::create_dir_all(root.join("Cabs.wav")).expect("a folder");
    std::fs::create_dir_all(root.join("more")).expect("a folder");
    std::fs::write(root.join("more").join("Barn.wav"), "impulse").expect("a file");
    let (_, mut app) = headless(Caps::DESKTOP);
    let bay = app.strip_slot_bay(recorder::StripRef::Row(0), 0).expect("track 0's first bay");
    app.set_plugin(bay, Some("@tangent-ir"));
    let knob = BuiltinFaceParam {
        id: 0,
        symbol: "mix".to_owned(),
        name: "mix".to_owned(),
        units: String::new(),
        default: 0.5,
        reading: String::new(),
        choices: Vec::new(),
        steps: 0,
        value: 0.25,
    };
    let extra = if loaded.is_empty() { Vec::new() } else { vec![named(&root.join(loaded))] };
    app.set_bay_face(bay, BuiltinFace { path: "@tangent-ir".to_owned(), params: vec![knob], extra, ..Default::default() });
    app.commit_undo_moment();
    let _ = app.take_bay_settings();
    (root, app, bay)
}

fn named(file: &Path) -> (String, String) {
    ("ir_path".to_owned(), file.to_string_lossy().into_owned())
}

/// What the host was asked to play, last.
fn plays(app: &mut TangentApp) -> Option<String> {
    let last = app.take_bay_settings().pop()?;
    assert_eq!(last.values, [("mix".to_owned(), 0.25)], "a step turned a knob");
    last.extra.iter().find(|(k, _)| k == "ir_path").map(|(_, v)| leaf_of(v))
}

fn leaf_of(path: &str) -> String {
    Path::new(path).file_name().expect("a file").to_string_lossy().into_owned()
}

/// **The impulses of the folder the browser stands in, by name, round and
/// round**: no folders, nothing that is no impulse, and one undo moment for
/// the run. With the browser in another folder than the impulse that plays,
/// that folder begins.
///
/// Undone (`step_ends` handed no settings), nothing of the run can be undone.
#[test]
fn the_impulses_of_the_folder_are_stepped() {
    let (root, mut app, bay) = an_ir("irstep", "arena.wav");
    let moments = app.history.len();
    for want in ["Hall.wav", "Plate.wav", "arena.wav", "Hall.wav"] {
        app.impulse_step(bay, 1);
        assert_eq!(plays(&mut app).as_deref(), Some(want));
    }
    app.impulse_step(bay, -1);
    app.impulse_step(bay, -1);
    assert_eq!(plays(&mut app).as_deref(), Some("Plate.wav"), "back past the first");
    assert_eq!(app.history.len(), moments + 1, "a run of six is not one moment");
    app.undo();
    assert_eq!(plays(&mut app).as_deref(), Some("arena.wav"), "the undo of the run");
    app.redo();
    assert_eq!(plays(&mut app).as_deref(), Some("Plate.wav"), "the redo of the run");

    let mut live = crate::faces::FaceLive { ir_dir: root.join("more").to_string_lossy().into_owned(), ..Default::default() };
    live.face.path = "@tangent-ir".to_owned();
    app.dialog = Some(Dialog::InsertFace { bay, live: Box::new(live) });
    app.impulse_step(bay, 1);
    assert_eq!(plays(&mut app).as_deref(), Some("Barn.wav"), "the browser's folder was not the one stepped");
    let shown = matches!(&app.dialog, Some(Dialog::InsertFace { live, .. }) if live.ir_reveal);
    assert!(shown, "the browser does not show the impulse it stepped to");
    let _ = std::fs::remove_dir_all(&root);
}

/// **An impulse picked by hand ends the run**: a pick makes no undo moment, so
/// without this the next step would go on with the run, and its undo would
/// jump back past the pick to where the run began.
///
/// Undone (`steps.picked` taken out of the `SetInsertIr` arm), the face says
/// the impulse of the step, and the undo plays the one from before the run.
#[test]
fn a_picked_impulse_ends_the_run() {
    let (root, mut app, bay) = an_ir("irpick", "arena.wav");
    app.impulse_step(bay, 1);
    let path = root.join("Plate.wav").to_string_lossy().into_owned();
    app.apply_dialog_action(DialogAction::SetInsertIr { bay, path });
    // The host binds it and says so.
    let mut face = app.bay_face(bay).expect("a face").clone();
    face.extra = vec![named(&root.join("Plate.wav"))];
    app.set_bay_face(bay, face.clone());
    assert_eq!(app.bay_face(bay).expect("a face").extra, face.extra, "the face goes on saying the step before the pick");
    app.impulse_step(bay, 1);
    assert_eq!(plays(&mut app).as_deref(), Some("arena.wav"), "past the last, round to the first");
    app.undo();
    assert_eq!(plays(&mut app).as_deref(), Some("Plate.wav"), "the undo went back past the pick");
    let _ = std::fs::remove_dir_all(&root);
}

/// **An IR with nothing loaded begins at the first**, of the folder impulses
/// are kept in, and a run back to the beginning leaves no moment.
#[test]
fn an_empty_ir_begins_at_the_first_impulse() {
    let (root, mut app, bay) = an_ir("irnone", "");
    app.settings.irs_dir = Some(root.to_string_lossy().into_owned());
    app.impulse_step(bay, 1);
    assert_eq!(plays(&mut app).as_deref(), Some("arena.wav"));
    app.rest_the_run();
    let moments = app.history.len();
    app.impulse_step(bay, 1);
    app.impulse_step(bay, -1);
    assert_eq!(app.history.len(), moments, "there and back left a moment");
    let _ = std::fs::remove_dir_all(&root);
}

/// **A bay says the file it was asked for while the host still has the one
/// before**, so the next press goes on from there; and once the host has it,
/// or has had long enough, the bay says what the host says.
///
/// Undone (`shield_extra` taken out of `set_bay_face`), a push between two
/// presses sends the hand back; and with every push held off alike, a preset
/// that brings its own impulse in the middle is not the one the face says.
#[test]
fn a_push_of_the_impulse_before_does_not_send_the_hand_back() {
    let (root, mut app, bay) = an_ir("irshield", "arena.wav");
    let push = |app: &mut TangentApp, file: &str| {
        let mut face = app.bay_face(bay).expect("a face").clone();
        face.extra = vec![named(&root.join(file))];
        app.set_bay_face(bay, face);
        leaf_of(&app.bay_face(bay).expect("a face").extra[0].1)
    };
    app.impulse_step(bay, 1);
    assert_eq!(push(&mut app, "arena.wav"), "Hall.wav", "the host's old impulse was believed");
    app.impulse_step(bay, 1);
    assert_eq!(plays(&mut app).as_deref(), Some("Plate.wav"));
    assert_eq!(push(&mut app, "Plate.wav"), "Plate.wav");
    assert_eq!(push(&mut app, "arena.wav"), "arena.wav", "the host's own change was held off");
    // Three on, and the host has not moved: what it is asked for is said, and
    // so it is while the ones on the way go by.
    let says: Vec<String> = (0..3)
        .map(|_| {
            app.impulse_step(bay, 1);
            push(&mut app, "arena.wav")
        })
        .collect();
    assert_eq!(says, ["Hall.wav", "Plate.wav", "arena.wav"]);
    app.impulse_step(bay, 1);
    app.impulse_step(bay, 1);
    assert_eq!(push(&mut app, "Hall.wav"), "Plate.wav", "a file on the way was believed");
    // A preset with an impulse of its own, bound past all of this.
    assert_eq!(push(&mut app, "more/Barn.wav"), "Barn.wav", "what another road brought was held off");
    assert_eq!(push(&mut app, "arena.wav"), "arena.wav");
    app.impulse_step(bay, 1);
    let held = (0..500).position(|_| push(&mut app, "arena.wav") == "arena.wav");
    assert!(held.is_some_and(|n| n > 30), "a unit that never took it is believed for ever: {held:?}");
    let _ = std::fs::remove_dir_all(&root);
}
