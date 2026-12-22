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
//! Which thread renders a lane never changes a sample, so nothing here can
//! be heard except as a block that was on time or late. Every doubt is
//! therefore settled towards forking, which is what every chunk did before.
//!
//! A bounce is not asked: it has no deadline and wants every core.

/// Fork when the lanes come to more than this share of the chunk's deadline.
///
/// **This and [`EASY`] are a starting guess, not a measurement.** The reason
/// for their size: the rest of a block (the fold, the master, the room) is
/// not counted here and needs its part of the deadline too, and a desk can
/// double its cost in one chunk when a chorus comes in. At two fifths both
/// still fit on one thread.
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
    /// The dearest recent chunk, as a share of ITS OWN deadline, falling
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
    /// `deadline_ns` is what that chunk had, and `chunk_ns` how much time has
    /// passed since the last question. `fresh` says the figure is about a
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
}

/// A chunk shorter than this is not judged by itself: its cost is added to
/// the next one's. A pass of the varispeed can end in a chunk of one frame,
/// and the fixed cost of a lane held against one frame's deadline would call
/// any desk dear.
const SHORTEST_NS: u64 = 1_000_000;

/// What a live engine keeps to answer the question, once a chunk.
#[derive(Debug)]
pub struct ForkLoad {
    gate: ForkGate,
    forks: bool,
    /// Since the last answer: what every hand spent in lanes, and in nodes,
    /// the most lanes one chunk rendered, and the time all of it had.
    lanes_ns: u64,
    nodes_ns: u64,
    lanes: u64,
    had_ns: u64,
    /// What one lane came to, on average, when lanes last rendered.
    lane_ns: u64,
    /// What the figures were measured on: see [`ChunkAhead::world`].
    world: [u64; 3],
}

/// The chunk about to be rendered, as [`ForkLoad::judge`] asks about it.
pub struct ChunkAhead {
    /// How many lanes it will render.
    pub lanes: usize,
    /// How long it plays for, and how long the whole callback it is part of
    /// does.
    pub chunk_ns: u64,
    pub callback_ns: u64,
    /// The song starts on it.
    pub starts: bool,
    /// Numbers that change when the desk or the place in the song does: the
    /// plan's, the racks swapped so far, the last locate. Any change makes
    /// what was measured before it worthless.
    pub world: [u64; 3],
}

impl ForkLoad {
    pub fn new() -> Self {
        Self {
            gate: ForkGate::new(),
            forks: true,
            lanes_ns: 0,
            nodes_ns: 0,
            lanes: 0,
            had_ns: 0,
            lane_ns: 0,
            world: [0; 3],
        }
    }

    /// The answer for the chunk being rendered.
    pub fn forks(&self) -> bool {
        self.forks
    }

    /// The chunk's lanes are done: `ns` over all hands, for `lanes` of them.
    pub fn add_lanes(&mut self, ns: u64, lanes: usize) {
        #[cfg(test)]
        let ns = tests::fixed_cost(ns, lanes);
        self.lanes_ns = self.lanes_ns.saturating_add(ns);
        self.lanes = self.lanes.max(lanes as u64);
    }

    /// And one level of its folders, buses and destinations.
    pub fn add_nodes(&mut self, ns: u64) {
        self.nodes_ns = self.nodes_ns.saturating_add(ns);
    }

    /// **Decide for the chunk ahead**, once a chunk, before its lanes.
    ///
    /// **More lanes than were measured are charged for**, at what one of
    /// them last came to. Thirty lanes that slept through a quiet verse all
    /// render again on the chunk the chorus comes in, and the figure from
    /// the chunk before it says nothing of them. Judged on that figure
    /// alone, that one chunk would be rendered on one thread, and late.
    pub fn judge(&mut self, ahead: &ChunkAhead) {
        let fresh = ahead.starts || ahead.world != self.world;
        self.world = ahead.world;
        if fresh {
            self.forks = self.gate.decide(0, 0, 0, true);
            self.lane_ns = 0;
            self.forget();
        } else if self.had_ns >= SHORTEST_NS.min(ahead.callback_ns) {
            if let Some(each) = self.lanes_ns.checked_div(self.lanes) {
                self.lane_ns = each;
            }
            let lanes_ns = self.lanes_ns.max(self.lane_ns.saturating_mul(ahead.lanes as u64));
            let serial_ns = lanes_ns.saturating_add(self.nodes_ns);
            self.forks = self.gate.decide(serial_ns, self.had_ns, self.had_ns, false);
            self.forget();
        }
        self.had_ns = self.had_ns.saturating_add(ahead.chunk_ns);
        #[cfg(test)]
        tests::note(self.forks);
    }

    /// The figures have been used, or were about another desk.
    fn forget(&mut self) {
        (self.lanes_ns, self.nodes_ns, self.lanes, self.had_ns) = (0, 0, 0, 0);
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
        static MEASURED_NS: Cell<u64> = const { Cell::new(0) };
    }

    /// **Through the test's door a lane costs a microsecond**, whatever it
    /// took: the machine the suite runs on takes threads off their cores for
    /// longer than the blocks here last, and an answer that depended on it
    /// would be a different one every run. What was really measured is kept,
    /// so the test can say that something was.
    pub(super) fn fixed_cost(ns: u64, lanes: usize) -> u64 {
        if !JUDGE_PLAIN.with(Cell::get) {
            return ns;
        }
        MEASURED_NS.with(|m| m.set(m.get() + ns));
        lanes as u64 * 1000
    }

    pub(super) fn note(forks: bool) {
        if JUDGE_PLAIN.with(Cell::get) {
            ANSWERS.with(|a| a.borrow_mut().push(forks));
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

    /// A chunk of a rolling song: `lanes` lanes over 256 frames.
    fn ahead(lanes: usize) -> ChunkAhead {
        ChunkAhead { lanes, chunk_ns: BLOCK, callback_ns: BLOCK, starts: false, world: [1, 1, 1] }
    }

    /// Two seconds of a song with `lanes` lanes awake at `each` ns, after
    /// which it is rendered on one thread.
    fn quiet_verse(lanes: usize, each: u64) -> ForkLoad {
        let mut l = ForkLoad::new();
        for _ in 0..2 * SECOND {
            l.judge(&ahead(lanes));
            l.add_lanes(each * lanes as u64, lanes);
        }
        assert!(!l.forks(), "a verse of {lanes} light lanes still forks");
        l
    }

    /// **The chunk the chorus comes in on is forked**, not the one after it.
    /// Three lanes were awake at a thirtieth of the block each; thirty of
    /// them are a whole block. Undone (no charge for the lanes nobody
    /// measured), that chunk is judged on the verse and renders alone.
    #[test]
    fn lanes_that_wake_together_are_charged_before_they_run() {
        let each = BLOCK / 30;
        let mut l = quiet_verse(3, each);
        l.judge(&ahead(4));
        assert!(!l.forks(), "one lane more is not a chorus");
        l.add_lanes(each * 4, 4);
        l.judge(&ahead(30));
        assert!(l.forks(), "thirty waking lanes were left to one thread");

        // Also when the chunk before it had none at all.
        let mut l = quiet_verse(3, each);
        l.judge(&ahead(0));
        l.add_lanes(0, 0);
        l.judge(&ahead(30));
        assert!(l.forks(), "after a chunk with no lane, thirty were left to one thread");
    }

    /// **Pressing play, a locate, a new plan and a swapped rack each fork
    /// the very chunk they land on.** Undone (`fresh` not looked at): the
    /// song's start did not fork.
    #[test]
    fn whatever_changes_the_desk_forks_at_once() {
        let mut l = quiet_verse(3, 1000);
        l.judge(&ChunkAhead { starts: true, ..ahead(3) });
        assert!(l.forks(), "the song's start did not fork");
        for i in 0..3 {
            let mut l = quiet_verse(3, 1000);
            let mut world = [1, 1, 1];
            world[i] += 1;
            l.judge(&ChunkAhead { world, ..ahead(3) });
            assert!(l.forks(), "a change of number {i} did not fork");
            l.judge(&ChunkAhead { world, ..ahead(3) });
            assert!(l.forks(), "number {i} forked one chunk only");
        }
    }

    /// Nodes count as lanes do, and a chunk of one frame is judged with its
    /// neighbour and not against its own deadline. Undone (every chunk judged
    /// by itself): three light lanes forked for ever.
    #[test]
    fn nodes_count_and_a_chunk_of_one_frame_is_not_judged_alone() {
        let mut l = quiet_verse(3, 1000);
        l.add_nodes(BLOCK / 2);
        l.judge(&ahead(3));
        assert!(l.forks(), "half a block of buses did not fork");

        let mut l = quiet_verse(3, 1000);
        let (long, one) = (10_666_666, 20_833);
        for _ in 0..2 * SECOND {
            for chunk_ns in [long, one] {
                l.judge(&ChunkAhead { chunk_ns, callback_ns: long + one, ..ahead(3) });
                assert!(!l.forks(), "one frame's deadline was held against three light lanes");
                l.add_lanes(90_000, 3);
            }
        }
    }

    /// **The renderer keeps the rule, and no sample moves with it.** An
    /// offline desk of four lanes on a plain pool, judged as a live one is:
    /// it forks for the first second, then renders alone, and forks again on
    /// the chunk a locate lands in. The same desk walked, and forked
    /// throughout, is the same bits.
    /// Undone (`fork_pool` not asking the gate): the block after the first
    /// second was shared all the same.
    #[test]
    fn a_judged_desk_goes_back_to_one_thread_and_moves_no_sample() {
        if std::env::var_os("TANGENT_FANOUT").is_some() {
            return; // Then the environment decides and not the gate.
        }
        use crate::instrument::Placed;
        use crate::render_golden::{noise, offline};
        use crate::rtwork::FORKED_HERE;
        const FRAMES: usize = 256;
        const BLOCKS: usize = 420;
        let render = |peers: usize, judged: bool| {
            let mut e = offline();
            e.set_offline_fanout_width(peers);
            e.set_clips(
                (0..4)
                    .map(|strip| {
                        let clip = noise(3.0, 0x51 + strip as u32);
                        let len = clip.frames() as u64;
                        Placed { clip, strip, start: 0, offset: 0, len, fade_in: 0, fade_out: 0, gain: 0.5 }
                    })
                    .collect(),
            );
            let mut out = vec![0.0f32; FRAMES * 2];
            for _ in 0..8 {
                e.render_offline(&mut out);
            }
            JUDGE_PLAIN.with(|j| j.set(judged));
            ANSWERS.with(|a| a.borrow_mut().clear());
            e.set_transport(1, 0);
            e.set_rolling(true);
            let mut bits = Vec::with_capacity((BLOCKS + 4) * FRAMES * 2);
            let mut rounds = Vec::with_capacity(BLOCKS + 4);
            for block in 0..BLOCKS + 4 {
                if block == BLOCKS {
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
        assert_eq!(answers.len(), BLOCKS + 4, "judged once a chunk");
        assert!(answers[..180].iter().all(|f| *f), "the first second after the start was not forked");
        assert!(!answers[BLOCKS - 1], "four plain clips still fork after two seconds");
        assert!(answers[BLOCKS..].iter().all(|f| *f), "a locate did not fork");
        for (block, (forks, rounds)) in answers.iter().zip(&rounds).enumerate() {
            assert_eq!(*forks, *rounds > 0, "block {block} was not rendered as it was decided");
        }
    }
}
