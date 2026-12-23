//! **What a frame's messages from a controller mean**: which controls to set
//! and to what, which to press, and, while a person is assigning, which knob
//! they mean (`docs/design/midi-assign.md`).
//!
//! Pure. It takes the assignments, the messages and a way to read a control,
//! and answers with [`Deed`]s. It knows no desk, no port and no clock but the
//! messages' own stamps, so every rule here can be tested with a list.
//!
//! **What it remembers between frames is all here** and nowhere in the app:
//! where every knob it has heard stands, which knobs have hold of their
//! control, which half of a pair has come, and what each knob has done since
//! a person began to assign. A hold is remembered by the knob, the control
//! and the plugin together, so an assignment that is taken away and made
//! again, or one whose plugin has been away, starts afresh.

use std::collections::BTreeMap;

use crate::control_name::{Assignment, ControlName, Encoder, Source, Way};
use crate::midi_port_name::same_port;

/// One step of a seven-bit knob, as a part of its travel.
const STEP: f32 = 1.0 / 127.0;

/// **How far apart two values may be and still be one.** Half a knob's step.
/// A control that was moved by less than this since the knob last set it does
/// not shake the knob off: the jump that follows is smaller than the knob's
/// own steps are.
const NEAR: f32 = STEP * 0.5;

/// **Two halves of a 14-bit pair belong together** when they come within this
/// of each other: a cable of the old kind needs 1 ms a message, and the next
/// movement of a hand is further off than this.
const PAIR_NS: i64 = 5_000_000;

/// **A button that only ever says 127 is pressed again** when this has gone
/// by since the last, and an encoder turned back is what says it sooner.
const REPEAT_NS: i64 = 250_000_000;

/// **How far a knob has to move to be meant**, in steps of 127. A knob nobody
/// touches jitters by one, now and then by two.
const MEANT: u8 = 4;

/// **One message as it came from the port**, a controller's, a note's or the
/// pitch wheel's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// The device's slot, good for this session.
    pub device: u8,
    /// The channel on the wire, 0 to 15.
    pub channel: u8,
    /// The message whole, its status byte with the channel in it.
    pub bytes: [u8; 3],
    /// When it was played, in nanoseconds on the host's clock.
    pub at_ns: i64,
    /// **It lay for a while with no frame to hear it**: a file panel was up,
    /// or the window was minimised. Where a knob stands is as true as ever,
    /// and what was pressed is not wanted any more.
    pub waited: bool,
}

impl Heard {
    /// The message, or `None` for one nothing can be assigned to: any but a
    /// note, a controller and the pitch wheel, and any that is cut short.
    pub fn of(device: u8, at_ns: i64, bytes: &[u8]) -> Option<Self> {
        let [status, a, b] = *bytes else {
            return None;
        };
        let kind = matches!(status & 0xF0, 0x80 | 0x90 | 0xB0 | 0xE0);
        (kind && a < 128 && b < 128).then_some(Heard {
            device,
            channel: status & 0x0F,
            bytes: [status, a, b],
            at_ns,
            waited: false,
        })
    }

    /// The same, of a message that may have waited. See [`Heard::waited`].
    #[must_use]
    pub fn after_a_wait(self, waited: bool) -> Self {
        Heard { waited, ..self }
    }

    /// What was turned or pressed, a pair by the half that came.
    pub fn source(&self) -> Source {
        match self.bytes[0] & 0xF0 {
            0x80 | 0x90 => Source::Note(self.bytes[1]),
            0xB0 => Source::Cc(self.bytes[1]),
            _ => Source::Bend,
        }
    }
}

/// **One thing to do to one control.**
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Deed {
    /// Put it at this value, 0 to 1. A switch that follows its button is set
    /// too, to 0 or 1: never pressed, so that saying it twice changes nothing.
    Set(ControlName, f32),
    /// Toggle it, or do it.
    Press(ControlName),
}

/// What a person turned or pressed while assigning, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learnt {
    /// The device by its port name.
    pub device: String,
    pub channel: u8,
    pub source: Source,
    /// How it seems to behave. A first guess, and a better one as it is
    /// turned.
    pub way: Way,
}

/// **A knob or a button on a device**: its slot, its channel and what it
/// sends. Good for one session, as the slot is.
type Dial = (u8, u8, Source);

/// What one message says of the knob it is from.
#[derive(Debug, Clone, Copy)]
struct News {
    /// Where the knob stood before it, 0 to 1, when that is known.
    before: Option<f32>,
    /// Where it stands now, 0 to 1.
    at: f32,
    /// The seven bits the message carries, for an encoder's step.
    raw: u8,
    /// The button went down with this message.
    pressed: bool,
    /// The button is down.
    down: bool,
    /// The button is down and was not, or the other way round, or nobody
    /// knows how it was.
    changed: bool,
}

/// Which half of a pair a message was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Upper,
    Lower,
}

/// **Two controllers that are one knob**: number `n` has the upper seven bits
/// and `n + 32` the lower.
///
/// The halves are two messages and a frame can end between them, so a half
/// that comes alone must not move the knob where it never was. From 10|127
/// to 11|0 is one step up, and the 11 taken with the old 127 is a whole
/// coarse step too far.
#[derive(Debug, Clone, Copy, Default)]
struct Pair {
    upper: u8,
    lower: u8,
    /// The upper half has been heard at all.
    heard: bool,
    /// The lower half has said something other than 0. Until it has, the
    /// device is taken for one that sends seven bits, whose top is 127 and
    /// not 127 of 128.
    fine: bool,
    /// Where the knob stands, in 14 bits.
    value: u16,
    /// The last half that came and has not found its other yet, and when.
    alone: Option<(Half, i64)>,
    /// Which half came last.
    last: Option<Half>,
    /// This device sends the lower half first, so a lower half alone waits
    /// for the upper one instead of joining the old.
    lower_first: bool,
}

impl Pair {
    fn whole(&self) -> u16 {
        u16::from(self.upper) << 7 | u16::from(self.lower)
    }

    /// 0 to 1, by the bits the device has shown it uses.
    fn at(&self) -> f32 {
        if self.fine {
            f32::from(self.value) / 16_383.0
        } else {
            f32::from(self.value >> 7) / 127.0
        }
    }

    /// Take one half in. Answers whether the knob's value is known by it.
    fn hear(&mut self, half: Half, v: u8, at_ns: i64) -> bool {
        let found = self.alone.take().is_some_and(|(h, t)| h != half && (at_ns - t).abs() <= PAIR_NS);
        let after = self.last.replace(half);
        match half {
            Half::Upper => {
                self.upper = v;
                self.heard = true;
                if found {
                    self.lower_first = true;
                    self.value = self.whole();
                } else {
                    // Its lower half is still to come, or never comes. Until
                    // then the nearest place that has this upper half: on
                    // the way there, and never past it.
                    self.alone = Some((half, at_ns));
                    let least = u16::from(v) << 7;
                    self.value = self.value.clamp(least, least + 127);
                }
                true
            }
            Half::Lower => {
                self.lower = v;
                self.fine |= v != 0;
                if found || after == Some(Half::Lower) {
                    // It has found its upper half, or it is the second in a
                    // row: a device that leaves out an upper half which has
                    // not changed. Nothing to wait for either way.
                    self.lower_first = false;
                } else {
                    self.alone = Some((half, at_ns));
                    if self.lower_first {
                        return false;
                    }
                }
                if self.heard {
                    self.value = self.whole();
                }
                self.heard
            }
        }
    }
}

/// **A knob that has hold of its control.**
#[derive(Debug, Clone, Copy)]
struct Hold {
    /// What it asked for last. A control with steps does not stand there: the
    /// next turn goes on from here, or an encoder would never leave a step.
    aim: f32,
    /// Where the control stood once it had been asked, which is how a move by
    /// anything else is seen. See [`ControlBrain::landed`].
    stood: f32,
}

impl Hold {
    /// Whether the control still stands where this knob put it.
    fn is_kept(&self, now: f32) -> bool {
        (now - self.stood).abs() <= NEAR || (now - self.aim).abs() <= NEAR
    }
}

/// What is remembered of one assignment.
#[derive(Debug, Clone)]
struct Grip {
    of: Assignment,
    hold: Option<Hold>,
    /// Whose knob spoke last, by its slot. Two devices alike may be meant by
    /// one name, and what one of them has hold of the other has not.
    slot: Option<u8>,
    /// Where the knob stands on the control's own travel, once it has been
    /// touched, for the mark beside a control that waits.
    at: Option<f32>,
    /// The count of messages when it was last touched.
    touched: u64,
}

/// A value asked of a control in this frame, and by which grip.
struct Wish {
    of: ControlName,
    to: f32,
    by: usize,
}

/// The state behind the rules. See the module.
#[derive(Debug, Default)]
pub struct ControlBrain {
    /// The last value of every controller heard, the halves of pairs too, and
    /// of every note (127 while it is down).
    raw: BTreeMap<Dial, u8>,
    /// Every pair heard, by its upper half's number, and every pitch wheel.
    pairs: BTreeMap<Dial, Pair>,
    grips: Vec<Grip>,
    /// The grips whose value was this frame's last word on their control,
    /// until the caller says what came of it.
    asked: Vec<(ControlName, usize)>,
    /// Messages heard, to say which of two knobs was touched last.
    count: u64,
    /// What each knob has done since a person began to assign.
    studies: BTreeMap<Dial, Study>,
    /// What [`ControlBrain::learn`] answered last, and of which knob.
    said: Option<(Dial, Learnt)>,
    /// See [`ControlBrain::barred`].
    barred: Option<u8>,
}

impl ControlBrain {
    /// **What this frame's messages come to.**
    ///
    /// `assigned` are the assignments that can work now: those whose plugin
    /// stands in its bay. `slots` names the device in each slot. `heard` is in
    /// the order it was played. `read` says where a control stands, 0 to 1,
    /// and `None` for one that is not there or cannot be moved now.
    ///
    /// The promises:
    ///
    /// * **A knob's last value** and nothing in between: at most one
    ///   [`Deed::Set`] a control a frame. **Every press of a button**, the one
    ///   that was let go inside the frame too.
    /// * A press is from under 64 to 64 or over, or a note's start. A button
    ///   that says 127 again while it is down is not pressed again. One that
    ///   waited for a frame ([`Heard::waited`]) does nothing.
    /// * [`Way::Pickup`] does nothing until the knob reaches or passes the
    ///   control's value, and then follows. If the control has been moved by
    ///   something else since (a hand, a curve, another song), it lets go and
    ///   waits again.
    /// * An encoder's steps add up from where the control stands, and stop at
    ///   the ends of the range.
    /// * Both halves of a 14-bit pair make one value, whichever comes first,
    ///   and a device that sends only the upper half still moves the control.
    /// * The range is the assignment's: `from` at the bottom of the knob's
    ///   travel, `to` at the top, turned round when `from` is above `to`. A
    ///   control that stands outside it is taken hold of at the nearer end.
    ///
    /// Say what came of each [`Deed::Set`] with [`ControlBrain::landed`].
    pub fn frame(
        &mut self,
        assigned: &[&Assignment],
        slots: &[String],
        heard: &[Heard],
        read: &dyn Fn(&ControlName) -> Option<f32>,
    ) -> Vec<Deed> {
        // One that has gone, or whose plugin is away, is forgotten: it starts
        // afresh when it is back.
        self.keep(|a| assigned.iter().any(|b| a.same_pair(b)));
        self.asked.clear();
        let grips: Vec<usize> = assigned.iter().map(|a| self.grip_of(a)).collect();
        let mut wishes: Vec<Wish> = Vec::new();
        let mut deeds: Vec<Deed> = Vec::new();
        for h in heard {
            self.count += 1;
            let told = self.note(h);
            let Some(device) = slots.get(usize::from(h.device)) else {
                continue;
            };
            for (a, &grip) in assigned.iter().zip(&grips) {
                if a.channel != h.channel || !same_port(&a.device, device) {
                    continue;
                }
                let Some(news) = told.of(a.source) else {
                    continue;
                };
                let to = match a.way {
                    Way::Press => {
                        if news.pressed && !h.waited {
                            deeds.push(Deed::Press(a.target));
                        }
                        continue;
                    }
                    // Only when the button goes over: a knob that is turned
                    // on within its upper half must not take back what a
                    // hand has done to the switch since.
                    Way::Follow if !news.changed => continue,
                    Way::Follow => Some(if news.down { a.to } else { a.from }),
                    Way::Jump => Some(on_travel(a, news.at)),
                    Way::Pickup | Way::Relative(_) => {
                        let wished = wishes.iter().find(|w| w.of == a.target);
                        // Its own wish of this frame is no move by another.
                        let own = wished.is_some_and(|w| w.by == grip);
                        let now = wished.map_or_else(|| read(&a.target), |w| Some(w.to));
                        self.of_slot(grip, h.device);
                        self.turn(grip, a, news, now, own)
                    }
                };
                let Some(to) = to else {
                    continue;
                };
                wishes.retain(|w| w.of != a.target);
                deeds.retain(|d| !matches!(d, Deed::Set(c, _) if *c == a.target));
                wishes.push(Wish { of: a.target, to, by: grip });
                deeds.push(Deed::Set(a.target, to));
            }
        }
        // Of two knobs on one control the last has it. The other finds the
        // control where it did not put it, and lets go by that.
        self.asked.extend(wishes.iter().map(|w| (w.of, w.by)));
        deeds
    }

    /// The knob that speaks is the device's in `slot`. If another one had
    /// hold, this one has not.
    fn of_slot(&mut self, grip: usize, slot: u8) {
        if let Some(grip) = self.grips.get_mut(grip).filter(|g| g.slot != Some(slot)) {
            (grip.hold, grip.slot) = (None, Some(slot));
        }
    }

    /// A knob or an encoder said something: the value it asks for, if it has
    /// hold. `now` is where the control stands.
    fn turn(&mut self, grip: usize, a: &Assignment, news: News, now: Option<f32>, own: bool) -> Option<f32> {
        let count = self.count;
        let grip = self.grips.get_mut(grip)?;
        let (low, high) = (a.from.min(a.to), a.from.max(a.to));
        let Some(now) = now else {
            // Not there. Where the knob is goes on being known.
            grip.hold = None;
            if a.way == Way::Pickup {
                (grip.at, grip.touched) = (Some(on_travel(a, news.at)), count);
            }
            return None;
        };
        let kept = grip.hold.filter(|h| own || h.is_kept(now));
        let aim = if let Way::Relative(encoder) = a.way {
            // Only a controller says steps.
            if !matches!(a.source, Source::Cc(_)) {
                return None;
            }
            let steps = f32::from(steps_of(encoder, news.raw));
            if steps == 0.0 {
                return None;
            }
            let from = kept.map_or(now, |h| h.aim).clamp(low, high);
            (from + steps * STEP * (a.to - a.from)).clamp(low, high)
        } else {
            let at = on_travel(a, news.at);
            let before = news.before.map(|b| on_travel(a, b));
            (grip.at, grip.touched) = (Some(at), count);
            if kept.is_none() && !reaches(before, at, now.clamp(low, high)) {
                grip.hold = None;
                return None;
            }
            at
        };
        grip.hold = Some(Hold { aim, stood: aim });
        Some(aim)
    }

    /// **What came of a [`Deed::Set`]**: where the control stands now that it
    /// has been asked, or `None` when it would not be moved.
    ///
    /// A switch stands at 0 or 1 whatever it was asked for, a stepped
    /// parameter at its step, the pitch dial at its detent. Without this the
    /// next message would find the control somewhere it was not put and let
    /// go of it. One that would not move is let go of here: its knob has gone
    /// on alone, and must not drag the control after it when it is free.
    pub fn landed(&mut self, target: &ControlName, stands: Option<f32>) {
        let Some(at) = self.asked.iter().position(|(c, _)| c == target) else {
            return;
        };
        let (_, grip) = self.asked.swap_remove(at);
        if let Some(grip) = self.grips.get_mut(grip) {
            grip.hold = match (grip.hold, stands) {
                (Some(h), Some(stood)) => Some(Hold { stood, ..h }),
                _ => None,
            };
        }
    }

    /// **Where the knob is while its control waits for it**, 0 to 1 on the
    /// control's own travel, for the mark beside the control. `None` when it
    /// has taken hold, has not been touched, or needs no pickup.
    ///
    /// Of two knobs on one control, the one touched last.
    pub fn waiting(&self, target: &ControlName) -> Option<f32> {
        self.grips
            .iter()
            .filter(|g| g.of.target == *target && g.of.way == Way::Pickup && g.hold.is_none())
            .filter_map(|g| Some((g.touched, g.at?)))
            .max_by_key(|(touched, _)| *touched)
            .map(|(_, at)| at)
    }

    /// **What the person is turning or pressing**, while they are assigning.
    /// To be asked every frame with that frame's messages.
    ///
    /// Answers the last knob or button touched, one that cannot be assigned
    /// never, and says it again with a better [`Way`] when more turning has
    /// told an endless encoder from a knob, or a pair from a single
    /// controller. A button's release is not a second touch. `None` in a
    /// frame that adds nothing. A knob that has only trembled was not
    /// touched.
    pub fn learn(&mut self, slots: &[String], heard: &[Heard]) -> Option<Learnt> {
        let mut touched: Vec<Dial> = Vec::new();
        let mut barred = None;
        for h in heard {
            self.count += 1;
            let Some(dial) = self.study(h) else {
                barred = pressed_in_vain(h).or(barred);
                continue;
            };
            touched.retain(|d| *d != dial);
            touched.push(dial);
        }
        // Some knobs send such a number in front of their own.
        if touched.is_empty() {
            self.barred = barred.or(self.barred);
        }
        let meant = |&(slot, channel, source): &Dial| {
            let (source, way) = self.judge((slot, channel, source))?;
            let device = slots.get(usize::from(slot))?.clone();
            Some(((slot, channel, source), Learnt { device, channel, source, way }))
        };
        // One that has just come to be meant goes before the one that was: a
        // knob which has been said already is meant by its next tremble too.
        let again = |d: &Dial| self.said.as_ref().is_some_and(|(s, _)| same_knob(*d, *s));
        let fresh = touched.iter().rev().filter(|d| !again(d)).find_map(meant);
        let (dial, learnt) = fresh.or_else(|| touched.iter().rev().filter(|d| again(d)).find_map(meant))?;
        // This is the one that is meant now. Another has to move as far again
        // to be, or its next tremble would take the control away.
        self.studies.retain(|d, _| same_knob(*d, dial));
        self.barred = None;
        if self.said.as_ref().is_some_and(|(_, l)| *l == learnt) {
            return None;
        }
        self.said = Some((dial, learnt.clone()));
        Some(learnt)
    }

    /// **The next thing to assign**: what was half learnt is dropped, so that
    /// the same knob is said again when it is turned again. Where the knobs
    /// stand is kept.
    pub fn learn_anew(&mut self) {
        self.studies.clear();
        self.said = None;
        self.barred = None;
    }

    /// **The controller a person has just pressed that nothing can be put
    /// on**: a pedal, or one of the numbers that are commands. They were told
    /// to press something, so they have to be told why nothing came of it.
    pub fn barred(&self) -> Option<u8> {
        self.barred
    }

    /// **A device is gone**, unplugged or closed. Its knobs may be turned
    /// before it is back, so where they stood is not where they stand: each
    /// is one that nobody has heard yet, and a hold on a control is over.
    pub fn lose(&mut self, slot: u8, device: &str) {
        self.raw.retain(|d, _| d.0 != slot);
        self.pairs.retain(|d, _| d.0 != slot);
        self.studies.retain(|d, _| d.0 != slot);
        self.said = self.said.take().filter(|(d, _)| d.0 != slot);
        for grip in self.grips.iter_mut().filter(|g| same_port(&g.of.device, device)) {
            (grip.hold, grip.at) = (None, None);
        }
    }

    /// **Another song, or the end of assigning**: every knob lets go, and
    /// what was half learnt is dropped. Where the knobs stand is kept, since
    /// nobody has moved them.
    pub fn forget(&mut self) {
        self.learn_anew();
        self.grips.clear();
        self.asked.clear();
    }

    /// Only the holds of the assignments that `stays` says yes to are kept.
    pub fn keep(&mut self, stays: impl Fn(&Assignment) -> bool) {
        self.grips.retain(|g| stays(&g.of));
        self.asked.clear();
    }

    /// **Only the knobs that are listened to keep a place.** One whose
    /// messages stop coming, because nothing is assigned to it any more, may
    /// be turned meanwhile, and its old place would make its next message
    /// look like a throw across everything in between.
    pub fn listen_only_to(&mut self, heard: impl Fn(u8, u8, Source) -> bool) {
        self.raw.retain(|&(slot, channel, source), _| heard(slot, channel, source));
        self.pairs.retain(|&(slot, channel, source), _| heard(slot, channel, source));
    }

    fn grip_of(&mut self, a: &Assignment) -> usize {
        if let Some(at) = self.grips.iter().position(|g| g.of.same_pair(a)) {
            // How it behaves may have been changed under it.
            if self.grips[at].of != *a {
                self.grips[at] = Grip { of: a.clone(), hold: None, slot: None, at: None, touched: 0 };
            }
            return at;
        }
        self.grips.push(Grip { of: a.clone(), hold: None, slot: None, at: None, touched: 0 });
        self.grips.len() - 1
    }

    /// Write down where the knob stands, and answer what is new about it.
    fn note(&mut self, h: &Heard) -> Told {
        let [status, a, b] = h.bytes;
        match status & 0xF0 {
            0x80 | 0x90 => {
                let down = is_start(h);
                let mut news = self.note_one(h, Source::Note(a), if down { 127 } else { 0 });
                // Every start of a note is a press: a pad whose release was
                // lost must not be dead the next time.
                news.pressed = down;
                Told { one: Some((Source::Note(a), news)), pair: None }
            }
            0xB0 => {
                let news = self.note_one(h, Source::Cc(a), b);
                let pair = (a < 64).then(|| {
                    let half = if a < 32 { Half::Upper } else { Half::Lower };
                    let source = Source::Cc14(a % 32);
                    Some((source, self.note_pair(h, source, &[(half, b)])?))
                });
                Told { one: Some((Source::Cc(a), news)), pair: pair.flatten() }
            }
            // The wheel sends both halves at once.
            _ => {
                let news = self.note_pair(h, Source::Bend, &[(Half::Upper, b), (Half::Lower, a)]);
                Told { one: None, pair: news.map(|n| (Source::Bend, n)) }
            }
        }
    }

    fn note_one(&mut self, h: &Heard, source: Source, v: u8) -> News {
        let before = self.raw.insert((h.device, h.channel, source), v);
        let (down, was_down) = (v >= 64, before.map(|b| b >= 64));
        News {
            before: before.map(|b| f32::from(b) / 127.0),
            at: f32::from(v) / 127.0,
            raw: v,
            pressed: down && was_down != Some(true),
            down,
            changed: was_down != Some(down),
        }
    }

    fn note_pair(&mut self, h: &Heard, source: Source, halves: &[(Half, u8)]) -> Option<News> {
        let pair = self.pairs.entry((h.device, h.channel, source)).or_default();
        let was = *pair;
        let mut known = false;
        for &(half, v) in halves {
            known = pair.hear(half, v, h.at_ns);
        }
        let is_down = |p: &Pair| p.value >= 64 << 7;
        let (down, was_down) = (is_down(pair), was.heard.then(|| is_down(&was)));
        known.then(|| News {
            before: was.heard.then(|| was.at()),
            at: pair.at(),
            raw: pair.upper,
            pressed: down && was_down != Some(true),
            down,
            changed: was_down != Some(down),
        })
    }
}

/// What one message says, of the controller it names and of the pair it is
/// half of.
struct Told {
    one: Option<(Source, News)>,
    /// `None` too when this half says nothing until the other has come.
    pair: Option<(Source, News)>,
}

impl Told {
    fn of(&self, source: Source) -> Option<News> {
        [self.one, self.pair].into_iter().flatten().find(|(s, _)| *s == source).map(|(_, news)| news)
    }
}

/// Whether a message is the start of a note.
fn is_start(h: &Heard) -> bool {
    h.bytes[0] & 0xF0 == 0x90 && h.bytes[2] > 0
}

/// The number of a controller that cannot be assigned, when this message is
/// somebody pressing it: a pedal that comes up is not a press.
fn pressed_in_vain(h: &Heard) -> Option<u8> {
    let [status, n, v] = h.bytes;
    (status & 0xF0 == 0xB0 && !Source::Cc(n).is_valid() && (n >= 98 || v >= 64)).then_some(n)
}

/// Whether two sources are one knob: itself, or a controller and the pair it
/// is half of.
fn same_knob(a: Dial, b: Dial) -> bool {
    let family = |s: Source| match s {
        Source::Cc(n) if n < 64 => Source::Cc14(n % 32),
        other => other,
    };
    (a.0, a.1, family(a.2)) == (b.0, b.1, family(b.2))
}

/// Whether what is heard as `heard` is the knob an assignment names as
/// `assigned`: itself, or one half of its pair.
pub fn is_of(assigned: Source, heard: Source) -> bool {
    assigned == heard || matches!((assigned, heard), (Source::Cc14(n), Source::Cc(h)) if h < 64 && h % 32 == n)
}

/// Where a knob at `at` stands on the control's own travel.
fn on_travel(a: &Assignment, at: f32) -> f32 {
    // By both ends, so that each is met exactly.
    (a.from * (1.0 - at) + a.to * at).clamp(0.0, 1.0)
}

/// Whether a knob that went from `before` to `at` reached or passed `value`.
fn reaches(before: Option<f32>, at: f32, value: f32) -> bool {
    (at - value).abs() <= NEAR || before.is_some_and(|b| (b - value) * (at - value) <= 0.0)
}

/// **An encoder's message in steps**, below 0 for back.
///
/// The first and the second way say one step on the same, so a person who
/// turned only that way while assigning has not told them apart. Where the
/// one would mean a leap of more than 31 steps and the other a small step,
/// the small step is meant: no hand turns an encoder that far in a message.
fn steps_of(encoder: Encoder, v: u8) -> i8 {
    let v = v.min(127) as i8;
    let sign = |v: i8| if v < 64 { v } else { 64 - v };
    match encoder {
        Encoder::Twos if (65..=96).contains(&v) => sign(v),
        // Past 63 the seventh bit is the sign: 127 is one back, 64 is 64.
        Encoder::Twos if v >= 64 => (i16::from(v) - 128) as i8,
        Encoder::Twos => v,
        Encoder::Sign => sign(v),
        Encoder::Offset => v - 64,
    }
}

// ── Assigning ───────────────────────────────────────────────────────────────

/// **What one controller has done since a person began to assign.**
#[derive(Debug, Clone, Copy)]
struct Study {
    /// Messages.
    n: u32,
    last: u8,
    last_ns: i64,
    low: u8,
    high: u8,
    /// Where it stood when this began, if it had been heard.
    known: Option<u8>,
    /// The same value twice running, which a knob never says: it speaks when
    /// it has moved.
    repeats: u32,
    /// From a small step on to a small step back in one message, by the two
    /// ways that are told apart by it.
    twos: bool,
    sign: bool,
    /// The same by the third way, from one side of 64 to the other. A knob
    /// that is turned fast steps over 64 too, so this alone says nothing.
    offset: bool,
    /// Said something no encoder says: that it stands still, or a step no
    /// hand makes.
    no_encoder: bool,
    /// Which of the four places encoders' steps lie in it has been in.
    near_0: bool,
    under_64: bool,
    over_64: bool,
    near_127: bool,
    /// A button's value while it is down, as long as it has said only that
    /// and 0.
    on: Option<u8>,
    no_button: bool,
    /// Messages that came beside one of the other half of the pair this
    /// number would be in.
    beside: u32,
}

impl Study {
    fn new(known: Option<u8>) -> Self {
        Study {
            n: 0,
            last: known.unwrap_or(0),
            last_ns: 0,
            low: known.unwrap_or(127),
            high: known.unwrap_or(0),
            known,
            repeats: 0,
            twos: false,
            sign: false,
            offset: false,
            no_encoder: false,
            near_0: false,
            under_64: false,
            over_64: false,
            near_127: false,
            on: None,
            no_button: false,
            beside: 0,
        }
    }

    fn hear(&mut self, v: u8, at_ns: i64) {
        let was = (self.n > 0 || self.known.is_some()).then_some(self.last);
        // How long since, unless it was before this began.
        let since = (self.n > 0).then_some(at_ns - self.last_ns);
        match v {
            1..=24 => self.near_0 = true,
            40..=63 => self.under_64 = true,
            65..=88 => self.over_64 = true,
            104..=127 => self.near_127 = true,
            _ => self.no_encoder = true,
        }
        if let Some(was) = was {
            let again = v == was && v != 0;
            // 127 and 127 again may be a button that says no release.
            if again && (v != 127 || since.is_some_and(|t| t <= REPEAT_NS)) {
                self.repeats += 1;
            }
            let (a, b) = (was.min(v), was.max(v));
            self.twos |= (1..=8).contains(&a) && b >= 120;
            self.sign |= (1..=8).contains(&a) && (65..=72).contains(&b);
            self.offset |= (56..=63).contains(&a) && (65..=72).contains(&b);
        }
        if v != 0 {
            self.no_button |= v < 64 || self.on.is_some_and(|on| on != v);
            self.on = Some(v);
        }
        self.low = self.low.min(v);
        self.high = self.high.max(v);
        self.n += 1;
        self.last = v;
        self.last_ns = at_ns;
    }

    /// How it seems to behave, or `None` while it may be anything, or
    /// nothing but a tremble.
    fn way(&self) -> Option<Way> {
        // Nothing but a letting go, of a button that was pressed for the
        // assignment before this one.
        if self.n == 1 && self.last == 0 {
            return None;
        }
        // A knob may say one value twice now and then. An encoder does it at
        // every other step.
        let repeats = self.repeats > 0 && (self.repeats * 4 >= self.n || self.offset);
        if !self.no_encoder && (repeats || self.twos || self.sign) {
            return Some(Way::Relative(if self.near_127 {
                Encoder::Twos
            } else if self.near_0 && self.over_64 {
                Encoder::Sign
            } else if self.under_64 || self.over_64 {
                Encoder::Offset
            } else {
                Encoder::Twos
            }));
        }
        if let (Some(on), false) = (self.on, self.no_button) {
            // Down and up again is a button whatever it says. Down alone is
            // one if it says 127 and did not stand beside that already, as a
            // knob near its end does.
            let thrown = on == 127 && self.known.is_none_or(|k| k < 64 || k == 127);
            return (thrown || (self.n > 1 && self.low == 0)).then_some(Way::Press);
        }
        (self.high.saturating_sub(self.low) >= MEANT).then_some(Way::Pickup)
    }
}

impl ControlBrain {
    /// Take one message into what is known of its knob. `None` for one that
    /// cannot be assigned.
    fn study(&mut self, h: &Heard) -> Option<Dial> {
        let [status, a, b] = h.bytes;
        let (source, v) = match status & 0xF0 {
            0x90 if b > 0 => (Source::Note(a), 127),
            // A release is no touch.
            0x80 | 0x90 => (Source::Note(a), 0),
            0xB0 => (Source::Cc(a), b),
            _ => (Source::Bend, b),
        };
        if !source.is_valid() {
            return None;
        }
        let dial = (h.device, h.channel, source);
        let known = match source {
            // The wheel rests in the middle until it is heard elsewhere.
            Source::Bend => Some(self.pairs.get(&dial).map_or(64, |p| p.upper)),
            _ => self.raw.get(&dial).copied(),
        };
        self.note(h);
        // Half of a pair when the other half came just now.
        let beside = match source {
            Source::Cc(n) if n < 64 => {
                let other = (h.device, h.channel, Source::Cc(n ^ 32));
                self.studies.get(&other).is_some_and(|s| s.n > 0 && (h.at_ns - s.last_ns).abs() <= PAIR_NS)
            }
            _ => false,
        };
        let study = self.studies.entry(dial).or_insert_with(|| Study::new(known));
        study.hear(v, h.at_ns);
        study.beside += u32::from(beside);
        (v > 0 || !matches!(source, Source::Note(_))).then_some(dial)
    }

    /// What this knob is and how it behaves, as far as it has shown.
    fn judge(&self, (slot, channel, source): Dial) -> Option<(Source, Way)> {
        let of = |source| self.studies.get(&(slot, channel, source));
        match source {
            Source::Note(_) => Some((source, Way::Press)),
            Source::Cc(n) if n < 64 => {
                let (upper, lower) = (n % 32, n % 32 + 32);
                match (of(Source::Cc(upper)), of(Source::Cc(lower))) {
                    // Together as often as not is a pair. Two knobs under two
                    // hands meet now and then.
                    (Some(u), Some(l)) if (u.beside + l.beside) * 2 >= u.n.min(l.n) && u.beside + l.beside > 0 => {
                        let moved = u.high.saturating_sub(u.low) >= MEANT;
                        moved.then_some((Source::Cc14(upper), Way::Pickup))
                    }
                    _ => of(source)?.way().map(|way| (source, way)),
                }
            }
            Source::Cc(_) => of(source)?.way().map(|way| (source, way)),
            Source::Bend | Source::Cc14(_) => {
                let s = of(source)?;
                (s.high.saturating_sub(s.low) >= MEANT).then_some((source, Way::Pickup))
            }
        }
    }
}

/// **What sort of control it is**, which decides how a knob or a button moves
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sort {
    /// A fader, a dial.
    Level,
    /// On or off.
    Switch,
    /// Something that is done.
    Action,
}

/// **How a knob or button that behaves `way` moves a control of this sort.**
/// `None` when it cannot: an endless encoder never says that it was pressed.
pub fn way_for(way: Way, sort: Sort) -> Option<Way> {
    match (sort, way) {
        // A knob does the action when it is turned past its middle.
        (Sort::Action, Way::Press | Way::Follow | Way::Pickup | Way::Jump) => Some(Way::Press),
        (Sort::Action, Way::Relative(_)) => None,
        // A switch has nothing to pick up: it is on in the knob's upper half.
        (Sort::Switch, Way::Pickup | Way::Jump) => Some(Way::Follow),
        (Sort::Switch, Way::Press | Way::Follow | Way::Relative(_)) => Some(way),
        // A button holds a level at the top for as long as it is down.
        (Sort::Level, Way::Press | Way::Follow) => Some(Way::Follow),
        (Sort::Level, Way::Pickup | Way::Jump | Way::Relative(_)) => Some(way),
    }
}

/// **What a person has done so far to assign something**: which control they
/// picked, which knob they turned, in either order.
///
/// * Pick, then turn: the knob goes on the picked control.
/// * Turn, then pick: the knob waits for the control.
/// * **An assignment that is made ends the pick.** The same knob turned
///   further makes it better (an encoder shows itself after a turn or two),
///   and another knob is the start of the next assignment, not a second
///   thought about this one: so a person can go through a desk by turning and
///   clicking, or by clicking and turning, and neither spoils the last.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Assigning {
    /// The control that is picked: lit as the one being assigned.
    picked: Option<ControlName>,
    /// What this pick has made.
    made: Option<Assignment>,
    /// A knob that was turned and has no control yet.
    turned: Option<Learnt>,
    /// The last knob cannot work the picked control.
    refused: bool,
}

impl Assigning {
    pub fn picked(&self) -> Option<ControlName> {
        self.picked
    }

    /// What the pick has made, for "CC 21" beside the control.
    pub fn made(&self) -> Option<&Assignment> {
        self.made.as_ref()
    }

    /// The knob that waits for a control, for "CC 21: click a control".
    pub fn turned(&self) -> Option<&Learnt> {
        self.turned.as_ref()
    }

    /// Whether the knob that was turned cannot work the picked control: an
    /// endless encoder never says that it was pressed. The control stays
    /// picked, for another knob.
    pub fn refused(&self) -> bool {
        self.refused
    }

    /// **A control is picked.** Answers the knob it is to be given, when one
    /// was turned first.
    pub fn pick(&mut self, target: ControlName) -> Option<Learnt> {
        self.picked = Some(target);
        self.made = None;
        self.refused = false;
        self.turned.clone()
    }

    /// **A knob is turned.** Answers the control it goes on now, if one waits
    /// for it.
    pub fn turn(&mut self, l: Learnt) -> Option<ControlName> {
        let target = match &self.made {
            Some(a) => {
                let same = |s: &Source| same_knob((0, 0, *s), (0, 0, a.source));
                (a.device == l.device && a.channel == l.channel && same(&l.source)).then_some(a.target)
            }
            None => self.picked,
        };
        if target.is_none() {
            self.turned = Some(l);
        }
        target
    }

    /// The assignment was made, so nothing waits any more.
    pub fn done(&mut self, a: Assignment) {
        self.made = Some(a);
        self.turned = None;
        self.refused = false;
    }

    /// The knob cannot work the control. See [`Assigning::refused`].
    pub fn refuse(&mut self) {
        self.made = None;
        self.turned = None;
        self.refused = true;
    }

    /// What the pick had made is no longer there: taken away, undone, or in
    /// hand to be made again. Answers what it was.
    pub fn unmade(&mut self) -> Option<Assignment> {
        self.made.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_name::Action;
    use std::collections::HashMap;

    /// Made-up numbers, the same every time.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    fn name(s: &str) -> ControlName {
        s.parse().expect("a control")
    }

    /// Knob `source` of the first device, on `target`.
    fn on(source: Source, target: &str, way: Way) -> Assignment {
        Assignment::new("Knobs", 0, source, name(target), way)
    }

    /// The brain with a desk under it whose controls stand where they are put.
    struct Rig {
        brain: ControlBrain,
        list: Vec<Assignment>,
        desk: HashMap<ControlName, f32>,
        /// The controls have this many steps between their ends.
        steps: Option<f32>,
        ns: i64,
    }

    impl Rig {
        fn new(list: Vec<Assignment>, at: f32) -> Self {
            let desk = list.iter().map(|a| (a.target, at)).collect();
            Rig { brain: ControlBrain::default(), list, desk, steps: None, ns: 0 }
        }

        fn at(&self, target: &str) -> f32 {
            self.desk[&name(target)]
        }

        /// One frame, its messages 1 ms apart and the frames 16 ms.
        fn frame(&mut self, bytes: &[[u8; 3]]) -> Vec<Deed> {
            let heard: Vec<Heard> = (0i64..)
                .zip(bytes)
                .map(|(n, b)| Heard::of(0, self.ns + n * 1_000_000, b).expect("a message"))
                .collect();
            self.ns += 16_000_000;
            let (list, desk) = (&self.list, &self.desk);
            let assigned: Vec<&Assignment> = list.iter().collect();
            let slots = ["Knobs".to_owned(), "Pads".to_owned()];
            let deeds = self.brain.frame(&assigned, &slots, &heard, &|c| desk.get(c).copied());
            for d in &deeds {
                if let Deed::Set(c, v) = d {
                    let stands = self.steps.map_or(*v, |n| (v * n).round() / n);
                    self.desk.insert(*c, stands);
                    self.brain.landed(c, Some(stands));
                }
            }
            deeds
        }

        /// A frame for each value of controller 21.
        fn turn(&mut self, values: impl IntoIterator<Item = u8>) {
            for v in values {
                self.frame(&[[0xB0, 21, v]]);
            }
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-5
    }

    /// Bites: with `reaches` asking for nearness alone, the knob that went
    /// from 20 to 110 in one message went past the control.
    #[test]
    fn a_knob_takes_hold_when_it_reaches_or_passes_the_control() {
        let rig = || Rig::new(vec![on(Source::Cc(21), "t1:gain", Way::Pickup)], 0.5);
        // Up to it, a step at a time.
        let mut r = rig();
        r.turn(0..=62);
        assert_eq!(r.at("t1:gain"), 0.5);
        assert!(r.brain.waiting(&name("t1:gain")).is_some_and(|at| near(at, 62.0 / 127.0)));
        r.turn([64]);
        assert!(near(r.at("t1:gain"), 64.0 / 127.0));
        assert_eq!(r.brain.waiting(&name("t1:gain")), None);
        r.turn([90, 12]);
        assert!(near(r.at("t1:gain"), 12.0 / 127.0));
        // Over it in one message, from below and from above, and inside one
        // frame.
        for (from, to) in [(20, 110), (110, 20)] {
            let mut r = rig();
            r.turn([from]);
            assert_eq!(r.at("t1:gain"), 0.5, "a knob nobody had heard took hold at {from}");
            r.turn([to]);
            assert!(near(r.at("t1:gain"), f32::from(to) / 127.0));
            let mut r = rig();
            r.frame(&[[0xB0, 21, from], [0xB0, 21, to], [0xB0, 21, from]]);
            assert!(near(r.at("t1:gain"), f32::from(from) / 127.0));
        }
    }

    /// Bites: with the hold kept whatever the control reads, the knob pulled
    /// the control back from where the hand had put it.
    #[test]
    fn a_knob_lets_go_when_the_control_was_moved_by_something_else() {
        let mut r = Rig::new(vec![on(Source::Cc(21), "t1:gain", Way::Pickup)], 0.2);
        r.turn(0..=40);
        assert!(near(r.at("t1:gain"), 40.0 / 127.0));
        r.desk.insert(name("t1:gain"), 0.9);
        r.turn(41..=60);
        assert_eq!(r.at("t1:gain"), 0.9);
        assert!(r.brain.waiting(&name("t1:gain")).is_some_and(|at| near(at, 60.0 / 127.0)));
        r.turn(61..=120);
        assert!(near(r.at("t1:gain"), 120.0 / 127.0));

        // A control that is not to be moved now lets go too, and is not
        // dragged after the knob when it is free.
        let gone = r.desk.remove(&name("t1:gain")).expect("it is there");
        r.turn([100, 60]);
        r.desk.insert(name("t1:gain"), gone);
        r.turn([59]);
        assert_eq!(r.at("t1:gain"), gone);

        // Asked, and it would not: `landed` with nothing.
        let mut r = Rig::new(vec![on(Source::Cc(21), "t1:gain", Way::Pickup)], 0.2);
        r.turn([0, 40]);
        let list = r.list.clone();
        let heard = [Heard::of(0, r.ns, &[0xB0, 21, 50]).expect("a message")];
        let deeds = r.brain.frame(&[&list[0]], &["Knobs".into()], &heard, &|_| Some(40.0 / 127.0));
        assert_eq!(deeds.len(), 1);
        r.brain.landed(&name("t1:gain"), None);
        r.turn([70]);
        assert!(near(r.at("t1:gain"), 40.0 / 127.0), "a knob that was refused kept its hold");
    }

    /// **A control with pickup never jumps**: over thirty thousand made-up
    /// messages with a hand on the control now and then, a frame moves it no
    /// further than the knob itself went in that frame.
    ///
    /// Bites: with [`Way::Pickup`] taken for [`Way::Jump`], frame 28 moved it
    /// from 0.657 to 0.961 while the knob went 5 steps.
    #[test]
    fn a_picked_up_control_never_goes_further_than_its_knob_did() {
        let mut dice = Dice(0x9E37_79B9);
        for (from, to) in [(0.0, 1.0), (1.0, 0.0), (0.25, 0.75), (0.9, 0.3)] {
            let mut a = on(Source::Cc(21), "t1:gain", Way::Pickup);
            (a.from, a.to) = (from, to);
            let mut r = Rig::new(vec![a], 0.5);
            let mut knob = 64i64;
            let mut moved = 0;
            for frame in 0..3_000 {
                if dice.below(40) == 0 {
                    r.desk.insert(name("t1:gain"), dice.below(1001) as f32 / 1000.0);
                }
                // Now and then a throw, more often a step or two.
                let mut travel = 0;
                let sent: Vec<[u8; 3]> = (0..1 + dice.below(5))
                    .map(|_| {
                        let far = if dice.below(12) == 0 { 90 } else { 3 };
                        let next = (knob + dice.below(2 * far + 1) as i64 - far as i64).clamp(0, 127);
                        travel += (next - knob).abs();
                        knob = next;
                        [0xB0, 21, next as u8]
                    })
                    .collect();
                let before = r.at("t1:gain");
                let deeds = r.frame(&sent);
                assert!(deeds.len() <= 1, "{} values for one control in a frame", deeds.len());
                let after = r.at("t1:gain");
                moved += usize::from(after != before);
                // From outside the range it comes in at the nearer end.
                let low = from.min(to);
                let inside = before.clamp(low, from.max(to));
                let went = (after - inside).abs();
                let most = travel as f32 * STEP * (to - from).abs() + 2.0 * NEAR;
                // The very first message has no place to have come from.
                assert!(after == before || went <= most, "frame {frame}: {before} to {after}, the knob went {travel}");
            }
            assert!(moved > 1_000, "it was moved {moved} times, so nothing is proved");
        }
    }

    /// Bites: with a hold's `stood` left where the knob had asked for, the
    /// control never got over its step.
    #[test]
    fn a_control_with_steps_does_not_shake_its_knob_off() {
        for way in [Way::Pickup, Way::Relative(Encoder::Twos)] {
            let mut r = Rig::new(vec![on(Source::Cc(21), "t1:mute", way)], 0.0);
            r.steps = Some(1.0);
            let up: Vec<u8> = if way == Way::Pickup { (0..=127).collect() } else { vec![1; 127] };
            r.turn(up.iter().copied().take(60));
            assert_eq!(r.at("t1:mute"), 0.0);
            r.turn(up.iter().copied().skip(60));
            assert_eq!(r.at("t1:mute"), 1.0, "{way:?}: it never got over the step");
        }
    }

    /// Bites: with the jump asked to pick up, the first value did nothing.
    #[test]
    fn a_knob_that_jumps_takes_hold_at_once() {
        let mut r = Rig::new(vec![on(Source::Cc(21), "t1:gain", Way::Jump)], 0.5);
        r.turn([127]);
        assert_eq!(r.at("t1:gain"), 1.0);
        r.desk.insert(name("t1:gain"), 0.3);
        r.turn([0]);
        assert_eq!(r.at("t1:gain"), 0.0);
        assert_eq!(r.brain.waiting(&name("t1:gain")), None);
    }

    fn says(encoder: Encoder, steps: i64) -> u8 {
        let n = steps.unsigned_abs() as u8;
        match encoder {
            Encoder::Twos => if steps < 0 { 128 - n } else { n },
            Encoder::Sign => if steps < 0 { 64 + n } else { n },
            Encoder::Offset => if steps < 0 { 64 - n } else { 64 + n },
        }
    }

    /// **Three encoders that say it in three ways end in one place**, over
    /// four thousand made-up turns, and stop at both ends.
    ///
    /// Bites: with `Sign` read as `Twos` above 64, the control stood at 0.130
    /// and not at 0.508.
    #[test]
    fn the_three_kinds_of_encoder_add_up_to_the_same() {
        let mut ends = Vec::new();
        for encoder in [Encoder::Twos, Encoder::Sign, Encoder::Offset] {
            let mut dice = Dice(77);
            let mut r = Rig::new(vec![on(Source::Cc(21), "t1:gain", Way::Relative(encoder))], 0.5);
            let mut at = 0.5f32;
            let (mut top, mut bottom) = (false, false);
            for _ in 0..4_000 {
                let steps = dice.below(17) as i64 - 8;
                if steps == 0 {
                    continue;
                }
                r.turn([says(encoder, steps)]);
                at = (at + steps as f32 * STEP).clamp(0.0, 1.0);
                (top, bottom) = (top || at == 1.0, bottom || at == 0.0);
                assert!((r.at("t1:gain") - at).abs() < 1.0e-3, "{encoder:?}: {} and not {at}", r.at("t1:gain"));
            }
            assert!(top && bottom, "it was never at both ends, so nothing is proved of them");
            ends.push(r.at("t1:gain"));
        }
        assert!(near(ends[0], ends[1]) && near(ends[1], ends[2]), "{ends:?}");

        // From where the control stands, wherever that is now, and turned
        // round with its range.
        let mut a = on(Source::Cc(21), "t1:gain", Way::Relative(Encoder::Twos));
        (a.from, a.to) = (1.0, 0.0);
        let mut r = Rig::new(vec![a], 0.5);
        r.turn([1, 1]);
        assert!(near(r.at("t1:gain"), 0.5 - 2.0 * STEP));
        r.desk.insert(name("t1:gain"), 0.8);
        r.turn([127]);
        assert!(near(r.at("t1:gain"), 0.8 + STEP));
    }

    /// **A 14-bit knob has all its steps, and its halves are never a step
    /// apart from each other**: swept up and down in the four orders devices
    /// send it in, with a frame ending after every message, the control only
    /// ever goes the way the knob does.
    ///
    /// Bites: with an upper half taken at once with the lower one of before,
    /// the sweep up fell from 0.0146 to 0.0090.
    #[test]
    fn both_halves_of_a_pair_make_one_value() {
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Sends {
            UpperFirst,
            LowerFirst,
            /// The upper half only when it has changed.
            UpperWhenNew,
            UpperOnly,
        }
        let up: Vec<u16> = (0..=16_383).step_by(37).chain([16_383]).collect();
        let values: Vec<u16> = up.iter().copied().chain(up.iter().rev().copied()).collect();
        for sends in [Sends::UpperFirst, Sends::LowerFirst, Sends::UpperWhenNew, Sends::UpperOnly] {
            for together in [true, false] {
                let mut r = Rig::new(vec![on(Source::Cc14(7), "t1:gain", Way::Jump)], 0.0);
                let mut upper_was = None;
                let mut last = 0.0f32;
                for (n, v) in values.iter().enumerate() {
                    let (u, l) = ((v >> 7) as u8, (v & 127) as u8);
                    let (upper, lower) = ([0xB0, 7, u], [0xB0, 39, l]);
                    let messages = match sends {
                        Sends::UpperFirst => vec![upper, lower],
                        Sends::LowerFirst => vec![lower, upper],
                        Sends::UpperWhenNew if upper_was == Some(u) => vec![lower],
                        Sends::UpperWhenNew => vec![upper, lower],
                        Sends::UpperOnly => vec![upper],
                    };
                    upper_was = Some(u);
                    if together {
                        r.frame(&messages);
                    } else {
                        for m in &messages {
                            // The two halves 1 ms apart, a frame between them.
                            r.frame(&[*m]);
                            r.ns -= 15_000_000;
                            let now = r.at("t1:gain");
                            let back = if n < up.len() { last - now } else { now - last };
                            // The first lower half of all says that there is
                            // one, and the scale changes by less than a step.
                            assert!(back < 1.0e-3, "{sends:?}: {last} to {now} at {v}");
                            last = now;
                        }
                        r.ns += 15_000_000;
                    }
                    let at = r.at("t1:gain");
                    let (want, within) = match sends {
                        Sends::UpperOnly => (f32::from(u) / 127.0, 1.0e-5),
                        _ => (f32::from(*v) / 16_383.0, if n < 2 { 1.0e-2 } else { 1.0e-5 }),
                    };
                    assert!((at - want).abs() <= within, "{sends:?}, together {together}: {at} and not {want} at {v}");
                    if n + 1 == up.len() {
                        assert_eq!(at, 1.0, "{sends:?}: it does not reach the top");
                    }
                }
            }
        }
        // The wheel, whose halves come in one message.
        let mut r = Rig::new(vec![on(Source::Bend, "t1:gain", Way::Jump)], 0.0);
        for v in values {
            r.frame(&[[0xE0, (v & 127) as u8, (v >> 7) as u8]]);
            assert!((r.at("t1:gain") - f32::from(v) / 16_383.0).abs() < 1.0e-5 || v < 128);
        }
    }

    /// Bites: with a press taken from any value of 64 or over, the button
    /// that says 127 twice was pressed twice.
    #[test]
    fn a_button_is_pressed_on_the_way_down_and_every_time() {
        let play = Deed::Press(name("do:play"));
        let mut r = Rig::new(vec![on(Source::Cc(21), "do:play", Way::Press)], 0.0);
        let cc = |v| [0xB0, 21, v];
        assert_eq!(r.frame(&[cc(127)]), [play]);
        assert_eq!(r.frame(&[cc(127), cc(100)]), [], "it was held");
        assert_eq!(r.frame(&[cc(0)]), []);
        // Pressed and let go three times inside one frame.
        assert_eq!(r.frame(&[cc(127), cc(0), cc(64), cc(63), cc(90), cc(0)]), [play, play, play]);
        // A knob on it does it past its middle, once each way up.
        let sweep: Vec<[u8; 3]> = (0..=127).chain((0..=127).rev()).map(cc).collect();
        assert_eq!(r.frame(&sweep), [play]);

        // A pad, whose release may be a note of no velocity, or lost.
        let mut r = Rig::new(vec![on(Source::Note(36), "do:play", Way::Press)], 0.0);
        assert_eq!(r.frame(&[[0x90, 36, 1], [0x90, 36, 0], [0x90, 36, 127], [0x80, 36, 64]]), [play, play]);
        assert_eq!(r.frame(&[[0x90, 36, 9], [0x90, 36, 9]]), [play, play]);
        assert_eq!(r.frame(&[[0x90, 37, 9], [0x91, 36, 9]]), [], "another pad, another channel");
        // Between the presses of one frame, the last value of a knob.
        r.list.push(on(Source::Cc(21), "t1:gain", Way::Jump));
        r.desk.insert(name("t1:gain"), 0.0);
        let deeds = r.frame(&[[0x90, 36, 9], cc(1), [0x90, 36, 9], cc(127)]);
        assert_eq!(deeds, [play, play, Deed::Set(name("t1:gain"), 1.0)]);
    }

    /// Bites: with a value set at every message, the knob that was turned on
    /// in its upper half switched the mute on again after the hand.
    #[test]
    fn a_followed_button_is_on_while_it_is_held() {
        let mute = |v| Deed::Set(name("t1:mute"), v);
        let mut r = Rig::new(vec![on(Source::Cc(21), "t1:mute", Way::Follow)], 0.0);
        assert_eq!(r.frame(&[[0xB0, 21, 127]]), [mute(1.0)]);
        assert_eq!(r.frame(&[[0xB0, 21, 0]]), [mute(0.0)]);
        r.turn([100]);
        r.desk.insert(name("t1:mute"), 0.0);
        r.turn(100..=127);
        assert_eq!(r.at("t1:mute"), 0.0);
        // Turned round: on while it is up.
        (r.list[0].from, r.list[0].to) = (1.0, 0.0);
        assert_eq!(r.frame(&[[0xB0, 21, 0]]), [mute(1.0)]);
        // A pad.
        let mut r = Rig::new(vec![on(Source::Note(36), "t1:mute", Way::Follow)], 0.0);
        assert_eq!(r.frame(&[[0x90, 36, 1]]), [mute(1.0)]);
        assert_eq!(r.frame(&[[0x80, 36, 1]]), [mute(0.0)]);
    }

    /// Bites: with `to` left out of [`on_travel`], the top of the knob was the
    /// top of the control.
    #[test]
    fn a_range_is_the_whole_travel_of_its_knob() {
        for (from, to) in [(0.2f32, 0.6f32), (0.6, 0.2)] {
            let mut a = on(Source::Cc(21), "t1:gain", Way::Pickup);
            (a.from, a.to) = (from, to);
            let mut r = Rig::new(vec![a.clone()], 0.4);
            r.turn(0..=127);
            assert_eq!(r.at("t1:gain"), to);
            r.turn([0]);
            assert_eq!(r.at("t1:gain"), from);
            // It stands outside: taken hold of at the end that is nearer, and
            // at that end only.
            let mut r = Rig::new(vec![a.clone()], 1.0);
            let far: Vec<u8> = if to > from { (0..=120).collect() } else { (7..=127).rev().collect() };
            r.turn(far);
            assert_eq!(r.at("t1:gain"), 1.0);
            r.turn(if to > from { 121..=127 } else { 0..=6 });
            r.turn([if to > from { 127 } else { 0 }]);
            assert!(near(r.at("t1:gain"), 0.6), "{}", r.at("t1:gain"));
            // An encoder comes in from there too, and stops at the ends.
            a.way = Way::Relative(Encoder::Twos);
            let mut r = Rig::new(vec![a], 1.0);
            r.turn([if to > from { 127 } else { 1 }]);
            assert!(r.at("t1:gain") < 0.6 && r.at("t1:gain") > 0.59);
        }
    }

    /// Bites: with every value a deed of its own, forty values were eighty deeds.
    #[test]
    fn of_two_knobs_on_one_control_the_last_has_it() {
        let gain = name("t1:gain");
        let list = vec![
            on(Source::Cc(21), "t1:gain", Way::Jump),
            on(Source::Cc(21), "t1:pan", Way::Jump),
            on(Source::Cc(22), "t1:gain", Way::Pickup),
        ];
        let mut r = Rig::new(list, 0.5);
        // One knob, two controls, one value each.
        let sweep: Vec<[u8; 3]> = (1..=40).map(|v| [0xB0, 21, v]).collect();
        let at = 40.0 / 127.0;
        assert_eq!(r.frame(&sweep), [Deed::Set(gain, at), Deed::Set(name("t1:pan"), at)]);
        // The second knob passes the control where the first has just put it.
        let deeds = r.frame(&[[0xB0, 22, 90], [0xB0, 21, 80], [0xB0, 22, 70]]);
        assert_eq!(deeds.last(), Some(&Deed::Set(gain, 70.0 / 127.0)));
        assert_eq!(deeds.iter().filter(|d| matches!(d, Deed::Set(c, _) if *c == gain)).count(), 1);
        // And lets go when the first has the last word.
        r.frame(&[[0xB0, 22, 60], [0xB0, 21, 10]]);
        r.turn([10]);
        r.frame(&[[0xB0, 22, 50]]);
        assert!(near(r.at("t1:gain"), 10.0 / 127.0));
        assert!(r.brain.waiting(&gain).is_some_and(|at| near(at, 50.0 / 127.0)));
    }

    /// Bites: without the pruning in [`ControlBrain::frame`], the knob still
    /// had hold when its plugin came back.
    #[test]
    fn an_assignment_that_was_away_starts_afresh() {
        let mut r = Rig::new(vec![on(Source::Cc(21), "t1:gain", Way::Pickup)], 0.0);
        r.turn([0, 30]);
        assert!(near(r.at("t1:gain"), 30.0 / 127.0));
        let away = std::mem::take(&mut r.list);
        r.turn([90]);
        r.list = away;
        r.turn([91]);
        assert!(near(r.at("t1:gain"), 30.0 / 127.0));
        // From where the knob stands, which was heard all the while.
        r.turn([20]);
        assert!(near(r.at("t1:gain"), 20.0 / 127.0));
        // Another song: no knob waits for anything in it before it is touched.
        r.desk.insert(name("t1:gain"), 0.9);
        r.turn([22]);
        assert!(r.brain.waiting(&name("t1:gain")).is_some());
        r.brain.forget();
        assert_eq!(r.brain.waiting(&name("t1:gain")), None);
        // One nobody listened to for a time is not known to be anywhere, so
        // it has passed nothing.
        r.brain.listen_only_to(|_, _, _| false);
        r.turn([127]);
        assert_eq!(r.at("t1:gain"), 0.9);
        // A device that is not the assignment's.
        let other = [Heard::of(1, r.ns, &[0xB0, 21, 0]).expect("a message")];
        let slots = ["Knobs".to_owned(), "Pads".to_owned()];
        assert_eq!(r.brain.frame(&[&r.list[0]], &slots, &other, &|_| Some(0.0)), []);
    }

    // ── Assigning ───────────────────────────────────────────────────────

    /// The brain asked what is meant, a frame a message, 20 ms apart.
    #[derive(Default)]
    struct Pupil {
        brain: ControlBrain,
        ns: i64,
        said: Vec<(u8, Source, Way)>,
    }

    impl Pupil {
        fn hear(&mut self, bytes: &[[u8; 3]]) -> &mut Self {
            for b in bytes {
                self.after(20, &[*b]);
            }
            self
        }

        /// One frame `ms` after the last, its messages 1 ms apart.
        fn after(&mut self, ms: i64, bytes: &[[u8; 3]]) -> &mut Self {
            self.ns += ms * 1_000_000;
            let heard: Vec<Heard> = (0i64..)
                .zip(bytes)
                .map(|(n, b)| Heard::of(0, self.ns + n * 1_000_000, b).expect("a message"))
                .collect();
            if let Some(l) = self.brain.learn(&["Knobs".to_owned()], &heard) {
                assert_eq!(l.device, "Knobs");
                self.said.push((l.channel, l.source, l.way));
            }
            self
        }

        fn cc(&mut self, n: u8, values: &[u8]) -> &mut Self {
            let all: Vec<[u8; 3]> = values.iter().map(|v| [0xB0, n, *v]).collect();
            self.hear(&all)
        }

        fn last(&self) -> Option<(Source, Way)> {
            self.said.last().map(|(_, s, w)| (*s, *w))
        }
    }

    /// Bites: with [`MEANT`] at 1, the knob that trembled was meant.
    #[test]
    fn a_knob_that_trembles_is_not_meant() {
        let mut p = Pupil::default();
        for at in [1, 50, 63, 64, 100, 125] {
            for _ in 0..200 {
                p.cc(21, &[at, at + 1]);
            }
            assert_eq!(p.said, [], "at {at}");
            p.brain.learn_anew();
            p.brain.listen_only_to(|_, _, _| false);
        }
        // Meant, however slowly, and said once.
        p.cc(21, &[50, 51, 52, 53]);
        assert_eq!(p.said, []);
        p.cc(21, &[54, 55, 56, 57, 58]);
        assert_eq!(p.said, [(0, Source::Cc(21), Way::Pickup)]);
        // The one beside it trembles, then is meant, and the first one's
        // tremble does not take it back.
        for _ in 0..50 {
            p.after(20, &[[0xB0, 22, 7], [0xB0, 22, 8]]);
        }
        assert_eq!(p.said.len(), 1);
        p.after(20, &[[0xB0, 22, 12], [0xB0, 21, 59]]);
        for _ in 0..50 {
            p.after(20, &[[0xB0, 21, 58], [0xB0, 21, 59]]);
        }
        assert_eq!(p.said[1..], [(0, Source::Cc(22), Way::Pickup)]);
    }

    /// Bites: with the repeats not counted, the third kind turned slowly on and
    /// back was never told to be anything.
    #[test]
    fn an_encoder_is_told_from_a_knob_by_its_first_turns() {
        for encoder in [Encoder::Twos, Encoder::Sign, Encoder::Offset] {
            // Slowly on and back, then back first, then fast.
            for turns in [
                &[1, 1, 1, 1, -1, -1, -1][..],
                &[-1, -1, -1, 1, 1, 1, 1],
                &[1, 2, 4, 5, 3, 2, 1, 1, -1, -2, -4, -3, -1, -1],
            ] {
                let values: Vec<u8> = turns.iter().map(|n| says(encoder, *n)).collect();
                let mut p = Pupil::default();
                p.cc(21, &values);
                assert_eq!(p.last(), Some((Source::Cc(21), Way::Relative(encoder))), "{turns:?}: {:?}", p.said);
            }
        }
        // Turned one way only, the first and the second kind say the same,
        // and the guess works for both.
        let mut p = Pupil::default();
        p.cc(21, &[1, 1, 1]);
        assert_eq!(p.last(), Some((Source::Cc(21), Way::Relative(Encoder::Twos))));
        assert_eq!((steps_of(Encoder::Twos, 65), steps_of(Encoder::Twos, 127)), (-1, -1));

        // A knob, swept whole and slowly with a value said twice now and
        // then, is a knob in the end.
        let mut p = Pupil::default();
        let sweep: Vec<u8> = (0..=127).flat_map(|v| if v % 9 == 0 { vec![v, v] } else { vec![v] }).collect();
        p.cc(21, &sweep);
        assert_eq!(p.last(), Some((Source::Cc(21), Way::Pickup)), "{:?}", p.said);
    }

    /// Bites: with a lone 0 studied like any value, the button let go after
    /// the next control was picked was learnt as a knob.
    #[test]
    fn a_button_is_learnt_by_its_press_and_not_by_its_release() {
        let mut p = Pupil::default();
        p.cc(21, &[127]);
        assert_eq!(p.said, [(0, Source::Cc(21), Way::Press)]);
        p.cc(21, &[0, 127, 0]);
        assert_eq!(p.said.len(), 1);
        p.cc(21, &[127]);
        p.brain.learn_anew();
        p.cc(21, &[0]);
        assert_eq!(p.said.len(), 1, "the release was a touch: {:?}", p.said);
        p.cc(21, &[127]);
        assert_eq!(p.said.len(), 2);
        // One that never says it was let go, and one that says 100.
        let mut p = Pupil::default();
        p.after(400, &[[0xB0, 21, 127]]).after(400, &[[0xB0, 21, 127]]).after(400, &[[0xB0, 21, 127]]);
        assert_eq!(p.said, [(0, Source::Cc(21), Way::Press)]);
        p.cc(23, &[100, 0]);
        assert_eq!(p.last(), Some((Source::Cc(23), Way::Press)));
        // A pad, on its own channel.
        p.hear(&[[0x89, 36, 0]]);
        assert_eq!(p.said.len(), 2);
        p.hear(&[[0x99, 36, 3], [0x99, 36, 0]]);
        assert_eq!(p.said[2..], [(9, Source::Note(36), Way::Press)]);
    }

    /// Bites: with the halves judged each for itself, the lower one was
    /// learnt as a knob of its own.
    #[test]
    fn a_pair_is_learnt_as_one_knob() {
        for lower_first in [false, true] {
            let mut p = Pupil::default();
            for v in (0..4_000u16).step_by(60) {
                let mut both = [[0xB0, 7, (v >> 7) as u8], [0xB0, 39, (v & 127) as u8]];
                if lower_first {
                    both.reverse();
                }
                p.after(20, &both);
            }
            assert_eq!(p.said, [(0, Source::Cc14(7), Way::Pickup)], "lower first: {lower_first}");
        }
        // Two knobs whose numbers are 32 apart and which are turned one after
        // the other are two.
        let mut p = Pupil::default();
        p.cc(7, &[10, 12, 14, 16]).cc(39, &[10, 12, 14, 16]);
        assert_eq!(p.said, [(0, Source::Cc(7), Way::Pickup), (0, Source::Cc(39), Way::Pickup)]);
        // The wheel is meant by leaving its middle.
        let mut p = Pupil::default();
        p.hear(&[[0xE0, 0, 64], [0xE0, 90, 65], [0xE0, 0, 64]]);
        assert_eq!(p.said, []);
        p.hear(&[[0xE0, 0, 70]]);
        assert_eq!(p.said, [(0, Source::Bend, Way::Pickup)]);
    }

    /// Bites: without the `is_valid` in [`ControlBrain::study`], the sustain
    /// pedal was learnt.
    #[test]
    fn what_cannot_be_assigned_is_never_learnt() {
        let mut p = Pupil::default();
        for n in [64, 66, 67, 98, 99, 100, 101, 120, 123, 127] {
            p.cc(n, &[127, 0, 127, 0, 20, 40, 60]);
        }
        assert_eq!(p.said, []);
        p.cc(65, &[127]);
        assert_eq!(p.said.len(), 1);
    }

    /// **It says which one was pressed in vain**, until something is learnt or
    /// the person goes on: a pedal by its going down, a number that is a
    /// command by itself, and none that a knob sends in front of its own.
    ///
    /// Bites: with `barred` never set nothing was said of any; with it set
    /// beside a knob that was touched, an encoder that sends 99 first was
    /// taken for one that cannot be had.
    #[test]
    fn what_cannot_be_assigned_is_named() {
        let mut p = Pupil::default();
        p.hear(&[[0xB0, 64, 0]]);
        assert_eq!(p.brain.barred(), None, "a pedal that came up");
        p.hear(&[[0xB0, 64, 127]]);
        assert_eq!(p.brain.barred(), Some(64));
        p.hear(&[[0xB0, 64, 0]]);
        assert_eq!(p.brain.barred(), Some(64), "it was let go of, and that is still the answer");
        p.cc(21, &[10, 20]);
        assert_eq!(p.brain.barred(), None);
        p.after(20, &[[0xB0, 99, 1], [0xB0, 98, 3], [0xB0, 22, 64]]);
        assert_eq!(p.brain.barred(), None);
        p.hear(&[[0xB0, 123, 0]]);
        assert_eq!(p.brain.barred(), Some(123));
        p.brain.learn_anew();
        assert_eq!(p.brain.barred(), None);
    }

    /// **What was pressed while no frame came is not done when one does**, and
    /// a knob is taken where it stands all the same. The button works again at
    /// its next press.
    ///
    /// Bites: without `waited` asked, all three presses were done at once.
    #[test]
    fn a_press_that_waited_for_a_frame_is_not_done() {
        let list = [on(Source::Note(36), "do:play", Way::Press), on(Source::Cc(7), "t1:gain", Way::Jump)];
        let (list, slots): (Vec<&Assignment>, _) = (list.iter().collect(), ["Knobs".to_owned()]);
        let mut brain = ControlBrain::default();
        let mut hear = |bytes: &[[u8; 3]], waited: bool| {
            let heard: Vec<Heard> =
                bytes.iter().filter_map(|b| Some(Heard::of(0, 1, b)?.after_a_wait(waited))).collect();
            brain.frame(&list, &slots, &heard, &|_| Some(0.0))
        };
        let press = [[0x90, 36, 90], [0x80, 36, 0]];
        let lain = [press[0], press[1], press[0], press[1], [0xB0, 7, 127], press[0], press[1]];
        assert_eq!(hear(&lain, true), [Deed::Set(name("t1:gain"), 1.0)]);
        assert_eq!(hear(&press, false), [Deed::Press(name("do:play"))]);
    }

    /// Bites: with a made assignment still open to another knob, the knob for
    /// the next control took the first one's place.
    #[test]
    fn picking_and_turning_go_in_either_order() {
        let l = |n| Learnt { device: "Knobs".into(), channel: 0, source: Source::Cc(n), way: Way::Pickup };
        let (gain, pan) = (name("t1:gain"), name("t1:pan"));
        let mut a = Assigning::default();
        // Pick, then turn, and the same knob again as more is known of it.
        assert_eq!(a.pick(gain), None);
        assert_eq!(a.turn(l(7)), Some(gain));
        a.done(on(Source::Cc(7), "t1:gain", Way::Pickup));
        let pair = Learnt { source: Source::Cc14(7), ..l(7) };
        assert_eq!(a.turn(pair), Some(gain));
        assert_eq!(a.turned(), None);
        // Another knob is the next assignment's, the same number on another
        // channel or device too.
        assert_eq!(a.turn(Learnt { channel: 1, ..l(7) }), None);
        assert_eq!(a.turn(Learnt { device: "Pads".into(), ..l(7) }), None);
        assert_eq!(a.turn(l(8)), None);
        assert_eq!(a.picked(), Some(gain));
        assert_eq!(a.pick(pan), Some(l(8)));
        a.done(on(Source::Cc(8), "t1:pan", Way::Pickup));
        assert_eq!((a.turned(), a.made().map(|m| m.source)), (None, Some(Source::Cc(8))));
        // One that cannot work it leaves the control picked for the next.
        assert_eq!(a.pick(name("do:play")), None);
        assert_eq!(a.turn(l(9)), Some(name("do:play")));
        a.refuse();
        assert!(a.refused() && a.made().is_none());
        assert_eq!(a.turn(l(10)), Some(name("do:play")));
        // Taken away again while it is still picked: the next knob is for it.
        a.done(on(Source::Cc(10), "do:play", Way::Press));
        a.unmade();
        assert_eq!(a.turn(l(11)), Some(name("do:play")));
    }

    /// Bites: with an encoder let onto an action, Play was given a knob that
    /// can never press it.
    #[test]
    fn how_a_knob_behaves_fits_what_it_is_on() {
        let twos = Way::Relative(Encoder::Twos);
        assert_eq!(way_for(twos, Sort::Action), None);
        assert_eq!(way_for(Way::Pickup, Sort::Action), Some(Way::Press));
        assert_eq!(way_for(Way::Press, Sort::Switch), Some(Way::Press));
        assert_eq!(way_for(Way::Pickup, Sort::Switch), Some(Way::Follow));
        assert_eq!(way_for(twos, Sort::Switch), Some(twos));
        assert_eq!(way_for(Way::Press, Sort::Level), Some(Way::Follow));
        assert_eq!(way_for(Way::Pickup, Sort::Level), Some(Way::Pickup));
        assert_eq!(way_for(twos, Sort::Level), Some(twos));
        assert_eq!(name("do:play"), ControlName::Do(Action::Play));
    }

    /// Bites: with the data bytes not looked at, `[0xB0, 21, 128]` was heard.
    #[test]
    fn only_what_can_be_assigned_is_heard() {
        let heard = Heard::of(3, 5, &[0xB2, 21, 127]);
        assert_eq!(heard, Some(Heard { device: 3, channel: 2, bytes: [0xB2, 21, 127], at_ns: 5, waited: false }));
        for status in [0x80, 0x9F, 0xE0] {
            assert!(Heard::of(0, 0, &[status, 0, 64]).is_some(), "{status:x}");
        }
        for bytes in [
            &[][..],
            &[0xB0],
            &[0xB0, 21],
            &[0xB0, 21, 128],
            &[0xB0, 200, 1],
            &[0xA0, 60, 1],
            &[0xC0, 5],
            &[0xD0, 5],
            &[0xF0, 1, 2],
            &[0xF0, 1, 2, 3, 0xF7],
            &[21, 100, 3],
        ] {
            assert_eq!(Heard::of(0, 0, bytes), None, "{bytes:?}");
        }
    }
}
