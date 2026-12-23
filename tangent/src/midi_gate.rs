//! **Which messages are played, and which are for a control and nothing
//! else** (`docs/design/midi-assign.md`). Asked once a message, on the port's
//! own thread, before the ring to the audio thread.
//!
//! What is assigned says most of it, and that is the shared table's. Two
//! things it cannot say, because they go by what was played before:
//!
//! * **A note's release goes where its start went.** A pad may be down at the
//!   moment it is assigned, and the instrument that was given its start has to
//!   be given its end, or it sounds for ever. The other way round, the end of
//!   a press that nobody played is not nothing: the same note may be held on
//!   another keyboard or by a clip, and a release would cut it there.
//! * **What springs back is let go of first.** The wheel is assigned while a
//!   hand has it bent, so the message that would take it back to the middle is
//!   withheld and the instrument would stay out of tune.
//!
//! Atomics and nothing else, all of them there from the start.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use tangent_ui::control_map::ControlTable;
use tangent_ui::recorder::MIDI_SOURCES;

/// Who a message is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// The instruments and the take, and the controls hear it too.
    Everybody,
    /// A control only: its knob or button is assigned, so it is no part of a
    /// performance.
    Controls,
    /// The instruments and the take only. No hand sent it: see
    /// [`Verdict::Withheld`].
    Players,
}

impl For {
    /// Whether the instruments had it, and the take has to.
    pub fn is_played(self) -> bool {
        self != For::Controls
    }

    /// Whether a hand on the device sent it.
    #[cfg_attr(not(feature = "recorder"), allow(dead_code, reason = "only the recorder drains the tap"))]
    pub fn is_a_hand(self) -> bool {
        self != For::Players
    }
}

/// What is to be done with one message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Played,
    /// For a control only. `first` is what the instruments are to be told
    /// before they hear no more of it: that the wheel is back in the middle.
    Withheld { first: Option<[u8; 3]> },
}

/// **What has a place to go back to**, as the messages that put it there on
/// the first channel. The ones a "reset all controllers" puts back, without
/// the pedals, which cannot be assigned. A volume or a pan has no such place:
/// it stays where the player left it.
const RESTS: [[u8; 3]; 4] = [
    // The pitch wheel, in the middle.
    [0xE0, 0, 64],
    // Modulation, down.
    [0xB0, 1, 0],
    // Expression, all of it.
    [0xB0, 11, 127],
    // Portamento, off.
    [0xB0, 65, 0],
];

/// One bit a note.
#[derive(Default)]
struct Notes([AtomicU64; 2]);

impl Notes {
    fn put(&self, n: u8) {
        self.0[usize::from(n >> 6 & 1)].fetch_or(1 << (n & 63), Ordering::Relaxed);
    }

    /// Whether it was there. It is not any more.
    fn take(&self, n: u8) -> bool {
        let bit = 1 << (n & 63);
        self.0[usize::from(n >> 6 & 1)].fetch_and(!bit, Ordering::Relaxed) & bit != 0
    }
}

/// One channel of one device.
#[derive(Default)]
struct Channel {
    /// The notes whose start was played and whose end has not come.
    played: Notes,
    /// The notes whose start was withheld and whose end has not come.
    withheld: Notes,
    /// Which of [`RESTS`] the instruments last heard away from its place.
    away: AtomicU8,
}

const CHANNELS_OF_A_PORT: usize = 16;

pub struct Gate {
    pub assigned: Arc<ControlTable>,
    channels: Box<[Channel]>,
}

impl Gate {
    pub fn new(assigned: Arc<ControlTable>) -> Self {
        Gate { assigned, channels: (0..MIDI_SOURCES * CHANNELS_OF_A_PORT).map(|_| Channel::default()).collect() }
    }

    /// **Who this message is for.** One call a message, in the order they
    /// came: the answer to a release is kept from its start.
    pub fn ask(&self, slot: u8, bytes: &[u8]) -> Verdict {
        let &[status @ 0x80..0xF0, a, b, ..] = bytes else {
            return Verdict::Played;
        };
        // Past the last slot nothing is ever assigned.
        let at = usize::from(slot) * CHANNELS_OF_A_PORT + usize::from(status & 0x0F);
        let Some(channel) = self.channels.get(at) else {
            return Verdict::Played;
        };
        let withheld = Verdict::Withheld { first: None };
        match status & 0xF0 {
            0x90 if b > 0 => {
                if self.assigned.withholds(slot, bytes) {
                    channel.withheld.put(a);
                    return withheld;
                }
                channel.withheld.take(a);
                channel.played.put(a);
                Verdict::Played
            }
            0x80 | 0x90 => {
                let (was_played, was_withheld) = (channel.played.take(a), channel.withheld.take(a));
                if was_played || !(was_withheld || self.assigned.withholds(slot, bytes)) {
                    Verdict::Played
                } else {
                    withheld
                }
            }
            kind => {
                let rest = RESTS.iter().position(|r| r[0] == kind && (kind == 0xE0 || r[1] == a));
                let Some(rest) = rest else {
                    return if self.assigned.withholds(slot, bytes) { withheld } else { Verdict::Played };
                };
                let bit = 1u8 << rest;
                let [_, first, second] = RESTS[rest];
                if self.assigned.withholds(slot, bytes) {
                    let was_away = channel.away.fetch_and(!bit, Ordering::Relaxed) & bit != 0;
                    return Verdict::Withheld { first: was_away.then_some([status, first, second]) };
                }
                if (a, b) == (first, second) {
                    channel.away.fetch_and(!bit, Ordering::Relaxed);
                } else {
                    channel.away.fetch_or(bit, Ordering::Relaxed);
                }
                Verdict::Played
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tangent_ui::control_name::Source;

    fn gate(assigned: &[Source]) -> Gate {
        let gate = Gate::new(Arc::default());
        assign(&gate, assigned);
        gate
    }

    fn assign(gate: &Gate, assigned: &[Source]) {
        gate.assigned.fill(assigned.iter().map(|s| (0, 9, *s)));
    }

    const WITHHELD: Verdict = Verdict::Withheld { first: None };

    /// **A release goes where its start went**, whichever way the note changed
    /// hands in between, and all three forms of a release do.
    ///
    /// Bites, each undone alone: with every release passed on, the end of an
    /// assigned pad's press was played; with every one withheld, the note that
    /// was down when it was assigned sounded on; without `withheld`, taking the
    /// assignment away under a held pad let its end through alone.
    #[test]
    fn a_release_goes_where_its_start_went() {
        for release in [[0x89, 36, 0], [0x89, 36, 64], [0x99, 36, 0]] {
            let g = gate(&[Source::Note(36)]);
            assert_eq!(g.ask(0, &[0x99, 36, 100]), WITHHELD);
            assert_eq!(g.ask(0, &release), WITHHELD, "{release:?}: nobody was given its start");
            assert_eq!(g.ask(0, &release), WITHHELD, "{release:?}: a second one");

            // It was down when it was assigned.
            assign(&g, &[]);
            assert_eq!(g.ask(0, &[0x99, 36, 100]), Verdict::Played);
            assign(&g, &[Source::Note(36)]);
            assert_eq!(g.ask(0, &release), Verdict::Played, "{release:?}: the note sounds for ever");
            assert_eq!(g.ask(0, &[0x99, 36, 100]), WITHHELD);

            // And down when the assignment was taken away.
            assign(&g, &[]);
            assert_eq!(g.ask(0, &release), WITHHELD, "{release:?}: an end with no start");
            assert_eq!(g.ask(0, &[0x99, 36, 100]), Verdict::Played);
            assert_eq!(g.ask(0, &release), Verdict::Played);
        }
        // Its neighbours in number, on another channel and on another device.
        let g = gate(&[Source::Note(36)]);
        g.ask(0, &[0x99, 36, 100]);
        for (slot, release) in [(0, [0x89, 37, 0]), (0, [0x89, 100, 0]), (0, [0x88, 36, 0]), (1, [0x89, 36, 0])] {
            assert_eq!(g.ask(slot, &release), Verdict::Played, "{release:?}");
        }
        assert_eq!(g.ask(u8::MAX, &[0x99, 36, 100]), Verdict::Played);
    }

    /// **The wheel is put back in the middle for the instruments** when it is
    /// taken from them in mid-bend, once, and only if it was bent. So are the
    /// two controllers that have a place of their own; a volume stays.
    ///
    /// Bites: with `first` always `None` the bend stayed for good.
    #[test]
    fn what_springs_back_is_let_go_of_when_it_is_taken() {
        let all = [Source::Bend, Source::Cc(1), Source::Cc(7), Source::Cc(11)];
        let first = |m| Verdict::Withheld { first: Some(m) };
        for (away, rest) in [
            ([0xE9, 0, 100], [0xE9, 0, 64]),
            ([0xE9, 1, 64], [0xE9, 0, 64]),
            ([0xB9, 1, 90], [0xB9, 1, 0]),
            ([0xB9, 11, 40], [0xB9, 11, 127]),
        ] {
            let g = gate(&[]);
            assert_eq!(g.ask(0, &away), Verdict::Played);
            assign(&g, &all);
            assert_eq!(g.ask(0, &away), first(rest), "{away:?}");
            assert_eq!(g.ask(0, &away), WITHHELD, "{away:?}: said twice");
            // Back at its place before it was taken: nothing to say.
            assign(&g, &[]);
            g.ask(0, &away);
            g.ask(0, &rest);
            assign(&g, &all);
            assert_eq!(g.ask(0, &away), WITHHELD, "{away:?}: it was at rest");
        }
        let g = gate(&[]);
        g.ask(0, &[0xB9, 7, 23]);
        assign(&g, &all);
        assert_eq!(g.ask(0, &[0xB9, 7, 24]), WITHHELD, "a volume has no place to go back to");
    }

    /// **While a person is assigning, no knob is played**: the turn that says
    /// which one is meant would leave its value in the instrument. The notes
    /// and the pedals go on.
    ///
    /// Bites: with only what is assigned withheld, the first turn of the
    /// volume's knob was played and the instrument kept it.
    #[test]
    fn a_knob_turned_while_assigning_is_not_played() {
        let g = gate(&[]);
        g.assigned.set_learning(true);
        for knob in [[0xB9, 7, 23], [0xB9, 1, 5], [0xE9, 0, 90]] {
            assert_eq!(g.ask(0, &knob), WITHHELD, "{knob:?}");
        }
        for played in [[0x99, 36, 100], [0x89, 36, 0], [0xB9, 64, 127], [0xB9, 66, 127], [0xB9, 123, 0], [0xA9, 36, 5]] {
            assert_eq!(g.ask(0, &played), Verdict::Played, "{played:?}");
        }
        g.assigned.set_learning(false);
        assert_eq!(g.ask(0, &[0xB9, 7, 23]), Verdict::Played);
        for short in [&[][..], &[0xC9, 4], &[0xF8], &[0xF0, 1, 0xF7]] {
            assert_eq!(g.ask(0, short), Verdict::Played);
        }
    }
}
