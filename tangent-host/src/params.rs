//! **A hosted plugin's own parameters, moved from outside its window**, read
//! as they stand, and the one a person touched last.
//!
//! A controller on a hosted plugin's knob needs what the plugin's own window
//! does by itself, and the window is only half of a plugin. A VST3 plugin is
//! two objects that may not touch each other's memory (`instance`, sixth
//! trap), so a parameter is moved in two places or the sound and the picture
//! part:
//!
//! * **The processor** hears it as a point in a block's parameter changes.
//!   [`Edits`] carries it there: a table of atomics this side writes and the
//!   audio thread empties at its next block. It is the road the plugin's own
//!   window has always used, and an instrument and an effect share it, because
//!   both render through `Instance::process_through`. A value waits in the
//!   table until a block takes it, so the last one of a sweep cannot be lost
//!   while the plugin is not running.
//! * **The controller** is told with `setParamNormalized`, on the main thread.
//!   Its window follows, and what the plugin says of itself afterwards, a
//!   saved state included, has the value.
//!
//! [`Knobs::set`] does both or neither.
//!
//! # What happens when the table is full
//!
//! The table never grows, because growing it would allocate on whichever
//! thread got there first. A plugin's window has [`MAX_EDIT_SLOTS`] different
//! parameters in the life of one instance, as it always had: the next one is
//! refused with `kResultFalse` and counted (`Instance::editor_overflow`).
//!
//! What is moved from outside has [`HOST_SLOTS`] places of its own beside
//! those. A plugin that announces every parameter when a preset is chosen in
//! its window fills the window's places in one click, and an assigned knob
//! must not be dead from then on. When those are taken too it uses what the
//! window has left. After that [`Knobs::set`] answers [`Turned::Full`] and
//! **moves neither half**, and [`Knobs::has_room`] says so beforehand, so the
//! app can say why a knob does nothing.
//!
//! # LV2
//!
//! An LV2 plugin has no controller to tell: the host is the only writer of a
//! control port and keeps the record itself. It uses [`Edits`] and [`Held`]
//! alone, with a place for every port, so its table is never full.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use vst3::Steinberg::kResultOk;
use vst3::Steinberg::Vst::{kNoParamId, IEditController, IEditControllerTrait};
use vst3::ComPtr;

use crate::instance::HandlerShared;

/// Parameters the plugin's own window has moved, places allocated once and
/// never more.
///
/// Sixty-four different parameters touched in one session is already generous,
/// since a person moves one at a time, and the cost of being wrong is that the
/// sixty-fifth control in a plugin's window stops working, which is visible.
pub(crate) const MAX_EDIT_SLOTS: usize = 64;

/// The places beside them that only [`By::Host`] may take. See the module.
/// More knobs than any controller has.
pub(crate) const HOST_SLOTS: usize = 32;

/// Who moved a parameter: the two have different places in a full table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The plugin's own window.
    Window,
    /// This host, for something outside it.
    Host,
}

/// One parameter's latest value.
///
/// **Latest wins, and not a queue.** A knob dragged across a block is dozens
/// of values, and the processor only needs where it ended up. That turns a
/// ring buffer with all its ordering into three atomics, and an edit that
/// arrives in the middle of a block is the value of the next one.
#[derive(Debug)]
struct EditSlot {
    /// `kNoParamId` until claimed, and never changed again.
    id: AtomicU32,
    /// The value, as its bit pattern. There is no `AtomicF64`.
    value: AtomicU64,
    /// Bumped by every edit, after the value. The audio thread remembers the
    /// last one it delivered.
    seq: AtomicU64,
}

/// **Values on their way to a plugin's processor**, from any thread but the
/// audio thread to the audio thread, with no lock and no allocation on either
/// side. See the module.
#[derive(Debug)]
pub struct Edits {
    /// The window's places first, then the host's own.
    slots: Vec<EditSlot>,
    /// How many of them the window may take.
    window: usize,
    /// Bumped by every edit, after its slot: a block in which nothing has
    /// moved costs the audio thread this one load.
    moved: AtomicU64,
}

/// What the audio thread has taken out of an [`Edits`] so far. Made with the
/// table, so taking from it allocates nothing.
#[derive(Debug)]
pub struct Taken {
    seq: Vec<u64>,
    moved: u64,
}

impl Edits {
    /// A table with `window` places for the plugin's own window and `host`
    /// more for what is moved from outside it.
    pub fn new(window: usize, host: usize) -> Self {
        let free = || EditSlot { id: AtomicU32::new(kNoParamId), value: AtomicU64::new(0), seq: AtomicU64::new(0) };
        Edits { slots: (0..window + host).map(|_| free()).collect(), window, moved: AtomicU64::new(0) }
    }

    /// The reader's side of this table. One reader: the audio thread.
    pub fn taken(&self) -> Taken {
        Taken { seq: vec![0; self.slots.len()], moved: 0 }
    }

    /// The place `id` has, or the one it takes now. `None` when there is none
    /// left for it.
    ///
    /// **Claimed with an exchange**, because there are two writers now. The
    /// host's is always the main thread, and the plugin's window should be,
    /// but a plugin may call `performEdit` from a thread of its own. Two that
    /// found the same free place and both wrote it would send one knob's value
    /// to the other knob.
    ///
    /// The one thing left to chance is the same parameter moved for the first
    /// time by both in the same instant: it may then hold a place in each
    /// part, and from its next move on only the first of the two is used.
    fn place(&self, id: u32, by: By) -> Option<&EditSlot> {
        if id == kNoParamId {
            return None;
        }
        if let Some(had) = self.slots.iter().find(|s| s.id.load(Ordering::Acquire) == id) {
            return Some(had);
        }
        let (window, host) = self.slots.split_at(self.window.min(self.slots.len()));
        let host: &[EditSlot] = if by == By::Host { host } else { &[] };
        host.iter().chain(window).find(|s| {
            match s.id.compare_exchange(kNoParamId, id, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => true,
                Err(theirs) => theirs == id,
            }
        })
    }

    /// Give a place its new value.
    fn give(&self, place: &EditSlot, value: f64) {
        place.value.store(value.to_bits(), Ordering::Relaxed);
        // Release, and after the value: whoever sees the bump sees the value.
        place.seq.fetch_add(1, Ordering::Release);
        self.moved.fetch_add(1, Ordering::Release);
    }

    /// **`id` is at `value` from the next block on.** `false` when there is no
    /// place left for it, and then nothing has moved.
    pub fn put(&self, id: u32, value: f64, by: By) -> bool {
        let Some(place) = self.place(id, by) else {
            return false;
        };
        self.give(place, value);
        true
    }

    /// Whether [`Self::put`] would find a place for `id`, claiming none.
    pub fn has_room(&self, id: u32, by: By) -> bool {
        let may = if by == By::Host { self.slots.len() } else { self.window };
        id != kNoParamId
            && self.slots.iter().enumerate().any(|(i, s)| {
                let held = s.id.load(Ordering::Acquire);
                held == id || (held == kNoParamId && i < may)
            })
    }

    /// **Every parameter that has moved since `taken`**, to `give(id, value)`.
    ///
    /// For the audio thread: no lock, no allocation, no index that can panic.
    /// `give` answers whether it could place the value. One that could not
    /// (the block's list is full) is offered again next time instead of being
    /// lost.
    pub fn take(&self, taken: &mut Taken, mut give: impl FnMut(u32, f64) -> bool) {
        // Read before the slots: an edit that lands while they are walked has
        // bumped this past what is remembered, and the next block walks again.
        let moved = self.moved.load(Ordering::Acquire);
        if moved == taken.moved {
            return;
        }
        let mut all = true;
        for (slot, had) in self.slots.iter().zip(&mut taken.seq) {
            let seq = slot.seq.load(Ordering::Acquire);
            if seq == *had {
                continue;
            }
            // The value may already be a newer one than `seq` promised, which
            // is right for a control whose only property is where it ended up.
            let value = f64::from_bits(slot.value.load(Ordering::Relaxed));
            if give(slot.id.load(Ordering::Relaxed), value) {
                *had = seq;
            } else {
                all = false;
            }
        }
        if all {
            taken.moved = moved;
        }
    }

    /// The places claimed so far, in order: what is on the way, for a test.
    #[cfg(test)]
    pub(crate) fn claimed(&self) -> Vec<(u32, f64, u64)> {
        self.slots
            .iter()
            .map(|s| (s.id.load(Ordering::Acquire), s.value.load(Ordering::Relaxed), s.seq.load(Ordering::Acquire)))
            .filter(|(id, ..)| *id != kNoParamId)
            .map(|(id, v, n)| (id, f64::from_bits(v), n))
            .collect()
    }
}

/// More different knobs than this between two looks is a preset chosen in the
/// plugin's window and no hand on a knob. A two-way pad moves two at once.
const HAND_KNOBS: u16 = 8;

/// **What a plugin has said of its parameters** to the component handler,
/// shared with the main thread through [`HandlerShared`].
#[derive(Debug)]
pub(crate) struct Spoken {
    pub(crate) edits: Edits,
    /// The last knob touched in the plugin's window: its id in the low half,
    /// then how often it was another knob than the one before (16 bits), then
    /// how many touches there were (16 bits). One word, so that a reader never
    /// has half of one touch and half of the next. Zero is none yet.
    touched: AtomicU64,
    /// The plugin has said `beginEdit` at least once, so it says so whenever a
    /// hand takes a knob, and a value on its own is no hand.
    says_when: AtomicBool,
    /// [`Knobs::set`] is inside the plugin's controller at this moment, so
    /// what the plugin says now is its answer and no hand.
    host_speaks: AtomicBool,
    /// The plugin has said that its parameters are not what they were.
    pub(crate) renamed: AtomicBool,
}

impl Spoken {
    pub(crate) fn new() -> Self {
        Spoken {
            edits: Edits::new(MAX_EDIT_SLOTS, HOST_SLOTS),
            touched: AtomicU64::new(0),
            says_when: AtomicBool::new(false),
            host_speaks: AtomicBool::new(false),
            renamed: AtomicBool::new(false),
        }
    }

    /// The plugin says a hand has taken `id` (`beginEdit`).
    pub(crate) fn begin(&self, id: u32) {
        if !self.host_speaks.load(Ordering::Relaxed) {
            self.says_when.store(true, Ordering::Relaxed);
            self.touch(id);
        }
    }

    /// The plugin says `id` is at `value` now (`performEdit`). `false` when
    /// the window has no place left for it.
    pub(crate) fn perform(&self, id: u32, value: f64) -> bool {
        if !self.host_speaks.load(Ordering::Relaxed) && !self.says_when.load(Ordering::Relaxed) {
            self.touch(id);
        }
        self.edits.put(id, value, By::Window)
    }

    fn touch(&self, id: u32) {
        let _ = self.touched.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |was| {
            let another = was == 0 || was as u32 != id;
            let knobs = ((was >> 32) as u16).wrapping_add(u16::from(another));
            let touches = ((was >> 48) as u16).wrapping_add(1);
            Some(u64::from(touches) << 48 | u64::from(knobs) << 32 | u64::from(id))
        });
    }
}

/// **What was asked for, while nothing else has moved the knob.**
///
/// A plugin may answer another value than it was given: a switch answers its
/// step, and some plugins round. Whoever turned the knob must still be told
/// where they put it, or they would take the plugin's rounding for another
/// hand on the knob and let go. So the value asked for stands until the plugin
/// answers something other than it answered right after it was asked.
#[derive(Debug, Default)]
pub struct Held(RefCell<Vec<Hold>>);

#[derive(Debug, Clone, Copy)]
struct Hold {
    id: u32,
    asked: f64,
    sent: f64,
    answered: f64,
}

impl Held {
    /// `id` was asked to be at `asked`, was sent `sent` and answered
    /// `answered`.
    pub fn keep(&self, id: u32, asked: f64, sent: f64, answered: f64) {
        let hold = Hold { id, asked, sent, answered };
        let mut all = self.0.borrow_mut();
        match all.iter_mut().find(|h| h.id == id) {
            Some(had) => *had = hold,
            None => all.push(hold),
        }
    }

    /// Where whoever moved `id` put it, if it still answers `now` as it did
    /// then. `None` when nobody has, or something else has moved it since.
    pub fn asked(&self, id: u32, now: f64) -> Option<f64> {
        self.0.borrow().iter().find(|h| h.id == id && h.answered == now).map(|h| h.asked)
    }

    /// **`sent` is where `id` already is**, so there is nothing to send: only
    /// what was asked is kept. A sweep over a switch of three positions is
    /// then three values to the plugin and not a hundred and twenty-eight,
    /// and a plugin may start its sound anew at each.
    pub fn again(&self, id: u32, asked: f64, sent: f64, now: f64) -> bool {
        match self.0.borrow_mut().iter_mut().find(|h| h.id == id && h.answered == now && h.sent == sent) {
            Some(had) => {
                had.asked = asked;
                true
            }
            None => false,
        }
    }
}

/// What came of [`Knobs::set`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turned {
    /// Both halves of the plugin have it.
    Both,
    /// Nothing moved. The plugin has no such parameter, hides it or lets
    /// nobody write it, or refused it, or the value was no number.
    Refused,
    /// Nothing moved: the table is full. See the module.
    Full,
}

/// **A hosted plugin's parameters, from the main thread**, after the plugin
/// itself has gone to the audio thread. Reached through
/// [`crate::StateHandle::knobs`], which keeps it on this thread and drops it
/// before the plugin.
pub struct Knobs {
    /// `None` for a plugin without a controller: it publishes no parameters,
    /// so there is nothing to move.
    controller: Option<ComPtr<IEditController>>,
    shared: Arc<HandlerShared>,
    /// What may be moved, `(id, steps)`, ascending by id: what
    /// [`crate::StateHandle::parameters`] lists. Read once, and again when the
    /// plugin says it has changed, because asking costs a call a parameter.
    known: RefCell<Option<Vec<(u32, i32)>>>,
    held: Held,
    /// The last touch answered. See [`Spoken::touched`].
    touch_answered: Cell<u64>,
}

impl Knobs {
    pub(crate) fn new(controller: Option<ComPtr<IEditController>>, shared: Arc<HandlerShared>) -> Self {
        Knobs { controller, shared, known: RefCell::new(None), held: Held::default(), touch_answered: Cell::new(0) }
    }

    /// The controller, if `id` is a parameter somebody may move, and how many
    /// steps it has.
    fn of(&self, id: u32) -> Option<(&ComPtr<IEditController>, i32)> {
        let controller = self.controller.as_ref()?;
        if self.shared.spoken.renamed.swap(false, Ordering::Relaxed) {
            *self.known.borrow_mut() = None;
        }
        // Asked for outside any borrow: the plugin's own code runs in it.
        if self.known.borrow().is_none() {
            let mut all: Vec<(u32, i32)> =
                crate::state::offered(controller).into_iter().map(|p| (p.id, p.step_count)).collect();
            all.sort_unstable();
            *self.known.borrow_mut() = Some(all);
        }
        let known = self.known.borrow();
        let all = known.as_ref()?;
        let at = all.binary_search_by_key(&id, |p| p.0).ok()?;
        Some((controller, all[at].1))
    }

    /// **Put `id` at `value`**, 0 to 1 and clamped to that, in both halves of
    /// the plugin or in neither. A stepped parameter goes to its nearest step
    /// by the format's own rule.
    pub fn set(&self, id: u32, value: f64) -> Turned {
        if !value.is_finite() {
            return Turned::Refused;
        }
        let Some((controller, steps)) = self.of(id) else {
            return Turned::Refused;
        };
        let asked = value.clamp(0.0, 1.0);
        let sent = on_a_step(asked, steps);
        let spoken = &self.shared.spoken;
        // **The place first.** A window that turned while the sound could not
        // follow would be the lie this whole road exists to avoid.
        let Some(place) = spoken.edits.place(id, By::Host) else {
            return Turned::Full;
        };
        // SAFETY: a live controller, on the thread that owns it: a `Knobs`
        // lives in a `StateHandle`, which is `!Send` and is dropped before the
        // instance that terminates the controller. The call takes and returns
        // plain numbers.
        let was = unsafe { controller.getParamNormalized(id) };
        if self.held.again(id, asked, sent, was) {
            return Turned::Both;
        }
        let before = place.seq.load(Ordering::Acquire);
        // What the plugin says from inside this call is its answer to it.
        spoken.host_speaks.store(true, Ordering::Relaxed);
        // SAFETY: as above. `setParamNormalized` is the main thread's call to
        // make at any time, `process` running or not. No borrow of ours is
        // held, so a plugin that calls the handler back from in here meets
        // only its atomics.
        let said = unsafe { controller.setParamNormalized(id, sent) };
        spoken.host_speaks.store(false, Ordering::Relaxed);
        // SAFETY: as above.
        let answered = unsafe { controller.getParamNormalized(id) };
        // Some plugins answer an error and do it all the same, so it is the
        // value that decides. Nothing has gone to the processor yet.
        if said != kResultOk && answered == was && was != sent {
            return Turned::Refused;
        }
        // **A plugin that has answered with a value of its own has the last
        // word**: it keeps one knob below another, say, and has just put that
        // value on this same road.
        if place.seq.load(Ordering::Acquire) == before {
            spoken.edits.give(place, sent);
        }
        self.held.keep(id, asked, sent, answered);
        Turned::Both
    }

    /// **Where `id` stands**, 0 to 1: what the plugin's own window shows, or
    /// what was asked for here if nothing has moved it since ([`Held`]).
    /// `None` for a parameter that is not there to be moved.
    ///
    /// The setting and not the sound: a curve that plays the parameter goes to
    /// the processor alone and moves nothing here.
    pub fn value(&self, id: u32) -> Option<f64> {
        let (controller, _) = self.of(id)?;
        // SAFETY: as in `set`.
        let now = unsafe { controller.getParamNormalized(id) };
        now.is_finite().then(|| self.held.asked(id, now).unwrap_or(now).clamp(0.0, 1.0))
    }

    /// Whether [`Self::set`] would have a place for `id`, claiming none.
    pub fn has_room(&self, id: u32) -> bool {
        self.shared.spoken.edits.has_room(id, By::Host)
    }

    /// **The parameter whose knob a person touched last in the plugin's own
    /// window**, once a touch: `None` until there is another.
    ///
    /// A touch is `beginEdit`, or a value from a plugin that never says
    /// `beginEdit`. What the plugin answers to [`Self::set`] is none, and
    /// neither is a preset ([`HAND_KNOBS`]). Nor is a parameter nobody may
    /// move, since this is how one is picked to be moved.
    pub fn take_touched(&self) -> Option<u32> {
        let now = self.shared.spoken.touched.load(Ordering::Relaxed);
        let was = self.touch_answered.replace(now);
        if now == was {
            return None;
        }
        let id = now as u32;
        let knobs = ((now >> 32) as u16).wrapping_sub((was >> 32) as u16);
        (knobs <= HAND_KNOBS && self.of(id).is_some()).then_some(id)
    }
}

/// `value` on the step a parameter with `steps` of them (VST3's `stepCount`:
/// one less than its positions, 0 for a continuous one) takes it for.
///
/// The format's own rule, applied here rather than left to the plugin, so that
/// its two halves are given the same position: a plugin that rounds one way in
/// its window and another in its sound would show one and play the other.
pub(crate) fn on_a_step(value: f64, steps: i32) -> f64 {
    if steps <= 0 {
        return value;
    }
    let steps = f64::from(steps);
    (value * (steps + 1.0)).floor().min(steps) / steps
}

#[cfg(test)]
#[path = "params_tests.rs"]
mod tests;
