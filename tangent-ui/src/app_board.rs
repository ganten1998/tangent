//! **The amp's preset and its board**: saving the pedals with the amp,
//! landing both as one thing somebody did, and taking that back.
//!
//! The format is `crate::preset::BoardSeat`'s, and what a place is told to
//! play is resolved by the host before it gets here
//! (`desktop::preset_board`). What is here is the desk's half: which pedal
//! stands where, which are in circuit, and one undo moment that holds the
//! knobs as well, because the moment's own words name every plugin on the
//! desk and none of its settings.

use super::preset_files::{levels_stand, same_lines};
use super::{pedal_bay, pedal_board_of, TangentApp};
use crate::desk_id::SeatBay;
use crate::recorder::RecorderRequest;
use crate::ports::{BaySettings, PresetLoaded, SeatLoaded};
use crate::preset::{board_key, BoardSeat};
use crate::recorder::AMP_PEDALS;

/// **What a preset turned, and from where**: the settings of the unit it was
/// loaded on, and for an amp of every built-in pedal it touched, before and
/// after. Kept in the moment the preset made (`Moment::settings`) and crossed
/// both ways by `cross_settings`. A hosted plugin is not in it: what it was
/// playing when it left its bay is the host's to keep, and comes back from
/// there.
#[derive(Clone, Debug, Default)]
pub(super) struct SettingsMove {
    pub(super) was: Vec<BaySettings>,
    pub(super) now: Vec<BaySettings>,
}

/// Two values of a knob that read as one: below what any knob's reading
/// shows, above what a number loses on its way through a file.
pub(super) const AS_ONE: f32 = 1.0e-5;

impl SettingsMove {
    /// **`first` and then this, as one move**: from where `first` began to
    /// where this ends. `here` says whether a plugin `first` turned still
    /// stands in its bay, because this one may have left it alone.
    pub(super) fn after(self, first: SettingsMove, here: impl Fn(&BaySettings) -> bool) -> SettingsMove {
        let names = |list: &[BaySettings], s: &BaySettings| list.iter().any(|h| h.bay == s.bay && h.path == s.path);
        // What this one found that `first` had not put there, it found as it
        // was before either of them.
        let found: Vec<BaySettings> =
            self.was.into_iter().filter(|s| !names(&first.was, s) && !names(&first.now, s)).collect();
        let left: Vec<BaySettings> = first.now.into_iter().filter(|s| !names(&self.now, s) && here(s)).collect();
        let (mut was, mut now) = (first.was, self.now);
        was.extend(found);
        now.extend(left);
        SettingsMove { was, now }
    }
}

impl SettingsMove {
    /// One bay's settings, or nothing where they did not move.
    pub(super) fn of_one(was: BaySettings, now: BaySettings) -> Option<Self> {
        let moved = was.values != now.values || !same_lines(&was.extra, &now.extra);
        moved.then(|| Self { was: vec![was], now: vec![now] })
    }

    /// What is not a knob, of every bay on either side of it: the files an
    /// undo or a redo of it would ask for.
    pub(super) fn extras(&self) -> impl Iterator<Item = &[(String, String)]> {
        self.was.iter().chain(&self.now).map(|s| s.extra.as_slice())
    }
}

/// What stood at the end of a new amp's board before the Verb.
const PLATE_PATH: &str = "@tangent-plate";

impl TangentApp {
    /// **The settings the host is to land**, taken once a frame, before it
    /// loads anything into a bay: on what is playing where the bay holds that
    /// plugin already, and into the plugin on its way in where it does not.
    pub fn take_bay_settings(&mut self) -> Vec<BaySettings> {
        std::mem::take(&mut self.bay_settings)
    }

    /// Whether `path` is a plugin the last scan found, the list the picker
    /// offers.
    pub fn has_plugin(&self, path: &str) -> bool {
        self.plugin_list.iter().any(|(bundle, ..)| bundle.to_str() == Some(path))
    }

    /// **The board in front of the amp in `amp`, as it stands**, for that
    /// amp's preset: seven entries, or none for an amp that has no board (the
    /// master's, a bus's).
    pub(super) fn board_state(&self, amp: SeatBay) -> Vec<(String, String)> {
        let Some(owner) = pedal_board_of(amp) else {
            return Vec::new();
        };
        let place = |n: usize| -> Option<BoardSeat> {
            let cell = pedal_bay(owner, n)?;
            let path = self.plugin(cell)?.to_owned();
            let mut lines: Vec<(String, String)> = Vec::new();
            // The face is the last tenant's until the new one's is pushed.
            if let Some(face) = self.bay_face(cell).filter(|f| f.path == path) {
                lines.extend(face.params.iter().map(|p| (p.symbol.clone(), p.value.to_string())));
                lines.extend(face.extra.iter().cloned());
            }
            Some(BoardSeat { path, on: !self.bay_bypassed(cell), lines })
        };
        (0..AMP_PEDALS).map(|n| (board_key(n), place(n).unwrap_or_default().text())).collect()
    }

    /// Where the built-in in `bay` stands now: as the host has it, or as it
    /// was sent on its way there. Nothing for a hosted plugin.
    pub(super) fn settings_now(&self, bay: SeatBay) -> Option<BaySettings> {
        let stands = self.plugin(bay)?;
        let Some(face) = self.bay_face(bay).filter(|f| f.path == stands) else {
            return self.settings_coming.get(&bay).filter(|s| s.path == stands).cloned();
        };
        Some(BaySettings {
            bay,
            path: face.path.clone(),
            values: face.params.iter().map(|p| (p.symbol.clone(), p.value)).collect(),
            extra: face.extra.clone(),
        })
    }

    /// Ask the host for `s`, and show it at once where its face is up, as a
    /// knob under a hand is (`set_bay_param`).
    ///
    /// A turn of one of this bay's knobs that the host has not taken yet was
    /// made before this and is part of what it replaces. The host lands
    /// settings before it takes the asks, so left in the queue the older turn
    /// would come out on top.
    pub(super) fn send_settings(&mut self, s: BaySettings) {
        self.recorder_request.retain(|r| {
            !matches!(r, RecorderRequest::SetInsertParam { bay, .. } | RecorderRequest::TypeInsertParam { bay, .. }
                if *bay == s.bay)
        });
        if let Some(face) = self.builtin_faces.get_mut(&s.bay).filter(|f| f.path == s.path) {
            for p in &mut face.params {
                if let Some((_, v)) = s.values.iter().find(|(symbol, v)| *symbol == p.symbol && v.is_finite()) {
                    p.value = v.clamp(0.0, 1.0);
                    self.pending_inserts.insert((s.bay, p.id), (p.value, 30));
                }
            }
            if face.extra != s.extra {
                let stood = std::mem::replace(&mut face.extra, s.extra.clone());
                self.steps.hold_extra(s.bay, stood, &s.extra);
            }
        } else {
            // Another plugin's knobs held against the pushes this one brings
            // would be held against its own.
            self.pending_inserts.retain(|(bay, _), _| *bay != s.bay);
            self.settings_coming.insert(s.bay, s.clone());
        }
        self.bay_settings.retain(|had| had.bay != s.bay);
        self.bay_settings.push(s);
    }

    /// **An amp's preset, on the amp in `amp` and the pedals in front of
    /// it**, inside the one moment `land_preset` holds for all of it. Answers
    /// what it turned.
    ///
    /// A pedal that already stands in its place is turned to its settings
    /// where it is, ringing or not; another one is seated
    /// (`set_plugin`) and comes up on them. A preset that says nothing about
    /// the board leaves the board alone, and so does any preset on an amp
    /// that has none. A frozen track, an automated knob and a running take
    /// are what they are to every other unit's preset: the settings land, and a
    /// curve goes on playing over the knob of the amp it holds. A pedal that is
    /// replaced takes no curve with it, because none can be drawn on one
    /// (`desk_id::auto_bay` has no number for it).
    pub(super) fn turn_amp(&mut self, amp: SeatBay, loaded: &PresetLoaded) -> SettingsMove {
        let owner = pedal_board_of(amp).filter(|_| loaded.board.is_some());
        let pedals = owner.into_iter().flat_map(|o| (0..AMP_PEDALS).filter_map(move |n| pedal_bay(o, n)));
        let cells: Vec<SeatBay> = std::iter::once(amp).chain(pedals).collect();
        let was: Vec<BaySettings> = cells.iter().filter_map(|c| self.settings_now(*c)).collect();
        let knobs = |values: &[(String, f64)]| values.iter().map(|(s, v)| (s.clone(), *v as f32)).collect();
        let mut now = Vec::new();
        if let Some(face) = self.settings_now(amp) {
            now.push(BaySettings { values: knobs(&loaded.values), ..face });
        }
        for (seat, &cell) in loaded.board.iter().flatten().zip(&cells[1..]) {
            let want = Some(seat.path.as_str()).filter(|p| !p.is_empty());
            if self.plugin(cell) != want {
                self.set_plugin(cell, want);
            }
            self.set_bay_bypass(cell, want.is_some() && !seat.on);
            if !seat.values.is_empty() {
                now.push(BaySettings {
                    bay: cell,
                    path: seat.path.clone(),
                    values: knobs(&seat.values),
                    extra: seat.extra.clone(),
                });
            }
        }
        for s in &now {
            self.send_settings(s.clone());
        }
        SettingsMove { was, now }
    }

    /// **Whether `moved` left anything to undo**, asked once its settings are
    /// sent: a knob the host does not know is not one of those that stand,
    /// and one that did not move is no work to take back.
    pub(super) fn settings_moved(&self, moved: &SettingsMove) -> bool {
        moved.now.iter().any(|n| match moved.was.iter().find(|w| w.bay == n.bay && w.path == n.path) {
            Some(w) => !same_lines(&w.extra, &n.extra) || self.settings_now(n.bay).is_some_and(|after| after.values != w.values),
            None => true,
        })
    }

    /// The preset a fresh `unit` opens on, for a unit that has one.
    pub fn preset_start(&self, unit: &str) -> Option<&PresetLoaded> {
        self.preset_sounds.get(unit)?.start.as_ref()
    }

    /// **The preset the unit in `bay` is on, by name**: the one that loading
    /// again would change nothing of, and nothing when there is none.
    ///
    /// Read off where the panel stands each time it is asked, and never
    /// remembered. A name kept from the load would have to be let go of by
    /// everything that moves a knob and brought back by every undo, reorder,
    /// copy and reopening that puts it back; and a fresh unit is on its
    /// preset with nothing loaded at all.
    ///
    /// **Where two agree it is the one the bay was last put on**, by a load, a
    /// step or a save. Any other rule would have an arrow stuck: it lands the
    /// second of the two, the panel is said to be on the first, and the next
    /// press lands the second again. With nothing to go by, as in a song just
    /// opened, the one a fresh unit opens on is said first, without a file
    /// too, unless the user has a preset of that name that is something else;
    /// a file they gave a name of their own is said by that name. Then the one
    /// that says the most, for a room's own levels are nearer to it than a
    /// preset that names none; then the first in the menu. A Keys sound's are
    /// its own: the track's knobs against the presets of the sound it has
    /// chosen.
    pub fn preset_standing(&self, bay: SeatBay) -> Option<String> {
        self.standing_preset(bay).map(|(name, _)| name)
    }

    /// The preset [`Self::preset_standing`] names, and the file its row on
    /// the menu is, which is empty for a start preset that has no file.
    pub(super) fn standing_preset(&self, bay: SeatBay) -> Option<(String, String)> {
        let unit = self.preset_unit(bay)?;
        let sounds = self.preset_sounds.get(&unit)?;
        let on: Box<dyn Fn(&PresetLoaded) -> bool> = if self.plugin(bay) == Some(crate::dialogs::KEYS_PATH) {
            Box::new(|p| self.keys_stand_on(bay, p))
        } else {
            let stands = self.settings_now(bay)?;
            Box::new(move |p| self.stands_on(&stands, p))
        };
        let row = |p: &PresetLoaded| (p.name.clone(), p.path.clone());
        let last = self.preset_last(bay, &unit).and_then(|path| sounds.saved.iter().find(|p| p.path == path));
        if let Some(last) = last.filter(|p| on(p)) {
            return Some(row(last));
        }
        let start = sounds.start.as_ref().filter(|p| on(p));
        let stand: Vec<&PresetLoaded> = sounds.saved.iter().filter(|p| on(p)).collect();
        let says = |p: &PresetLoaded| {
            [p.board.is_some(), !p.extra.is_empty(), !p.sample.is_empty(), !p.impulse.is_empty()].iter().filter(|s| **s).count()
        };
        let most = stand.iter().map(|p| says(p)).max();
        let first = stand.iter().find(|p| Some(says(p)) == most).map(|p| row(p));
        match start {
            Some(s) => match stand.iter().find(|p| p.name == s.name) {
                Some(its) => Some(row(its)),
                None if first.is_none() && sounds.saved.iter().all(|p| p.name != s.name) => {
                    Some((s.name.clone(), String::new()))
                }
                None => first,
            },
            None => first,
        }
    }

    /// Whether landing `p` on the unit standing at `stands` would change
    /// nothing: its knobs, the impulse it names, the levels a denoiser had
    /// learned, the file a sampler plays, and an amp's pedals, those that are
    /// out of circuit too, because a load puts them back as well. One of
    /// those is passed over, the Plate of an older board.
    fn stands_on(&self, stands: &BaySettings, p: &PresetLoaded) -> bool {
        let knobs = |stands: &BaySettings, wants: &[(String, f64)]| {
            stands.values.iter().all(|(symbol, v)| {
                let want = wants.iter().find(|(s, _)| s == symbol).map(|(_, w)| (*w as f32).clamp(0.0, 1.0));
                want.is_none_or(|w| (w - v).abs() < AS_ONE)
            })
        };
        let seat = |cell: SeatBay, seat: &SeatLoaded| {
            if seat.path.is_empty() {
                return self.plugin(cell).is_none();
            }
            // **An amp from before the Verb.** The reverb at the end of a new
            // amp's board was the Plate, and a song keeps the one it was saved
            // with. Out of circuit in both, there is nothing between them to
            // hear, so the amp is still on its preset.
            let verb_waits = !seat.on && seat.path == crate::faces_verb::VERB_PATH;
            if verb_waits && self.bay_bypassed(cell) && self.plugin(cell) == Some(PLATE_PATH) {
                return true;
            }
            let there = self.plugin(cell) == Some(seat.path.as_str()) && self.bay_bypassed(cell) != seat.on;
            // A hosted plugin's knobs are its own and no preset holds them.
            let turned = || self.settings_now(cell).is_some_and(|s| knobs(&s, &seat.values) && same_lines(&s.extra, &seat.extra));
            there && (seat.values.is_empty() || turned())
        };
        let board = match (&p.board, pedal_board_of(stands.bay)) {
            (Some(board), Some(owner)) => {
                board.iter().enumerate().all(|(n, s)| pedal_bay(owner, n).is_none_or(|cell| seat(cell, s)))
            }
            _ => true,
        };
        let impulse = || p.impulse.is_empty() || stands.extra.iter().any(|(k, v)| k == "ir_path" && *v == p.impulse);
        knobs(stands, &p.values) && impulse() && board && levels_stand(stands, p) && self.sample_stands(stands, p)
    }

    /// **Init on a unit that opens on a preset**: that preset landed as a
    /// load of it lands, so an amp's pedals go back with it and one step of
    /// undo takes all of it away again.
    pub(super) fn back_to_start(&mut self, bay: SeatBay) {
        let Some(start) = self.plugin(bay).and_then(|unit| self.preset_start(unit)).cloned() else {
            return;
        };
        let (unit, name) = (start.unit.clone(), start.name.clone());
        self.land_preset(bay, start, false);
        self.preset_put_on(bay, &unit, &name);
    }

    /// Take back a file on its way to `bay` that the host has not taken yet.
    fn unbind_file(&mut self, bay: SeatBay) -> bool {
        let queued = self.recorder_request.len() + self.sampler_load.len();
        self.recorder_request.retain(|r| !matches!(r, RecorderRequest::SetInsertIr { bay: b, .. } if *b == bay));
        self.sampler_load.retain(|(b, _)| *b != bay);
        self.recorder_request.len() + self.sampler_load.len() < queued
    }

    /// **The settings a moment holds, crossed**: back to where they were, or
    /// forward to where the preset put them. What stands now is kept on the
    /// side being left, so a knob turned since the preset is there again when
    /// the hand comes back.
    ///
    /// **What a preset left alone, its undo leaves alone.** A preset that
    /// brought no file has the same one on both sides of its move, and a file
    /// picked in the bay since is no part of it: the bay goes on holding what
    /// it holds now, both ways across. One the preset did bring and the host
    /// has not taken yet is taken back out of the queue, or it would be bound
    /// after the undo; the bay does not say it holds it, and the move does.
    pub(super) fn cross_settings(&mut self, moment: usize, back: bool) {
        let Some(held) = self.history.get(moment).and_then(|m| m.settings.clone()) else {
            return;
        };
        let mut held = (*held).clone();
        let (left, sent) = if back { (&mut held.now, &mut held.was) } else { (&mut held.was, &mut held.now) };
        for s in left.iter_mut() {
            let unbound = self.unbind_file(s.bay);
            if let Some(mut stands) = self.settings_now(s.bay).filter(|stands| stands.path == s.path) {
                if unbound {
                    stands.extra.clone_from(&s.extra);
                }
                for other in sent.iter_mut().filter(|o| o.bay == s.bay && o.path == s.path && same_lines(&o.extra, &s.extra)) {
                    other.extra.clone_from(&stands.extra);
                }
                *s = stands;
            }
        }
        for s in sent.clone() {
            self.send_settings(s);
        }
        if let Some(m) = self.history.get_mut(moment) {
            m.settings = Some(std::sync::Arc::new(held));
        }
    }
}
