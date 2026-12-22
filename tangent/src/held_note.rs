//! **The held note**: what an editor plays while a hand holds a note down.
//!
//! One voice for the whole engine, because there is one hand. The host makes
//! the note off the audio thread, its round included
//! (`tangent_melody::sustain`), and hands it over in one `Arc`; the callback
//! reads it into the lane it belongs to ahead of that lane's rack, so it is
//! heard through the track: rack, fader, pan, folder and sends.
//!
//! **The hold is a LEVEL**, for the reason `Shared::audition` is one: the
//! host writes which press is being held (`Shared::held`, a number that is
//! never used twice; zero for none) and the voice agrees with it once a
//! chunk. A release is one store, there is no message whose loss would leave
//! a note sounding, and a note that arrives after its press has ended is
//! handed straight back.
//!
//! **Only while the transport stands still.** A roll ends the note it finds
//! sounding, and for good: the same press does not start again when the song
//! stops. A press made while the tape is still coming to rest waits for it.
//!
//! **And only while the host goes on saying so.** It says it once a frame; one
//! that has said nothing for [`LAPSE_S`] is a window nobody draws any more, or
//! one that hangs, and there the button coming up would be seen by nobody. The
//! note ends by itself.
//!
//! Nothing here allocates, locks or frees: every note that has been read goes
//! back to the host on a ring, and none is taken while that ring could not
//! take it back.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};
use tangent_melody::sustain::Held;

/// How long a note takes to come up, seconds: enough to hide that it begins
/// in the middle of a take, and too short to blunt an attack.
const UP_S: f64 = 0.004;
/// How long it takes to fade when the button comes up.
const DOWN_S: f64 = 0.015;
/// How long a new render of the note takes over from the last.
const OVER_S: f64 = 0.025;
/// How long a hold stands that nobody has said again.
const LAPSE_S: f64 = 2.0;
/// Room for a hand that drags faster than the notes fade over.
const NOTES: usize = 8;

/// **One render of one held note**, for the lane it is heard through.
#[derive(Debug, Clone)]
pub(crate) struct HeldNote {
    /// Which press it answers.
    pub hold: u32,
    /// The lane, by slot and by the generation it was made for: a slot that
    /// has another lane by the time it arrives plays nothing.
    pub slot: usize,
    pub gen: u32,
    /// Interleaved stereo at the engine's rate, and where its round begins.
    pub sound: Held,
}

impl HeldNote {
    fn frames(&self) -> usize {
        self.sound.samples.len() / 2
    }

    /// The frame `at` stands for once the note is in its round, and the
    /// length itself for one that has none.
    fn place(&self, at: usize) -> usize {
        let (len, wrap) = (self.frames(), self.sound.wrap);
        if at < len {
            at
        } else if wrap < len {
            wrap + (at - len) % (len - wrap)
        } else {
            len
        }
    }

    fn at(&self, frame: usize) -> [f32; 2] {
        match self.sound.samples.get(frame * 2..frame * 2 + 2) {
            Some(&[l, r]) => [l, r],
            _ => [0.0; 2],
        }
    }
}

/// **The host's end**: notes in, spent notes out.
pub(crate) struct HeldDoor {
    to_audio: Producer<Arc<HeldNote>>,
    from_audio: Consumer<Arc<HeldNote>>,
}

impl HeldDoor {
    /// Hand a note over; back with it when the callback has not taken the
    /// ones before it, which the caller offers again.
    pub(crate) fn send(&mut self, note: Arc<HeldNote>) -> Result<(), Arc<HeldNote>> {
        self.sweep();
        self.to_audio.push(note).map_err(|rtrb::PushError::Full(note)| note)
    }

    /// Free what the callback has finished with.
    pub(crate) fn sweep(&mut self) {
        while self.from_audio.pop().is_ok() {}
    }
}

/// **The callback's end.** See the module.
pub(crate) struct HeldVoice {
    incoming: Consumer<Arc<HeldNote>>,
    retiring: Producer<Arc<HeldNote>>,
    now: Option<Arc<HeldNote>>,
    at: usize,
    /// The render `now` takes over from, until it has.
    was: Option<Arc<HeldNote>>,
    was_at: usize,
    /// How far `now` has taken over, 0 to 1.
    over: f32,
    /// The press's own envelope, 0 to 1.
    level: f32,
    /// A press that has been ended while it was held.
    spent: u32,
    /// The count of times the hold was said, as last seen, and the frames
    /// since it moved.
    said: u32,
    unsaid: usize,
    lapse: usize,
    /// Per frame.
    steps: [f32; 3],
    out: [Vec<f32>; 2],
    /// The lane this chunk's sound is for.
    lane: Option<usize>,
}

/// Both ends, for an engine at `rate` whose chunks are `most` frames at most.
pub(crate) fn pair(rate: f64, most: usize) -> (HeldDoor, HeldVoice) {
    let (to_audio, incoming) = RingBuffer::new(NOTES);
    // Everything that can be on its way or sounding fits at once.
    let (retiring, from_audio) = RingBuffer::new(NOTES * 2 + 2);
    let step = |s: f64| (1.0 / (s * rate.max(1.0)).max(1.0)) as f32;
    let voice = HeldVoice {
        incoming,
        retiring,
        now: None,
        at: 0,
        was: None,
        was_at: 0,
        over: 1.0,
        level: 0.0,
        spent: 0,
        said: 0,
        unsaid: 0,
        lapse: (LAPSE_S * rate) as usize,
        steps: [step(UP_S), step(DOWN_S), step(OVER_S)],
        out: [vec![0.0; most], vec![0.0; most]],
        lane: None,
    };
    (HeldDoor { to_audio, from_audio }, voice)
}

impl HeldVoice {
    /// The lane this chunk's sound is heard through, `None` when nothing
    /// sounds.
    pub(crate) fn lane(&self) -> Option<usize> {
        self.lane
    }

    /// This chunk's sound, a side at a time.
    pub(crate) fn out(&self) -> &[Vec<f32>; 2] {
        &self.out
    }

    /// Hand one back. Only called where room for it has been seen.
    fn back(retiring: &mut Producer<Arc<HeldNote>>, note: Arc<HeldNote>) {
        if let Err(rtrb::PushError::Full(note)) = retiring.push(note) {
            // Never dropped here: a leak of one note beats a free in the
            // callback. No road reaches this (`run` asks for the room first).
            std::mem::forget(note);
        }
    }

    /// Nothing sounds, and what did goes back.
    fn end(&mut self) {
        for note in [self.now.take(), self.was.take()].into_iter().flatten() {
            Self::back(&mut self.retiring, note);
        }
        self.over = 1.0;
        self.level = 0.0;
        self.lane = None;
    }

    /// **One chunk**: agree with what is held, and write its sound.
    ///
    /// `held` is the press held now, `said` a count that moves every time the
    /// host says so again, and `here` whether a lane is still the one a
    /// note was made for. Answers the press that sounds, 0 for none and for
    /// one already fading: what the window says about itself.
    pub(crate) fn run(&mut self, frames: usize, rolling: bool, held: &AtomicU32, said: u32, here: impl Fn(usize, u32) -> bool) -> u32 {
        self.unsaid = if said == self.said { self.unsaid.saturating_add(frames) } else { 0 };
        self.said = said;
        // Room for everything this chunk could hand back: what sounds, what
        // it takes over from, and the whole ring.
        let room = self.retiring.slots() >= NOTES + 2;
        // **Only the newest is worth hearing**: a render behind it is of the
        // same note at a pitch the hand has left, or of a press that is over.
        while room && self.incoming.slots() > 1 {
            if let Ok(old) = self.incoming.pop() {
                Self::back(&mut self.retiring, old);
            }
        }
        // **Read after the ring is looked at**: the host names the press
        // before it sends the note, so a note seen here has its press seen
        // too, and one whose press does not stand is over rather than early.
        let next = self.incoming.peek().ok().map(|n| (n.hold, here(n.slot, n.gen)));
        let want = held.load(Ordering::Acquire);
        if let Some(now) = self.now.as_deref() {
            if (rolling || self.unsaid > self.lapse) && now.hold == want {
                self.spent = want;
            }
            if !here(now.slot, now.gen) && room {
                self.end();
            }
        }
        let lasts = |hold: u32| hold != 0 && hold == want && hold != self.spent;
        if let Some((hold, there)) = next.filter(|_| room) {
            if !lasts(hold) || !there {
                if let Ok(old) = self.incoming.pop() {
                    Self::back(&mut self.retiring, old);
                }
            } else if !rolling {
                match self.now.as_deref().map(|n| n.hold) {
                    None => {
                        self.now = self.incoming.pop().ok();
                        self.at = 0;
                        self.level = 0.0;
                        self.over = 1.0;
                    }
                    // **The same press at another pitch**: it takes over
                    // where the note stands, once the last one has.
                    Some(h) if h == hold && self.was.is_none() => {
                        self.was = self.now.take();
                        self.was_at = self.at;
                        self.now = self.incoming.pop().ok();
                        self.at = self.now.as_deref().map_or(0, |n| n.place(self.at));
                        self.over = 0.0;
                    }
                    // Another press, or a render on the last one's heels:
                    // it waits for the few milliseconds the fade takes.
                    Some(_) => {}
                }
            }
        }
        let Some(now) = self.now.as_deref() else {
            self.lane = None;
            return 0;
        };
        let holds = !rolling && lasts(now.hold);
        let (hold, slot) = (now.hold, now.slot);
        self.lane = Some(slot);
        let [up, down, over] = self.steps;
        let frames = frames.min(self.out[0].len());
        for f in 0..frames {
            self.level = if holds { (self.level + up).min(1.0) } else { (self.level - down).max(0.0) };
            let mut s = now.at(self.at);
            self.at = now.place(self.at + 1);
            if self.over < 1.0 {
                if let Some(was) = self.was.as_deref() {
                    let o = was.at(self.was_at);
                    self.was_at = was.place(self.was_at + 1);
                    // The two are the same voice at two pitches: neither the
                    // same sound nor two different ones, so the weights keep
                    // the level of something between.
                    let (a, b) = (self.over, 1.0 - self.over);
                    let g = 1.0 / (a * a + b * b + a * b).sqrt();
                    s = [(s[0] * a + o[0] * b) * g, (s[1] * a + o[1] * b) * g];
                }
                self.over = (self.over + over).min(1.0);
            }
            // Quadratic both ways, so neither end of a fade is a corner.
            let g = self.level * (2.0 - self.level);
            self.out[0][f] = s[0] * g;
            self.out[1][f] = s[1] * g;
        }
        if self.over >= 1.0 {
            if let Some(was) = self.was.take() {
                if room {
                    Self::back(&mut self.retiring, was);
                } else {
                    self.was = Some(was);
                }
            }
        }
        if !holds && self.level <= 0.0 && room {
            let lane = self.lane;
            self.end();
            // The chunk it ended in still carries the end of the fade.
            self.lane = lane;
        }
        if holds { hold } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48_000;
    const CHUNK: usize = 256;

    struct Desk {
        door: HeldDoor,
        voice: HeldVoice,
        held: AtomicU32,
        said: u32,
        hangs: bool,
        rolling: bool,
        gone: bool,
    }

    impl Desk {
        fn new() -> Self {
            let (door, voice) = pair(RATE as f64, 1024);
            Self { door, voice, held: AtomicU32::new(0), said: 0, hangs: false, rolling: false, gone: false }
        }

        fn press(&mut self, note: HeldNote) {
            self.held.store(note.hold, Ordering::Release);
            self.door.send(Arc::new(note)).expect("room");
        }

        /// `s` seconds of the voice's left side, silence where it says none.
        fn hear(&mut self, s: f64) -> Vec<f32> {
            let mut out = Vec::new();
            while (out.len() as f64) < s * RATE as f64 {
                let gone = self.gone;
                self.said += u32::from(!self.hangs);
                self.voice.run(CHUNK, self.rolling, &self.held, self.said, |_, _| !gone);
                match self.voice.lane() {
                    Some(_) => out.extend_from_slice(&self.voice.out()[0][..CHUNK]),
                    None => out.extend(std::iter::repeat_n(0.0, CHUNK)),
                }
            }
            out
        }
    }

    /// A whole number of periods of a sine, round from its middle.
    fn sine(hold: u32, hz: f64, level: f32) -> HeldNote {
        let samples = (0..RATE)
            .flat_map(|i| {
                let s = (std::f64::consts::TAU * hz * i as f64 / RATE as f64).sin() as f32 * level;
                [s, s]
            })
            .collect();
        HeldNote { hold, slot: 3, gen: 1, sound: Held { samples, wrap: RATE / 2 } }
    }

    fn roughest(x: &[f32]) -> f32 {
        x.windows(3).fold(0.0f32, |m, w| m.max((w[2] - 2.0 * w[1] + w[0]).abs()))
    }

    fn loud(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }

    /// **It sounds for as long as it is held, and is gone 15 ms after.**
    #[test]
    fn a_note_sounds_while_it_is_held_and_fades_when_it_is_let_go() {
        let mut d = Desk::new();
        assert_eq!(loud(&d.hear(0.05)), 0.0);
        d.press(sine(1, 440.0, 0.5));
        let held = d.hear(4.0);
        assert!(loud(&held[held.len() - RATE / 10..]) > 0.49, "it stopped while it was held");
        d.held.store(0, Ordering::Release);
        let after = d.hear(0.2);
        assert!(loud(&after[..300]) > 0.2, "it was cut, not faded");
        assert_eq!(loud(&after[RATE * 16 / 1000 + CHUNK..]), 0.0, "it went on after the button came up");
        assert_eq!(d.voice.lane(), None);
        let all: Vec<f32> = held.iter().chain(&after).copied().collect();
        let own = (std::f32::consts::TAU * 440.0 / RATE as f32).powi(2) * 0.5;
        assert!(roughest(&all) < own * 3.0, "a click: {} where the tone has {own}", roughest(&all));
    }

    /// **The pitch goes over without a click and without starting again**: a
    /// render of the same press takes over at the place the note stands.
    ///
    /// Revert check, performed: taking over from the top reads the low half
    /// of a note whose second half is louder, and the level falls.
    #[test]
    fn a_new_pitch_takes_over_where_the_note_stands() {
        let mut d = Desk::new();
        // Quiet in its first half, loud in its second, at either pitch.
        let two = |hz: f64| {
            let mut n = sine(7, hz, 0.5);
            for (i, s) in n.sound.samples.iter_mut().enumerate() {
                *s *= if i / 2 < RATE / 4 { 0.1 } else { 1.0 };
            }
            n
        };
        d.press(two(440.0));
        let before = d.hear(0.4);
        d.press(two(466.0));
        let after = d.hear(0.3);
        assert!(loud(&before[before.len() - 2000..]) > 0.45);
        for (i, w) in after.chunks_exact(480).enumerate() {
            assert!(loud(w) > 0.38, "the level fell to {} at {i}: it started over", loud(w));
        }
        let own = (std::f32::consts::TAU * 466.0 / RATE as f32).powi(2) * 0.5;
        assert!(roughest(&after) < own * 3.0, "a click: {} where the tone has {own}", roughest(&after));
    }

    /// **A roll ends it for good**: silent through the roll, and still silent
    /// when the song stops with the button down.
    ///
    /// Revert check, performed: without `spent` the note comes back at the
    /// stop.
    #[test]
    fn a_roll_ends_a_hold_and_a_stop_does_not_bring_it_back() {
        let mut d = Desk::new();
        d.press(sine(1, 440.0, 0.5));
        d.hear(0.2);
        d.rolling = true;
        assert_eq!(loud(&d.hear(0.3)[RATE / 20..]), 0.0, "it sounded over the song");
        d.press(sine(1, 466.0, 0.5));
        assert_eq!(loud(&d.hear(0.1)), 0.0);
        d.rolling = false;
        d.press(sine(1, 494.0, 0.5));
        assert_eq!(loud(&d.hear(0.3)), 0.0, "the press came back when the song stopped");
        d.press(sine(2, 440.0, 0.5));
        assert!(loud(&d.hear(0.2)) > 0.4, "the next press is a new one");
    }

    /// **A hold nobody says again ends by itself**: a window that hangs, or
    /// is no longer drawn, would not see the button come up.
    ///
    /// Revert check, performed: without the count the note sounds on.
    #[test]
    fn a_hold_nobody_says_again_ends() {
        let mut d = Desk::new();
        d.press(sine(1, 440.0, 0.5));
        assert!(loud(&d.hear(3.0)[2 * RATE..]) > 0.4, "one said again and again stands");
        d.hangs = true;
        assert!(loud(&d.hear(1.0)) > 0.4, "a frame that comes late is not the end");
        d.hear(1.2);
        assert_eq!(loud(&d.hear(1.0)), 0.0, "it sounds on with nobody there");
        d.hangs = false;
        assert_eq!(loud(&d.hear(1.0)), 0.0, "and it does not come back");
    }

    /// A press made while the tape comes to rest sounds when it has.
    #[test]
    fn a_press_waits_for_the_tape_to_stand() {
        let mut d = Desk::new();
        d.rolling = true;
        d.press(sine(1, 440.0, 0.5));
        assert_eq!(loud(&d.hear(0.2)), 0.0);
        d.rolling = false;
        assert!(loud(&d.hear(0.1)) > 0.4);
    }

    /// **A note whose press is over, or whose lane is gone, is never heard**,
    /// and every note comes home.
    #[test]
    fn a_late_note_is_handed_back_and_so_is_every_other() {
        let mut d = Desk::new();
        d.press(sine(1, 440.0, 0.5));
        d.held.store(0, Ordering::Release);
        assert_eq!(loud(&d.hear(0.1)), 0.0, "a note sounded after its press had ended");
        d.press(sine(2, 440.0, 0.5));
        assert!(loud(&d.hear(0.1)) > 0.4);
        d.gone = true;
        let after = d.hear(0.1);
        assert_eq!(loud(&after), 0.0, "a lane that is gone still played");
        d.gone = false;
        let note = Arc::new(sine(3, 440.0, 0.5));
        let watch = Arc::downgrade(&note);
        d.held.store(3, Ordering::Release);
        d.door.send(note).expect("room");
        // A hand that shakes: more renders than there is room for.
        for i in 0..100 {
            let _ = d.door.send(Arc::new(sine(3, 440.0 + f64::from(i), 0.5)));
            if i % 3 == 0 {
                d.hear(0.004);
            }
        }
        d.held.store(0, Ordering::Release);
        d.hear(0.1);
        d.door.sweep();
        assert_eq!(watch.strong_count(), 0, "a note was kept, or forgotten");
        assert_eq!(d.voice.lane(), None);
    }
}
