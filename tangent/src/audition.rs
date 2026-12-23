//! **What a preset is played with, and what is read off it.**
//!
//! A keyboard sound is judged by the part it was made for: a clav held under
//! a ballad's chord says nothing about a clav. So the phrases are here,
//! short and in the idiom (a ii-V-I with its extensions, a sixteenth-note
//! clav figure, a bossa comping bar), each a list of notes with a hand's own
//! touch in it, and beside them the numbers a render is read for: how loud
//! it seems, where its weight sits, how fast it speaks, how long it rings,
//! how far a throb swings it, and how far apart two renders are.
//!
//! **One copy for every reader**: the preset tests in `keys`, `analog` and
//! `units::amp_presets`, and the two benches (`tools/keysrig`,
//! `tools/analogrig`), which reach this file by `#[path]` as they reach the
//! instruments. The app itself never plays a phrase, so the module is only in
//! the app's tests.
//!
//! **An amp has to be handed a guitar**, and no instrument here is one, so
//! there is a plain one at the foot ([`guitar`]): a plucked string with a
//! pickup over it, in two places.
//!
//! Pure `std`, and [`crate::loudness`] for the loudness, the meter beside the
//! master: what these presets are balanced by is what the desk shows.

// Each reader uses its own half: the tests hold levels and differences, the
// benches print the rest.
#![allow(dead_code)]

pub const RATE: f32 = 48_000.0;
/// The block the benches and the tests render in: the callback's usual one.
pub const BLOCK: usize = 128;

/// One thing a hand or a foot does. Velocities are MIDI's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    On(u8, u8),
    Off(u8),
    Pedal(bool),
}

/// A phrase as `(seconds, event)`, in time order, and how long to go on
/// listening after the last of them.
pub struct Score {
    pub events: Vec<(f32, Ev)>,
    pub tail: f32,
}

impl Score {
    pub fn len_secs(&self) -> f32 {
        self.events.iter().map(|e| e.0).fold(0.0, f32::max) + self.tail
    }

    /// The phrase through an instrument, interleaved stereo: `block` is
    /// handed each block's events with their offsets into it, and the block
    /// to fill.
    pub fn render(&self, mut block: impl FnMut(&[(usize, Ev)], &mut [f32])) -> Vec<f32> {
        let blocks = (self.len_secs() * RATE) as usize / BLOCK + 1;
        let mut out = vec![0.0_f32; blocks * BLOCK * 2];
        for (n, b) in out.chunks_exact_mut(BLOCK * 2).enumerate() {
            let start = n * BLOCK;
            let due: Vec<(usize, Ev)> = self
                .events
                .iter()
                .map(|(t, e)| ((t * RATE) as usize, *e))
                .filter(|(at, _)| (start..start + BLOCK).contains(at))
                .map(|(at, e)| (at - start, e))
                .collect();
            block(&due, b);
        }
        out
    }
}

/// Writes a phrase in beats.
struct Page {
    beat: f32,
    ev: Vec<(f32, Ev)>,
}

impl Page {
    fn at(bpm: f32) -> Self {
        Page { beat: 60.0 / bpm, ev: Vec::new() }
    }

    fn note(&mut self, at: f32, len: f32, key: u8, vel: u8) {
        self.ev.push((at * self.beat, Ev::On(key, vel)));
        self.ev.push(((at + len) * self.beat, Ev::Off(key)));
    }

    /// A chord from the bottom up, 7 ms between the fingers: hands are not
    /// simultaneous, and a chord struck in one sample is a trigger.
    fn chord(&mut self, at: f32, len: f32, keys: &[u8], vel: u8) {
        for (i, &key) in keys.iter().enumerate() {
            let late = i as f32 * 0.007 / self.beat;
            // The top of a voicing is what a player leans on.
            let lean = if i + 1 == keys.len() { 6 } else { 0 };
            self.note(at + late, len, key, (vel + lean).min(127));
        }
    }

    /// The pedal changed on a chord: up on the beat, down just behind it.
    fn pedal(&mut self, at: f32) {
        self.ev.push((at * self.beat, Ev::Pedal(false)));
        self.ev.push((at * self.beat + 0.06, Ev::Pedal(true)));
    }

    /// A plectrum across the strings, 13 ms from one to the next and a
    /// little less as the hand speeds up through them: down from the low
    /// string, or up from the high one, lighter and over the top four.
    fn strum(&mut self, at: f32, len: f32, keys: &[u8], vel: u8, down: bool) {
        let n = if down { keys.len() } else { keys.len().min(4) };
        for i in 0..n {
            let (key, v) = if down { (keys[i], vel - i as u8 * 2) } else { (keys[keys.len() - 1 - i], vel - 14) };
            let late = (i as f32 * 0.013 - (i * i) as f32 * 0.0008) / self.beat;
            self.note(at + late, len, key, v);
        }
    }

    fn lift(&mut self, at: f32) {
        self.ev.push((at * self.beat, Ev::Pedal(false)));
    }

    fn score(mut self, tail: f32) -> Score {
        self.ev.sort_by(|a, b| a.0.total_cmp(&b.0));
        Score { events: self.ev, tail }
    }
}

/// The parts, by what they are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phrase {
    /// A pedalled ii-V-I with its ninths and thirteenth and a line on top.
    Ballad,
    /// A quiet comping hand over a two-beat bass, two bars.
    Bossa,
    /// Eighth-note chords over octaves, forte: a chorus at 120.
    Eighths,
    /// Octaves and broken chords under the pedal, wide and loud.
    Anthem,
    /// Syncopated sixteenths on four seventh chords, an electric piano's
    /// verse.
    Comp,
    /// The same hand leaning: accents near the top of the touch.
    Lean,
    /// Two chords held for four beats each, for whatever moves by itself.
    Hold,
    /// Sixteenths high on the keyboard under the pedal, touched lightly.
    Bells,
    /// Two hands of sixteenths with ghost notes between them.
    Funk,
    /// A steady eighth-note reed piano, soft and loud by turns.
    Pulse,
    /// Thumb and three fingers, the samba bar on nylon strings.
    Thumb,
    /// One chord a bar, picked across the strings and left to ring.
    Picked,
    /// Short chord hits and one held, at the front of a chorus.
    Hits,
    /// Close chords, half as loud, two beats each.
    Under,
    /// A high three-note chord with the top voice moving.
    High,
    /// A legato line, each note overlapping the next.
    Solo,
    /// Roots, fifths and octaves in eighths and sixteenths, low.
    Bass,
    /// The thumb low and the finger an octave up, short.
    Slap,
    /// A single-note line in muted sixteenths, where a guitar plays.
    Double,
    /// A guitar's verse: two strummed ninths, a run between them, a double
    /// stop held. What every amp preset is compared on.
    Verse,
    /// Three notes high on the neck in sixteenths, the left hand killing
    /// every other stroke.
    Chop,
    /// Ninths picked a string at a time and left to ring into one another.
    Rolling,
    /// Shells low on the neck with a melody over them, no pick.
    Box,
    /// A bass string and a brush of the three above it, eighths, uphill.
    Brush,
    /// Two strings at a time, each pair held as long as it will ring.
    Pairs,
    /// Whole chords across six strings, struck and left standing.
    Stand,
    /// Two bars of a riff under the palm on the lowest string, fifths struck
    /// between, and the last one held.
    Riff,
    /// A chord every four beats with the guitar's own volume turned up behind
    /// the pick ([`guitar`] does the turning), so that no front is heard.
    Swell,
}

/// F9 with a major seventh, G13, E minor 9, A minor 9: four, five, three,
/// six. Bass and hand.
const FOUR_CHORDS: [(u8, [u8; 4]); 4] =
    [(41, [57, 60, 64, 67]), (43, [53, 57, 59, 64]), (40, [55, 59, 62, 66]), (45, [55, 59, 60, 64])];

impl Phrase {
    pub fn score(self) -> Score {
        match self {
            Phrase::Ballad => {
                let mut p = Page::at(66.0);
                p.pedal(0.0);
                p.note(0.0, 1.9, 38, 62);
                p.note(0.5, 1.4, 45, 50);
                p.chord(0.02, 1.8, &[53, 57, 60, 64], 56);
                p.note(1.0, 0.5, 69, 70);
                p.note(1.5, 0.5, 72, 64);
                p.pedal(2.0);
                p.note(2.0, 1.9, 43, 64);
                p.chord(2.02, 1.8, &[53, 57, 59, 64], 58);
                p.note(3.0, 0.5, 71, 72);
                p.note(3.5, 0.5, 69, 60);
                p.pedal(4.0);
                p.note(4.0, 3.5, 36, 66);
                p.note(4.5, 3.0, 43, 50);
                p.chord(4.02, 3.4, &[52, 55, 59, 62], 54);
                p.note(4.5, 2.5, 67, 74);
                p.lift(7.8);
                p.score(1.5)
            }
            Phrase::Bossa => {
                let mut p = Page::at(136.0);
                for (bar, (root, fifth, hand)) in
                    [(45, 40, [55, 60, 64, 71]), (38, 45, [54, 59, 60, 64]), (43, 38, [54, 57, 59, 62])].iter().enumerate()
                {
                    let b = bar as f32 * 4.0;
                    p.note(b, 1.4, *root, 58);
                    p.note(b + 1.5, 0.4, *fifth, 44);
                    p.note(b + 2.0, 1.4, *fifth, 54);
                    p.note(b + 3.5, 0.4, *root, 44);
                    let hits: &[(f32, f32)] =
                        if bar % 2 == 0 { &[(0.0, 0.6), (1.5, 0.5), (3.0, 0.9)] } else { &[(0.5, 0.5), (2.0, 0.6), (3.5, 0.4)] };
                    for (i, (at, len)) in hits.iter().enumerate() {
                        p.chord(b + at, *len, hand, if i == 0 { 58 } else { 50 });
                    }
                }
                p.chord(12.0, 3.0, &[55, 59, 62, 66], 52);
                p.note(12.0, 3.0, 43, 56);
                p.score(1.5)
            }
            Phrase::Eighths => {
                let mut p = Page::at(120.0);
                for (bar, (low, hand)) in [
                    (36u8, [60u8, 64, 67, 74]),
                    (35, [59, 62, 67, 74]),
                    (33, [60, 64, 67, 72]),
                    (29, [57, 60, 65, 72]),
                ]
                .iter()
                .enumerate()
                {
                    let b = bar as f32 * 2.0;
                    p.note(b, 1.4, *low, 98);
                    p.note(b, 1.4, low + 12, 94);
                    p.note(b + 1.5, 0.45, low + 12, 84);
                    for i in 0..4 {
                        p.chord(b + i as f32 * 0.5, 0.42, hand, [100, 82, 94, 84][i]);
                    }
                }
                p.chord(8.0, 2.0, &[60, 64, 67, 76], 104);
                p.note(8.0, 2.0, 36, 100);
                p.note(8.0, 2.0, 48, 96);
                p.score(1.5)
            }
            Phrase::Anthem => {
                let mut p = Page::at(72.0);
                for (bar, (low, hand)) in [
                    (29u8, [60u8, 65, 69, 72]),
                    (31, [59, 62, 67, 74]),
                    (33, [60, 64, 67, 76]),
                ]
                .iter()
                .enumerate()
                {
                    let b = bar as f32 * 2.0;
                    p.pedal(b);
                    p.note(b, 1.8, *low, 92);
                    p.note(b, 1.8, low + 12, 88);
                    p.chord(b, 0.5, &hand[1..], 92);
                    for (i, key) in [hand[0], hand[1], hand[2], hand[1]].iter().enumerate().skip(1) {
                        p.note(b + i as f32 * 0.5, 0.5, *key, 78);
                    }
                }
                p.pedal(6.0);
                p.chord(6.0, 2.5, &[60, 64, 67, 72, 76], 96);
                p.note(6.0, 2.5, 36, 96);
                p.note(6.0, 2.5, 24, 90);
                p.lift(8.6);
                p.score(1.5)
            }
            Phrase::Comp => Self::comping(104.0, [84, 58, 78], 80),
            Phrase::Lean => Self::comping(112.0, [108, 68, 100], 96),
            Phrase::Hold => {
                let mut p = Page::at(76.0);
                p.chord(0.0, 3.8, &[53, 57, 60, 64, 67], 74);
                p.note(0.0, 3.8, 41, 72);
                p.chord(4.0, 3.8, &[52, 55, 59, 62, 66], 70);
                p.note(4.0, 3.8, 40, 70);
                p.score(1.5)
            }
            Phrase::Bells => {
                let mut p = Page::at(80.0);
                p.pedal(0.0);
                p.chord(0.0, 1.8, &[53, 60, 64], 52);
                for (i, key) in [76u8, 79, 84, 88, 86, 84, 79, 76].iter().enumerate() {
                    p.note(0.25 + i as f32 * 0.25, 0.4, *key, 62 + (i as u8 % 3) * 7);
                }
                p.pedal(2.5);
                p.chord(2.5, 2.4, &[52, 59, 62], 52);
                for (i, key) in [74u8, 78, 83, 86].iter().enumerate() {
                    p.note(2.75 + i as f32 * 0.25, 0.6, *key, 64 + (i as u8) * 4);
                }
                p.lift(5.2);
                p.score(2.0)
            }
            Phrase::Funk => {
                let mut p = Page::at(102.0);
                // (step, keys, velocity, length in steps)
                let bar: [(u8, &[u8], u8, f32); 15] = [
                    (0, &[40], 106, 1.4),
                    (2, &[47], 44, 0.5),
                    (3, &[62, 67], 102, 0.8),
                    (4, &[47], 40, 0.5),
                    (5, &[52], 72, 0.6),
                    (6, &[64, 69], 98, 0.9),
                    (7, &[47], 42, 0.5),
                    (8, &[40], 100, 1.2),
                    (10, &[62, 67], 104, 0.7),
                    (11, &[52], 44, 0.5),
                    (12, &[50], 84, 0.8),
                    (13, &[64, 69], 96, 0.7),
                    (14, &[55], 86, 0.7),
                    (15, &[57], 92, 0.7),
                    (15, &[47], 40, 0.5),
                ];
                for twice in 0..2 {
                    for (step, keys, vel, len) in bar {
                        let at = twice as f32 * 4.0 + f32::from(step) * 0.25;
                        p.chord(at, len * 0.25, keys, vel);
                    }
                }
                p.chord(8.0, 1.5, &[40, 52, 59, 62, 67], 104);
                p.score(1.0)
            }
            Phrase::Pulse => {
                let mut p = Page::at(92.0);
                for (bar, (low, hand)) in [(45u8, [60u8, 64, 67, 71]), (38, [60, 64, 66, 71])].iter().enumerate() {
                    let b = bar as f32 * 4.0;
                    for i in 0..8 {
                        let loud = [92, 62, 80, 66, 88, 62, 84, 74][i];
                        p.chord(b + i as f32 * 0.5, if i % 2 == 0 { 0.4 } else { 0.25 }, hand, loud);
                    }
                    p.note(b, 1.4, *low, 90);
                    p.note(b + 1.75, 0.2, *low, 70);
                    p.note(b + 2.0, 0.9, low + 12, 84);
                    p.note(b + 3.5, 0.4, low + 7, 80);
                }
                p.chord(8.0, 2.0, &[59, 62, 66, 69], 86);
                p.note(8.0, 2.0, 43, 88);
                p.score(1.0)
            }
            Phrase::Thumb => {
                let mut p = Page::at(132.0);
                for (bar, (root, fifth, hand)) in
                    [(45u8, 40u8, [55u8, 60, 64]), (50, 45, [54, 60, 64]), (43, 50, [54, 59, 62])].iter().enumerate()
                {
                    let b = bar as f32 * 4.0;
                    p.note(b, 1.8, *root, 78);
                    p.note(b + 2.0, 1.8, *fifth, 70);
                    let hits: &[f32] = if bar % 2 == 0 { &[0.0, 1.5, 3.0] } else { &[0.5, 2.0, 3.5] };
                    for at in hits {
                        p.chord(b + at, 0.8, hand, 72);
                    }
                }
                p.chord(12.0, 3.0, &[43, 54, 59, 62], 74);
                p.score(1.5)
            }
            Phrase::Picked => {
                let mut p = Page::at(80.0);
                for (bar, chord) in [[45u8, 52, 59, 60, 64], [38, 53, 57, 60, 64]].iter().enumerate() {
                    let b = bar as f32 * 2.5;
                    for (i, s) in [0usize, 1, 2, 3, 4, 3, 2, 3].iter().enumerate() {
                        let at = i as f32 * 0.25;
                        p.note(b + at, 2.4 - at, chord[*s], if i == 0 { 84 } else { 66 + (i as u8 % 2) * 8 });
                    }
                }
                p.chord(5.0, 3.0, &[36, 52, 55, 59, 64], 74);
                p.score(1.5)
            }
            Phrase::Hits => {
                let mut p = Page::at(116.0);
                p.chord(0.0, 0.4, &[53, 57, 60, 64, 67], 108);
                p.chord(0.75, 0.2, &[53, 57, 60, 64, 67], 96);
                p.chord(1.5, 1.4, &[55, 59, 62, 65, 69], 110);
                p.chord(4.0, 0.4, &[52, 55, 59, 62, 66], 108);
                p.chord(4.75, 0.2, &[52, 55, 59, 62, 66], 96);
                p.chord(5.5, 2.2, &[57, 60, 64, 67, 71], 112);
                p.score(1.0)
            }
            Phrase::Under => {
                let mut p = Page::at(84.0);
                for (i, (_, hand)) in FOUR_CHORDS.iter().enumerate() {
                    p.chord(i as f32 * 2.0, 1.85, hand, 74);
                }
                p.score(1.5)
            }
            Phrase::High => {
                let mut p = Page::at(92.0);
                p.chord(0.0, 3.8, &[65, 69, 72], 82);
                p.note(0.0, 1.9, 76, 86);
                p.note(1.95, 1.85, 79, 88);
                p.chord(4.0, 3.8, &[64, 67, 71], 82);
                p.note(4.0, 1.9, 78, 86);
                p.note(5.95, 1.85, 74, 84);
                p.score(1.5)
            }
            Phrase::Solo => {
                let mut p = Page::at(100.0);
                let line: [(f32, f32, u8, u8); 10] = [
                    (0.0, 0.55, 69, 96),
                    (0.5, 0.3, 72, 92),
                    (0.75, 0.3, 74, 94),
                    (1.0, 1.05, 76, 104),
                    (2.0, 0.55, 79, 106),
                    (2.5, 0.3, 76, 92),
                    (2.75, 0.3, 74, 90),
                    (3.0, 0.55, 72, 96),
                    (3.5, 0.55, 74, 96),
                    (4.0, 3.0, 69, 104),
                ];
                for (at, len, key, vel) in line {
                    p.note(at, len, key, vel);
                }
                p.score(1.0)
            }
            Phrase::Bass => {
                let mut p = Page::at(106.0);
                for (bar, (root, fifth)) in [(41u8, 48u8), (43, 50), (40, 47), (45, 40)].iter().enumerate() {
                    let b = bar as f32 * 2.0;
                    p.note(b, 0.7, *root, 100);
                    p.note(b + 0.75, 0.2, *root, 78);
                    p.note(b + 1.0, 0.45, *fifth, 92);
                    p.note(b + 1.5, 0.22, *root, 88);
                    p.note(b + 1.75, 0.22, root - 1, 80);
                }
                p.note(8.0, 2.0, 41, 100);
                p.score(0.8)
            }
            Phrase::Slap => {
                let mut p = Page::at(108.0);
                for (bar, root) in [41u8, 43, 40, 45].iter().enumerate() {
                    let b = bar as f32 * 2.0;
                    p.note(b, 0.3, *root, 104);
                    p.note(b + 0.5, 0.15, root + 12, 116);
                    p.note(b + 0.75, 0.15, *root, 74);
                    p.note(b + 1.0, 0.2, *root, 98);
                    p.note(b + 1.25, 0.12, root + 12, 112);
                    p.note(b + 1.75, 0.15, root + 10, 104);
                }
                p.note(8.0, 1.0, 41, 104);
                p.score(0.8)
            }
            Phrase::Double => {
                let mut p = Page::at(112.0);
                let bar = [69u8, 0, 72, 74, 0, 76, 74, 0, 72, 0, 69, 67, 0, 69, 0, 64];
                for twice in 0..2 {
                    for (i, key) in bar.iter().enumerate().filter(|(_, k)| **k > 0) {
                        p.note(twice as f32 * 4.0 + i as f32 * 0.25, 0.18, *key, if i % 4 == 0 { 102 } else { 86 });
                    }
                }
                p.note(8.0, 0.5, 69, 100);
                p.score(1.2)
            }
            Phrase::Verse => {
                let mut p = Page::at(92.0);
                p.strum(0.0, 1.4, &[41, 48, 57, 60, 64, 67], 88, true);
                p.strum(1.5, 0.45, &[41, 48, 57, 60, 64, 67], 82, false);
                p.strum(2.0, 1.4, &[43, 53, 59, 64, 69], 92, true);
                for (i, key) in [67u8, 69, 72, 74].iter().enumerate() {
                    p.note(3.5 + i as f32 * 0.25, 0.3, *key, 84 + i as u8 * 4);
                }
                p.note(4.5, 1.4, 71, 96);
                p.note(4.51, 1.4, 76, 90);
                p.strum(6.0, 2.6, &[40, 47, 55, 59, 62, 66], 86, true);
                p.score(1.2)
            }
            Phrase::Chop => {
                let mut p = Page::at(104.0);
                // One bar of sixteenths: struck, killed or missed.
                let bar = [2u8, 1, 1, 2, 0, 1, 2, 1, 0, 2, 1, 2, 1, 1, 2, 0];
                let hands: [&[u8]; 2] = [&[60, 64, 67, 74], &[59, 65, 69, 74]];
                for (b, hand) in hands.iter().chain(&hands[..1]).enumerate() {
                    for (i, how) in bar.iter().enumerate().filter(|(i, how)| **how > 0 && (b < 2 || *i < 7)) {
                        let at = b as f32 * 4.0 + i as f32 * 0.25;
                        if *how == 2 {
                            p.strum(at, 0.19, hand, if i % 4 == 0 { 108 } else { 100 }, i % 2 == 0);
                        } else {
                            p.strum(at, 0.03, hand, 60, i % 2 == 0);
                        }
                    }
                }
                p.score(1.2)
            }
            Phrase::Rolling => {
                let mut p = Page::at(84.0);
                for (bar, chord) in [[45u8, 52, 59, 64, 71], [41, 48, 57, 64, 67]].iter().enumerate() {
                    let b = bar as f32 * 4.0;
                    for (i, s) in [0usize, 1, 2, 3, 4, 3, 2, 3, 1, 2, 3, 4, 3, 2, 4, 3].iter().enumerate() {
                        let at = i as f32 * 0.25;
                        // Each string rings until it is picked again.
                        let next = (i + 1..16).find(|j| {
                            [0usize, 1, 2, 3, 4, 3, 2, 3, 1, 2, 3, 4, 3, 2, 4, 3][*j] == *s
                        });
                        let len = next.map_or(4.0 - at, |j| (j - i) as f32 * 0.25);
                        p.note(b + at, len, chord[*s], if i % 4 == 0 { 92 } else { 78 });
                    }
                }
                p.strum(8.0, 2.4, &[43, 50, 57, 62, 66], 84, true);
                p.score(1.2)
            }
            Phrase::Box => {
                let mut p = Page::at(96.0);
                let bars: [(&[u8], [(f32, f32, u8); 4]); 3] = [
                    (&[50, 53, 60], [(0.0, 0.9, 65), (1.0, 0.45, 67), (1.5, 0.45, 69), (2.0, 1.8, 72)]),
                    (&[43, 53, 59], [(0.0, 0.9, 71), (1.0, 0.45, 69), (1.5, 0.45, 67), (2.0, 1.8, 64)]),
                    (&[48, 52, 59], [(0.0, 1.4, 67), (1.5, 0.45, 64), (2.0, 0.0, 0), (2.0, 0.0, 0)]),
                ];
                for (bar, (shell, line)) in bars.iter().enumerate() {
                    let b = bar as f32 * 4.0;
                    p.chord(b, 1.6, shell, 76);
                    p.chord(b + 2.5, 0.8, shell, 66);
                    for (at, len, key) in line.iter().filter(|n| n.2 > 0) {
                        p.note(b + at + 0.03, *len, *key, 88);
                    }
                }
                p.score(1.4)
            }
            Phrase::Brush => {
                let mut p = Page::at(112.0);
                for (bar, (low, fifth, hand)) in
                    [(43u8, 50u8, [55u8, 59, 62, 67]), (48, 43, [55, 60, 64, 67]), (50, 45, [57, 62, 66, 69])]
                        .iter()
                        .enumerate()
                {
                    let b = bar as f32 * 4.0;
                    p.note(b, 1.1, *low, 106);
                    p.strum(b + 1.0, 0.7, hand, 96, true);
                    p.strum(b + 1.5, 0.45, hand, 92, false);
                    p.note(b + 2.0, 1.1, *fifth, 102);
                    p.strum(b + 2.5, 0.45, hand, 90, false);
                    p.strum(b + 3.0, 0.7, hand, 98, true);
                    p.strum(b + 3.5, 0.45, hand, 92, false);
                }
                p.strum(12.0, 2.4, &[43, 50, 55, 59, 62, 67], 104, true);
                p.score(1.0)
            }
            Phrase::Pairs => {
                let mut p = Page::at(70.0);
                for (at, len, a, b) in
                    [(0.0, 1.9, 62u8, 67u8), (2.0, 0.9, 64, 69), (3.0, 1.9, 67, 71), (5.0, 0.9, 64, 67), (6.0, 3.0, 62, 66)]
                {
                    p.note(at, len, a, 94);
                    p.note(at + 0.02, len, b, 98);
                }
                p.score(1.6)
            }
            Phrase::Stand => {
                let mut p = Page::at(100.0);
                for (at, len, keys, down) in [
                    (0.0, 1.9, [45u8, 52, 57, 61, 64], true),
                    (2.0, 0.9, [45, 52, 57, 61, 64], true),
                    (3.0, 0.45, [43, 50, 55, 59, 62], true),
                    (3.5, 0.45, [43, 50, 55, 59, 62], false),
                    (4.0, 1.9, [50, 57, 62, 66, 69], true),
                    (6.0, 0.9, [50, 57, 62, 66, 69], false),
                    (7.0, 0.9, [40, 47, 52, 56, 59], true),
                    (8.0, 2.8, [45, 52, 57, 61, 64], true),
                ] {
                    p.strum(at, len, &keys, 104, down);
                }
                p.score(1.2)
            }
            Phrase::Riff => {
                let mut p = Page::at(96.0);
                // (step, how many steps it lasts, its fret on the low string
                // and whether the two strings over it are struck as well)
                let bar: [(u8, f32, u8, bool); 11] = [
                    (0, 1.6, 40, true),
                    (2, 0.5, 40, false),
                    (3, 0.5, 40, false),
                    (4, 1.4, 43, true),
                    (6, 0.5, 40, false),
                    (7, 0.5, 40, false),
                    (8, 1.4, 45, true),
                    (10, 0.5, 40, false),
                    (11, 0.8, 46, false),
                    (12, 1.4, 45, true),
                    (14, 1.6, 43, true),
                ];
                for twice in 0..2u8 {
                    for (step, long, low, fifth) in bar {
                        let at = f32::from(twice) * 4.0 + f32::from(step) * 0.25;
                        if fifth {
                            p.strum(at, long * 0.25, &[low, low + 7, low + 12], 108, true);
                        } else {
                            p.note(at, long * 0.25, low, 92);
                        }
                    }
                }
                p.strum(8.0, 2.6, &[40, 47, 52], 110, true);
                p.score(1.2)
            }
            Phrase::Swell => {
                let mut p = Page::at(SWELL_BPM);
                for (bar, keys) in [[45u8, 52, 59, 64, 67], [41, 52, 57, 60, 67]].iter().enumerate() {
                    p.strum(bar as f32 * 4.0, 3.9, keys, 90, true);
                }
                p.score(1.6)
            }
        }
    }

    /// Two beats on each of [`FOUR_CHORDS`], struck on one, ghosted on its
    /// last sixteenth and pushed on the and of two; then the first held.
    fn comping(bpm: f32, touch: [u8; 3], bass: u8) -> Score {
        let mut p = Page::at(bpm);
        for (i, (low, hand)) in FOUR_CHORDS.iter().enumerate() {
            let b = i as f32 * 2.0;
            p.chord(b, 0.6, hand, touch[0]);
            p.chord(b + 0.75, 0.2, hand, touch[1]);
            p.chord(b + 1.5, 0.42, hand, touch[2]);
            p.note(b, 0.65, *low, bass);
            p.note(b + 0.75, 0.2, *low, bass - 18);
            p.note(b + 1.75, 0.2, low + 7, bass - 8);
        }
        p.chord(8.0, 2.2, &FOUR_CHORDS[0].1, touch[0]);
        p.note(8.0, 2.2, 41, bass);
        p.score(1.2)
    }
}

/// **The part each factory preset was made for**, by its name: the Keys' and
/// the Analog's. Beside the phrases and not in the presets' own tables, which
/// the app compiles and this it does not; the presets' tests hold the lists
/// to each other.
pub const KEYS_PARTS: [(&str, Phrase); 30] = [
    ("Bright Avenue", Phrase::Bells),
    ("Basement Session", Phrase::Lean),
    ("Glass Terrace", Phrase::Bells),
    ("Last Set", Phrase::Ballad),
    ("Quick Hands", Phrase::Lean),
    ("Paper Lantern", Phrase::Hold),
    ("Night Harbour", Phrase::Hold),
    ("Motorway at Dusk", Phrase::Comp),
    ("Velvet Booth", Phrase::Hold),
    ("House Band", Phrase::Lean),
    ("Sunday Veranda", Phrase::Bossa),
    ("Evening Rain", Phrase::Ballad),
    ("Dry Room", Phrase::Eighths),
    ("Corner Piano", Phrase::Bossa),
    ("Front Row", Phrase::Eighths),
    ("Hotel Ballroom", Phrase::Ballad),
    ("Far Balcony", Phrase::Ballad),
    ("Tight Alley", Phrase::Funk),
    ("Neon Stairs", Phrase::Funk),
    ("Loose Talk", Phrase::Funk),
    ("Half Open", Phrase::Funk),
    ("Practice Room", Phrase::Pulse),
    ("Loading Dock", Phrase::Pulse),
    ("Low Lamp", Phrase::Hold),
    ("Gravel Lot", Phrase::Pulse),
    ("Upper Tier", Phrase::Anthem),
    ("Chrome Rail", Phrase::Comp),
    ("Slow Ferry", Phrase::Ballad),
    ("Kitchen Table", Phrase::Thumb),
    ("Open Courtyard", Phrase::Picked),
];

/// See [`KEYS_PARTS`].
pub const ANALOG_PARTS: [(&str, Phrase); 37] = [
    ("First Lead", Phrase::Solo),
    ("Sync Lead", Phrase::Solo),
    ("Whistle", Phrase::Solo),
    ("Fat Unison", Phrase::Solo),
    ("Pulse Lead", Phrase::Solo),
    ("Model Bass", Phrase::Bass),
    ("Pedal Bass", Phrase::Bass),
    ("Pluck Bass", Phrase::Bass),
    ("Sub Bass", Phrase::Bass),
    ("Acid Bass", Phrase::Bass),
    ("Poly Brass", Phrase::Hits),
    ("Brass Stab", Phrase::Hits),
    ("SEM Brass", Phrase::Under),
    ("Warm Pad", Phrase::Hold),
    ("Glass Pad", Phrase::Hold),
    ("Dark Pad", Phrase::Hold),
    ("Hollow Pad", Phrase::Hold),
    ("Pluck", Phrase::Double),
    ("Harp", Phrase::Bells),
    ("Clav Pluck", Phrase::Funk),
    ("Strings", Phrase::Hold),
    ("Ensemble Strings", Phrase::High),
    ("Arp Pluck", Phrase::Hold),
    ("Arp Bass Line", Phrase::Hold),
    ("Skyline Brass", Phrase::Hits),
    ("Velvet Brass", Phrase::Under),
    ("Rooftop Strings", Phrase::High),
    ("Slow Dusk Pad", Phrase::Hold),
    ("Sea Air Pad", Phrase::Hold),
    ("Coast Road Lead", Phrase::Solo),
    ("Breath Lead", Phrase::Solo),
    ("Paper Flute", Phrase::Solo),
    ("Round Bass", Phrase::Bass),
    ("Thumb Bass", Phrase::Slap),
    ("Poolside Bell", Phrase::Bells),
    ("Soft Mallet", Phrase::Double),
    ("Muted Double", Phrase::Double),
];

/// See [`KEYS_PARTS`]: the amp's, each with the pickup it is played on.
pub const AMP_PARTS: [(&str, Phrase, Pickup); 40] = [
    ("Front Door", Phrase::Solo, Pickup::Neck),
    ("Room Twelve", Phrase::Verse, Pickup::Neck),
    ("Morning Downbeat", Phrase::Rolling, Pickup::Bridge),
    ("Seventeenth Floor", Phrase::Rolling, Pickup::Neck),
    ("Ticket Gate", Phrase::Chop, Pickup::Bridge),
    ("Parking Level Two", Phrase::Double, Pickup::Bridge),
    ("Saturday Market", Phrase::Thumb, Pickup::Bridge),
    ("Afternoon Shade", Phrase::Thumb, Pickup::Neck),
    ("Downstairs Bar", Phrase::Box, Pickup::Neck),
    ("Ceiling Fan", Phrase::Hold, Pickup::Neck),
    ("Cabin Lights", Phrase::Hold, Pickup::Bridge),
    ("Outer Loop", Phrase::Double, Pickup::Neck),
    ("Arcade Floor", Phrase::Funk, Pickup::Bridge),
    ("Dry Lake", Phrase::Pairs, Pickup::Neck),
    ("Gravel Turnout", Phrase::Brush, Pickup::Bridge),
    ("Hillside Drive", Phrase::Solo, Pickup::Neck),
    ("Long Shadows", Phrase::Solo, Pickup::Bridge),
    ("Standing Room", Phrase::Stand, Pickup::Bridge),
    ("Drafting Room", Phrase::Chop, Pickup::Bridge),
    ("Both Ends of the Sofa", Phrase::Brush, Pickup::Neck),
    ("Quarry Gate", Phrase::Riff, Pickup::Bridge),
    ("Heat off the Road", Phrase::Stand, Pickup::Bridge),
    ("Upstairs Window", Phrase::Solo, Pickup::Bridge),
    ("Airing Cupboard", Phrase::Under, Pickup::Neck),
    ("Motel Pool in October", Phrase::Pairs, Pickup::Bridge),
    ("Net Curtains", Phrase::Comp, Pickup::Neck),
    ("Lighthouse Road", Phrase::Hold, Pickup::Neck),
    ("Empty Planetarium", Phrase::Swell, Pickup::Neck),
    ("Slow Thaw", Phrase::Hold, Pickup::Bridge),
    ("Across the Reservoir", Phrase::Solo, Pickup::Neck),
    ("Poplars in the Wind", Phrase::Rolling, Pickup::Neck),
    ("Passing Carriages", Phrase::Double, Pickup::Neck),
    ("Fairground in the Rain", Phrase::Under, Pickup::Bridge),
    ("Houseboat Lounge", Phrase::Picked, Pickup::Neck),
    ("Rope Bridge", Phrase::Rolling, Pickup::Neck),
    ("Storm Behind Glass", Phrase::Stand, Pickup::Neck),
    ("Radio in the Shed", Phrase::Double, Pickup::Neck),
    ("Coin Down a Well", Phrase::Hits, Pickup::Bridge),
    ("Level Crossing", Phrase::Hold, Pickup::Bridge),
    ("Boiler House", Phrase::Double, Pickup::Bridge),
];

/// **The part every preset of one Keys sound is compared on**, by the
/// sound's place in the list. Two sounds are told apart, and balanced, on
/// the same notes.
pub const KEYS_COMMON: [Phrase; 10] = [
    Phrase::Ballad,
    Phrase::Comp,
    Phrase::Ballad,
    Phrase::Comp,
    Phrase::Funk,
    Phrase::Funk,
    Phrase::Pulse,
    Phrase::Pulse,
    Phrase::Anthem,
    Phrase::Thumb,
];

pub fn part(parts: &[(&str, Phrase)], name: &str) -> Option<Phrase> {
    parts.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// One key held for `secs`, struck at `vel`: for the numbers a phrase hides.
pub fn held(key: u8, vel: u8, secs: f32) -> Score {
    Score { events: vec![(0.0, Ev::On(key, vel)), (secs, Ev::Off(key))], tail: 0.5 }
}

// ── what a render is read for ───────────────────────────────────────────────

pub fn db(v: f32) -> f32 {
    20.0 * v.max(1e-9).log10()
}

pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
}

/// How loud a stereo render seems, integrated, in LUFS.
pub fn loudness(stereo: &[f32]) -> f32 {
    let mut m = crate::loudness::Loudness::new(RATE);
    for f in stereo.chunks_exact(2) {
        m.push(f[0], f[1]);
    }
    m.read().2
}

pub fn mono(stereo: &[f32]) -> Vec<f32> {
    stereo.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])).collect()
}

const WINDOW: usize = 4096;
const HOP: usize = 2048;

/// In place, over [`WINDOW`] points; `turn` holds the half circle's sines
/// and cosines.
fn fft(re: &mut [f64], im: &mut [f64], turn: &[(f64, f64)]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = turn[k * (n / len)];
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
            }
        }
        len <<= 1;
    }
}

/// Power per bin, a frame every 43 ms, through a Hann window.
fn frames(x: &[f32]) -> Vec<Vec<f64>> {
    let step = std::f64::consts::TAU / WINDOW as f64;
    let turn: Vec<(f64, f64)> = (0..WINDOW / 2).map(|k| (-step * k as f64).sin_cos()).collect();
    let hann: Vec<f64> = (0..WINDOW).map(|i| 0.5 - 0.5 * (step * i as f64).cos()).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at + WINDOW <= x.len() {
        let mut re: Vec<f64> = (0..WINDOW).map(|i| f64::from(x[at + i]) * hann[i]).collect();
        let mut im = vec![0.0; WINDOW];
        fft(&mut re, &mut im, &turn);
        out.push((0..WINDOW / 2).map(|i| re[i] * re[i] + im[i] * im[i]).collect());
        at += HOP;
    }
    out
}

/// **Where the weight of a sound sits**, Hz: the centroid of its spectrum's
/// AMPLITUDE over the whole phrase. By power it barely moves, the
/// fundamental carries so much of it (`docs/KEYS.md`, "Measure, do not
/// opine"); by amplitude the upper partials count for what they are heard
/// as.
pub fn centroid(x: &[f32]) -> f32 {
    let (mut num, mut den) = (0.0, 0.0);
    for f in frames(x) {
        for (i, p) in f.iter().enumerate().skip(2) {
            let a = p.sqrt();
            num += a * i as f64;
            den += a;
        }
    }
    (num / f64::max(den, 1e-12) * f64::from(RATE) / WINDOW as f64) as f32
}

/// The share of the power over 2 kHz, in dB: where glass and bark are.
pub fn top_share(x: &[f32]) -> f32 {
    let cut = (2_000.0 / RATE * WINDOW as f32) as usize;
    let (mut all, mut top) = (0.0, 0.0);
    for f in frames(x) {
        all += f.iter().skip(2).sum::<f64>();
        top += f.iter().skip(cut).sum::<f64>();
    }
    (10.0 * f64::max(top / f64::max(all, 1e-30), 1e-12).log10()) as f32
}

/// **Growl**: the power in a note's second to eighth harmonics against its
/// first, dB, over the first half second. A pickup leaned on makes them.
pub fn growl_db(x: &[f32], hz: f32) -> f32 {
    let x = &x[..x.len().min((0.5 * RATE) as usize)];
    let at = |f: f32| {
        let (mut re, mut im) = (0.0_f64, 0.0_f64);
        for (i, v) in x.iter().enumerate() {
            let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
            let (s, c) = (std::f64::consts::TAU * f64::from(f) * i as f64 / f64::from(RATE)).sin_cos();
            re += f64::from(*v) * hann * c;
            im += f64::from(*v) * hann * s;
        }
        re * re + im * im
    };
    let over: f64 = (2..=8).map(|n| at(hz * n as f32)).sum();
    (10.0 * (over / f64::max(at(hz), 1e-30)).log10()) as f32
}

/// RMS every 5 ms, over 10.
fn envelope(x: &[f32]) -> Vec<f32> {
    let hop = (0.005 * RATE) as usize;
    (0..x.len().saturating_sub(2 * hop) / hop)
        .map(|i| {
            let w = &x[i * hop..(i + 2) * hop];
            (w.iter().map(|v| v * v).sum::<f32>() / w.len() as f32).sqrt()
        })
        .collect()
}

/// How long a held note takes to speak, ms: until it first stands within 3 dB
/// of the loudest it is in its first second. Within 3 dB and not at the top,
/// because two oscillators a few cents apart go on beating toward a crest
/// that is not the attack.
pub fn attack_ms(x: &[f32]) -> f32 {
    let e = envelope(x);
    let top = peak(&e[..e.len().min(200)]);
    e.iter().position(|v| *v >= 0.707 * top).map_or(0.0, |i| i as f32 * 5.0)
}

/// How far a held note has fallen `secs` after it spoke, dB: the loudest of
/// the quarter second round that place against the loudest of the first, so
/// neither a throb's trough nor a beat's reads as a decay.
pub fn fall_db(x: &[f32], secs: f32) -> f32 {
    let e = envelope(x);
    let spoke = (attack_ms(x) / 5.0) as usize;
    let around = |at: usize| peak(&e[at.saturating_sub(25).min(e.len())..(at + 25).min(e.len())]);
    db(around(spoke + (secs / 0.005) as usize)) - db(around(spoke))
}

/// **How far one channel of a held note swings by itself**, dB from trough
/// to crest, once the note's own fall is taken out as a straight line in dB:
/// a tremolo or a slow beat, and nothing at all for a note that only decays.
pub fn throb_db(channel: &[f32]) -> f32 {
    let e: Vec<f32> = envelope(channel).iter().map(|v| db(*v)).collect();
    let (a, b) = ((0.5 / 0.005) as usize, (2.5 / 0.005) as usize);
    let Some(w) = e.get(a..b) else { return 0.0 };
    // 25 ms means, so the waveform's own ripple is not the throb.
    let s: Vec<f32> = w.windows(5).map(|v| v.iter().sum::<f32>() / 5.0).collect();
    let n = s.len() as f32;
    let (mx, my) = ((n - 1.0) / 2.0, s.iter().sum::<f32>() / n);
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, v) in s.iter().enumerate() {
        sxy += (i as f32 - mx) * (v - my);
        sxx += (i as f32 - mx) * (i as f32 - mx);
    }
    let slope = sxy / sxx;
    let mut flat: Vec<f32> = s.iter().enumerate().map(|(i, v)| v - my - slope * (i as f32 - mx)).collect();
    flat.sort_by(f32::total_cmp);
    flat[flat.len() * 95 / 100] - flat[flat.len() * 5 / 100]
}

/// **A render as an ear might file it**: third-octave bands from 50 Hz to
/// 12 kHz every 43 ms, in dB against the render's own loudness, each channel
/// on its own, because a throb between two speakers is not there in their
/// sum. Taken once and compared as often as it is needed.
pub struct Picture(pub Vec<[f32; 25]>);

pub fn picture(stereo: &[f32]) -> Picture {
    let lufs = loudness(stereo);
    let bin = |hz: f32| (hz / RATE * WINDOW as f32).round() as usize;
    let bands: [(usize, usize); 25] = std::array::from_fn(|i| {
        let mid = 50.0 * 2.0_f32.powf(i as f32 / 3.0);
        (bin(mid * 0.891), bin(mid * 1.122).min(WINDOW / 2 - 1))
    });
    let mut out = Vec::new();
    for ch in 0..2 {
        let side: Vec<f32> = stereo.chunks_exact(2).map(|f| f[ch]).collect();
        for f in frames(&side) {
            out.push(bands.map(|(lo, hi)| {
                let p: f64 = f[lo..=hi].iter().sum();
                (10.0 * p.max(1e-20).log10()) as f32 - lufs
            }));
        }
    }
    Picture(out)
}

/// **How far apart two renders of one phrase are**, dB, their loudness
/// matched: the RMS difference over the cells of their pictures that either
/// has within 50 dB of its loudest. Tone, decay and motion all count, level
/// alone does not. An ear tells one band moved by about 1 dB, so two sounds
/// more than two apart by this over a whole phrase are two sounds.
pub fn apart_db(a: &Picture, b: &Picture) -> f32 {
    let top = a.0.iter().chain(&b.0).flatten().fold(f32::MIN, |m, v| m.max(*v));
    let floor = top - 50.0;
    let (mut sum, mut n) = (0.0_f64, 0usize);
    for (va, vb) in a.0.iter().flatten().zip(b.0.iter().flatten()) {
        if va.max(*vb) > floor {
            sum += f64::from(va.max(floor) - vb.max(floor)).powi(2);
            n += 1;
        }
    }
    (sum / n.max(1) as f64).sqrt() as f32
}

// ── a guitar to put through an amp ──────────────────────────────────────────

/// Where the pickup is. The one by the neck hears the string where it swings
/// widest and is round; the one by the bridge hears it where only the upper
/// partials move and is thin and bright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pickup {
    Neck,
    Bridge,
}

/// One string sounding: a loop a period long, a little of its top lost and a
/// little of its level each time round, and the pickup reading it in two
/// places a fixed distance apart, which is what a place along a string is.
struct Plucked {
    key: u8,
    line: Vec<f32>,
    at: usize,
    /// The part of a sample the loop's length leaves over, as an allpass.
    tune: f32,
    tuned: [f32; 2],
    last: f32,
    keep: f32,
    /// How far back the second place is, samples.
    back: f32,
    lifted: bool,
}

/// How much of each sample is the one before it, going round: how fast the
/// top goes. A second for 3 kHz on a high string, five on a low one.
const STRING_LOSS: f32 = 0.2;

impl Plucked {
    fn new(key: u8, vel: u8, pickup: Pickup) -> Self {
        let hz = 440.0 * 2.0_f32.powf((f32::from(key) - 69.0) / 12.0);
        let period = RATE / hz;
        // The loop's own filter holds a sample back by its loss.
        let n = (period - STRING_LOSS - 0.3).floor();
        let over = period - STRING_LOSS - n;
        let len = n as usize;
        // Pulled aside a seventh of the way along and let go: the string's
        // speed is a pulse that wide. A soft touch rounds its corners off.
        let (pick, hard) = (0.14_f32, f32::from(vel) / 127.0);
        let mut line: Vec<f32> =
            (0..len).map(|i| if (i as f32) < pick * n { 1.0 - pick } else { -pick }).collect();
        let round = 0.25 + 0.6 * hard;
        let mut y = 0.0;
        for _ in 0..2 {
            for v in &mut line {
                y += round * (*v - y);
                *v = y;
            }
        }
        let loud = hard.powf(1.5);
        line.iter_mut().for_each(|v| *v *= loud);
        // The string it is on and the fret, which is how much of the open
        // string is left for the pickup to stand under.
        let open = [40u8, 45, 50, 55, 59, 64].iter().rev().find(|o| **o <= key).copied().unwrap_or(key);
        let along = match pickup {
            Pickup::Neck => 0.23,
            Pickup::Bridge => 0.07,
        } * 2.0_f32.powf(f32::from(key - open) / 12.0);
        // Seven seconds to silence on the lowest string, three on a high one.
        let ring = 7.0 * (82.4 / hz).powf(0.4);
        Plucked {
            key,
            line,
            at: 0,
            tune: (1.0 - over) / (1.0 + over),
            tuned: [0.0; 2],
            last: 0.0,
            keep: 10.0_f32.powf(-3.0 / (ring * hz)),
            back: along.min(0.45) * period,
            lifted: false,
        }
    }

    /// A finger laid on it: gone in a tenth of a second.
    fn lift(&mut self) {
        if !self.lifted {
            self.lifted = true;
            self.keep *= 10.0_f32.powf(-3.0 * self.line.len() as f32 / (0.1 * RATE));
        }
    }

    fn next(&mut self) -> f32 {
        let n = self.line.len();
        let x = self.line[self.at];
        // The other place, between two samples of the loop.
        let far = self.at as f32 + n as f32 - self.back;
        let (i, part) = (far as usize, far.fract());
        let late = self.line[i % n] * (1.0 - part) + self.line[(i + 1) % n] * part;
        let lost = (x * (1.0 - STRING_LOSS) + self.last * STRING_LOSS) * self.keep;
        self.last = x;
        let y = self.tune * (lost - self.tuned[1]) + self.tuned[0];
        self.tuned = [lost, y];
        self.line[self.at] = y;
        self.at = (self.at + 1) % n;
        x - late
    }
}

/// How loud every phrase on the guitar is, LUFS: a guitar straight into an
/// interface with its gain set by the part, firm strums peaking near -4 dBFS,
/// which is what the amp's own levels are written for (`units::amp`, "Levels,
/// on purpose").
const GUITAR_LUFS: f32 = -18.0;

/// **A phrase on a plain electric guitar, straight in**: the same signal on
/// both sides, as a mono track hands an insert.
pub fn guitar(phrase: Phrase, pickup: Pickup) -> Vec<f32> {
    let mut out = plucked(&phrase.score(), pickup, GUITAR_LUFS);
    if phrase == Phrase::Swell {
        // The little finger on the guitar's volume: shut for each chord's
        // pick, and round to full over a second and a quarter behind it.
        let bar = (4.0 * 60.0 / SWELL_BPM * RATE) as usize;
        let open = |i: usize| {
            let since = if i < 2 * bar { i % bar } else { i - bar };
            let up = (since as f32 / (1.25 * RATE)).min(1.0);
            let shut = if i < bar { ((bar - i % bar) as f32 / (0.03 * RATE)).min(1.0) } else { 1.0 };
            up * up * (3.0 - 2.0 * up) * shut
        };
        out.chunks_exact_mut(2).enumerate().for_each(|(i, f)| f.iter_mut().for_each(|v| *v *= open(i)));
        let gain = 10.0_f32.powf((GUITAR_LUFS - loudness(&out)) / 20.0);
        out.iter_mut().for_each(|v| *v *= gain);
    }
    out
}

/// The pace of [`Phrase::Swell`], whose bars [`guitar`] has to find again.
const SWELL_BPM: f32 = 66.0;

/// **A guitar tuned down a fourth and played hard on its low strings**,
/// straight in: the same player on [`Phrase::Bass`], and 3.7 dB louder than
/// the rest.
///
/// It stands in for a real take, which has most of its power under 200 Hz and
/// is not kept here. Amp presets that were level on [`guitar`]'s parts lay
/// 9 dB apart on that take, and of a hundred and ten plain parts tried this
/// one says so best: each of the first seventeen stands against the others as it
/// does on the take, to 0.6 dB RMS.
pub fn low_guitar() -> Vec<f32> {
    let mut score = Phrase::Bass.score();
    for (_, ev) in &mut score.events {
        if let Ev::On(key, _) | Ev::Off(key) = ev {
            *key -= 5;
        }
    }
    plucked(&score, Pickup::Neck, GUITAR_LUFS + 3.7)
}

/// **A bass guitar straight in**, on [`Phrase::Bass`] an octave down: the
/// same strings, as long as a bass has them, over its neck pickup.
pub fn bass_guitar() -> Vec<f32> {
    let mut score = Phrase::Bass.score();
    for (_, ev) in &mut score.events {
        if let Ev::On(key, _) | Ev::Off(key) = ev {
            *key -= 12;
        }
    }
    plucked(&score, Pickup::Neck, GUITAR_LUFS)
}

/// A score on the plucked strings, through one pickup, brought to `lufs`.
fn plucked(score: &Score, pickup: Pickup, lufs: f32) -> Vec<f32> {
    let mut strings: Vec<Plucked> = Vec::new();
    // The coil and its cable: a resonance, and nothing over it.
    let (hz, q) = match pickup {
        Pickup::Neck => (3_000.0, 0.9),
        Pickup::Bridge => (4_200.0, 1.3),
    };
    let g = (std::f32::consts::PI * hz / RATE).tan();
    let k = 1.0 / q;
    let a = 1.0 / (1.0 + g * (g + k));
    let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
    let mut out = score.render(|events, block| {
        let mut due = events.iter().peekable();
        for (f, out) in block.chunks_exact_mut(2).enumerate() {
            while let Some((_, ev)) = due.next_if(|(at, _)| *at == f) {
                match *ev {
                    Ev::On(key, vel) => {
                        strings.retain(|s| s.key != key);
                        strings.push(Plucked::new(key, vel, pickup));
                    }
                    Ev::Off(key) => strings.iter_mut().filter(|s| s.key == key).for_each(Plucked::lift),
                    // A guitar has none.
                    Ev::Pedal(_) => {}
                }
            }
            let x = strings.iter_mut().map(Plucked::next).sum::<f32>() * 0.2;
            let v1 = a * (s1 + g * (x - s2));
            let v2 = s2 + g * v1;
            (s1, s2) = (2.0 * v1 - s1, 2.0 * v2 - s2);
            out.fill(v2);
        }
    });
    let gain = 10.0_f32.powf((lufs - loudness(&out)) / 20.0);
    out.iter_mut().for_each(|v| *v *= gain);
    out
}

/// The highest a render reaches between its samples as well as on them, four
/// times as finely: what a converter would have to make.
pub fn true_peak(stereo: &[f32]) -> f32 {
    const REACH: isize = 12;
    let mut top = peak(stereo);
    let near = top * 0.7;
    // The three places between two samples, through a windowed sinc.
    let taps: Vec<Vec<f32>> = (1..4)
        .map(|k| {
            let part = k as f32 / 4.0;
            (1 - REACH..=REACH)
                .map(|j| {
                    let t = part - j as f32;
                    let win = 0.5 + 0.5 * (std::f32::consts::PI * t / REACH as f32).cos();
                    (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t) * win
                })
                .collect()
        })
        .collect();
    for ch in 0..2 {
        let x: Vec<f32> = stereo.chunks_exact(2).map(|f| f[ch]).collect();
        for at in REACH as usize..x.len().saturating_sub(REACH as usize + 1) {
            // Nothing between two small samples is a peak.
            if x[at].abs().max(x[at + 1].abs()) < near {
                continue;
            }
            let from = at + 1 - REACH as usize;
            for t in &taps {
                let y: f32 = t.iter().zip(&x[from..]).map(|(a, b)| a * b).sum();
                top = top.max(y.abs());
            }
        }
    }
    top
}

/// Four notes of a chord as steady tones, an A with its fifth, third and
/// octave, half a second to settle and a second to read. As strong together
/// as a firm strum of [`guitar`] is in its first quarter second.
const CHORD_HZ: [f32; 4] = [110.0, 165.0, 277.0, 440.0];

pub fn still_chord() -> Vec<f32> {
    let level = 0.115;
    (0..(1.5 * RATE) as usize)
        .flat_map(|i| {
            let t = i as f32 / RATE;
            let v: f32 = CHORD_HZ.iter().map(|hz| level * (std::f32::consts::TAU * hz * t).sin()).sum();
            [v, v]
        })
        .collect()
}

/// **How much of a chord comes back as notes nobody played**, a share of the
/// chord's own: everything in the last second of a render of
/// [`still_chord`] that is not one of its four notes. A clean amp adds a
/// few in a hundred, and one that is breaking up adds a fifth and more.
pub fn stray(stereo: &[f32]) -> f32 {
    let x = mono(stereo);
    let x = &x[x.len() - RATE as usize..];
    let mean = x.iter().sum::<f32>() / RATE;
    let all: f64 = x.iter().map(|v| f64::from(v - mean).powi(2)).sum();
    let played: f64 = CHORD_HZ
        .iter()
        .map(|hz| {
            let (mut re, mut im) = (0.0_f64, 0.0_f64);
            for (i, v) in x.iter().enumerate() {
                let (s, c) = (std::f64::consts::TAU * f64::from(*hz) * i as f64 / f64::from(RATE)).sin_cos();
                re += f64::from(v - mean) * c;
                im += f64::from(v - mean) * s;
            }
            2.0 * (re * re + im * im) / f64::from(RATE)
        })
        .sum();
    ((all - played).max(0.0) / played.max(1e-30)).sqrt() as f32
}

// ── a drummer ───────────────────────────────────────────────────────────────

/// The tempo of [`drums`], and of [`Phrase::Comp`] that goes with it.
pub const DRUMS_BPM: f32 = 104.0;

/// **Two bars and a stop on a drum kit in a room**, stereo: a bass drum, a
/// snare with two ghost strokes, a hat in eighths that opens once, and the
/// room behind them. Sharp fronts and a body under them, which is what a
/// compressor, a tape and a crusher are told apart by.
///
/// Worked out and not recorded: a falling tone with a knock on it, two skin
/// tones under a burst of noise, and noise over 7 kHz.
pub fn drums() -> Vec<f32> {
    let beat = 60.0 / DRUMS_BPM;
    let frames = ((8.0 * beat + 1.6) * RATE) as usize;
    let mut seed = 0x02F6_E2B1_u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let mut close = vec![[0.0_f32; 2]; frames];
    // `voice` is handed the seconds since the stroke.
    let mut hit = |at: f32, level: f32, pan: f32, secs: f32, voice: &mut dyn FnMut(f32) -> f32| {
        let from = (at * beat * RATE) as usize;
        for i in 0..(secs * RATE) as usize {
            let Some(f) = close.get_mut(from + i) else { break };
            let v = level * voice(i as f32 / RATE);
            f[0] += v * (1.0 - pan.max(0.0));
            f[1] += v * (1.0 + pan.min(0.0));
        }
    };
    let turn = std::f32::consts::TAU;
    for bar in 0..2 {
        let b = bar as f32 * 4.0;
        for (at, level) in [(0.0, 1.0), (0.75, 0.6), (2.0, 0.95), (2.5, 0.8)] {
            hit(b + at, level, 0.0, 0.5, &mut |t| {
                let phase = 47.0 * t + 1.9 * (1.0 - (-t / 0.02).exp());
                let knock = noise() * (-t / 0.0015).exp() * 0.35;
                ((turn * phase).sin() * (-t / 0.14).exp() + knock) * 0.9
            });
        }
        for (at, level) in [(1.0, 1.0), (1.75, 0.18), (3.0, 1.0), (3.25, 0.14)] {
            let (mut low, mut high) = (0.0_f32, 0.0_f32);
            hit(b + at, level, 0.08, 0.45, &mut |t| {
                let n = noise();
                high += 0.55 * (n - high);
                low += 0.14 * (high - low);
                let skin = (turn * 186.0 * t).sin() * 0.55 + (turn * 331.0 * t).sin() * 0.3;
                skin * (-t / 0.06).exp() + (high - low) * (-t / 0.09).exp() * 0.95
            });
        }
        for eighth in 0..8 {
            let open = bar == 1 && eighth == 7;
            let level = if eighth % 2 == 0 { 0.26 } else { 0.17 };
            let (mut a, mut c) = (0.0_f32, 0.0_f32);
            hit(b + eighth as f32 * 0.5, level, 0.35, 0.6, &mut |t| {
                let n = noise();
                a += 0.6 * (n - a);
                let once = n - a;
                c += 0.6 * (once - c);
                (once - c) * (-t / if open { 0.16 } else { 0.028 }).exp()
            });
        }
    }
    hit(8.0, 1.0, 0.0, 0.5, &mut |t| (turn * (47.0 * t + 1.9 * (1.0 - (-t / 0.02).exp()))).sin() * (-t / 0.16).exp() * 0.9);
    // The room: four combs a side, no two alike, half a second long, their
    // tops going first.
    let mut out = Vec::with_capacity(frames * 2);
    let lengths = [[1_423usize, 1_777, 2_111, 2_539], [1_511, 1_693, 2_239, 2_393]];
    let mut lines = lengths.map(|side| side.map(|n| (vec![0.0_f32; n], 0.0_f32)));
    for (i, f) in close.iter().enumerate() {
        let sent = 0.5 * (f[0] + f[1]);
        for (ch, side) in lines.iter_mut().enumerate() {
            let mut wet = 0.0;
            for (line, last) in side.iter_mut() {
                let at = i % line.len();
                let back = line[at];
                *last += 0.45 * (back - *last);
                line[at] = sent + *last * 10.0_f32.powf(-3.0 * line.len() as f32 / (0.5 * RATE));
                wet += back;
            }
            out.push(0.5 * (f[ch] + 0.07 * wet));
        }
    }
    out
}
