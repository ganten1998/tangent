//! **Whether this chunk's lanes are worth sharing out.**
//!
//! Sharing lanes with the workers costs a wake for each of them and a wait
//! at the end, every chunk: about 187 times a second at 256 frames. On a
//! desk whose lanes come to a twentieth of the block that buys nothing. It
//! takes four real-time threads out of their sleep to save the audio thread
//! time it had plenty of, and it makes the block wait on four threads that
//! each have to be given a core. So a live engine forks when the work is
//! large enough to need it, and renders on its own thread when it is not.
//!
//! [`ForkGate`] is the rule and nothing else: numbers in, an answer out, no
//! clock of its own. [`ForkLoad`] is what the renderer keeps, and turns what
//! a chunk's lanes and nodes cost into those numbers.
//!
//! **A figure is about the chunks behind, and the chunk ahead can be
//! another one.** Twelve lanes that slept through the intro all render on
//! the chunk the band comes in, and what the intro cost says nothing of
//! them. So a chunk with something in it that nobody has measured lately
//! forks whatever the figure says: see [`Lately`] and [`ChunkAhead`].
//!
//! Which thread renders a lane never changes a sample, so nothing here can
//! be heard except as a block that was on time or late. Every doubt is
//! therefore settled towards forking, which is what every chunk did before.
//!
//! A bounce is not asked: it has no deadline and wants every core.

use crate::laneset::LaneSet;

/// Fork when the lanes come to more than this share of the time there is for
/// them: the chunk's deadline, less what the rest of the block takes of it.
///
/// **This and [`EASY`] are a starting guess, not a measurement.** The reason
/// for their size: the lanes that are already awake can come to double from
/// one chunk to the next with nothing to announce it, and at two fifths the
/// double still fits on one thread.
const DEAR: f64 = 0.40;

/// Go back to one thread only under this share, for [`SETTLED_NS`] without a
/// break. The gap between the two is what keeps a desk that wanders around
/// one figure from switching back and forth.
const EASY: f64 = 0.25;

/// How long the lanes must have been cheap before the workers are left
/// asleep, and so also the least time a fork lasts once it is decided.
const SETTLED_NS: u64 = 1_000_000_000;

/// The time in which the remembered peak falls to a half.
const PEAK_HALF_LIFE_NS: f64 = 1e9;

/// The rule. See the module docs.
#[derive(Debug)]
pub struct ForkGate {
    /// The dearest recent chunk, as a share of ITS OWN time, falling
    /// slowly. A share and not a time, so that chunks of different lengths
    /// can be held against each other: a figure from 512 frames says nothing
    /// about 64 until both are divided by the time they had.
    peak: f64,
    forking: bool,
    /// How long the peak has been under [`EASY`] without a break.
    easy_ns: u64,
}

impl ForkGate {
    /// As if everything were new, which it is.
    pub fn new() -> Self {
        Self { peak: 0.0, forking: true, easy_ns: 0 }
    }

    /// Whether to fork the chunk about to be rendered.
    ///
    /// `serial_ns` is what one thread would have needed for the lanes and
    /// nodes: the sum over all of them, whichever thread ran each.
    /// `deadline_ns` is what that chunk had for them, and `chunk_ns` how much
    /// time has passed since the last question. `fresh` says the figure is about a
    /// desk that no longer exists: it is thrown away, and the chunk forks,
    /// and so does everything for at least [`SETTLED_NS`] after it, because
    /// that is how long it takes to be found cheap.
    pub fn decide(&mut self, serial_ns: u64, deadline_ns: u64, chunk_ns: u64, fresh: bool) -> bool {
        if fresh {
            *self = Self::new();
            return true;
        }
        if deadline_ns == 0 {
            return self.forking;
        }
        let faded = self.peak * (-(chunk_ns as f64) / PEAK_HALF_LIFE_NS).exp2();
        self.peak = faded.max(serial_ns as f64 / deadline_ns as f64);
        if self.peak < EASY {
            self.easy_ns = self.easy_ns.saturating_add(chunk_ns);
            if self.easy_ns >= SETTLED_NS {
                self.forking = false;
            }
        } else {
            self.easy_ns = 0;
            if self.peak > DEAR {
                self.forking = true;
            }
        }
        self.forking
    }

    /// **Fork from here for at least [`SETTLED_NS`], and keep the figure**:
    /// something came in that it says nothing of, on a desk that is otherwise
    /// the one it was measured on.
    fn hold(&mut self) -> bool {
        self.easy_ns = 0;
        self.forking = true;
        true
    }
}

/// A chunk shorter than this is not judged by itself: its cost is added to
/// the next one's. A pass of the varispeed can end in a chunk of one frame,
/// and the fixed cost of a lane held against one frame's deadline would call
/// any desk dear.
const SHORTEST_NS: u64 = 1_000_000;

/// The least share of a chunk its lanes are ever held against. The rest of a
/// block that was itself held up can come to more than the whole deadline,
/// and a share of nothing is no figure at all.
const LEAST_LEFT: f64 = 0.1;

/// **The lanes measured in this second and in the one before it**, and apart
/// from them the lanes a note was struck on. So a lane is remembered for one
/// second at the least and two at the most.
///
/// **Two sets, and not one that is emptied every second**, because a lane
/// that renders ahead of the song does so on one chunk in several
/// (`Renderer::plan_grains`), and each emptying would make strangers of all
/// those whose turn had not come round yet.
///
/// Two seconds is not too long to believe a figure for. A lane that comes
/// back inside them was in a chunk the gate still remembers, and a gate that
/// has gone back to one thread since found that chunk under half of the time
/// it had: the peak takes a second to fall from there to [`EASY`], and has to
/// stay under it for another.
#[derive(Debug)]
struct Lately {
    now: [LaneSet; 2],
    before: [LaneSet; 2],
    /// How much of this second has gone.
    ns: u64,
}

impl Lately {
    fn new(slots: usize) -> Self {
        let sets = || std::array::from_fn(|_| LaneSet::with_capacity(slots));
        Self { now: sets(), before: sets(), ns: 0 }
    }

    /// Write the chunk ahead down. Whether there is anything in it that
    /// neither second knows: a lane, or a lane that is played.
    fn meets(&mut self, ahead: &ChunkAhead<'_>) -> bool {
        self.ns = self.ns.saturating_add(ahead.chunk_ns);
        if self.ns >= SETTLED_NS {
            self.ns = 0;
            std::mem::swap(&mut self.now, &mut self.before);
            self.now.iter_mut().for_each(LaneSet::clear);
        }
        let mut new = false;
        for &lane in ahead.lanes {
            let kinds = 1 + usize::from((ahead.struck)(lane));
            let lane = lane as usize;
            for (now, before) in self.now.iter_mut().zip(&self.before).take(kinds) {
                new |= !now.contains(lane) && !before.contains(lane);
                now.insert(lane);
            }
        }
        new
    }

    fn forget(&mut self) {
        self.now.iter_mut().chain(&mut self.before).for_each(LaneSet::clear);
        self.ns = 0;
    }
}

/// What a live engine keeps to answer the question, once a chunk.
#[derive(Debug)]
pub struct ForkLoad {
    gate: ForkGate,
    forks: bool,
    /// Since the last answer: what every hand spent in lanes and nodes, and
    /// the time all of it had.
    serial_ns: u64,
    had_ns: u64,
    lately: Lately,
    /// Since the last callback ended: how long the audio thread was at the
    /// lanes and nodes, its waits for the other hands included.
    at_them_ns: u64,
    /// How many callbacks had ended when `rest` was taken.
    callbacks: u64,
    /// **The share of its deadline the last callback spent on everything
    /// else**: the walks that decide, the fold, the room, the master, the
    /// taps. The lanes have what that leaves them, and a desk whose lanes
    /// come to a third of the block is a cheap one under an empty master and
    /// a late one under a master that needs the other two thirds.
    rest: f64,
    /// What the figures were measured on: see [`ChunkAhead::world`].
    world: [u64; 4],
}

/// The last callback that ended, as the engine's own meter has it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Callback {
    /// How many have ended so far.
    pub count: u64,
    pub took_ns: u64,
    pub had_ns: u64,
}

/// The chunk about to be rendered, as [`ForkLoad::judge`] asks about it.
pub struct ChunkAhead<'a> {
    /// The lanes it will render, by slot.
    pub lanes: &'a [u32],
    /// **Whether a note is struck on one of them in it.** An instrument is
    /// kept awake through a roll and costs next to nothing until it is
    /// played, so for one of those it is the note that is the news and not
    /// the lane.
    pub struck: &'a dyn Fn(u32) -> bool,
    /// How long it plays for, and how long the whole callback it is part of
    /// does.
    pub chunk_ns: u64,
    pub callback_ns: u64,
    /// The song starts on it, or a loop has just gone round: every lane that
    /// renders ahead fills its ring again in this one chunk, where on any
    /// other chunk a few of them do.
    pub starts: bool,
    /// Numbers that change when the desk, the place in the song or the way
    /// the lanes are rendered does. Any change makes what was measured before
    /// it worthless.
    pub world: [u64; 4],
    pub last: Callback,
}

impl ForkLoad {
    /// For a desk of at most `slots` lanes, whatever it holds now: nothing
    /// here grows afterwards, because the audio thread asks.
    pub fn new(slots: usize) -> Self {
        Self {
            gate: ForkGate::new(),
            forks: true,
            serial_ns: 0,
            had_ns: 0,
            lately: Lately::new(slots),
            at_them_ns: 0,
            callbacks: 0,
            rest: 0.0,
            world: [0; 4],
        }
    }

    /// The answer for the chunk being rendered.
    pub fn forks(&self) -> bool {
        self.forks
    }

    /// The chunk's lanes are done, or one level of its folders, buses and
    /// destinations: `serial_ns` over all hands, `wall_ns` for the audio
    /// thread.
    pub fn add(&mut self, serial_ns: u64, wall_ns: u64) {
        #[cfg(test)]
        let serial_ns = tests::fixed_cost(serial_ns);
        self.serial_ns = self.serial_ns.saturating_add(serial_ns);
        self.at_them_ns = self.at_them_ns.saturating_add(wall_ns);
    }

    /// **Decide for the chunk ahead**, once a chunk, before its lanes.
    pub fn judge(&mut self, ahead: &ChunkAhead<'_>) {
        self.take_rest(ahead.last);
        if ahead.starts || ahead.world != self.world {
            self.world = ahead.world;
            self.forks = self.gate.decide(0, 0, 0, true);
            // The figure that covered these lanes is thrown away, and they
            // have to be thrown away with it.
            self.lately.forget();
            (self.serial_ns, self.had_ns) = (0, 0);
        } else if self.had_ns >= SHORTEST_NS.min(ahead.callback_ns) {
            let left_ns = (self.had_ns as f64 * (1.0 - self.rest).max(LEAST_LEFT)) as u64;
            self.forks = self.gate.decide(self.serial_ns, left_ns, self.had_ns, false);
            (self.serial_ns, self.had_ns) = (0, 0);
        }
        if self.lately.meets(ahead) {
            self.forks = self.gate.hold();
        }
        self.had_ns = self.had_ns.saturating_add(ahead.chunk_ns);
        #[cfg(test)]
        tests::note(self.forks, self.rest);
    }

    /// What the callback that has just ended spent outside the lanes. Only
    /// when it is the one callback since the last time: with two of them the
    /// time is one's and the lanes in it may be the other's.
    fn take_rest(&mut self, last: Callback) {
        match last.count.wrapping_sub(self.callbacks) {
            0 => return,
            1 if last.had_ns > 0 => {
                self.rest = last.took_ns.saturating_sub(self.at_them_ns) as f64 / last.had_ns as f64;
            }
            _ => {}
        }
        self.callbacks = last.count;
        self.at_them_ns = 0;
    }
}

/// **A test's door**: judge a plain pool as if it were the live one, on this
/// thread only, so that the renderer's side of this can be held to its
/// promises without a real-time thread or a device.
#[cfg(test)]
pub(crate) fn judge_plain_pools() -> bool {
    tests::JUDGE_PLAIN.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        pub(super) static JUDGE_PLAIN: Cell<bool> = const { Cell::new(false) };
        static ANSWERS: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
        static RESTS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
        static MEASURED_NS: Cell<u64> = const { Cell::new(0) };
    }

    /// **Through the test's door a chunk's lanes cost four microseconds**,
    /// whatever they took: the machine the suite runs on takes threads off
    /// their cores for longer than the blocks here last, and an answer that
    /// depended on it would be a different one every run. What was really
    /// measured is kept, so the test can say that something was.
    pub(super) fn fixed_cost(ns: u64) -> u64 {
        if !JUDGE_PLAIN.with(Cell::get) {
            return ns;
        }
        MEASURED_NS.with(|m| m.set(m.get() + ns));
        4000
    }

    pub(super) fn note(forks: bool, rest: f64) {
        if JUDGE_PLAIN.with(Cell::get) {
            ANSWERS.with(|a| a.borrow_mut().push(forks));
            RESTS.with(|r| r.borrow_mut().push(rest));
        }
    }

    /// 256 frames at 48 kHz, and 64.
    const BLOCK: u64 = 5_333_333;
    const SMALL: u64 = 1_333_333;
    /// How many blocks make a little over a second.
    const SECOND: usize = 190;

    /// `share` of `deadline`, in thousandths.
    fn cost(deadline: u64, share: u64) -> u64 {
        deadline * share / 1000
    }

    /// The answers over `chunks` blocks that all cost `share` thousandths.
    fn run(g: &mut ForkGate, share: u64, chunks: usize) -> Vec<bool> {
        (0..chunks).map(|_| g.decide(cost(BLOCK, share), BLOCK, BLOCK, false)).collect()
    }

    /// A gate that has been watching a cheap desk and renders it alone.
    fn settled() -> ForkGate {
        let mut g = ForkGate::new();
        run(&mut g, 50, 2 * SECOND);
        assert!(!g.forking, "a desk at a twentieth of the block still forks after two seconds");
        g
    }

    /// Today's rule forks every one of these. Undone by leaving `forking`
    /// set, every line here fails.
    #[test]
    fn a_cheap_desk_is_left_on_one_thread() {
        let mut g = settled();
        assert!(run(&mut g, 50, 10 * SECOND).iter().all(|f| !f), "a cheap desk forked");
        assert!(run(&mut g, 240, 10 * SECOND).iter().all(|f| !f), "a quarter of the block forked");
    }

    #[test]
    fn a_dear_desk_forks_and_goes_on_forking() {
        let mut g = settled();
        assert!(run(&mut g, 410, 1)[0], "two fifths of the block did not fork at once");
        assert!(run(&mut g, 410, 10 * SECOND).iter().all(|f| *f), "a dear desk stopped forking");
        // One dear block in a cheap stretch is remembered, not averaged away.
        let mut g = settled();
        assert!(run(&mut g, 900, 1)[0]);
        assert!(run(&mut g, 50, SECOND).iter().all(|f| *f), "a dear block was forgotten within a second");
        // From nine tenths the peak needs just under two seconds to fall to a
        // quarter, and then a second of staying there.
        let after = run(&mut g, 50, 4 * SECOND);
        assert!(!after[after.len() - 1], "a cheap desk never went back to one thread");
    }

    /// **Between the two figures nothing changes**, whichever way it stood.
    /// Undone (one figure for both): it stopped forking.
    #[test]
    fn a_desk_between_the_two_figures_does_not_flap() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut between = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            260 + seed % 130
        };
        let mut g = settled();
        for _ in 0..20 * SECOND {
            assert!(!g.decide(cost(BLOCK, between()), BLOCK, BLOCK, false), "it began to fork");
        }
        run(&mut g, 500, 1);
        for _ in 0..20 * SECOND {
            assert!(g.decide(cost(BLOCK, between()), BLOCK, BLOCK, false), "it stopped forking");
        }
    }

    /// **Whatever the figure says, a new desk forks for a second.** The
    /// figure that comes with it is about the old one and is not believed
    /// either way: a dear one must not outlive the desk it was measured on.
    #[test]
    fn a_fresh_desk_forks_for_a_second() {
        let mut g = settled();
        assert!(g.decide(0, BLOCK, BLOCK, true), "a fresh desk was not forked");
        let mut forked_ns = 0;
        while g.decide(cost(BLOCK, 10), BLOCK, BLOCK, false) {
            forked_ns += BLOCK;
            assert!(forked_ns < 2 * SETTLED_NS, "a cheap fresh desk forks for ever");
        }
        assert!(forked_ns + BLOCK >= SETTLED_NS, "a fresh desk forked for {forked_ns} ns only");

        let mut g = settled();
        g.decide(cost(BLOCK, 5000), BLOCK, BLOCK, true);
        assert!(g.peak < EASY, "the old desk's cost was carried into the new one");
    }

    /// **A small buffer is judged as a small buffer.** The same half a
    /// millisecond of lanes is a tenth of 256 frames and two fifths of 64.
    /// Undone (every chunk held against 256 frames): 64 did not fork.
    #[test]
    fn sixty_four_frames_are_judged_as_sixty_four_frames() {
        let same = 560_000;
        let mut g = settled();
        assert!(!g.decide(same, BLOCK, BLOCK, false), "a tenth of 256 frames forked");
        let mut g = settled();
        assert!(g.decide(same, SMALL, SMALL, false), "two fifths of 64 frames did not fork");
        // And a second is a second, however many chunks it is cut into.
        let mut g = ForkGate::new();
        let chunks = (0..).take_while(|_| g.decide(0, SMALL, SMALL, false)).count() as u64;
        assert!((chunks + 1) * SMALL >= SETTLED_NS && chunks * SMALL <= SETTLED_NS, "{chunks} chunks of 64");
    }

    /// Slots to build a chunk's list from.
    const SLOTS: [u32; 64] = {
        let mut slots = [0; 64];
        let mut i = 0;
        while i < slots.len() {
            slots[i] = i as u32;
            i += 1;
        }
        slots
    };

    /// A chunk of a rolling song over 256 frames, with nothing struck in it.
    fn ahead(lanes: &[u32]) -> ChunkAhead<'_> {
        ChunkAhead {
            lanes,
            struck: &|_| false,
            chunk_ns: BLOCK,
            callback_ns: BLOCK,
            starts: false,
            world: [1; 4],
            last: Callback::default(),
        }
    }

    /// `chunks` chunks like `ahead`, whose lanes come to `ns` each time.
    fn play(l: &mut ForkLoad, ahead: &ChunkAhead<'_>, ns: u64, chunks: usize) {
        for _ in 0..chunks {
            l.judge(ahead);
            l.add(ns, ns);
        }
    }

    /// Ten seconds of a song with `lanes` awake at `each` ns, after which it
    /// is rendered on one thread.
    fn quiet_verse(lanes: &[u32], each: u64) -> ForkLoad {
        let mut l = ForkLoad::new(64);
        play(&mut l, &ahead(lanes), each * lanes.len() as u64, 10 * SECOND);
        assert!(!l.forks(), "a verse of {} light lanes still forks", lanes.len());
        l
    }

    /// **The chunk that lanes wake on is forked**, not the one after it,
    /// whatever the lanes awake before them cost and however many they were.
    /// Every one of these is a whole block of work on one thread. Undone
    /// (each waking lane taken to cost what an awake one did): the first
    /// three and the last were left to one thread.
    #[test]
    fn a_chunk_that_lanes_wake_on_is_forked() {
        let us = 1000;
        // One light lane alone, and then the band.
        let mut l = quiet_verse(&SLOTS[..1], 20 * us);
        l.judge(&ahead(&SLOTS[..13]));
        assert!(l.forks(), "twelve lanes came in beside a light one, on one thread");

        // Play is pressed, and nothing sounds for two seconds.
        let mut l = ForkLoad::new(64);
        l.judge(&ChunkAhead { starts: true, ..ahead(&[]) });
        play(&mut l, &ahead(&[]), 0, 2 * SECOND);
        assert!(!l.forks(), "an empty desk still forks after two seconds");
        l.judge(&ahead(&SLOTS[..12]));
        assert!(l.forks(), "twelve lanes came in out of nothing, on one thread");

        // As many as before, and none of them the same.
        let mut l = quiet_verse(&SLOTS[..4], 30 * us);
        l.judge(&ahead(&SLOTS[4..8]));
        assert!(l.forks(), "four lanes gave way to four others, on one thread");

        // Many of what there was little of, and after a chunk with none.
        let mut l = quiet_verse(&SLOTS[..3], BLOCK / 30);
        l.judge(&ahead(&SLOTS[..30]));
        assert!(l.forks(), "thirty waking lanes were left to one thread");
        let mut l = quiet_verse(&SLOTS[..3], BLOCK / 30);
        play(&mut l, &ahead(&[]), 0, 1);
        l.judge(&ahead(&SLOTS[..30]));
        assert!(l.forks(), "after a chunk with no lane, thirty were left to one thread");

        // And at 64 frames.
        let small = |n: usize| ChunkAhead { chunk_ns: SMALL, callback_ns: SMALL, ..ahead(&SLOTS[..n]) };
        let mut l = ForkLoad::new(64);
        play(&mut l, &small(2), 20 * us, 10 * 4 * SECOND);
        assert!(!l.forks(), "two light lanes still fork at 64 frames");
        l.judge(&small(12));
        assert!(l.forks(), "ten lanes came in at 64 frames, on one thread");
    }

    /// **Forked for a second and no longer**, when what came in is cheap, and
    /// a lane that stays is not news again. Eight lanes that render ahead
    /// take a chunk each in turn, and a seventh of a second of silence in
    /// one of them is nothing either. Undone (one set, emptied every second):
    /// every second made strangers of them and the desk forked for ever.
    /// Undone (the sets emptied by each lane that comes in): the eight lanes
    /// that take turns did.
    #[test]
    fn a_lane_that_stays_is_new_once() {
        let mut l = quiet_verse(&SLOTS[..1], 1000);
        l.judge(&ahead(&SLOTS[..3]));
        assert!(l.forks());
        let mut forked = 1;
        while l.forks() {
            play(&mut l, &ahead(&SLOTS[..3]), 3000, 1);
            forked += 1;
            assert!(forked < 2 * SECOND, "two cheap lanes that came in fork for ever");
        }
        assert!(forked as u64 * BLOCK >= SETTLED_NS, "forked for {forked} chunks only");

        let mut l = ForkLoad::new(64);
        for chunk in 0..10 * SECOND {
            l.judge(&ahead(&SLOTS[chunk % 8..][..1]));
            l.add(1000, 1000);
            assert!(chunk < SECOND + 8 || !l.forks(), "chunk {chunk} of eight lanes in turn forked");
        }
        for chunk in 0..10 * SECOND {
            let awake = if chunk % SECOND < 27 { 8 } else { 9 };
            l.judge(&ahead(&SLOTS[..awake]));
            l.add(1000, 1000);
            assert!(chunk < 2 * SECOND || !l.forks(), "chunk {chunk} forked for a lane that was away a moment");
        }
    }

    /// **An instrument is news when it is played**, not when it wakes: it
    /// has been awake all along, at next to nothing. Undone (`struck` not
    /// asked): the first chord was left to one thread.
    #[test]
    fn a_chunk_that_instruments_begin_to_play_on_is_forked() {
        let four = &SLOTS[..4];
        let chord = ChunkAhead { struck: &|lane| lane > 0, ..ahead(four) };
        let mut l = quiet_verse(four, 1000);
        l.judge(&chord);
        assert!(l.forks(), "three instruments began to play on one thread");
        // Playing on, a chord every half second, is one desk.
        l.add(4000, 4000);
        for half in 0..20 {
            play(&mut l, &ahead(four), 4000, SECOND / 2);
            play(&mut l, &chord, 4000, 1);
            assert!(half < 3 || !l.forks(), "chord {half} of a cheap part was forked");
        }
        // After a rest it is news again.
        play(&mut l, &ahead(four), 4000, 3 * SECOND);
        assert!(!l.forks());
        l.judge(&chord);
        assert!(l.forks(), "after a rest the instruments came in on one thread");
    }

    /// **Pressing play, a loop going round, a locate, a new plan, a swapped
    /// rack and the varispeed letting go each fork the very chunk they land
    /// on**, and the second after it. Undone (`fresh` not looked at): the
    /// song's start did not fork.
    #[test]
    fn whatever_changes_the_desk_forks_at_once() {
        let three = &SLOTS[..3];
        let mut l = quiet_verse(three, 1000);
        l.judge(&ChunkAhead { starts: true, ..ahead(three) });
        assert!(l.forks(), "the song's start did not fork");
        for i in 0..4 {
            let mut l = quiet_verse(three, 1000);
            let mut world = [1; 4];
            world[i] += 1;
            l.judge(&ChunkAhead { world, ..ahead(three) });
            assert!(l.forks(), "a change of number {i} did not fork");
            play(&mut l, &ChunkAhead { world, ..ahead(three) }, 3000, SECOND / 2);
            assert!(l.forks(), "number {i} did not fork for its second");
        }
    }

    /// **A lane last heard before a locate is a stranger after it**, because
    /// what it cost was thrown away there. Undone (the lanes kept): the
    /// second song's lanes came in on one thread.
    #[test]
    fn a_locate_forgets_the_lanes_with_their_figure() {
        let mut l = quiet_verse(&SLOTS[..1], 1000);
        play(&mut l, &ahead(&SLOTS[..12]), BLOCK, 1);
        let moved = ChunkAhead { world: [2; 4], ..ahead(&SLOTS[..1]) };
        play(&mut l, &moved, 1000, SECOND + 1);
        assert!(!l.forks(), "one light lane forks more than a second after a locate");
        l.judge(&ChunkAhead { lanes: &SLOTS[..12], ..moved });
        assert!(l.forks(), "twelve lanes nobody has measured since the locate came in on one thread");
    }

    /// Nodes count as lanes do, and a chunk of one frame is judged with its
    /// neighbour and not against its own deadline. Undone (every chunk judged
    /// by itself): three light lanes forked for ever.
    #[test]
    fn nodes_count_and_a_chunk_of_one_frame_is_not_judged_alone() {
        let three = &SLOTS[..3];
        let mut l = quiet_verse(three, 1000);
        l.add(BLOCK / 2, BLOCK / 2);
        l.judge(&ahead(three));
        assert!(l.forks(), "half a block of buses did not fork");

        let mut l = quiet_verse(three, 1000);
        let (long, one) = (10_666_666, 20_833);
        for _ in 0..2 * SECOND {
            for chunk_ns in [long, one] {
                l.judge(&ChunkAhead { chunk_ns, callback_ns: long + one, ..ahead(three) });
                assert!(!l.forks(), "one frame's deadline was held against three light lanes");
                l.add(90_000, 90_000);
            }
        }
    }

    /// Three seconds of callbacks whose lanes come to `lanes` thousandths of
    /// the block and everything else to `rest`, spread over five hands while
    /// they fork. Whether they still do.
    fn beside(l: &mut ForkLoad, last: &mut Callback, lanes: u64, rest: u64) -> bool {
        for _ in 0..3 * SECOND {
            l.judge(&ChunkAhead { last: *last, ..ahead(&SLOTS[..4]) });
            let serial = cost(BLOCK, lanes);
            let wall = if l.forks() { serial / 5 } else { serial };
            l.add(serial, wall);
            *last = Callback { count: last.count + 1, took_ns: wall + cost(BLOCK, rest), had_ns: BLOCK };
        }
        l.forks()
    }

    /// **The lanes are held against what the rest of the block leaves
    /// them.** Three tenths of the block fits on one thread, and does not
    /// beside a room and a master that take six. Undone (held against the
    /// whole deadline): they stayed on one thread, at nine tenths.
    #[test]
    fn a_heavy_master_takes_its_part_of_the_deadline() {
        let fresh = || (ForkLoad::new(64), Callback::default());
        let (mut l, mut last) = fresh();
        assert!(!beside(&mut l, &mut last, 200, 0), "a fifth of the block forks beside nothing");
        assert!(!beside(&mut l, &mut last, 300, 0), "three tenths of the block fork beside nothing");
        assert!(beside(&mut l, &mut last, 300, 600), "three tenths beside six were left to one thread");
        // It is the audio thread's time that is taken off, not every hand's:
        // forked, the lanes are a fifth of their sum on the clock.
        assert!((l.rest - 0.6).abs() < 0.01, "the rest of the block came to {}", l.rest);
        // Light lanes stay where they are, however heavy the master.
        let (mut l, mut last) = fresh();
        assert!(!beside(&mut l, &mut last, 50, 600), "a twentieth beside six tenths forks for ever");
    }

    /// A callback that was held up for three blocks leaves the lanes a time
    /// they can still be held against, and one nobody was asked about in
    /// between leaves the figure as it was. Undone (no least share): lanes
    /// with no time left them were not shared out. Undone (two callbacks
    /// taken for one): the rest of the block came to nothing.
    #[test]
    fn a_callback_that_was_held_up_does_not_break_the_figure() {
        let (mut l, mut last) = (ForkLoad::new(64), Callback::default());
        assert!(!beside(&mut l, &mut last, 20, 100));
        last.took_ns = 3 * BLOCK;
        l.judge(&ChunkAhead { last, ..ahead(&SLOTS[..4]) });
        assert!(l.rest > 2.0 && !l.forks(), "a fiftieth of a block forked, at a rest of {}", l.rest);
        assert!(beside(&mut l, &mut last, 60, 3000), "lanes with no time left them were not shared out");

        let (mut l, mut last) = (ForkLoad::new(64), Callback::default());
        beside(&mut l, &mut last, 200, 300);
        l.judge(&ChunkAhead { last: Callback { count: last.count + 1, took_ns: 0, had_ns: BLOCK }, ..ahead(&SLOTS[..4]) });
        assert!((l.rest - 0.3).abs() < 0.01, "two callbacks were taken for one: {}", l.rest);
    }

    /// **The renderer keeps the rule, and no sample moves with it.** An
    /// offline desk on a plain pool, judged as a live one is: it forks for
    /// the first second of the song, then renders alone, and forks again for
    /// a second on the very chunk that a lane which has stood parked since
    /// before Play wakes on, that an instrument strikes its first note on,
    /// that a loop goes round on, and that a locate lands in. The same desk
    /// walked, and forked throughout, is the same bits.
    /// Undone (`fork_pool` not asking the gate): the block after the first
    /// second was shared all the same. Undone (`judge_fork` handing over no
    /// lanes, no strikes, no wrap and no callback): each of those three
    /// blocks was rendered on one thread, and no rest was measured.
    #[test]
    fn a_judged_desk_goes_back_to_one_thread_and_moves_no_sample() {
        if std::env::var_os("TANGENT_FANOUT").is_some() {
            return; // Then the environment decides and not the gate.
        }
        use crate::instrument::{ClipNote, Placed, PlacedMidi, RACK_PARK_S};
        use crate::render_golden::{noise, offline, RATE};
        use crate::rtwork::FORKED_HERE;
        const FRAMES: usize = 256;
        /// The blocks things happen on, each more than a second after the
        /// one before. The loop goes round once, and to a place after the
        /// note, so that the wrap is all the news there is on its block.
        const LATE_LANE: usize = 400;
        const NOTE: usize = 700;
        const WRAP: usize = 1000;
        const LOCATE: usize = 1250;
        const BLOCKS: usize = LOCATE + 4;
        /// Four lanes from the start, the late one, and the instrument.
        const LATE: usize = 4;
        const PLAYED: usize = 5;
        let at = |block: usize| (block * FRAMES) as u64;
        let render = |peers: usize, judged: bool| {
            let mut e = offline();
            e.set_offline_fanout_width(peers);
            e.set_clips(
                (0..=LATE)
                    .map(|strip| {
                        let clip = noise(if strip == LATE { 0.5 } else { 6.0 }, 0x51 + strip as u32);
                        let len = clip.frames() as u64;
                        let start = if strip == LATE { at(LATE_LANE) } else { 0 };
                        Placed { clip, strip, start, offset: 0, len, fade_in: 0, fade_out: 0, gain: 0.5 }
                    })
                    .collect(),
            );
            e.set_builtin_strips(1 << PLAYED);
            e.sync_instrument_lanes(1 << PLAYED, 0);
            e.set_channel_gain(PLAYED, 0.3);
            e.set_midi_clips(vec![PlacedMidi {
                strip: PLAYED,
                start: 0,
                len: at(BLOCKS),
                notes: std::sync::Arc::new(vec![ClipNote { at: at(NOTE), dur: at(8), key: 60, vel: 110 }]),
                pedal: std::sync::Arc::new(Vec::new()),
                bend: Default::default(),
            }]);
            e.set_loop(at(NOTE + 20), at(WRAP));
            let mut out = vec![0.0f32; FRAMES * 2];
            // Stopped for longer than a lane with nothing to do stays awake.
            for _ in 0..((RACK_PARK_S + 0.2) * f64::from(RATE)) as usize / FRAMES {
                e.render_offline(&mut out);
            }
            JUDGE_PLAIN.with(|j| j.set(judged));
            ANSWERS.with(|a| a.borrow_mut().clear());
            RESTS.with(|r| r.borrow_mut().clear());
            e.set_transport(1, 0);
            e.set_rolling(true);
            let mut bits = Vec::with_capacity(BLOCKS * FRAMES * 2);
            let mut rounds = Vec::with_capacity(BLOCKS);
            for block in 0..BLOCKS {
                if block == LOCATE {
                    e.set_transport(2, 4800);
                }
                out.fill(0.0);
                let before = FORKED_HERE.with(Cell::get);
                e.render_offline(&mut out);
                rounds.push(FORKED_HERE.with(Cell::get) - before);
                bits.extend(out.iter().map(|v| v.to_bits()));
            }
            JUDGE_PLAIN.with(|j| j.set(false));
            (bits, ANSWERS.with(RefCell::take), rounds)
        };
        let (walked, none, _) = render(0, false);
        assert!(none.is_empty(), "an engine with no pool was judged");
        assert!(walked.iter().any(|b| *b != 0), "the desk rendered silence");
        let (forked, none, rounds) = render(2, false);
        assert!(none.is_empty(), "a bounce was judged");
        assert!(rounds.iter().all(|n| *n > 0), "a bounce left a block on one thread");
        let (judged, answers, rounds) = render(2, true);
        assert!(walked == forked, "the fork moved a sample");
        assert!(walked == judged, "the judged desk moved a sample");

        assert!(MEASURED_NS.with(Cell::get) > 0, "no lane was timed");
        // The first block has no callback of this engine's rolling before it
        // to go by, and every one after it does.
        let rests = RESTS.with(RefCell::take);
        assert!(rests[1..].iter().all(|r| *r > 0.0), "the rest of a block was not measured");
        assert_eq!(answers.len(), BLOCKS, "judged once a chunk");
        for (block, (forks, rounds)) in answers.iter().zip(&rounds).enumerate() {
            assert_eq!(*forks, *rounds > 0, "block {block} was not rendered as it was decided");
        }
        assert!(answers[..180].iter().all(|f| *f), "the first second after the start was not forked");
        // All of them before any is judged, so that one run tells of each. A
        // lane that renders ahead of the song begins a few blocks early.
        let news = [("a parked lane's clip", LATE_LANE), ("a first note", NOTE), ("the loop", WRAP), ("a locate", LOCATE)];
        let alone: Vec<&str> = news.iter().filter(|(_, b)| !answers[*b]).map(|(what, _)| *what).collect();
        assert!(alone.is_empty(), "rendered on one thread: the block of {alone:?}");
        for (what, block) in news {
            assert!(!answers[block - 8], "the desk still forks just before {what}, so nothing was tested");
        }
    }
}
