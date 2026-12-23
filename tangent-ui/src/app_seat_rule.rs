//! **What a plugin's arrival does to the track it lands on**, one rule for
//! every road a hand puts one there by: the picker, a copy dropped on another
//! strip, a paste, a swap between two strips.
//!
//! An INSTRUMENT on a track that takes no input yet binds it to every MIDI
//! device, because a synth nobody can play is a bay wired to nothing. An
//! EFFECT changes nothing about the track: its input is still to be chosen.
//! Every plugin used to bind, so a new track that was given an amp before its
//! input became a MIDI track, and the guitar plugged into it was never heard.
//!
//! The house's own units say by their names which they are. Of a plugin
//! somebody else made only the host can tell, once it is loaded
//! (`instrument::Loaded::voice`), so the first pick of one waits for its load
//! and joins the pick's own undo moment when it lands.
//!
//! Drum pads, an amp's pedals, the buses, the master and the effects strip
//! hold plugins too, and are not tracks waiting for an input: nothing here
//! touches them. A copied track keeps the copy's own input
//! (`paste_track_inner`), and an open, an undo and a redo put a whole desk
//! back without passing here.

use super::{ShapeChange, TangentApp};
use crate::desk_id::{Rack, SeatBay};
use crate::dialogs;
use std::sync::Arc;

/// **Whether a plugin plays notes, as far as its path says**: the house's
/// instruments do, every other unit of the house does not, and a hosted
/// plugin's path says nothing.
pub(super) fn plays_notes(path: &str) -> Option<bool> {
    let instrument = [dialogs::BUILTIN_PATH, dialogs::DRUMPAD_PATH, dialogs::KEYS_PATH].contains(&path)
        || crate::faces::is_voice_face(path);
    if instrument {
        Some(true)
    } else {
        dialogs::is_builtin(path).then_some(false)
    }
}

impl TangentApp {
    /// **The picker's landing**: `path` into `sb`, with what the pick makes
    /// of the track there, as one undo moment. The bay it landed in, or
    /// `None` when the track it would have made was refused and nothing
    /// changed.
    ///
    /// A plugin picked onto a row that is no track yet makes one, whatever
    /// the plugin is, so the creation gate is asked first: a refused pick
    /// loads nothing rather than leaving a plugin on a row that is no track.
    /// The new track is a bare one, as the circled plus makes it, and what it
    /// is fed by is the rule's to say.
    pub(super) fn pick_plugin(&mut self, sb: SeatBay, path: &str) -> Option<SeatBay> {
        let empty = self.chain_row(sb).filter(|r| self.channel_kind(*r).is_none() && !self.row_counted(*r));
        self.begin_one_moment();
        let at = match empty {
            None => Some(sb),
            // The row's new id is the bay's too, so the bay is asked for
            // again.
            Some(row) => self
                .add_bare_track(row)
                .then(|| SeatBay::new(self.row_node(row), sb.seat.rack, sb.bay)),
        };
        let owed = at.is_some_and(|at| {
            self.set_plugin(at, Some(path));
            self.plugin_arrived(at)
        });
        self.commit_undo_moment();
        if let Some(at) = at.filter(|_| owed) {
            self.ask_when_loaded(at);
        }
        at
    }

    /// **A plugin the host put in a bay for a hand** (a copy, a paste), one
    /// undo moment. The host has written the plugin's settings under this
    /// bay already, so the bay keeps its name and a row that is no track
    /// stays one.
    pub fn land_plugin(&mut self, sb: SeatBay, path: &str) {
        self.begin_one_moment();
        self.set_plugin(sb, Some(path));
        let owed = self.plugin_arrived(sb);
        self.commit_undo_moment();
        if owed {
            self.ask_when_loaded(sb);
        }
    }

    /// **The rule, for the plugin now standing in `sb`.** `true` when only
    /// its load can say what it is, and the caller owes
    /// [`Self::ask_when_loaded`] once its moment is made.
    pub(super) fn plugin_arrived(&mut self, sb: SeatBay) -> bool {
        let Some(path) = self.plugin(sb) else {
            return false;
        };
        let plays = plays_notes(path).or_else(|| self.plugin_says.get(path).copied());
        if plays == Some(true) {
            self.bind_for_notes(sb);
        }
        plays.is_none() && self.row_without_input(sb).is_some()
    }

    /// Wait for the plugin in `sb` to load and say what it is, holding on to
    /// the moment that seated it.
    pub(super) fn ask_when_loaded(&mut self, sb: SeatBay) {
        let Some(moment) = self.history.get(self.hist_at).map(|m| Arc::clone(&m.words)) else {
            return;
        };
        self.arrivals.retain(|(at, _)| *at != sb);
        self.arrivals.push((sb, moment));
    }

    /// **The host has loaded `path` into `sb`, and it plays notes or it does
    /// not.** Asked after every load, a launch's and an undo's too: what each
    /// plugin is is kept for the session, so its next arrival knows at once,
    /// and only an arrival still waiting changes its track.
    ///
    /// The binding takes the place of the moment that seated the plugin, so
    /// one Cmd+Z takes back the whole of what the hand did, unless something
    /// else was done in between.
    pub fn plugin_loaded(&mut self, sb: SeatBay, path: &str, plays: bool) {
        if plays_notes(path).is_none() {
            self.plugin_says.insert(path.to_owned(), plays);
        }
        let Some(seated) = self.take_arrival(sb) else {
            return;
        };
        if !plays || self.plugin(sb) != Some(path) || self.row_without_input(sb).is_none() {
            return;
        }
        // A record or an export holds every input where it is; the binding
        // below says so, and the moment stays as it was made.
        if self.desk_shape_hold_line(ShapeChange::Input).is_none() {
            self.reopen_moment(&seated);
        }
        self.bind_for_notes(sb);
        self.undo_commit();
    }

    /// The load failed, so there is nothing in `sb` to ask.
    pub fn plugin_did_not_load(&mut self, sb: SeatBay) {
        let _ = self.take_arrival(sb);
    }

    fn take_arrival(&mut self, sb: SeatBay) -> Option<Arc<Vec<u64>>> {
        let at = self.arrivals.iter().position(|(b, _)| *b == sb)?;
        Some(self.arrivals.remove(at).1)
    }

    /// The row whose own rack `sb` is a bay of. A drum pad's bays and an
    /// amp's pedals are racks of a track too, and not its own.
    fn chain_row(&self, sb: SeatBay) -> Option<usize> {
        matches!(sb.seat.rack, Rack::Chain(_)).then(|| sb.seat.node.track().and_then(|id| self.row_of(id))).flatten()
    }

    /// [`Self::chain_row`], when that row is a track that takes no input. A
    /// bus has a kind, and so is never one.
    fn row_without_input(&self, sb: SeatBay) -> Option<usize> {
        self.chain_row(sb).filter(|r| self.channel_kind(*r).is_none() && self.row_counted(*r))
    }

    fn bind_for_notes(&mut self, sb: SeatBay) {
        if let Some(row) = self.row_without_input(sb) {
            let _ = self.set_channel_input_spec(row, "midi:all");
        }
    }

    /// **Go on with the moment whose words these are**, if it is still the
    /// newest and the one stood on: it comes off the history, with what rode
    /// in it, and the commit that follows makes it again with the edit in it.
    fn reopen_moment(&mut self, words: &Arc<Vec<u64>>) {
        let newest = self.undo_hold == 0
            && self.hist_at > 0
            && self.hist_at + 1 == self.history.len()
            && self.history.last().is_some_and(|m| Arc::ptr_eq(&m.words, words));
        if !newest {
            return;
        }
        if let Some(m) = self.history.pop() {
            self.hist_at -= 1;
            self.relabels_since_moment = m.relabels.map(|r| r.to_vec()).unwrap_or_default();
            self.rows_closed_since_moment = m.rows_closed.map(|r| (*r).clone()).unwrap_or_default();
            self.settings_since_moment = m.settings.map(|s| (*s).clone());
        }
    }
}
