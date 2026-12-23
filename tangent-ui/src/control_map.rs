//! **What is assigned**: the app's list, the project's list, and the one
//! table the MIDI callback and the audio thread read
//! (`docs/design/midi-assign.md`).
//!
//! The lists are the truth and belong to the window's thread. The table is a
//! shadow of them for the two threads that may not wait for it: it says
//! whether a message is assigned, never to what.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::Value;

use crate::control_name::{Assignment, ControlName, Home, Source};
use crate::desk_id::{BayRelabel, SeatBay};
use crate::midi_port_name::same_port;
use crate::recorder::MIDI_SOURCES;

/// One line of a list as a file holds it.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Live(Assignment),
    /// **An entry this build cannot read**, kept whole. It moves nothing, and
    /// it is written back in its place, so that opening a song in an older
    /// build costs it no assignment of a newer one.
    Idle(Value),
}

/// **One list of assignments**, in the order they were made.
///
/// A knob may be in it more than once, on different controls, and so may a
/// control. The same knob on the same control is there once.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ControlList {
    entries: Vec<Entry>,
}

impl ControlList {
    /// The list in a file, or `None` when what is there is no list.
    ///
    /// The same knob twice on the same control, as only a hand can have
    /// written it, is there once, behaving as the later one says.
    ///
    /// `home` is whose list it is. An assignment that belongs in the other
    /// one stands idle: every gesture goes by its target to the other list
    /// and would not find it here, so it could be neither changed nor removed.
    fn from_value(value: &Value, home: Home) -> Option<Self> {
        let mut list = ControlList::default();
        for v in value.as_array()? {
            match Assignment::from_value(v) {
                Ok(a) if a.target.home() == home => list.add(a),
                _ => list.entries.push(Entry::Idle(v.clone())),
            }
        }
        Some(list)
    }

    pub fn to_value(&self) -> Value {
        let entry = |e: &Entry| match e {
            Entry::Live(a) => a.to_value(),
            Entry::Idle(v) => v.clone(),
        };
        Value::Array(self.entries.iter().map(entry).collect())
    }

    /// Whether there is nothing to write, the idle entries counted: a file
    /// that never had a list gets none.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every line, the idle ones too, for the list a person reads.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The assignments this build understands.
    pub fn iter(&self) -> impl Iterator<Item = &Assignment> {
        self.entries.iter().filter_map(|e| match e {
            Entry::Live(a) => Some(a),
            Entry::Idle(_) => None,
        })
    }

    /// Add one, in the place of the same knob on the same control if there is
    /// one.
    pub fn add(&mut self, a: Assignment) {
        match self.entries.iter_mut().find(|e| matches!(e, Entry::Live(b) if b.same_pair(&a))) {
            Some(place) => *place = Entry::Live(a),
            None => self.entries.push(Entry::Live(a)),
        }
    }

    /// Take away the same knob on the same control. Answers whether it was
    /// there.
    pub fn remove(&mut self, a: &Assignment) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| !matches!(e, Entry::Live(b) if b.same_pair(a)));
        self.entries.len() != before
    }

    /// Take away the `nth` of the entries this build cannot read. By its place
    /// among them, since nothing is known of what it says.
    pub fn remove_unread(&mut self, nth: usize) {
        let mut seen = 0;
        self.entries.retain(|e| {
            let unread = matches!(e, Entry::Idle(_));
            seen += usize::from(unread);
            !(unread && seen == nth + 1)
        });
    }

    /// **The list under its key in a file**, whatever is there, and which of
    /// the two it is. A file without the key has none, and a `null` is none.
    ///
    /// Something that is no list is kept whole as one line that stands idle.
    /// No build has ever written such a thing, and if one does, a person sees
    /// that something is there which this build cannot read, and it is still
    /// in the file after the next save.
    pub fn read(value: Option<&Value>, home: Home) -> Self {
        match value {
            None | Some(Value::Null) => ControlList::default(),
            Some(v) => Self::from_value(v, home)
                .unwrap_or_else(|| ControlList { entries: vec![Entry::Idle(v.clone())] }),
        }
    }

    /// **Plugins moved from bay to bay**: their assignments go with them.
    /// `stands` says which plugin stands in a bay now, after the move.
    ///
    /// The set is applied together, as [`BayRelabel`] says, so a swap is a
    /// swap. Only the assignments of the plugin that moved go: one that waits
    /// in that bay for a plugin which stood there before goes on waiting
    /// there, since that one has not moved anywhere.
    pub fn relabel<'a>(&mut self, moves: &[BayRelabel], stands: impl Fn(SeatBay) -> Option<&'a str>) {
        self.reaim(|a| {
            let bay = a.target.bay()?;
            let to = moves.iter().find(|m| m.from == bay)?.to;
            (stands(to) == Some(a.tenant.as_str())).then(|| a.target.in_bay(to))
        });
    }

    /// **A row has a new id and is the same row**: what is on its controls
    /// stays on them. For `retarget_row`.
    pub(crate) fn rekey(&mut self, rekey: &crate::settings::Rekey) {
        self.reaim(|a| Some(a.target.rekeyed(rekey)));
    }

    /// Put each assignment on the control `to` answers, and leave it where it
    /// is when that is `None`.
    ///
    /// One that lands where the same knob already is takes its place, so the
    /// same knob is on the same control once here too.
    fn reaim(&mut self, to: impl Fn(&Assignment) -> Option<ControlName>) {
        let mut moved: Vec<Assignment> = Vec::new();
        for e in &mut self.entries {
            if let Entry::Live(a) = e {
                if let Some(target) = to(a).filter(|t| *t != a.target) {
                    a.target = target;
                    moved.push(a.clone());
                }
            }
        }
        for m in moved {
            // The one that moved is the last of them to have been put there.
            let mut kept = false;
            self.entries.retain(|e| match e {
                Entry::Live(a) if a.same_pair(&m) => a == &m && !std::mem::replace(&mut kept, true),
                _ => true,
            });
        }
    }
}

/// **Both lists, and the table made from them.**
///
/// The lists here are copies. The settings hold the ones that are saved, that
/// undo puts back and that a document brings with it
/// (`Settings::midi_controls`, `Settings::desk_midi_controls`), and
/// `TangentApp::adopt_controls` is the one road from there to here.
#[derive(Debug, Default)]
pub struct ControlMap {
    /// Kept in the settings: the things every song has (`Home::App`).
    pub app: ControlList,
    /// Kept in the project (`Home::Project`). Replaced whole when another
    /// document opens, with none when it has none.
    pub project: ControlList,
    table: Arc<ControlTable>,
}

impl ControlMap {
    /// Every assignment this build understands, the app's first.
    pub fn iter(&self) -> impl Iterator<Item = &Assignment> {
        self.app.iter().chain(self.project.iter())
    }

    /// What is on one control: its badge, and what Remove takes away.
    pub fn on<'a>(&'a self, target: &ControlName) -> impl Iterator<Item = &'a Assignment> {
        let target = *target;
        self.iter().filter(move |a| a.target == target)
    }

    /// The table, for the port's callback and the engine. One for the life of
    /// the app: both hold it from when they were made, so its contents change
    /// and it is never replaced.
    pub fn table(&self) -> Arc<ControlTable> {
        Arc::clone(&self.table)
    }

    /// **The devices that hold an assignment**, by port name, each once, in
    /// the order they are first named: what `wanted_midi_ports` opens beside
    /// the tracks' own.
    ///
    /// One whose plugin is away is named too. Its knob is still assigned, and
    /// a device that closed and opened as plugins come and go would be deaf
    /// for the moment that takes.
    pub fn devices(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for a in self.iter() {
            if !names.contains(&a.device) {
                names.push(a.device.clone());
            }
        }
        names
    }

    /// **Write the lists into the table**, with `slots` saying which device
    /// is in which slot (`MidiPorts::source_slots`).
    ///
    /// To be called whenever a list or the slots have changed
    /// (`TangentApp::renew_the_control_table`). A device without a slot is
    /// not in the table. An assignment whose plugin is away still is: its
    /// knob goes on doing nothing else while it waits.
    pub fn publish(&self, slots: &[String]) {
        self.table.fill(self.iter().flat_map(|a| {
            let its = slots.iter().enumerate().filter(|(_, s)| same_port(&a.device, s));
            its.filter_map(|(slot, _)| Some((u8::try_from(slot).ok()?, a.channel, a.source)))
        }));
    }
}

/// Channels on one device.
const CHANNELS_OF_A_PORT: usize = 16;

/// What one channel of one device has assigned: a bit a controller, a bit a
/// note, and the pitch wheel.
#[derive(Debug, Default)]
struct Row {
    cc: [AtomicU64; 2],
    note: [AtomicU64; 2],
    bend: AtomicU64,
}

/// **Which knobs and buttons are assigned**, by device slot, channel and
/// number.
///
/// Read in the MIDI library's callback and on the audio thread, so it is
/// atomics and nothing else: no lock, no allocation, a load or two a message.
/// [`MIDI_SOURCES`] slots and sixteen channels, all there from the start. A
/// device past the last slot cannot be told from the others there and is
/// never assigned, nor is anything the app plays itself.
///
/// The orderings are relaxed. A message that arrives while the table changes
/// is answered by the old one or the new one, and both are right.
#[derive(Debug)]
pub struct ControlTable {
    rows: Box<[Row]>,
    learning: AtomicBool,
}

impl Default for ControlTable {
    fn default() -> Self {
        ControlTable {
            rows: (0..MIDI_SOURCES * CHANNELS_OF_A_PORT).map(|_| Row::default()).collect(),
            learning: AtomicBool::new(false),
        }
    }
}

impl ControlTable {
    /// **Everything that is assigned**, as `(slot, channel, source)`: what is
    /// not here is assigned no more. One caller, the window's thread, through
    /// [`ControlMap::publish`].
    ///
    /// Worked out beside the table and then written over it, so a knob that
    /// was assigned and still is never reads as free on the way.
    pub fn fill(&self, assigned: impl IntoIterator<Item = (u8, u8, Source)>) {
        #[derive(Clone, Copy, Default)]
        struct Next {
            cc: u128,
            note: u128,
            bend: u64,
        }
        let mut next = vec![Next::default(); self.rows.len()];
        for (slot, channel, source) in assigned {
            let Some(row) = row_of(slot, channel).and_then(|at| next.get_mut(at)) else {
                continue;
            };
            if !source.is_valid() {
                continue;
            }
            match source {
                Source::Cc(n) => row.cc |= 1 << n,
                Source::Cc14(n) => row.cc |= (1 << n) | (1 << (n + 32)),
                Source::Note(n) => row.note |= 1 << n,
                Source::Bend => row.bend = 1,
            }
        }
        for (row, next) in self.rows.iter().zip(next) {
            for (words, bits) in [(&row.cc, next.cc), (&row.note, next.note)] {
                words[0].store(bits as u64, Ordering::Relaxed);
                words[1].store((bits >> 64) as u64, Ordering::Relaxed);
            }
            row.bend.store(next.bend, Ordering::Relaxed);
        }
    }

    /// **Whether this message is from an assigned knob or button.** Both
    /// edges of a button are: the press and the letting go.
    pub fn holds(&self, slot: u8, bytes: &[u8]) -> bool {
        let Some(&status) = bytes.first() else {
            return false;
        };
        if !(0x80..0xF0).contains(&status) {
            return false;
        }
        let Some(row) = row_of(slot, status & 0x0F).and_then(|at| self.rows.get(at)) else {
            return false;
        };
        let bit = |words: &[AtomicU64; 2]| match bytes.get(1) {
            Some(&n) if n < 128 => words[usize::from(n >> 6)].load(Ordering::Relaxed) >> (n & 63) & 1 == 1,
            _ => false,
        };
        match status & 0xF0 {
            0x80 | 0x90 => bit(&row.note),
            0xB0 => bit(&row.cc),
            0xE0 => row.bend.load(Ordering::Relaxed) != 0,
            _ => false,
        }
    }

    /// **Whether an instrument is not to be given it, going by what is
    /// assigned**: that is one thing, and the turn of any knob while a person
    /// is assigning is the other. The turn says which knob they mean, and an
    /// instrument that was given it would keep the value for good, since the
    /// ones after it are withheld. Notes and pedals play on meanwhile.
    ///
    /// Not the last word: a note's release goes by its start
    /// (`tangent/src/midi_gate.rs`).
    pub fn withholds(&self, slot: u8, bytes: &[u8]) -> bool {
        let a_knob = match *bytes {
            [0xB0..=0xBF, n, _, ..] => Source::Cc(n).is_valid(),
            [0xE0..=0xEF, _, _, ..] => true,
            _ => false,
        };
        (a_knob && usize::from(slot) < MIDI_SOURCES && self.is_learning()) || self.holds(slot, bytes)
    }

    /// **Whether it should wake the window.** What is assigned does, and so
    /// does every channel message of a device while a person is assigning.
    /// Anything else must not: a wheel somebody plays would redraw the window
    /// for each of its steps.
    pub fn wakes(&self, slot: u8, bytes: &[u8]) -> bool {
        let of_a_channel = bytes.first().is_some_and(|s| (0x80..0xF0).contains(s));
        (of_a_channel && usize::from(slot) < MIDI_SOURCES && self.learning.load(Ordering::Relaxed))
            || self.holds(slot, bytes)
    }

    /// Whether a person is assigning, so that a knob nobody has assigned yet
    /// is heard, and played no more.
    pub fn set_learning(&self, on: bool) {
        self.learning.store(on, Ordering::Relaxed);
    }

    /// Whether a person is assigning, for `wanted_midi_ports`: every device
    /// is open meanwhile, since any of them may be the one they turn.
    pub fn is_learning(&self) -> bool {
        self.learning.load(Ordering::Relaxed)
    }
}

/// Where a channel of a device is in the table, or `None` past its end.
fn row_of(slot: u8, channel: u8) -> Option<usize> {
    let (slot, channel) = (usize::from(slot), usize::from(channel));
    (slot < MIDI_SOURCES && channel < CHANNELS_OF_A_PORT).then_some(slot * CHANNELS_OF_A_PORT + channel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_name::{Action, Way};
    use crate::recorder::MIDI_SRC_APP;
    use serde_json::json;

    fn knob(n: u8, target: &str) -> Assignment {
        Assignment::new("Knobs", 0, Source::Cc(n), target.parse().unwrap(), Way::Pickup)
    }

    /// An entry from a later build is neither lost nor moved nor obeyed.
    ///
    /// Bites: with those entries dropped, two of the four were left.
    #[test]
    fn what_a_list_cannot_read_stands_idle_in_its_place() {
        let mut later = knob(3, "t1:gain").to_value();
        later["target"] = json!("t1:warmth");
        let file = json!([knob(1, "t1:mono").to_value(), later, 7, knob(2, "t1:pan").to_value()]);
        let mut list = ControlList::from_value(&file, Home::Project).unwrap();
        assert_eq!(list.iter().map(|a| a.source).collect::<Vec<_>>(), [Source::Cc(1), Source::Cc(2)]);
        assert_eq!(list.entries().len(), 4);
        assert_eq!(list.to_value().to_string(), file.to_string());

        // Still there after the ones around it have gone.
        assert!(list.remove(&knob(1, "t1:mono")));
        assert!(list.remove(&knob(2, "t1:pan")));
        assert!(!list.is_empty());
        assert_eq!(list.to_value(), json!([file[1], 7]));

        assert_eq!(ControlList::from_value(&json!({ "version": 2 }), Home::App), None);
        assert!(ControlList::from_value(&json!([]), Home::App).unwrap().is_empty());
    }

    /// **A list a hand has edited is one the gestures can work with**: what
    /// belongs in the other list stands idle and is written back, and one knob
    /// twice on one control is there once.
    ///
    /// Bites, each undone alone: without `home` the tempo was live in the
    /// project's list, where nothing could change or remove it; with every
    /// entry pushed the pan was there twice.
    #[test]
    fn a_list_edited_by_hand_is_taken_as_far_as_it_makes_sense() {
        let tempo = knob(1, "band:tempo").to_value();
        let jumps = Assignment { way: Way::Jump, ..knob(2, "t1:pan") };
        let file = json!([tempo, knob(2, "t1:pan").to_value(), knob(3, "t1:pan").to_value(), jumps.to_value()]);
        let mut list = ControlList::read(Some(&file), Home::Project);
        assert_eq!(list.iter().cloned().collect::<Vec<_>>(), [jumps.clone(), knob(3, "t1:pan")]);
        assert_eq!(list.to_value(), json!([tempo, jumps.to_value(), knob(3, "t1:pan").to_value()]));
        assert!(matches!(&list.entries()[0], Entry::Idle(v) if *v == tempo));
        list.remove_unread(0);
        assert_eq!(list.entries().len(), 2);
        assert_eq!(ControlList::read(Some(&json!([tempo])), Home::App).iter().count(), 1);
    }

    /// Bites: with the second go added at the end, the first was still there.
    #[test]
    fn a_knob_is_on_a_control_once_and_a_second_go_replaces_the_first() {
        let mut list = ControlList::default();
        list.add(knob(1, "t1:gain"));
        list.add(knob(1, "t2:gain"));
        list.add(knob(2, "t1:gain"));
        let mut again = knob(1, "t1:gain");
        again.way = Way::Jump;
        list.add(again.clone());
        let now: Vec<Assignment> = list.iter().cloned().collect();
        assert_eq!(now, [again, knob(1, "t2:gain"), knob(2, "t1:gain")]);
        assert!(!list.remove(&knob(3, "t1:gain")));
        // However it behaves, it is the same pair.
        assert!(list.remove(&knob(1, "t1:gain")));
        assert_eq!(list.iter().count(), 2);
    }

    /// **A set of moves is one move**, so a swap is a swap, and only what was
    /// made for the plugin that moved goes with it.
    ///
    /// Bites, each undone alone: with one move applied after the other both
    /// knobs ended in the first bay; with the plugin not asked, the knob that
    /// waits in the first bay for a third went too; without the last loop of
    /// `reaim` one knob was on one control twice.
    #[test]
    fn what_is_on_a_plugin_goes_where_it_goes() {
        let bay = |s: &str| s.parse::<SeatBay>().unwrap();
        let (a, b) = (bay("t1-c0-b0"), bay("t2-c0-b1"));
        let on = |n, target: &str, tenant: &str| Assignment { tenant: tenant.into(), ..knob(n, target) };
        let mut list = ControlList::default();
        for x in [
            on(1, "t1-c0-b0:p:3", "amp"),
            on(2, "t2-c0-b1:bypass", "tape"),
            on(3, "t1-c0-b0:p:3", "echo"),
            on(4, "t1:gain", ""),
        ] {
            list.add(x);
        }
        let moves = [BayRelabel { from: a, to: b }, BayRelabel { from: b, to: a }];
        let targets = |l: &ControlList| l.iter().map(|a| a.target.to_string()).collect::<Vec<_>>();
        let before = targets(&list);
        // The amp stands in the second bay now and the tape in the first.
        let now = |x| if x == a { Some("tape") } else if x == b { Some("amp") } else { None };
        list.relabel(&moves, now);
        assert_eq!(targets(&list), ["t2-c0-b1:p:3", "t1-c0-b0:bypass", "t1-c0-b0:p:3", "t1:gain"]);
        list.relabel(&moves, |x| if x == a { Some("amp") } else if x == b { Some("tape") } else { None });
        assert_eq!(targets(&list), before);

        // The same knob waited for the same plugin where it has just come to.
        let mut list = ControlList::default();
        list.add(on(1, "t2-c0-b1:p:3", "amp"));
        list.add(on(1, "t1-c0-b0:p:3", "amp"));
        list.relabel(&moves[..1], now);
        assert_eq!(targets(&list), ["t2-c0-b1:p:3"]);
    }

    /// Bites: with the app's list left out, the master had none.
    #[test]
    fn a_control_finds_its_assignments_in_either_list() {
        let mut map = ControlMap::default();
        for a in [knob(1, "band:master"), knob(2, "t1:gain"), knob(3, "t1:gain")] {
            match a.target.home() {
                Home::App => map.app.add(a),
                Home::Project => map.project.add(a),
            }
        }
        assert_eq!((map.app.iter().count(), map.project.iter().count()), (1, 2));
        let on = |t: &str| map.on(&t.parse().unwrap()).map(|a| a.source).collect::<Vec<_>>();
        assert_eq!(on("master:gain"), [Source::Cc(1)]);
        assert_eq!(on("t1:gain"), [Source::Cc(2), Source::Cc(3)]);
        assert!(map.on(&ControlName::Do(Action::Play)).next().is_none());
    }

    /// The table says what the lists say, by the slots of this session, and a
    /// pedal that got into a file by hand is not withheld from the piano.
    ///
    /// Bites: with every device given slot 0, slot 1 held nothing.
    #[test]
    fn the_lists_reach_the_table_by_the_slots_of_this_session() {
        let on = |device: &str, n: u8, target: &str| Assignment { device: device.into(), ..knob(n, target) };
        let mut map = ControlMap::default();
        map.app.add(on("Knobs", 21, "band:master"));
        map.project.add(on("Pads", 5, "t1:gain"));
        map.project.add(on("Knobs", 22, "t1:pan"));
        map.project.add(on("Knobs", 64, "t2:pan"));
        assert_eq!(map.devices(), ["Knobs", "Pads"]);

        let table = map.table();
        let slots = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        map.publish(&slots(&["Keys", "Knobs"]));
        assert!(table.holds(1, &[0xB0, 21, 1]) && table.holds(1, &[0xB0, 22, 1]));
        assert!(!table.holds(0, &[0xB0, 21, 1]), "the keyboard's own controller 21 was taken");
        assert!(!table.withholds(1, &[0xB0, 64, 127]), "a pedal was withheld");
        assert!((0..=u8::MAX).all(|s| !table.holds(s, &[0xB0, 5, 1])), "a device that was never opened has a slot");

        // Plugged in later, and then the last assignment on the first gone.
        map.publish(&slots(&["Keys", "Knobs", "Pads"]));
        assert!(table.holds(2, &[0xB0, 5, 1]));
        map.app.remove(&on("Knobs", 21, "band:master"));
        map.publish(&slots(&["Keys", "Knobs", "Pads"]));
        assert!(!table.holds(1, &[0xB0, 21, 1]), "a knob that was given back is still withheld");
        assert!(table.holds(1, &[0xB0, 22, 1]));
    }

    /// Bites: with a pair taken for its upper half, controller 39 was free.
    #[test]
    fn the_table_holds_what_it_was_filled_with_and_nothing_beside_it() {
        let table = ControlTable::default();
        let all = |table: &ControlTable| {
            let mut held = Vec::new();
            for slot in 0..=u8::MAX {
                for status in 0x80..=0xFFu8 {
                    for data in 0..=u8::MAX {
                        if table.holds(slot, &[status, data, 100]) {
                            held.push((slot, status, data));
                        }
                    }
                }
            }
            held
        };
        assert!(all(&table).is_empty(), "an empty table holds something");

        let last = MIDI_SOURCES as u8 - 1;
        table.fill([
            (0, 0, Source::Cc(21)),
            (last, 15, Source::Cc(119)),
            (2, 3, Source::Cc14(7)),
            (2, 3, Source::Note(127)),
            // Not to be had: past the last slot, the app's own notes, past
            // the last channel, a pedal.
            (last + 1, 0, Source::Cc(1)),
            (MIDI_SRC_APP, 0, Source::Cc(1)),
            (0, 16, Source::Cc(1)),
            (0, 0, Source::Cc(64)),
        ]);
        assert_eq!(
            all(&table),
            [(0, 0xB0, 21), (2, 0x83, 127), (2, 0x93, 127), (2, 0xB3, 7), (2, 0xB3, 39), (last, 0xBF, 119)]
        );

        // The next filling is the whole truth, the wheel included.
        table.fill([(1, 4, Source::Bend)]);
        let held = all(&table);
        assert_eq!(held.len(), 256);
        assert!(held.iter().all(|(slot, status, _)| (*slot, *status) == (1, 0xE4)));
        for bytes in [&[][..], &[0xB0], &[21, 100], &[0xF0, 21, 0xF7]] {
            assert!(!table.holds(0, bytes), "{bytes:?}");
        }
    }

    /// Which knobs an instrument is not given: the assigned ones, and any that
    /// can be assigned while a person is assigning. What a note's release does
    /// is the gate's, with the tests there.
    ///
    /// Bites: with only what is assigned withheld, controller 7 turned while
    /// assigning was the instrument's.
    #[test]
    fn a_knob_is_the_controls_when_it_is_assigned_or_a_person_is_assigning() {
        let table = ControlTable::default();
        table.fill([(0, 9, Source::Note(36)), (0, 9, Source::Cc(21))]);
        assert!(table.withholds(0, &[0x99, 36, 100]));
        // A controller at 0 is a value like any other.
        assert!(table.withholds(0, &[0xB9, 21, 0]));
        let knobs = [[0xB9, 7, 100], [0xB2, 1, 0], [0xE9, 0, 64]];
        assert!(knobs.iter().all(|m| !table.withholds(0, m)));
        table.set_learning(true);
        assert!(knobs.iter().all(|m| table.withholds(0, m)));
        for played in [[0x99, 37, 100], [0xB9, 64, 127], [0xB9, 99, 1], [0xB9, 123, 0], [0xA9, 36, 1]] {
            assert!(!table.withholds(0, &played), "{played:?}");
        }
        assert!(!table.withholds(MIDI_SRC_APP, &knobs[0]) && !table.withholds(0, &[0xF8]));
    }

    /// A wheel somebody is playing must not redraw the window for each step.
    ///
    /// Bites: without asking whether a person is assigning, controller 1 woke it.
    #[test]
    fn only_what_is_assigned_wakes_the_window_until_a_person_is_assigning() {
        let table = ControlTable::default();
        table.fill([(0, 0, Source::Cc(21))]);
        assert!(table.wakes(0, &[0xB0, 21, 5]));
        assert!(!table.wakes(0, &[0xB0, 1, 5]));
        table.set_learning(true);
        assert!(table.wakes(0, &[0xB0, 1, 5]));
        assert!(!table.wakes(MIDI_SRC_APP, &[0xB0, 1, 5]) && !table.wakes(0, &[0xF8]));
        table.set_learning(false);
        assert!(!table.wakes(0, &[0xB0, 1, 5]));
    }
}
