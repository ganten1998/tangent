//! **A place for one thread to sleep until another wakes it.**
//!
//! The lane pool (`rtwork`) makes two kinds of thread wait: a worker between
//! rounds, and the audio thread at the end of one, for the last lane. Both
//! have to give the core up and get it back the moment there is something to
//! do, and neither may allocate or poll.
//!
//! **Why not a yield.** On macOS `std::thread::yield_now` is `sched_yield`,
//! and the kernel answers it by dropping the CALLER to the lowest priority
//! for up to 10 ms whenever anything else is queued for the core, whether
//! the caller is a real-time thread or not. An audio block at 256 frames is
//! 5.3 ms, so one yield can cost two of them. A thread asleep here keeps its
//! priority: the wake makes it runnable at once, as the real-time thread it
//! is.
//!
//! **A wake is never lost.** One sent before the sleeper gets here is kept,
//! and the next wait takes it and returns at once. So a waiter raises its
//! flag, looks once more at what it is waiting for, and only then sleeps;
//! whoever finishes in between has either been seen by that look or has left
//! a wake behind. A wake nobody needed any more is kept as well, which is why
//! every waiter looks again after each wait instead of believing it.
//!
//! One sleeper at a time. Any number of threads may wake.

#[cfg(target_os = "macos")]
pub use mach::Parker;
#[cfg(not(target_os = "macos"))]
pub use portable::Parker;

/// macOS: a mach semaphore, the primitive the system's own audio threads
/// sleep on. One system call to sleep, one to wake, and no lock whose holder
/// could be off its core when the audio thread wants it.
#[cfg(target_os = "macos")]
mod mach {
    use std::time::Duration;

    const KERN_SUCCESS: i32 = 0;
    /// Sleepers are woken in the order they came. There is only ever one.
    const SYNC_POLICY_FIFO: i32 = 0;

    /// `mach_timespec_t`: seconds unsigned, nanoseconds signed.
    #[repr(C)]
    struct MachTimespec {
        tv_sec: u32,
        tv_nsec: i32,
    }

    // libsystem, which every Rust binary already links, so no `#[link]`.
    extern "C" {
        static mach_task_self_: u32;
        fn semaphore_create(task: u32, semaphore: *mut u32, policy: i32, value: i32) -> i32;
        fn semaphore_destroy(task: u32, semaphore: u32) -> i32;
        fn semaphore_signal(semaphore: u32) -> i32;
        fn semaphore_timedwait(semaphore: u32, wait_time: MachTimespec) -> i32;
    }

    pub struct Parker(u32);

    impl Parker {
        pub fn new() -> Self {
            let mut port = 0u32;
            // SAFETY: a live out parameter of the declared width, and this
            // process's own task port, which libsystem sets before `main`.
            let kr = unsafe { semaphore_create(mach_task_self_, &mut port, SYNC_POLICY_FIFO, 0) };
            Self(if kr == KERN_SUCCESS { port } else { 0 })
        }

        /// Whether the kernel had a semaphore to give. Without one no wait
        /// sleeps, so nobody may be sent here: the pool then starts no
        /// workers and every lane renders on the caller.
        pub fn works(&self) -> bool {
            self.0 != 0
        }

        /// Sleep until a wake, or for `timeout`. `true` when a wake was
        /// taken. `Duration::ZERO` never sleeps: it takes a wake that is
        /// already there, or answers `false`.
        pub fn wait(&self, timeout: Duration) -> bool {
            let time = MachTimespec {
                tv_sec: u32::try_from(timeout.as_secs()).unwrap_or(u32::MAX),
                // Below a thousand million by construction, so it fits.
                tv_nsec: timeout.subsec_nanos() as i32,
            };
            // SAFETY: a semaphore this value made and still owns. Anything
            // but success is a wait that ended without a wake, and the
            // caller looks again whichever it was.
            unsafe { semaphore_timedwait(self.0, time) == KERN_SUCCESS }
        }

        /// Wake the sleeper, or leave the wake for its next wait.
        pub fn wake(&self) {
            // SAFETY: as above. It can fail only for a semaphore that is
            // gone, and this one lives as long as `self`.
            unsafe { semaphore_signal(self.0) };
        }
    }

    impl Drop for Parker {
        fn drop(&mut self) {
            if self.works() {
                // SAFETY: made by `new`, given back exactly once, and nobody
                // can be asleep on it: a sleeper holds a reference to this.
                unsafe { semaphore_destroy(mach_task_self_, self.0) };
            }
        }
    }
}

/// Everywhere else: a flag under a mutex with a condition variable. The lock
/// is held for the length of one store. Built into the macOS test binary as
/// well, so that both are held to the same tests on the machine at hand.
#[cfg(any(test, not(target_os = "macos")))]
mod portable {
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::time::Duration;

    pub struct Parker {
        woken: Mutex<bool>,
        bell: Condvar,
    }

    impl Parker {
        pub fn new() -> Self {
            Self { woken: Mutex::new(false), bell: Condvar::new() }
        }

        /// Always, here. See the macOS half for what a `false` would mean.
        pub fn works(&self) -> bool {
            true
        }

        /// See the macOS half: the same three answers.
        pub fn wait(&self, timeout: Duration) -> bool {
            let mut woken = self.woken.lock().unwrap_or_else(PoisonError::into_inner);
            if !*woken && !timeout.is_zero() {
                woken = self
                    .bell
                    .wait_timeout_while(woken, timeout, |w| !*w)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            std::mem::take(&mut *woken)
        }

        pub fn wake(&self) {
            *self.woken.lock().unwrap_or_else(PoisonError::into_inner) = true;
            self.bell.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::rtwork::LanePool;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// The two promises every waiter in `rtwork` leans on, on both parkers:
    /// a wake that comes first is kept, and a wait ends by its limit.
    macro_rules! parker_keeps_its_promises {
        ($name:ident, $parker:ty) => {
            #[test]
            fn $name() {
                let p = <$parker>::new();
                assert!(p.works());
                assert!(!p.wait(Duration::ZERO), "a wake nobody sent");
                p.wake();
                assert!(p.wait(Duration::from_secs(20)), "a wake sent first was lost");
                assert!(!p.wait(Duration::ZERO), "one wake was taken twice");

                let t = Instant::now();
                assert!(!p.wait(Duration::from_millis(5)), "a wait nobody ended said it was woken");
                assert!(t.elapsed() >= Duration::from_millis(4), "the wait left early: {:?}", t.elapsed());

                // And across threads, with the sleeper most likely asleep.
                let t = Instant::now();
                std::thread::scope(|s| {
                    s.spawn(|| {
                        std::thread::sleep(Duration::from_millis(5));
                        p.wake();
                    });
                    assert!(p.wait(Duration::from_secs(20)), "the sleeper was not woken");
                });
                assert!(t.elapsed() < Duration::from_secs(10), "the wake was not what ended the wait");
            }
        };
    }
    parker_keeps_its_promises!(a_parker_keeps_an_early_wake_and_its_limit, super::Parker);
    parker_keeps_its_promises!(the_portable_parker_keeps_the_same_promises, super::portable::Parker);

    /// The part of `rtwork.rs` that ships.
    fn shipped_rtwork() -> &'static str {
        include_str!("rtwork.rs")
            .split_once("\n#[cfg(test)]\nmod tests")
            .expect("rtwork.rs has a test module")
            .0
    }

    /// **The audio thread never offers its core away.** `yield_now` and
    /// `sched_yield` drop the caller to the lowest priority for up to 10 ms
    /// on macOS (module docs), so neither word may be in the pool, comments
    /// included: a comment that names the call is where the next one is
    /// copied from. Fails on the barrier as it was before the parker.
    #[test]
    fn the_pool_never_yields_its_core() {
        for word in ["yield_now", "sched_yield"] {
            let at: Vec<usize> = shipped_rtwork()
                .lines()
                .enumerate()
                .filter(|(_, l)| l.contains(word))
                .map(|(n, _)| n + 1)
                .collect();
            assert!(at.is_empty(), "rtwork.rs says {word} on lines {at:?}");
        }
    }

    /// **Handing a round over takes no lock.** Four workers used to wake into
    /// the mutex the caller had just let go of, and a worker taken off its
    /// core while it held one kept the audio thread out. The whole of the
    /// pool is read, so the lock cannot come back one call further down.
    /// Fails on the pool as it was before `Gate::publish`.
    #[test]
    fn the_pool_takes_no_lock() {
        let src = shipped_rtwork();
        let run_list = src
            .split_once("    pub fn run_list(")
            .and_then(|(_, rest)| rest.split_once("\nimpl Drop for LanePool"))
            .expect("run_list, and what follows it")
            .0;
        assert!(run_list.contains("claim("), "the scan is not reading run_list");
        assert!(!run_list.contains(".lock()"), "run_list takes a lock");
        for word in [".lock()", "Mutex", "Condvar"] {
            assert!(!src.contains(word), "rtwork.rs has {word} outside its tests");
        }
    }

    /// Processor time this thread has used, in nanoseconds.
    #[cfg(unix)]
    fn thread_cpu_ns() -> u64 {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: a live out parameter of the declared type.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
        assert_eq!(rc, 0, "no thread clock");
        t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
    }

    /// Hold the calling lane for `ns`, by the clock, so that a slow core or
    /// an unoptimised build does not change the shape of a round.
    fn busy(ns: u64) {
        let t = Instant::now();
        while (t.elapsed().as_nanos() as u64) < ns {
            std::hint::spin_loop();
        }
    }

    /// Run `body` on its own thread and fail, rather than hang the suite, if
    /// it has not come back within `limit`.
    fn within<T: Send + 'static>(limit: Duration, what: &str, body: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        let hand = std::thread::spawn(move || {
            let _ = tx.send(body());
        });
        match rx.recv_timeout(limit) {
            Ok(v) => v,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("{what} did not come back within {limit:?}"),
            Err(_) => match hand.join() {
                Err(why) => std::panic::resume_unwind(why),
                Ok(()) => panic!("{what} ended without an answer"),
            },
        }
    }

    /// **The caller sleeps through a long lane and is back at once when it
    /// ends.** Two lanes, 200 rounds: the caller's is over as soon as a
    /// worker is inside the other one, which lasts 3 ms, longer than one
    /// sleep of the barrier, so every round also holds that a sleep that runs
    /// out only looks again. The lane sleeps, so the only processor time
    /// here that could be the wait's is the caller's own thread's, and that
    /// is what is measured: the process's would count the tests beside this
    /// one. Undone (the old yield in place of the sleep): 13 ms of processor
    /// time a round where the sleep uses under 0.05.
    #[cfg(unix)]
    #[test]
    fn the_caller_sleeps_through_a_long_lane_and_wakes_at_its_end() {
        const ROUNDS: usize = 200;
        let (mut late, cpu, tally) = within(Duration::from_secs(60), "the held lane", || {
            let pool = LanePool::new(1, None, None);
            let base = Instant::now();
            let stamp = || base.elapsed().as_nanos() as u64;
            let (ended, cpu_at) = (AtomicU64::new(0), AtomicU64::new(0));
            let (mut late, mut cpu) = (Vec::with_capacity(ROUNDS), 0u64);
            for _ in 0..ROUNDS {
                let held = AtomicBool::new(false);
                cpu_at.store(thread_cpu_ns(), Ordering::Relaxed);
                pool.run_list(&[0, 1], &|_, hand| {
                    if hand == 0 {
                        // Not before a worker has the other lane, or the
                        // caller would simply take both.
                        while !held.load(Ordering::Acquire) {
                            std::hint::spin_loop();
                        }
                        cpu_at.store(thread_cpu_ns(), Ordering::Relaxed);
                    } else {
                        held.store(true, Ordering::Release);
                        std::thread::sleep(Duration::from_millis(3));
                        ended.store(stamp(), Ordering::Release);
                    }
                });
                late.push(stamp().saturating_sub(ended.load(Ordering::Acquire)));
                cpu += thread_cpu_ns() - cpu_at.load(Ordering::Relaxed);
            }
            (late, cpu, pool.take_tally())
        });
        late.sort_unstable();
        let median = late[ROUNDS / 2];
        println!(
            "back {} us after the lane (median), worst {} us; {} us of processor time a round; {tally:?}",
            median / 1000,
            late[ROUNDS - 1] / 1000,
            cpu / 1000 / ROUNDS as u64,
        );
        assert!(median < 1_000_000, "the caller came back {median} ns after the last lane ended");
        // A tenth of the 600 ms the lanes were held for.
        assert!(cpu < 60_000_000, "the caller used {cpu} ns of processor time while it waited");
        assert_eq!(tally.forks as usize, ROUNDS);
        // Not every one: a caller taken off its core in the middle of its spin
        // comes back to a finished round.
        assert!(tally.parks as usize >= ROUNDS * 9 / 10, "3 ms were waited out without sleeping: {tally:?}");
        assert!(tally.longest_wait_ns >= 2_900_000, "{tally:?}");
        assert!(tally.wait_ns >= tally.longest_wait_ns, "{tally:?}");
        assert!(tally.timeouts >= 1, "a 3 ms lane outlasts a 2 ms sleep: {tally:?}");
    }

    /// Where a stress stops short of its rounds. On a machine full of other
    /// work, which is where the suite runs at a low priority, a round can
    /// take a hundred times as long; that is a shorter test and not a
    /// failure, and a pool that hangs is still caught by [`within`].
    const ENOUGH: Duration = Duration::from_secs(45);

    /// What a stress of the pool found: the rounds it got through, those in
    /// which a lane ran twice or not at all, and the pools' own tallies.
    struct Stress {
        rounds: usize,
        wrong: usize,
        lost: u32,
        parks: u32,
        timeouts: u32,
    }

    /// `rounds` rounds of two to nine lanes, in turn on each of `pools`
    /// pools, dispatched back to back.
    ///
    /// The lengths are chosen to land on the seam. In two rounds of three the
    /// caller waits until a worker has a lane, and that lane then ends around
    /// the moment the caller stops spinning and lies down, which is the only
    /// moment a wake can be lost. The rest are next to nothing, which is when
    /// a worker is late for the next round.
    fn stress(rounds: usize, pools: usize) -> Stress {
        let pools: Vec<LanePool> = (0..pools).map(|_| LanePool::new(4, None, None)).collect();
        let spin = crate::rtwork::CALLER_SPIN.as_nanos() as u64;
        let (mut wrong, mut done) = (0, 0);
        let began = Instant::now();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut roll = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for round in 0..rounds {
            let lanes = 2 + roll(8) as usize;
            // Each list is its own allocation and its own numbers, so a
            // worker holding the round before would run a lane this round
            // does not have.
            let list: Vec<u32> = (0..lanes as u32).map(|i| (round % 7) as u32 * 16 + i).collect();
            let ran: Vec<AtomicUsize> = (0..7 * 16).map(|_| AtomicUsize::new(0)).collect();
            let long = roll(3) != 0;
            let at_the_seam = spin - 3_000 + roll(6_000);
            let taken = AtomicBool::new(false);
            pools[round % pools.len()].run_list(&list, &|lane, hand| {
                if long && hand == 0 {
                    // Not for ever: the workers may have been too late.
                    let t = Instant::now();
                    while !taken.load(Ordering::Relaxed) && t.elapsed() < Duration::from_micros(200) {
                        std::hint::spin_loop();
                    }
                } else if long && !taken.swap(true, Ordering::Relaxed) {
                    busy(at_the_seam);
                } else {
                    busy((lane as u64 % 5) * 150);
                }
                if let Some(r) = ran.get(lane) {
                    r.fetch_add(1, Ordering::Relaxed);
                }
            });
            let once = ran
                .iter()
                .enumerate()
                .all(|(lane, r)| r.load(Ordering::Relaxed) == usize::from(list.contains(&(lane as u32))));
            wrong += usize::from(!once);
            done = round + 1;
            // Each lost wake is 2 ms, so a pool that loses them would reach
            // the watchdog before it reached the end and say nothing of why.
            if pools.iter().map(LanePool::lost_wakes).sum::<u32>() > 100 || began.elapsed() > ENOUGH {
                break;
            }
        }
        let (mut lost, mut parks, mut timeouts) = (0, 0, 0);
        for p in &pools {
            lost += p.lost_wakes();
            let t = p.take_tally();
            parks += t.parks;
            timeouts += t.timeouts;
        }
        Stress { rounds: done, wrong, lost, parks, timeouts }
    }

    /// **No wake is lost, over 200,000 rounds**, and no lane is run twice or
    /// left out.
    ///
    /// A lost wake does not hang: the sleep's limit finds the round finished
    /// 2 ms late, which in a session is a dropout nobody could explain. So
    /// it is counted (`LanePool::lost_wakes`) rather than waited for. A
    /// handful is allowed because a worker can be taken off its core between
    /// its last count and its look at the flag, which looks the same. Undone
    /// (no second look at the count once the flag is up): 101 wakes lost in
    /// 1,888 rounds.
    #[test]
    fn no_wake_is_lost_in_two_hundred_thousand_rounds() {
        const ROUNDS: usize = 200_000;
        let t = Instant::now();
        let s = within(Duration::from_secs(60), "the stress", || stress(ROUNDS, 1));
        println!(
            "{} rounds in {:?}: {} slept, {} sleeps ran out, {} wakes lost",
            s.rounds,
            t.elapsed(),
            s.parks,
            s.timeouts,
            s.lost
        );
        assert_eq!(s.wrong, 0, "rounds that did not run each lane exactly once");
        assert!(s.lost <= 5, "{} wakes were lost in {} rounds", s.lost, s.rounds);
        let (slept, of) = (s.parks as usize, s.rounds);
        assert!(slept > of / 50, "the caller slept in {slept} of {of} rounds, so nothing was tested");
    }

    /// **The same with two pools in turn**, so that every round finds the
    /// other pool's workers still busy with theirs and its own late from the
    /// round before last: what a worker reads of a round has to be that
    /// round's or be refused (`Gate::publish`). Undone (the word not closed
    /// while the job is written): 23 rounds of the test above and one of this
    /// ran a lane twice or not at all.
    #[test]
    fn two_pools_back_to_back_keep_their_rounds_apart() {
        const ROUNDS: usize = 200_000;
        let t = Instant::now();
        let s = within(Duration::from_secs(60), "the stress of two pools", || stress(ROUNDS, 2));
        println!(
            "{} rounds on two pools in {:?}: {} slept, {} sleeps ran out, {} wakes lost",
            s.rounds,
            t.elapsed(),
            s.parks,
            s.timeouts,
            s.lost
        );
        assert_eq!(s.wrong, 0, "rounds that did not run each lane exactly once");
        assert!(s.lost <= 5, "{} wakes were lost in {} rounds", s.lost, s.rounds);
    }

    /// **A hand late out of one round leaves the next round's flag alone.**
    /// It has counted the last lane of round 7 and is held up before it looks
    /// at the flag; the caller leaves, dispatches round 8 and lies down in
    /// it. The wake belongs to round 8's own last hand. No running pool can be
    /// made to stop there, so the two hands are played one after the other.
    /// Undone (the flag taken by whoever finds it up): round 7's hand woke
    /// the caller, and round 8's would have found nobody to wake.
    #[test]
    fn a_hand_late_out_of_a_round_leaves_the_next_ones_flag_up() {
        let pool = LanePool::new(1, None, None);
        assert!(!pool.last_hand_out_of(6), "a caller that was awake was woken");
        pool.lie_down_in(8);
        assert!(!pool.last_hand_out_of(7), "a hand of round 7 woke the caller asleep in round 8");
        assert!(pool.last_hand_out_of(8), "round 8's last hand did not wake its caller");
        assert!(!pool.last_hand_out_of(8), "one sleep was woken twice");
    }

    /// **A worker on its way to lie down hears the next round.** One worker,
    /// two lanes, and a caller that will not finish without it, dispatching
    /// again a different moment later each time, so that some rounds land
    /// between the worker's last look at the word and its sleep. A wake lost
    /// there costs the round a worker until `BERTH_NAP` is over, ten seconds.
    /// Undone (no second look at the word): a round of 10.06 s.
    #[test]
    fn a_worker_lying_down_hears_the_next_round() {
        const ROUNDS: u64 = 100_000;
        let longest = within(Duration::from_secs(60), "the rounds of one worker", || {
            let pool = LanePool::new(1, None, None);
            let mut longest = Duration::ZERO;
            let began = Instant::now();
            for round in 0..ROUNDS {
                let joined = AtomicBool::new(false);
                let t = Instant::now();
                pool.run_list(&[0, 1], &|_, hand| {
                    if hand == 0 {
                        while !joined.load(Ordering::Acquire) {
                            std::hint::spin_loop();
                        }
                    } else {
                        joined.store(true, Ordering::Release);
                    }
                });
                longest = longest.max(t.elapsed());
                if longest > Duration::from_secs(5) || began.elapsed() > ENOUGH {
                    break;
                }
                busy(round % 40 * 50);
            }
            longest
        });
        println!("rounds with one worker, the longest {longest:?}");
        assert!(longest < Duration::from_secs(5), "a worker slept through a round: {longest:?}");
    }

    /// **A lane that panics on a worker while the caller is asleep wakes
    /// it**, and not by the sleep running out: the count and the wake are one
    /// destructor (`MarkDone`), so an unwind cannot take one without the
    /// other. Undone (the unwind counts and does not wake): back 14 ms after
    /// the panic at the median, against 0.1.
    #[test]
    fn a_panic_on_a_worker_wakes_the_sleeping_caller() {
        let (late, parks) = within(Duration::from_secs(60), "the caller of a lane that panicked", || {
            let (mut late, mut parks) = (Vec::new(), 0);
            for _ in 0..40 {
                // A pool each, because the panic takes the worker with it.
                let pool = LanePool::new(1, None, None);
                let held = AtomicBool::new(false);
                let ended: Mutex<Option<Instant>> = Mutex::new(None);
                pool.run_list(&[0, 1], &|_, hand| {
                    if hand == 0 {
                        while !held.load(Ordering::Acquire) {
                            std::hint::spin_loop();
                        }
                    } else {
                        held.store(true, Ordering::Release);
                        std::thread::sleep(Duration::from_micros(500));
                        if let Ok(mut e) = ended.lock() {
                            *e = Some(Instant::now());
                        }
                        // The unwind alone, without the hook's message and
                        // its backtrace, which take longer than the wait.
                        std::panic::resume_unwind(Box::new("the lane"));
                    }
                });
                let ended = ended.lock().expect("ended").expect("the worker's lane ran");
                late.push(ended.elapsed());
                parks += pool.take_tally().parks;
            }
            (late, parks)
        });
        let mut late = late;
        late.sort_unstable();
        println!("back {:?} after the panic (median), worst {:?}, {parks} of 40 slept", late[20], late[39]);
        assert!(parks >= 30, "the caller was not asleep when the lane panicked ({parks} of 40)");
        assert!(late[20] < Duration::from_millis(1), "the panic did not wake the caller: {:?}", late[20]);
    }
}
