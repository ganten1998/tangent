//! **Stepping what has no preset strip of its own**: the FM instrument's
//! patches, the drum pad's kits, and the impulses of the folder an IR's
//! browser stands in.
//!
//! What the three share is here once: which one is next ([`next_of`]), and
//! that a run of presses is one thing somebody did, so one Cmd+Z takes all of
//! it back ([`Run`]). What each of them lands is its own.
//!
//! A kit is the one that writes files. Loading a kit copies its samples into
//! the project, and a hand going through twenty kits would leave twenty kits'
//! samples there. So a run takes away what it brought for a kit it has left,
//! and is careful about it: only a file this run made itself, only while that
//! file is as the run left it, and only when nothing in the session names it.

use super::*;
use crate::desk_id::{Node, SeatBay, TrackId};
use crate::desk_model::Dx7;
use crate::drumpad::KitPreset;
use crate::ports::BaySettings;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// How long a hand may rest between two presses and still be on one run.
const REST: Duration = Duration::from_secs(2);

/// How many loads the panel remembers the kit of. More than the undo history
/// holds, so every kit an undo can bring back is still known by its name.
const KITS_KNOWN: usize = 200;

/// How many frames a bay's file is shown as asked for while the host still
/// answers with the one before it. Longer than a knob's shield, because an
/// impulse is read from the disk and a unit built round it.
const EXTRA_SHIELD: u8 = 120;

/// **The row a step lands on**, `by` -1 for the one before and 1 for the one
/// after. `rows` is what there is to step, in order; `at` is where it stands,
/// or nothing when it stands on none of them.
///
/// It wraps at both ends. From nowhere the next is the first and the previous
/// is the last. A place that is not among the rows (the filter hides it) goes
/// to its neighbour on that side, so a filter never sends a hand back to the
/// top.
pub(super) fn next_of(rows: &[usize], at: Option<usize>, by: i32) -> Option<usize> {
    let (first, last) = (*rows.first()?, *rows.last()?);
    Some(match (at, by >= 0) {
        (None, true) => first,
        (None, false) => last,
        (Some(at), true) => rows.iter().copied().find(|r| *r > at).unwrap_or(first),
        (Some(at), false) => rows.iter().rev().copied().find(|r| *r < at).unwrap_or(last),
    })
}

/// What a run of steps is on, by identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Patch(TrackId),
    Kit(TrackId),
    Impulse(SeatBay),
}

/// **A run of steps**: from where it began to where it stands now, which is
/// one undo moment however many presses it took.
///
/// It goes on while the moment the last step made is still the one stood on.
/// Any other edit makes a moment of its own and an undo leaves this one, so
/// both end it, and neither has to know there was a run.
struct Run {
    on: On,
    /// The moment it began from.
    from: Arc<Vec<u64>>,
    /// The moment the last step left on top: `from` again when a run came
    /// back to where it began.
    last: Arc<Vec<u64>>,
    at: Instant,
    /// Where a bay's settings stood when it began. A moment's words name no
    /// bay's settings, so the run keeps them.
    was: Option<BaySettings>,
    /// The samples it brought into the project and has not taken away.
    made: Vec<Made>,
}

/// **A sample a run wrote into the project**, as the run left it. One that has
/// changed since is somebody else's file, whatever it is called.
struct Made {
    file: PathBuf,
    len: u64,
    at: SystemTime,
}

impl Made {
    fn of(file: PathBuf) -> Option<Self> {
        let m = std::fs::symlink_metadata(&file).ok()?;
        Some(Self { len: m.len(), at: m.modified().ok()?, file })
    }

    fn untouched(&self) -> bool {
        std::fs::symlink_metadata(&self.file).is_ok_and(|m| {
            m.is_file() && m.len() == self.len && m.modified().is_ok_and(|at| at == self.at)
        })
    }
}

/// A kit file and the samples it put on a track's pads: how the panel knows
/// which kit is on them, after an undo too, without reading a file.
struct KitOn {
    track: TrackId,
    pads: Vec<(usize, String)>,
    file: PathBuf,
}

/// Everything stepping remembers. None of it is saved.
#[derive(Default)]
pub(super) struct Steps {
    run: Option<Run>,
    /// The kits that were loaded, the newest last.
    kits: Vec<KitOn>,
    /// The drawer was looked in and held no kit.
    no_kits: bool,
    /// Sample files a run took away. A name on this list that is written again
    /// is another sample, and the host is told (`take_media_rewritten`).
    spent: HashSet<PathBuf>,
    rewritten: Vec<PathBuf>,
    /// Which of the sampler presets' files is the one a bay plays, as far as
    /// the disk has been asked (`sample_stands`).
    pub(super) one_sample: std::cell::RefCell<HashMap<(PathBuf, PathBuf), bool>>,
    /// The drum panel's arrow under the pointer, -1 or 1, and whether it is
    /// held down.
    hand: Option<(i32, bool)>,
    /// What a bay was asked for that is no knob (its file, its levels), while
    /// the host still pushes what was there before.
    extras: HashMap<SeatBay, Held>,
    /// The preset steps a controller asked for, until the frame comes to them.
    asked: Vec<(SeatBay, i32)>,
}

/// What a bay's face says while the host is on its way there.
struct Held {
    want: Vec<(String, String)>,
    /// What the host may still be pushing: what stood there before, and what
    /// was asked for on the way.
    before: Vec<Vec<(String, String)>>,
    /// For how many more pushes.
    left: u8,
}

impl Steps {
    /// **A file was picked by hand for `bay`**, which makes no undo moment: the
    /// run is over all the same, and what the bay was asked to play before is
    /// asked no longer, so its face says the pick as soon as the host does.
    pub(super) fn picked(&mut self, bay: SeatBay) {
        self.run = None;
        self.extras.remove(&bay);
    }

    pub(super) fn hand(&self) -> Option<(i32, bool)> {
        self.hand
    }

    /// The same track under a new id, or the same bay on it.
    pub(super) fn rekey(&mut self, rekey: &crate::settings::Rekey) {
        let track = |id: TrackId| rekey.node(Node::Track(id)).track().unwrap_or(id);
        if let Some(run) = self.run.as_mut() {
            run.on = match run.on {
                On::Patch(id) => On::Patch(track(id)),
                On::Kit(id) => On::Kit(track(id)),
                On::Impulse(bay) => On::Impulse(rekey.bay(bay)),
            };
            if let Some(was) = run.was.as_mut() {
                was.bay = rekey.bay(was.bay);
            }
        }
        for kit in &mut self.kits {
            kit.track = track(kit.track);
        }
        self.extras = std::mem::take(&mut self.extras).into_iter().map(|(bay, e)| (rekey.bay(bay), e)).collect();
    }

    /// **What bays were asked for goes where their plugins went**, by a gesture
    /// that carried plugins between bays. Left behind, it would be held against
    /// the pushes of whatever stands in the old bay now. The run needs no
    /// carrying: the gesture is an edit, and that ends it.
    pub(super) fn carry(&mut self, to: impl Fn(SeatBay) -> SeatBay) {
        self.extras = std::mem::take(&mut self.extras).into_iter().map(|(bay, held)| (to(bay), held)).collect();
    }

    /// `bay` was asked for `want`, which its face is to say from now on;
    /// `stood` is what it said until now.
    pub(super) fn hold_extra(&mut self, bay: SeatBay, stood: Vec<(String, String)>, want: &[(String, String)]) {
        let mut before = self.extras.remove(&bay).map(|held| held.before).unwrap_or_default();
        before.push(stood);
        self.extras.insert(bay, Held { want: want.to_vec(), before, left: EXTRA_SHIELD });
    }

    /// The host's push for `bay`, with what it was asked for in place of what
    /// it has not let go of yet. Something that is neither came by another
    /// road (a preset brought its own file) and is what the bay has.
    pub(super) fn shield_extra(&mut self, bay: SeatBay, extra: &mut Vec<(String, String)>) {
        let Some(held) = self.extras.get_mut(&bay) else { return };
        if !held.before.contains(extra) || *extra == held.want || held.left == 0 {
            self.extras.remove(&bay);
            return;
        }
        held.left -= 1;
        extra.clone_from(&held.want);
    }
}

// ── one run, one moment ─────────────────────────────────────────────────────

impl TangentApp {
    /// **A step asked for by a controller**, taken where presets land. Its
    /// message is heard in the middle of a batch that holds its undo moment,
    /// and a run of steps makes its own.
    pub(super) fn step_soon(&mut self, bay: SeatBay, by: i32) {
        self.steps.asked.push((bay, by));
        self.presets_woken = true;
    }

    pub(super) fn take_the_steps(&mut self) {
        for (bay, by) in std::mem::take(&mut self.steps.asked) {
            self.preset_step(bay, by);
        }
    }

    fn words_on_top(&self) -> Option<Arc<Vec<u64>>> {
        self.history.get(self.hist_at).map(|m| Arc::clone(&m.words))
    }

    /// **A step is about to change `on`.** It goes on with the run that is on
    /// it, or begins one from here.
    ///
    /// What stands uncommitted is somebody's edit and gets its own moment
    /// first, as an undo gives it one, so it is never swallowed by the run.
    fn step_begins(&mut self, on: On) {
        self.end_movement();
        self.undo_commit();
        let Some(top) = self.words_on_top() else {
            self.steps.run = None;
            return;
        };
        let goes_on = self
            .steps
            .run
            .as_ref()
            .is_some_and(|run| run.on == on && run.at.elapsed() < REST && Arc::ptr_eq(&run.last, &top));
        if !goes_on {
            let was = match on {
                On::Impulse(bay) => self.settings_now(bay),
                On::Patch(_) | On::Kit(_) => None,
            };
            self.steps.run =
                Some(Run { on, from: Arc::clone(&top), last: top, at: Instant::now(), was, made: Vec::new() });
        }
    }

    /// **The step has landed**: the moment the run made before it gives way
    /// to one that goes from where the run began to here. A run that is back
    /// where it began leaves no moment at all. `now` is a bay's settings, for
    /// a step that turned them.
    fn step_ends(&mut self, now: Option<BaySettings>) {
        let words = |app: &Self, at: usize| app.history.get(at).map(|m| Arc::clone(&m.words));
        let made_one = self.steps.run.as_ref().is_some_and(|run| {
            let is = |at: usize, w: &Arc<Vec<u64>>| words(self, at).is_some_and(|m| Arc::ptr_eq(&m, w));
            self.undo_hold == 0
                && !Arc::ptr_eq(&run.from, &run.last)
                && self.hist_at > 0
                && is(self.hist_at, &run.last)
                && is(self.hist_at - 1, &run.from)
        });
        if made_one {
            self.history.truncate(self.hist_at);
            self.hist_at -= 1;
        }
        if let Some((was, now)) = self.steps.run.as_ref().and_then(|r| r.was.clone()).zip(now) {
            self.settings_since_moment = board::SettingsMove::of_one(was, now);
        }
        self.undo_commit();
        let top = self.words_on_top();
        if let Some((run, top)) = self.steps.run.as_mut().zip(top) {
            run.last = top;
            run.at = Instant::now();
        }
    }
}

// ── the FM instrument ───────────────────────────────────────────────────────

impl TangentApp {
    /// **The patch after or before the one that plays**, on the instrument on
    /// row `slot`: the rows the picker's filter shows, or the whole bank when
    /// the editor asks, with the blank places passed over. A bank that is
    /// being built is stepped among its filled slots while one of them is
    /// what plays.
    ///
    /// The picker lights the row it lands on, as a click does. The editor
    /// opens on the new patch, and an edit that was not saved goes where a
    /// choice in the picker sends it: into the staged bank. While that bank
    /// is full it has nowhere to go, so the step is not taken and the editor
    /// says why.
    pub(super) fn patch_step(&mut self, slot: usize, by: i32) {
        let (rows, at, staged) = self.patches_to_step(slot);
        let Some(to) = next_of(&rows, at, by) else { return };
        if let Some(Dialog::PatchEditor { patch, note, name, staged: on, .. }) = self.dialog.as_mut() {
            if patch.stuck {
                *note = PATCH_STUCK.to_owned();
                return;
            }
            name.clear();
            note.clear();
            *on = staged.then_some(to);
        }
        if let Some(Dialog::PatchPicker { selected, staged_selected, reveal, .. }) = self.dialog.as_mut() {
            (*selected, *staged_selected) = if staged { (None, Some(to)) } else { (Some(to), None) };
            *reveal = true;
        }
        if staged {
            // Nothing is written down: a staged patch is in no file, and the
            // strip's setting still names its cartridge's.
            self.request_recorder(recorder::RecorderRequest::ChooseStaged { slot, index: to });
        } else {
            self.step_begins(On::Patch(self.track_id_at(slot)));
            if let Some(row) = self.row_mut(slot) {
                row.dx7.patch = to.min(dialogs::CARTRIDGE_VOICES - 1);
            }
            self.step_ends(None);
            self.save_settings_soon();
            self.request_recorder(recorder::RecorderRequest::ChoosePatch { slot, index: to });
        }
        // The editor is filled again after the choice, which is when the host
        // has put the edit it was on away.
        if matches!(self.dialog, Some(Dialog::PatchEditor { .. })) {
            self.request_recorder(if staged {
                recorder::RecorderRequest::EditStaged { slot, index: to }
            } else {
                recorder::RecorderRequest::EditPatch { slot }
            });
        }
    }

    /// The patches a step on row `slot` goes through, the one it stands on,
    /// and whether they are the staged bank's.
    fn patches_to_step(&self, slot: usize) -> (Vec<usize>, Option<usize>, bool) {
        let filled = |bank: &[Option<String>]| -> Vec<usize> {
            bank.iter().enumerate().filter(|(_, s)| s.is_some()).map(|(i, _)| i).collect()
        };
        match self.dialog.as_ref() {
            Some(Dialog::PatchPicker { staged, staged_selected: Some(i), .. }) => (filled(staged), Some(*i), true),
            Some(Dialog::PatchPicker { voices, blank, filter, selected, .. }) => {
                (dialogs::steppable_patches(voices, filter, blank), *selected, false)
            }
            Some(Dialog::PatchEditor { staged: Some(i), .. }) => (filled(&self.staged), Some(*i), true),
            _ => {
                let bank = &self.cartridge;
                (dialogs::steppable_patches(&bank.voices, "", &bank.blank), Some(self.dx7_choice_of(slot).1), false)
            }
        }
    }

    /// The open editor's arrows, lit while there is a patch to go to. The
    /// picker holds its own rows and needs nobody to say.
    pub(super) fn refresh_patch_arrows(&mut self) {
        let Some(Dialog::PatchEditor { slot, .. }) = self.dialog.as_ref() else { return };
        let can = !self.patches_to_step(*slot).0.is_empty();
        if let Some(Dialog::PatchEditor { steps, .. }) = self.dialog.as_mut() {
            *steps = can;
        }
    }

    /// **What every FM instrument on the desk is set to play**, by its track.
    pub(super) fn fm_voices(&self) -> Vec<(TrackId, Dx7)> {
        let plays_fm = |row: usize| {
            (0..recorder::INSERTS)
                .filter_map(|bay| self.strip_slot_bay(recorder::StripRef::Row(row), bay))
                .any(|bay| self.plugin(bay) == Some(dialogs::BUILTIN_PATH))
        };
        let rows = self.settings.rows.iter().enumerate();
        rows.filter(|(row, _)| plays_fm(*row)).map(|(_, r)| (r.id, r.dx7.clone())).collect()
    }

    /// **An undo that moved a patch is heard.** The moment puts the setting
    /// back, and the instrument plays the voice it was last handed, so the
    /// host is asked for the one the setting names; and an open picker or
    /// editor on that track shows it. `before` is [`Self::fm_voices`] from
    /// before the moment landed. An instrument the undo brought back whole is
    /// not in it, and is handed its voice as it is built.
    pub(super) fn fm_follows_the_desk(&mut self, before: &[(TrackId, Dx7)]) {
        for (track, now) in self.fm_voices() {
            let was = before.iter().find(|(id, was)| *id == track && *was != now).map(|(_, was)| was);
            let Some((was, slot)) = was.zip(self.row_of(track)) else { continue };
            self.request_recorder(recorder::RecorderRequest::ChoosePatch { slot, index: now.patch });
            match self.dialog.as_mut() {
                Some(Dialog::PatchPicker { slot: on, selected, staged_selected, reveal, .. }) if *on == slot => {
                    (*selected, *staged_selected, *reveal) = (Some(now.patch), None, true);
                    // Another bank is another list of names, which the host
                    // answers with (`set_cartridge`).
                    if was.cart != now.cart {
                        self.request_recorder(recorder::RecorderRequest::LoadStripCartridge { strip: slot });
                    }
                }
                Some(Dialog::PatchEditor { slot: on, name, note, staged, .. }) if *on == slot => {
                    name.clear();
                    note.clear();
                    *staged = None;
                    self.request_recorder(recorder::RecorderRequest::EditPatch { slot });
                }
                _ => {}
            }
        }
    }
}

/// What the editor says when a step would lose an edit.
pub(super) const PATCH_STUCK: &str =
    "The staged bank is full, so this edit has nowhere to go. Empty a slot, or save the bank, and step again.";

// ── the drum pad ────────────────────────────────────────────────────────────

/// The kits in `drawer`, by name.
fn kits_in(drawer: &Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(drawer) else { return Vec::new() };
    let named = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut kits: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        // By its name alone: `looks_like_a_kit` opens what has another one.
        .filter(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let kit = ext == crate::drumpad::PRESET_EXT || ext == crate::drumpad::PRESET_EXT_OLD;
            kit && !named(p).starts_with('.') && p.is_file()
        })
        .collect();
    kits.sort_by_key(|p| (p.file_stem().map(|n| n.to_string_lossy().to_lowercase()), named(p)));
    kits
}

/// **Put `bytes` in `media` as `name`**, or as `name 2` where another file has
/// that name, and answer what it is called there and whether this call made
/// it. A file with the same name and the same bytes is the same sample and is
/// used as it stands.
///
/// It opens the file as a NEW one, so it can never write over a file that is
/// there, not even one that arrived since anybody looked; and so what it says
/// it made, it made. That is what lets a run take it away again.
fn lay_sample(media: &Path, name: &str, bytes: &[u8]) -> std::io::Result<(String, bool)> {
    use std::io::Write as _;
    let name = plain_file_name(name);
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    for n in 1..10_000 {
        let chosen = if n == 1 { name.to_owned() } else { format!("{stem} {n}{ext}") };
        let at = media.join(&chosen);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&at) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes) {
                    // Half a sample is no sample, and this call made it.
                    drop(file);
                    let _ = std::fs::remove_file(&at);
                    return Err(e);
                }
                return Ok((chosen, true));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let same = std::fs::metadata(&at).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                    && std::fs::read(&at).is_ok_and(|have| have == bytes);
                if same {
                    return Ok((chosen, false));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("every name for it is taken"))
}

/// Every string in a JSON value.
fn strings_in(v: &serde_json::Value, name: &mut dyn FnMut(&str)) {
    match v {
        serde_json::Value::String(s) => name(s),
        serde_json::Value::Array(a) => a.iter().for_each(|v| strings_in(v, name)),
        serde_json::Value::Object(o) => o.values().for_each(|v| strings_in(v, name)),
        _ => {}
    }
}

/// The last part of a path, as a file system that ignores case compares it.
fn leaf(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase()
}

impl TangentApp {
    /// The drawer the drum pad's kits are kept in.
    fn kit_drawer(&self) -> PathBuf {
        self.preset_root().join(dialogs::DRUMPAD_NAME)
    }

    /// The samples on the panel's pads, by key.
    fn pads_hold(&self) -> Vec<(usize, String)> {
        let pads = self.drumpad().pads.iter().enumerate();
        pads.filter(|(_, p)| !p.path.is_empty()).map(|(key, p)| (key, p.path.clone())).collect()
    }

    /// **The kit on the panel's pads**, if one was loaded and its samples are
    /// still the ones there. A pad's knobs may have moved; a pad with another
    /// sample on it makes it a kit of its own.
    fn kit_on(&self) -> Option<&Path> {
        let (track, pads) = (self.drumpad_track(), self.pads_hold());
        let known = self.steps.kits.iter().rev().filter(|k| k.track == track);
        known.filter(|k| !k.pads.is_empty()).find(|k| k.pads == pads).map(|k| k.file.as_path())
    }

    /// What the panel calls the kit on its pads, or nothing.
    pub(super) fn kit_name(&self) -> &str {
        self.kit_on().and_then(Path::file_stem).and_then(|n| n.to_str()).unwrap_or("")
    }

    /// Whether the panel's arrows have a kit to go to.
    pub(super) fn kits_to_step(&self) -> bool {
        !self.steps.no_kits && self.drumpad_row().is_some()
    }

    /// Look in the drawer: as the panel opens, and after a kit was saved.
    pub(super) fn look_for_kits(&mut self) {
        self.steps.no_kits = kits_in(&self.kit_drawer()).is_empty();
    }

    /// The panel's pads are `file` now: it was loaded onto them, or they were
    /// saved as it.
    pub(super) fn kit_is_on(&mut self, file: &Path) {
        let (track, pads) = (self.drumpad_track(), self.pads_hold());
        self.steps.kits.push(KitOn { track, pads, file: file.to_path_buf() });
        let over = self.steps.kits.len().saturating_sub(KITS_KNOWN);
        self.steps.kits.drain(..over);
    }

    /// Where the panel stands among `kits`: on the kit that is on its pads,
    /// else on the last one this track was given, else, for a track nothing
    /// was loaded onto since the project was opened, on the one its pads
    /// agree with. Only that last question reads a file, and only the text at
    /// the head of each.
    fn kit_place(&self, kits: &[PathBuf]) -> Option<usize> {
        let track = self.drumpad_track();
        let last = || self.steps.kits.iter().rev().find(|k| k.track == track).map(|k| k.file.as_path());
        match self.kit_on().or_else(last) {
            // One that came from elsewhere stands on none of them.
            Some(file) => kits.iter().position(|k| k == file),
            None => {
                let doc = self.kit_doc()?;
                let size = |path: &str| {
                    std::fs::metadata(crate::drumpad::resolve(&doc, path)).map(|m| m.len()).unwrap_or(0)
                };
                kits.iter().position(|k| KitPreset::layout(k).is_some_and(|l| l.is_on(self.drumpad(), size)))
            }
        }
    }

    /// **What the drum panel's arrows are besides a picture**: which one the
    /// pointer is on, the words that say so, and two buttons a screen reader
    /// can press.
    ///
    /// The panel is painted and takes its presses off the pointer itself, on
    /// the way down, as LOAD beside them does (`drumpad_input_on`); so a
    /// click of the mouse is not answered here a second time. They take no
    /// keyboard focus either: a focus left on the canvas would have Space
    /// start the transport and step a kit. `held` is a menu or a question
    /// over the panel.
    pub(super) fn kit_arrows(&mut self, ui: &egui::Ui, panel: Rect, held: bool) {
        let mut hand = None;
        let mut asked = None;
        let can = self.kits_to_step();
        if !held {
            let pair = crate::drumpad_panel::Layout::new(panel).step_kit;
            for (rect, by) in pair.into_iter().zip([-1, 1]).filter(|(r, _)| r.is_positive()) {
                let says = if by < 0 { "previous kit" } else { "next kit" };
                // A drag as well, though it means nothing here: a press held
                // for a moment counts as one, and the ground under the panel
                // would take it and put the held arrow out.
                let sense = egui::Sense::CLICK | egui::Sense::DRAG;
                let hit = ui.interact(rect, ui.id().with(("drumpad-kit", by)), sense);
                hit.widget_info(|| {
                    let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, can, says);
                    info.current_text_value = Some(self.kit_name().to_owned()).filter(|n| !n.is_empty());
                    info
                });
                if hit.hovered() {
                    hand = Some((by, hit.is_pointer_button_down_on()));
                }
                if can && hit.clicked() && !hit.clicked_by(egui::PointerButton::Primary) {
                    asked = Some(by);
                }
                hit.on_hover_text(if can { says } else { "no kits saved yet" });
            }
        }
        if self.steps.hand != hand {
            self.steps.hand = hand;
            ui.ctx().request_repaint();
        }
        if let Some(by) = asked {
            self.kit_step(by);
        }
    }

    /// **The kit after or before this one**, onto the panel's pads.
    ///
    /// One that cannot be read is passed over, and named. The drawer is read
    /// at the press, so a kit put there a moment ago is on the way.
    pub(super) fn kit_step(&mut self, by: i32) {
        if self.drumpad_row().is_none() {
            self.track.error = Self::PADS_TRACK_GONE.to_owned();
            return;
        }
        let drawer = self.kit_drawer();
        let kits = kits_in(&drawer);
        self.steps.no_kits = kits.is_empty();
        if kits.is_empty() {
            self.track.error = format!("there are no kits in {}", drawer.display());
            return;
        }
        let rows: Vec<usize> = (0..kits.len()).collect();
        let mut at = self.kit_place(&kits);
        let mut passed: Option<String> = None;
        for _ in &rows {
            let Some(to) = next_of(&rows, at, by) else { return };
            at = Some(to);
            let kit = KitPreset::load(&kits[to]).and_then(|p| {
                if p.pads.is_empty() { Err("it has no pads in it".to_owned()) } else { Ok(p) }
            });
            let landed = kit.and_then(|p| Ok((self.land_kit(&p)?, p.pads.len())));
            let called = kits[to].file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match landed {
                Ok((missing, pads)) => {
                    self.kit_is_on(&kits[to]);
                    self.track.error = match (missing, passed) {
                        (0, None) => String::new(),
                        (0, Some(said)) => said,
                        (n, _) => format!("{n} of {pads} samples could not be found"),
                    };
                    return;
                }
                Err(why) => passed = passed.or(Some(format!("could not load the kit {called}: {why}"))),
            }
        }
        self.track.error = passed.unwrap_or_default();
    }

    /// **`preset` on the panel's pads, as a step of a run**, and how many of
    /// its samples could not be found.
    ///
    /// The samples go into the project before a pad is touched, so a disk
    /// that fills up in the middle leaves the kit that was playing, and takes
    /// away the part that arrived. Then the pads change at once, in one
    /// moment, and what the run brought for the kit it has left goes.
    fn land_kit(&mut self, preset: &KitPreset) -> Result<usize, String> {
        let doc = self.project_doc().map(Path::to_path_buf).ok_or("no project is open")?;
        // Real first, so what is on the pads now comes across: the undo of
        // this run needs it. See `import_audio_at`.
        self.materialize_project_dir();
        let media = doc.parent().ok_or("no project is open")?.join("media");
        std::fs::create_dir_all(&media).map_err(|e| e.to_string())?;

        let mut wrote: Vec<PathBuf> = Vec::new();
        let mut pads: Vec<(usize, crate::drumpad::PadSlot)> = Vec::new();
        let mut missing = 0usize;
        // One sample on many pads is written, and compared, once.
        let mut by_blob: HashMap<usize, String> = HashMap::new();
        for pad in &preset.pads {
            // The kit's own audio first, then the file it was made from: see
            // `apply_kit_preset`.
            let carried = pad.blob.and_then(|b| Some((b, preset.media.get(b)?)));
            let laid = match carried {
                Some((b, _)) if by_blob.contains_key(&b) => Some(Ok((by_blob[&b].clone(), false))),
                Some((_, blob)) if blob.bytes.is_empty() => None,
                Some((_, blob)) => Some(lay_sample(&media, &blob.name, &blob.bytes)),
                None => pad.file.file_name().zip(std::fs::read(&pad.file).ok()).map(|(name, bytes)| {
                    lay_sample(&media, &name.to_string_lossy(), &bytes)
                }),
            };
            let Some(laid) = laid.filter(|_| pad.key < recorder::DRUM_PADS) else {
                missing += 1;
                continue;
            };
            let (name, new) = match laid {
                Ok(laid) => laid,
                Err(e) => {
                    for file in &wrote {
                        let _ = std::fs::remove_file(file);
                    }
                    return Err(format!("its samples could not be written into the project ({e})"));
                }
            };
            if new {
                wrote.push(media.join(&name));
            }
            if let Some((b, _)) = carried {
                by_blob.insert(b, name.clone());
            }
            pads.push((
                pad.key,
                crate::drumpad::PadSlot {
                    path: format!("media/{name}"),
                    name: pad.name.clone(),
                    params: pad.params,
                    extra: Default::default(),
                },
            ));
        }

        self.step_begins(On::Kit(self.drumpad_track()));
        let was = self.pads_hold();
        let Some(kit) = self.drumpad_mut() else {
            return Err(Self::PADS_TRACK_GONE.to_owned());
        };
        for pad in kit.pads.iter_mut() {
            *pad = crate::drumpad::PadSlot::default();
        }
        kit.master = preset.master;
        for (key, pad) in pads {
            kit.pads[key] = pad;
        }
        let now = self.pads_hold();
        for (key, status) in self.drumpad_status.iter_mut().enumerate() {
            // A pad that kept its sample keeps its picture.
            let of = |pads: &[(usize, String)]| pads.iter().find(|(k, _)| *k == key).map(|(_, p)| p.clone());
            if of(&was) != of(&now) {
                *status = crate::ports::PadStatus::default();
            }
        }
        self.drumpad_dirty = true;
        self.drumpad_save();
        self.step_ends(None);

        for file in wrote {
            // The host may still hold what this name was, or that it was gone.
            if self.steps.spent.remove(&file) {
                self.steps.rewritten.push(file.clone());
            }
            if let Some((run, made)) = self.steps.run.as_mut().zip(Made::of(file)) {
                run.made.push(made);
            }
        }
        self.clear_left_samples();
        Ok(missing)
    }

    /// **The samples of the kits a run has left, taken out of the project.**
    ///
    /// Three things have to hold for each one: this run made the file, it is
    /// as the run left it, and nothing names it any more. One that something
    /// names stays on the list and is asked about again at the next step, and
    /// so is one the disk would not let go of (a decoder has it open).
    ///
    /// And only in the project that is open. One saved under another name in
    /// the middle of a run left a whole project behind, whose samples are its
    /// own.
    fn clear_left_samples(&mut self) {
        let media = self.project_doc().and_then(Path::parent).map(|p| p.join("media"));
        let mut made = match self.steps.run.as_mut() {
            Some(run) if !run.made.is_empty() => std::mem::take(&mut run.made),
            _ => return,
        };
        made.retain(|m| m.file.parent() == media.as_deref());
        let named = self.files_named();
        let mut keep = Vec::new();
        for made in made {
            let called = made.file.to_string_lossy();
            if named.contains(&leaf(&called)) {
                keep.push(made);
            } else if made.untouched() {
                if std::fs::remove_file(&made.file).is_ok() {
                    self.steps.spent.insert(made.file);
                } else {
                    keep.push(made);
                }
            }
        }
        if let Some(run) = self.steps.run.as_mut() {
            run.made = keep;
        }
    }

    /// **Every file anything in the session could still ask for**, by the last
    /// part of its path: the pads, the clips and the bays as they stand, the
    /// same in every moment an undo or a redo can go back to, what is copied
    /// and waiting for a paste, what is on its way into a sampler, and the kit
    /// as the disk has it.
    ///
    /// By the name alone, wherever the path says the file is. That can only
    /// keep a file that could have gone, never the other way round.
    fn files_named(&self) -> HashSet<String> {
        let mut named = HashSet::new();
        let mut name = |path: &str| {
            if !path.is_empty() {
                named.insert(leaf(path));
            }
        };
        let kit = |kit: &crate::drumpad::DrumpadDoc, name: &mut dyn FnMut(&str)| {
            kit.pads.iter().for_each(|p| name(&p.path));
        };
        let extras = |extra: &[(String, String)], name: &mut dyn FnMut(&str)| {
            extra.iter().for_each(|(_, v)| name(v));
        };
        self.drumpad_kits.values().for_each(|k| kit(k, &mut name));
        self.arrangement.clips.iter().for_each(|c| name(&c.path));
        self.clip_clipboard.iter().for_each(|c| name(&c.path));
        self.frozen_lanes().iter().for_each(|z| name(&z.path));
        if let Some(copy) = &self.track_clipboard {
            copy.clips.iter().for_each(|c| name(&c.path));
            copy.kit.iter().for_each(|k| kit(k, &mut name));
        }
        // The moments share what did not change between them.
        let (mut texts, mut arrs) = (HashSet::new(), HashSet::new());
        for m in &self.history {
            if texts.insert(m.kits.as_str()) {
                crate::drumpad::DrumpadDoc::from_compact_tracks(&m.kits).values().for_each(|k| kit(k, &mut name));
            }
            if arrs.insert(Arc::as_ptr(&m.arr)) {
                m.arr.clips.iter().for_each(|c| name(&c.path));
            }
            m.settings.iter().for_each(|s| s.extras().for_each(|e| extras(e, &mut name)));
        }
        self.builtin_faces.values().for_each(|f| extras(&f.extra, &mut name));
        self.settings_coming.values().for_each(|s| extras(&s.extra, &mut name));
        self.bay_settings.iter().for_each(|s| extras(&s.extra, &mut name));
        self.sampler_info.values().for_each(|i| name(&i.name));
        self.sampler_media.iter().for_each(|p| name(p));
        self.sampler_load.iter().for_each(|(_, p)| name(&p.to_string_lossy()));
        name(&self.settings.click_sample);
        // A sidecar that could not be written still names the kit before.
        let sidecar = self.project_doc().map(crate::drumpad::DrumpadDoc::sidecar);
        let text = sidecar.and_then(|at| std::fs::read(at).ok());
        if let Some(on_disk) = text.and_then(|t| serde_json::from_slice(&t).ok()) {
            strings_in(&on_disk, &mut name);
        }
        named
    }

    /// **The sample files written again under a name a run had taken away**,
    /// since the host last asked: what it knows of each is about another
    /// sample.
    pub fn take_media_rewritten(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.steps.rewritten)
    }

    /// Whether a pad of any track on the desk plays `file`.
    pub fn kits_name(&self, file: &Path) -> bool {
        (0..self.desk_extent()).flat_map(|row| self.drumpad_paths_of(row)).flatten().any(|p| p == file)
    }
}

// ── the impulses ────────────────────────────────────────────────────────────

pub(super) const IR_PATH: &str = "@tangent-ir";

/// The impulse a bay's settings name, or nothing.
fn impulse_of(extra: &[(String, String)]) -> &str {
    extra.iter().find(|(k, _)| k == "ir_path").map_or("", |(_, v)| v.as_str())
}

/// The impulses in `dir`, by name, as the browser lists them.
fn impulses_in(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && crate::faces::is_ir_file(n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

impl TangentApp {
    /// The live half of the face open on `bay`, in whichever window it is.
    fn face_on(&mut self, bay: SeatBay) -> Option<&mut crate::faces::FaceLive> {
        let stacks = self.parked_faces.iter_mut().flat_map(|p| {
            [p.dialog.as_mut(), p.stack.as_mut().and_then(|st| st.dialog.as_mut())]
        });
        [self.dialog.as_mut(), self.pedal_stack.as_mut().and_then(|st| st.dialog.as_mut())]
            .into_iter()
            .chain(stacks)
            .flatten()
            .find_map(|d| match d {
                Dialog::InsertFace { bay: at, live } if *at == bay => Some(&mut **live),
                _ => None,
            })
    }

    /// **The impulse `by` after the one the IR in `bay` plays**, or before it
    /// for a negative one, among those of the folder its browser stands in;
    /// with no browser open, of the folder that impulse is in. The strip's
    /// arrows and every other step reach it through `preset_step`.
    ///
    /// It lands the way an undo lands a bay's settings, so the undo of the run
    /// is the same road back. A browser standing in another folder than the
    /// impulse it plays begins that folder at its first, or its last.
    pub(super) fn impulse_step(&mut self, bay: SeatBay, by: i32) {
        let Some(stands) = self.settings_now(bay).filter(|s| s.path == IR_PATH) else {
            return;
        };
        let loaded = PathBuf::from(impulse_of(&stands.extra));
        let browsed = self.face_on(bay).map(|live| PathBuf::from(&live.ir_dir)).filter(|d| !d.as_os_str().is_empty());
        let beside = loaded.parent().filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf);
        let dir = browsed.or(beside).unwrap_or_else(|| self.irs_root());
        let files = impulses_in(&dir);
        let rows: Vec<usize> = (0..files.len()).collect();
        let name = loaded.file_name().map(|n| n.to_string_lossy().into_owned());
        let at = (loaded.parent() == Some(dir.as_path())).then(|| files.iter().position(|f| Some(f) == name.as_ref())).flatten();
        let Some(first) = next_of(&rows, at, by) else { return };
        // More than one asked for at once, by a wheel or a fast hand, goes on
        // from there, and round.
        let on = i64::from(by) - i64::from(by.signum());
        let to = (first as i64 + on).rem_euclid(rows.len() as i64) as usize;
        let mut now = stands;
        now.extra.retain(|(k, _)| k != "ir_path");
        now.extra.push(("ir_path".to_owned(), dir.join(&files[to]).to_string_lossy().into_owned()));
        self.step_begins(On::Impulse(bay));
        self.send_settings(now.clone());
        self.step_ends(Some(now));
        if let Some(live) = self.face_on(bay) {
            live.ir_reveal = true;
            // The menu names a row the list is about to slide away from.
            live.ir_menu = None;
        }
    }
}

#[cfg(test)]
impl TangentApp {
    /// The hand rests long enough for the run to be over.
    pub(super) fn rest_the_run(&mut self) {
        if let Some(run) = self.steps.run.as_mut() {
            run.at = Instant::now().checked_sub(REST * 2).expect("the machine has been up for four seconds");
        }
    }
}
