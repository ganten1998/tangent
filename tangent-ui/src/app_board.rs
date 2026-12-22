//! **The amp's preset and its board**: saving the pedals with the amp,
//! landing both as one thing somebody did, and taking that back.
//!
//! The format is `crate::preset::BoardSeat`'s, and what a place is told to
//! play is resolved by the host before it gets here
//! (`desktop::preset_board`). What is here is the desk's half: which pedal
//! stands where, which are in circuit, and one undo moment that holds the
//! knobs as well, because the moment's own words name every plugin on the
//! desk and none of its settings.

use super::{pedal_bay, pedal_board_of, TangentApp};
use crate::desk_id::SeatBay;
use crate::ports::{BaySettings, PresetLoaded};
use crate::preset::{board_key, BoardSeat};
use crate::recorder::AMP_PEDALS;

/// **What a preset turned, and from where**: the settings of the amp and of
/// every built-in pedal it touched, before and after. Kept in the moment the
/// preset made (`Moment::settings`) and crossed both ways by
/// `cross_settings`. A hosted plugin is not in it: what it was playing when
/// it left its bay is the host's to keep, and comes back from there.
#[derive(Clone, Debug, Default)]
pub(super) struct SettingsMove {
    was: Vec<BaySettings>,
    now: Vec<BaySettings>,
}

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
    fn settings_now(&self, bay: SeatBay) -> Option<BaySettings> {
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
    fn send_settings(&mut self, s: BaySettings) {
        if let Some(face) = self.builtin_faces.get_mut(&s.bay).filter(|f| f.path == s.path) {
            for p in &mut face.params {
                if let Some((_, v)) = s.values.iter().find(|(symbol, v)| *symbol == p.symbol && v.is_finite()) {
                    p.value = v.clamp(0.0, 1.0);
                    self.pending_inserts.insert((s.bay, p.id), (p.value, 30));
                }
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
    /// it**: one undo moment for all of it.
    ///
    /// A pedal that already stands in its place is turned to its settings
    /// where it is, ringing or not; another one is seated
    /// (`set_plugin`) and comes up on them. A preset that says nothing about
    /// the board leaves the board alone, and so does any preset on an amp
    /// that has none. A frozen track, an automated knob and a running take
    /// are what they are to every other unit's preset: the settings land, a
    /// curve goes on playing over the knob it holds, and a pedal that is
    /// replaced takes its curves with it, back at the undo.
    pub(super) fn land_amp_preset(&mut self, amp: SeatBay, loaded: PresetLoaded) {
        let owner = pedal_board_of(amp).filter(|_| loaded.board.is_some());
        let pedals = owner.into_iter().flat_map(|o| (0..AMP_PEDALS).filter_map(move |n| pedal_bay(o, n)));
        let cells: Vec<SeatBay> = std::iter::once(amp).chain(pedals).collect();
        let was: Vec<BaySettings> = cells.iter().filter_map(|c| self.settings_now(*c)).collect();
        let knobs = |values: &[(String, f64)]| values.iter().map(|(s, v)| (s.clone(), *v as f32)).collect();
        let mut now = Vec::new();
        if let Some(face) = self.settings_now(amp) {
            now.push(BaySettings { values: knobs(&loaded.values), ..face });
        }
        self.begin_one_moment();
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
        // The settings that stand once they are sent: a knob the host does
        // not know is not one of them, and one that did not move is no work
        // to undo.
        let moved = now.iter().any(|n| match was.iter().find(|w| w.bay == n.bay && w.path == n.path) {
            Some(w) => w.extra != n.extra || self.settings_now(n.bay).is_some_and(|after| after.values != w.values),
            None => true,
        });
        if moved {
            self.settings_since_moment = Some(SettingsMove { was, now });
        }
        self.commit_undo_moment();
    }

    /// **The settings a moment holds, crossed**: back to where they were, or
    /// forward to where the preset put them. What stands now is kept on the
    /// side being left, so a knob turned since the preset is there again when
    /// the hand comes back.
    pub(super) fn cross_settings(&mut self, moment: usize, back: bool) {
        let Some(held) = self.history.get(moment).and_then(|m| m.settings.clone()) else {
            return;
        };
        let mut held = (*held).clone();
        let (left, sent) = if back { (&mut held.now, &held.was) } else { (&mut held.was, &held.now) };
        for s in left.iter_mut() {
            if let Some(stands) = self.settings_now(s.bay).filter(|stands| stands.path == s.path) {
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
