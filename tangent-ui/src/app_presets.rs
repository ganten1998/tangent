//! **Presets on their way to a bay**: which bay asked, where a step goes from,
//! and how a load lands as one thing somebody did.
//!
//! Every road that puts a preset on a unit ends in `land_preset`: the menu's
//! row, which the host reads off the disk; a step to the next one or the one
//! before (`preset_step`), which takes it from the list the app holds; and
//! Init. All of them name the bay they are for, by its identity, so a load
//! lands where it was asked for with its window open or shut, whatever unit
//! the bay beside it holds, and wherever a drag took the plugin meanwhile.
//!
//! What a landing turned rides in its undo moment (`board::SettingsMove`), on
//! every unit of ours alike. A Keys sound's knobs are its track's own, so the
//! moment's words are all of it there.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::board::SettingsMove;
use super::preset_files::{levels_stand, put_line};
use super::{ClosedRows, TangentApp};
use crate::desk_id::{BayRelabel, SeatBay};
use crate::ports::{BaySettings, PresetLoaded};
use crate::preset::{keys_knobs, keys_sound, keys_unit, keys_values};
use crate::recorder::RecorderRequest;

/// How long a run of steps may rest and still be one thing somebody did.
const RUN_REST: Duration = Duration::from_secs(2);

/// **A preset on its way to a bay**, from the press to the landing.
#[derive(Clone, Debug, PartialEq)]
enum Coming {
    /// This many steps, pressed before the unit's list had been read. The
    /// list has been asked for and says where they end.
    Owed(i32),
    /// This row of the list the app holds: it lands with the next frame.
    Row(String),
    /// This file, which the host is reading, asked for in the name of `by`.
    /// The plugin may stand in another bay by the time the answer is here,
    /// and the answer says the name it was asked in.
    Asked { path: String, by: SeatBay },
}

/// **What a bay last did with its presets.** Session state: never in the
/// document, never in a moment, and gone when the bay holds another unit.
#[derive(Clone, Debug, Default)]
pub(super) struct PresetPlace {
    /// The unit all of this is about: a plugin's path, or one Keys sound.
    unit: String,
    /// The row last loaded, stepped to or saved, by its file. Which of two
    /// presets with the same settings the panel is on (`standing_preset`), and
    /// where a step starts from once a hand has turned a knob and it is on none.
    last: Option<String>,
    /// The name just saved under, until the list that holds its file is here.
    kept: Option<String>,
    coming: Option<Coming>,
}

/// **A run of steps**: what the moment it is standing on holds, so that the
/// next step can take that moment's place.
#[derive(Clone, Debug)]
pub(super) struct StepRun {
    /// The words of the moment on top when the run last landed. Any other
    /// edit puts another moment there, which ends the run.
    words: Arc<Vec<u64>>,
    /// Whether that moment is the run's own, or the one it started from: a
    /// run that has come back to where it began leaves nothing to undo.
    stands: bool,
    moved: SettingsMove,
    at: Instant,
}

impl TangentApp {
    /// **The unit whose presets the plugin in `bay` takes**: a built-in's
    /// path, or for Keys the one sound its track has chosen, because each of
    /// those has presets of its own. Nothing for an empty bay or a hosted
    /// plugin.
    pub fn preset_unit(&self, bay: SeatBay) -> Option<String> {
        let path = self.plugin(bay).filter(|p| crate::dialogs::is_builtin(p))?;
        if path != crate::dialogs::KEYS_PATH {
            return Some(path.to_owned());
        }
        self.keys_row(bay).map(|row| keys_unit(self.keys_patch_of(row)))
    }

    /// The row whose knobs the Keys in `bay` plays.
    fn keys_row(&self, bay: SeatBay) -> Option<usize> {
        self.row_of(bay.seat.node.track()?)
    }

    /// The bay row `row`'s Keys stands in: the first of them, for a row that
    /// has been given two, which play the same knobs.
    pub(super) fn keys_bay_of(&self, row: usize) -> Option<SeatBay> {
        let node = self.row_node(row);
        let keys = |(sb, path): (&SeatBay, &String)| (sb.seat.node == node && path == crate::dialogs::KEYS_PATH).then_some(*sb);
        self.plugins().iter().find_map(keys)
    }

    /// The bay's own entry, a new one when it holds another unit than the
    /// entry was made for.
    fn preset_place(&mut self, bay: SeatBay, unit: &str) -> &mut PresetPlace {
        let place = self.preset_places.entry(bay).or_default();
        if place.unit != unit {
            *place = PresetPlace { unit: unit.to_owned(), ..Default::default() };
        }
        place
    }

    /// **Ask for the preset at `path` on the plugin in `bay`**, a row of the
    /// menu picked. The host reads the file, and the answer lands here
    /// (`land_presets`). A panel that asks for a unit the bay no longer holds
    /// asks for nothing.
    pub(super) fn load_preset(&mut self, bay: SeatBay, unit: &str, path: String) {
        if self.preset_unit(bay).as_deref() != Some(unit) {
            return;
        }
        self.preset_place(bay, unit).coming = Some(Coming::Asked { path: path.clone(), by: bay });
        self.presets_woken = true;
        self.request_recorder(RecorderRequest::LoadPreset { bay, unit: unit.to_owned(), path });
    }

    /// **The panel in `bay` was saved as `name`**, so that is the preset it is
    /// on, whichever other has the same settings. The file is known once the
    /// host has written it and read the folder again (`find_kept_presets`).
    pub(super) fn preset_saved_as(&mut self, bay: SeatBay, unit: &str, name: &str) {
        self.preset_place(bay, unit).kept = Some(name.trim().to_owned());
    }

    /// The list of `unit`'s presets is here: the ones just saved have a file in
    /// it. A save the disk refused is in no list, and leaves the bay where it
    /// was.
    pub(super) fn find_kept_presets(&mut self, unit: &str) {
        let Some(sounds) = self.preset_sounds.get(unit) else { return };
        for place in self.preset_places.values_mut().filter(|p| p.unit == unit) {
            let file = place.kept.as_ref().and_then(|name| sounds.saved.iter().find(|p| p.name == *name));
            if let Some(file) = file {
                (place.last, place.kept) = (Some(file.path.clone()), None);
            }
        }
    }

    /// `bay` is on the preset called `name`, which came without its file: Init
    /// lands the build's own, and its row on the menu is the one of that name.
    pub(super) fn preset_put_on(&mut self, bay: SeatBay, unit: &str, name: &str) {
        let file = self.preset_sounds.get(unit).and_then(|s| s.saved.iter().find(|p| p.name == name)).map(|p| p.path.clone());
        self.preset_place(bay, unit).last = file;
    }

    /// The row `bay` was last put on, by its file.
    pub(super) fn preset_last(&self, bay: SeatBay, unit: &str) -> Option<&str> {
        self.preset_places.get(&bay).filter(|p| p.unit == unit)?.last.as_deref()
    }

    /// **The host could not read what `bay` asked for**, and has said why.
    /// Without this the bay would stand on its way to a preset that never
    /// comes, and the next step would start from it.
    pub fn preset_refused(&mut self, bay: SeatBay, path: &str) {
        for place in self.preset_places.values_mut() {
            if matches!(&place.coming, Some(Coming::Asked { path: p, by }) if p == path && *by == bay) {
                place.coming = None;
            }
        }
    }

    /// **One preset on from where the plugin in `bay` stands, or one back**:
    /// `by` rows down the menu, or up it for a negative one, through every
    /// category and round at both ends. The one road for the strip's arrows,
    /// a key, and a controller.
    ///
    /// Where it stands is, in this order: the row already on its way to the
    /// bay, the preset the panel stands on, the last one loaded or stepped to
    /// there, and nothing, from where the next is the first row and the one
    /// before is the last.
    ///
    /// It only says where to go: the row lands at the start of the next frame
    /// (`land_presets`), once however many steps were pressed before it. A
    /// caller outside a frame has to ask for one.
    ///
    /// On the IR it is the impulse before or after the one that plays, which
    /// has a run of its own (`impulse_step`).
    pub fn preset_step(&mut self, bay: SeatBay, by: i32) {
        let Some(unit) = self.preset_unit(bay).filter(|_| by != 0) else {
            return;
        };
        self.presets_woken = true;
        // **What a hand steps through on the IR is impulses**, in the folder
        // its browser stands in: few of its settings are ever saved, and a
        // folder of rooms is what somebody goes through by ear.
        if unit == super::step::IR_PATH {
            self.impulse_step(bay, by);
            return;
        }
        if self.preset_sounds.contains_key(&unit) {
            let to = self.row_after(bay, &unit, by);
            if to.is_some() {
                self.preset_place(bay, &unit).coming = to.map(Coming::Row);
            }
            return;
        }
        // Nobody has opened this unit's panel yet, so its folder has not been
        // read. Asked for once, however many steps are waiting on it.
        let place = self.preset_place(bay, &unit);
        let owed = match place.coming {
            Some(Coming::Owed(owed)) => Some(owed),
            _ => None,
        };
        place.coming = Some(Coming::Owed(owed.unwrap_or(0).saturating_add(by)));
        if owed.is_none() {
            self.request_recorder(RecorderRequest::ListPresets { unit });
        }
    }

    /// The row `by` rows from where `bay` stands, by its file. Nothing for a
    /// unit with no presets.
    fn row_after(&self, bay: SeatBay, unit: &str, by: i32) -> Option<String> {
        let rows = &self.preset_sounds.get(unit)?.saved;
        let count = i64::try_from(rows.len()).ok().filter(|n| *n > 0)?;
        let place = self.preset_places.get(&bay).filter(|p| p.unit == unit);
        let coming = place.and_then(|p| match &p.coming {
            Some(Coming::Row(path) | Coming::Asked { path, .. }) => Some(path.clone()),
            _ => None,
        });
        let row_of = |path: String| rows.iter().position(|p| p.path == path);
        let from = coming
            .and_then(row_of)
            .or_else(|| self.preset_standing_row(bay).and_then(row_of))
            .or_else(|| place.and_then(|p| p.last.clone()).and_then(row_of));
        let to = match from.and_then(|at| i64::try_from(at).ok()) {
            Some(at) => at + i64::from(by),
            // Before the first row for a step on, past the last for one back.
            None if by > 0 => i64::from(by) - 1,
            None => i64::from(by),
        };
        usize::try_from(to.rem_euclid(count)).ok().and_then(|at| rows.get(at)).map(|p| p.path.clone())
    }

    /// **Whatever is due to land, landed**: the answers the host has given
    /// since the last frame, and the rows the steps came to. At the start of
    /// a frame, before any panel is drawn, and before an undo, which has to
    /// find a step that was pressed first.
    pub(super) fn land_presets(&mut self) {
        // What cannot land yet waits for the host's next word and not for a
        // clock: a window kept awake for it would never rest.
        self.presets_woken = false;
        self.take_the_steps();
        // A bay that holds another unit, another Keys sound, or nothing, is
        // waiting for nothing and stands nowhere.
        let mut places = std::mem::take(&mut self.preset_places);
        places.retain(|bay, place| self.preset_unit(*bay).as_ref() == Some(&place.unit));
        self.preset_places = places;
        for loaded in std::mem::take(&mut self.preset_loaded) {
            let asked = self.preset_places.iter().find_map(|(bay, place)| {
                let its = matches!(&place.coming, Some(Coming::Asked { path, by })
                    if *path == loaded.path && Some(*by) == loaded.bay);
                (its && place.unit == loaded.unit).then_some(*bay)
            });
            // Nobody is waiting for it: another preset was picked since, an
            // undo took the asking back, or the plugin has gone.
            let Some(bay) = asked else { continue };
            if self.can_land(bay) {
                self.land_preset(bay, loaded, false);
            } else {
                self.preset_loaded.push_back(loaded);
            }
        }
        let mut due: Vec<SeatBay> = self.preset_places.iter().filter(|(_, p)| p.coming.is_some()).map(|(b, _)| *b).collect();
        due.sort_unstable();
        for bay in due {
            self.land_step(bay);
        }
    }

    /// Whether the plugin in `bay` can be turned yet. One seated in this very
    /// frame has no knobs to be read until the host has pushed them.
    fn can_land(&self, bay: SeatBay) -> bool {
        self.plugin(bay) == Some(crate::dialogs::KEYS_PATH) || self.settings_now(bay).is_some()
    }

    /// The row `bay` is on its way to, landed from the list the app holds.
    fn land_step(&mut self, bay: SeatBay) {
        let Some(place) = self.preset_places.get(&bay).cloned() else {
            return;
        };
        if !self.preset_sounds.contains_key(&place.unit) || !self.can_land(bay) {
            return;
        }
        let path = match place.coming {
            Some(Coming::Row(path)) => Some(path),
            Some(Coming::Owed(by)) if by != 0 => self.row_after(bay, &place.unit, by),
            Some(Coming::Asked { .. }) => return,
            _ => None,
        };
        let row = self.preset_sounds.get(&place.unit).and_then(|s| s.saved.iter().find(|p| Some(&p.path) == path.as_ref()));
        match row.cloned() {
            Some(row) => {
                if !row.missing.is_empty() {
                    self.notify(crate::notify::Kind::Error, row.missing.clone());
                }
                self.land_preset(bay, row, true);
            }
            // Deleted since it was stepped to, or there are none.
            None => self.preset_place(bay, &place.unit).coming = None,
        }
    }

    /// **`loaded` on the plugin in `bay`, as one undo moment.**
    ///
    /// `step` says it is one of a run: the moment it makes takes the place of
    /// the one the step before it made, and goes back to where the run began.
    pub(super) fn land_preset(&mut self, bay: SeatBay, loaded: PresetLoaded, step: bool) {
        // What a knob in motion has done until now is a step of its own.
        self.end_movement();
        let place = self.preset_place(bay, &loaded.unit);
        (place.coming, place.kept) = (None, None);
        if !loaded.path.is_empty() {
            place.last = Some(loaded.path.clone());
        }
        let run = self.preset_run.take().filter(|(of, run)| step && *of == bay && run.at.elapsed() <= RUN_REST);
        let run = run.map(|(_, run)| run).filter(|run| self.still_on(run));
        let earlier = run.map(|run| {
            if run.stands {
                self.drop_top_moment();
            }
            run.moved
        });
        let from = self.top_words();
        self.begin_one_moment();
        let mut moved = match keys_sound(&loaded.unit) {
            Some(sound) => self.turn_keys(bay, sound, &loaded),
            None if loaded.unit == crate::faces_amp::AMP_PATH => self.turn_amp(bay, &loaded),
            None => self.turn_unit(bay, &loaded),
        };
        if let Some(first) = earlier {
            moved = moved.after(first, |s| self.plugin(s.bay) == Some(s.path.as_str()));
        }
        if self.settings_moved(&moved) {
            self.settings_since_moment = Some(moved.clone());
        }
        self.commit_undo_moment();
        if let Some(words) = self.top_words().filter(|_| step) {
            let stands = !from.is_some_and(|from| Arc::ptr_eq(&from, &words));
            self.preset_run = Some((bay, StepRun { words, stands, moved, at: Instant::now() }));
        }
    }

    /// Whether nothing has happened since `run` last landed: the moment it
    /// stood on is still the one on top, once whatever stands uncommitted has
    /// made a moment of its own.
    fn still_on(&mut self, run: &StepRun) -> bool {
        self.undo_commit();
        let top = self.history.get(self.hist_at);
        top.is_some_and(|top| Arc::ptr_eq(&top.words, &run.words) && (!run.stands || (self.hist_at > 0 && top.relabels.is_none())))
    }

    fn top_words(&self) -> Option<Arc<Vec<u64>>> {
        self.history.get(self.hist_at).map(|m| Arc::clone(&m.words))
    }

    /// **The moment on top, dropped for the one about to take its place.** The
    /// automation rows it closed go to that one, whose undo has to open them.
    fn drop_top_moment(&mut self) {
        let closed = self.history.get(self.hist_at).and_then(|m| m.rows_closed.clone());
        self.history.truncate(self.hist_at);
        self.hist_at = self.hist_at.saturating_sub(1);
        self.rows_closed_since_moment = closed.map_or_else(ClosedRows::default, |c| (*c).clone());
    }

    /// Every knob of the track's Keys sound, those the file does not name at
    /// the sound's defaults. The knobs are the track's own settings, so the
    /// moment's words hold them and there is nothing else to keep.
    fn turn_keys(&mut self, bay: SeatBay, sound: usize, loaded: &PresetLoaded) -> SettingsMove {
        if let Some(row) = self.keys_row(bay) {
            for (knob, value) in keys_knobs(sound, &loaded.values).into_iter().enumerate() {
                self.set_keys_param_of(row, knob, value);
            }
        }
        SettingsMove::default()
    }

    /// **Every knob the unit has, and the file it plays.**
    ///
    /// The host hands a built-in's preset over whole, the knobs an older file
    /// does not name at their defaults (`builtin_fx::preset_values` in the
    /// binary), so a 5.1 Tape preset puts the speed, the range and the wear
    /// back where a fresh machine has them instead of leaving them where this
    /// bay stood. A value the unit does not know is a newer build's knob, and
    /// is skipped.
    ///
    /// The knobs go as settings, which the host lands before it binds a file
    /// (`board::land_settings`). Binding one builds the bay again from the
    /// state it writes, so knobs that came after it would be lost.
    fn turn_unit(&mut self, bay: SeatBay, loaded: &PresetLoaded) -> SettingsMove {
        let Some(stands) = self.settings_now(bay) else {
            return SettingsMove::default();
        };
        let want = |symbol: &str| loaded.values.iter().find(|(s, v)| s == symbol && v.is_finite()).map(|(_, v)| *v as f32);
        let values = stands.values.iter().map(|(s, v)| (s.clone(), want(s).unwrap_or(*v))).collect();
        let mut now = BaySettings { values, ..stands.clone() };
        // What a denoiser had learned goes with the knobs, in the same moment:
        // it is read as the unit is built, and an undo has to know it moved.
        // Levels that stand already are left as the unit spells them, because
        // the same ones spelled another way would have it built again.
        if !levels_stand(&stands, loaded) {
            now.extra.clone_from(&loaded.extra);
        }
        self.send_settings(now.clone());
        // What the bay holds that is no knob, as the host will have it once
        // the file is bound, so an undo knows it has one to put back.
        if let Some(stored) = self.bring_preset_sample(bay, loaded) {
            let name = stored.rsplit('/').next().unwrap_or(&stored).to_owned();
            put_line(&mut now.extra, "sample_path", stored);
            put_line(&mut now.extra, "sample_name", name);
        }
        if self.bind_preset_impulse(bay, loaded) {
            put_line(&mut now.extra, "ir_path", loaded.impulse.clone());
        }
        SettingsMove { was: vec![stands], now: vec![now] }
    }

    /// **A sampler preset's file, brought into the project and bound on the
    /// bay**, as a pick from the browser goes (`sample_into_project`): the
    /// preset names it absolutely and the bay stores this project's own copy.
    /// Answers what the bay stores. A file that cannot come is said, and the
    /// preset has landed without it.
    fn bring_preset_sample(&mut self, bay: SeatBay, loaded: &PresetLoaded) -> Option<String> {
        if loaded.sample.is_empty() || self.plugin(bay) != Some(crate::faces_sampler::SAMPLER_PATH) {
            return None;
        }
        let file = std::path::PathBuf::from(&loaded.sample);
        let name = file_name_of(&loaded.sample);
        // **Audio only, as the browser's own road asks** (the `PickSample`
        // arm): a preset can come from anybody, and what it names is copied
        // into the project.
        if !crate::drumpad_panel::is_audio_file(&name) {
            self.notify(
                crate::notify::Kind::Error,
                format!("{name} is not audio the sampler can play, so the preset loaded without it."),
            );
            return None;
        }
        let Some(stored) = self.sample_into_project(&file) else {
            self.notify(
                crate::notify::Kind::Error,
                format!(
                    "{name}, the sample this preset plays, could not be copied into the project, \
                     so the preset loaded without it."
                ),
            );
            return None;
        };
        self.queue_sampler_load(bay, stored.clone());
        Some(stored.to_string_lossy().into_owned())
    }

    /// **A convolver preset's impulse, bound on the bay** on the road the IR
    /// face's own shelf takes. Only a file that is there: `SetInsertIr`
    /// decodes asks out of its path, and the host hands on nothing shaped
    /// like one (`preset_impulse`). One that is not is said, and the preset
    /// has landed without it.
    fn bind_preset_impulse(&mut self, bay: SeatBay, loaded: &PresetLoaded) -> bool {
        if loaded.impulse.is_empty() || self.plugin(bay) != Some("@tangent-ir") {
            return false;
        }
        let file = std::path::Path::new(&loaded.impulse);
        if loaded.impulse.starts_with('\u{1f}') || !file.is_file() {
            self.notify(
                crate::notify::Kind::Error,
                format!(
                    "{}, the impulse this preset plays, is not where the preset names it, so the \
                     preset loaded without it.",
                    file_name_of(&loaded.impulse)
                ),
            );
            return false;
        }
        // A run of impulse steps is over, and the face says this one as soon as
        // the host does: a file asked for by name is a pick like any other.
        self.steps.picked(bay);
        self.request_recorder(RecorderRequest::SetInsertIr { bay, path: loaded.impulse.clone() });
        true
    }

    /// **Init, on a unit that opens on no preset**: every knob where `sets`
    /// puts it, as one moment. `false` when that is not every knob the unit
    /// has, or it has none to read yet: one band of the EQ put back is a turn
    /// of its knobs and not an Init.
    pub(super) fn init_bay(&mut self, bay: SeatBay, sets: &[(u32, f32)]) -> bool {
        let Some(face) = self.bay_face(bay).filter(|f| self.plugin(bay) == Some(f.path.as_str())) else {
            return false;
        };
        let value = |id: u32| sets.iter().find(|(i, _)| *i == id).map(|(_, v)| f64::from(*v));
        let all: Option<Vec<(String, f64)>> = face.params.iter().map(|p| Some((p.symbol.clone(), value(p.id)?))).collect();
        let Some(values) = all.filter(|v| !v.is_empty()) else {
            return false;
        };
        let unit = face.path.clone();
        self.land_preset(bay, PresetLoaded { unit, values, ..Default::default() }, false);
        true
    }

    /// **The row of the menu the plugin in `bay` stands on, by its file.**
    /// `preset_standing` with the place in place of the name: two files may
    /// wear one name, and a step has to know which of them it is leaving.
    pub fn preset_standing_row(&self, bay: SeatBay) -> Option<String> {
        let (_, path) = self.standing_preset(bay)?;
        (!path.is_empty()).then_some(path)
    }

    /// Whether the knobs of the Keys sound in `bay` are where `p` would put
    /// them, every one: a knob the file does not name stands at the sound's
    /// default, which is where a load puts it.
    pub(super) fn keys_stand_on(&self, bay: SeatBay, p: &PresetLoaded) -> bool {
        let Some((sound, row)) = keys_sound(&p.unit).zip(self.keys_row(bay)) else {
            return false;
        };
        let want = keys_values(&keys_knobs(sound, &p.values));
        let stands = keys_values(&self.keys_params_of(row));
        sound == self.keys_patch_of(row) && stands.iter().zip(&want).all(|(a, b)| (a.1 - b.1).abs() < super::board::AS_ONE.into())
    }

    /// **The places follow the plugins a gesture carried between bays**, and
    /// so does whatever is waiting for the host: settings sent to a plugin
    /// that is moved in the same frame are its settings in the bay it lands
    /// in. A set is always a trade of bays, a move into an empty one too, so
    /// no two entries end in one bay.
    pub(super) fn carry_presets(&mut self, set: &[BayRelabel]) {
        let to = |bay: SeatBay| set.iter().find(|r| r.from == bay).map_or(bay, |r| r.to);
        self.rekey_presets(to);
        self.steps.carry(to);
    }

    /// Every bay the presets' own state names, renamed by `to`.
    pub(super) fn rekey_presets(&mut self, to: impl Fn(SeatBay) -> SeatBay) {
        self.preset_places = std::mem::take(&mut self.preset_places).into_iter().map(|(b, p)| (to(b), p)).collect();
        for s in &mut self.bay_settings {
            s.bay = to(s.bay);
        }
        self.settings_coming = std::mem::take(&mut self.settings_coming)
            .into_iter()
            .map(|(b, s)| (to(b), BaySettings { bay: to(b), ..s }))
            .collect();
        // The moment a run stands on names its bays as they were.
        self.preset_run = None;
    }

    /// **An undo or a redo stands somewhere else now**, so nothing that was
    /// on its way before it may land on top, and no step continues a run
    /// across it.
    pub(super) fn drop_coming_presets(&mut self) {
        self.preset_run = None;
        for place in self.preset_places.values_mut() {
            place.coming = None;
        }
    }

    /// The document is another one: its bays wear the same names and are not
    /// the same plugins.
    pub(super) fn forget_presets_coming(&mut self) {
        self.preset_places.clear();
        self.preset_loaded.clear();
        self.preset_run = None;
        self.bay_settings.clear();
        self.settings_coming.clear();
    }
}

/// The file's name, for a sentence about it.
fn file_name_of(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
impl StepRun {
    /// The same run, having rested `long` more than it has.
    pub(super) fn rested(&self, long: Duration) -> Self {
        Self { at: self.at.checked_sub(long).expect("a clock that has run that long"), ..self.clone() }
    }
}
