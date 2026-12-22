//! **What held a block up**: the record a late callback leaves, and the words
//! the log says about it.
//!
//! The device calls the output callback once per block. When the callback
//! overstays, or is itself called late, the system drops the block and says
//! only that it did. The log could say whether the render had been long; it
//! could not say what the render had been doing, and in the isolated dropouts
//! of December 2026 it had mostly been waiting. So a callback that is late
//! leaves one [`LateBlock`]: how late it was called, where its time went, how
//! much of it the thread spent on a processor, which bay was slowest, and what
//! the window thread was doing meanwhile. The window thread reads the records
//! when the system reports a dropout, reads the machine beside them, and
//! writes one line.
//!
//! **Three hands.** [`CallbackWatch`] belongs to the device's callback and is
//! moved into it. [`BlockWatch`] stands in the engine's shared state: counters
//! any thread may touch, and the reading end of the ring behind a lock that
//! only the window thread takes. [`Reporter`] belongs to the window thread.
//! Nothing the callback calls here takes a lock, allocates, formats or logs.
//!
//! **What a block that is on time pays**: one reading of the thread's own
//! counters (about 1,850 instructions, nearly all of them the system call),
//! five clock reads and a handful of relaxed atomics. The second reading of the
//! counters is made only by a block that is already late.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use tangent_record::audio::this_thread;

// ───────────────────────────────────────────────────────────────────────────
// The limit
// ───────────────────────────────────────────────────────────────────────────

/// **How much of a block's time the system lets a callback have**, percent.
///
/// It is not all of it. Read off this machine's own overload reports, the
/// system gave up on the block at 5.04 ms of 5.333, at 5.507 of 5.805 and at
/// 2.52 of 2.667: 94.5, 94.9 and 94.5 percent, counting everything in the
/// callback. Judged at a hundred percent, a block that took 95 was logged as
/// one that kept its time, and the dropout it made was blamed on the machine.
pub const GIVES_UP_PERCENT: u64 = 94;

/// The time the system lets a callback have, of a block `period_ns` long.
pub fn gives_up_at(period_ns: u64) -> u64 {
    period_ns.saturating_mul(GIVES_UP_PERCENT) / 100
}

/// A stream younger than this, or whose block changed size within it, is one
/// whose device is still changing.
const CHANGING_NS: u64 = 2_000_000_000;

/// A bay is worth naming once its processing took this long.
const SLOW_BAY_NS: u64 = 200_000;

/// Late blocks the ring holds for the window thread.
const RING: usize = 32;

// ───────────────────────────────────────────────────────────────────────────
// The clocks
// ───────────────────────────────────────────────────────────────────────────

/// **The machine's own clock, raw**: on Apple the counter the device stamps
/// its callbacks with, elsewhere nanoseconds since the first reading. Twenty
/// or so instructions, no system call. [`ns_of`] makes nanoseconds of it.
#[inline]
pub fn ticks() -> u64 {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: takes nothing, touches nothing, answers a counter.
        unsafe { mac::mach_absolute_time() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let since = EPOCH.get_or_init(std::time::Instant::now).elapsed();
        u64::try_from(since.as_nanos()).unwrap_or(u64::MAX).max(1)
    }
}

/// `t` of [`ticks`]'s units, in nanoseconds.
#[inline]
pub fn ns_of(t: u64) -> u64 {
    #[cfg(target_os = "macos")]
    {
        let (numer, denom) = mac::timebase();
        t.saturating_mul(numer) / denom
    }
    #[cfg(not(target_os = "macos"))]
    {
        t
    }
}

/// [`ticks`], in nanoseconds.
pub fn now_ns() -> u64 {
    ns_of(ticks())
}

/// **What the calling thread has spent on a processor.** The total anywhere
/// there is a clock for it; the split only where the system keeps one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Processor {
    pub total_ns: u64,
    pub split: Option<Split>,
}

/// The parts of a thread's processor time, where the system keeps them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Split {
    /// In our code, a hosted plugin's included.
    pub user_ns: u64,
    /// In the kernel on our behalf: page faults, wakes, system calls.
    pub kernel_ns: u64,
    /// Of both, what ran on the slower of the two kinds of core.
    pub slow_ns: u64,
    pub cycles: u64,
}

/// **A thread's counters as they are read**, in whatever they count in. They
/// become times in [`Counts::since`] and not before: the difference of two
/// figures already rounded to nanoseconds can make a part a nanosecond longer
/// than the whole.
#[derive(Clone, Copy, Debug)]
struct Counts {
    /// All the time on a processor: ticks when there is a split, and
    /// nanoseconds when there is not.
    total: u64,
    split: Option<CountsSplit>,
}

/// The parts, in [`ticks`], and the cycles.
#[derive(Clone, Copy, Debug)]
struct CountsSplit {
    user: u64,
    kernel: u64,
    slow: u64,
    cycles: u64,
}

impl Counts {
    /// What was spent between `earlier` and this reading. `None` when only one
    /// of them has a split, because the two then count in different things.
    fn since(self, earlier: Self) -> Option<Processor> {
        let total = self.total.saturating_sub(earlier.total);
        match (self.split, earlier.split) {
            (Some(b), Some(a)) => Some(Processor {
                total_ns: ns_of(total),
                split: Some(Split {
                    user_ns: ns_of(b.user.saturating_sub(a.user)),
                    kernel_ns: ns_of(b.kernel.saturating_sub(a.kernel)),
                    slow_ns: ns_of(b.slow.saturating_sub(a.slow)),
                    cycles: b.cycles.saturating_sub(a.cycles),
                }),
            }),
            (None, None) => Some(Processor { total_ns: total, split: None }),
            _ => None,
        }
    }

    /// The calling thread's counters now. Audio-thread safe once
    /// [`prepare`] has run on some other thread.
    fn now() -> Option<Self> {
        #[cfg(target_os = "macos")]
        if let Some(c) = mac::selfcounts() {
            return Some(c);
        }
        #[cfg(unix)]
        {
            let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            // SAFETY: a live, correctly typed local the call writes and
            // nothing else; the clock is this thread's own.
            let ok = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } == 0;
            ok.then(|| Self {
                total: (ts.tv_sec as u64).saturating_mul(1_000_000_000).saturating_add(ts.tv_nsec as u64),
                split: None,
            })
        }
        #[cfg(not(unix))]
        {
            None
        }
    }
}

/// The slower of the machine's two kinds of core, by the system's own name for
/// it, asked once. For the window thread.
pub fn slower_cores() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        #[cfg(target_os = "macos")]
        let name = mac::slower_cores();
        #[cfg(not(target_os = "macos"))]
        let name = None;
        name.unwrap_or_else(|| "slow".to_owned())
    })
}

/// Look up everything the callback will call, on a thread that may wait.
fn prepare() {
    let _ = ns_of(ticks());
    #[cfg(target_os = "macos")]
    mac::look_up();
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Counts, CountsSplit};
    use std::ffi::{c_int, c_void};
    use std::sync::OnceLock;

    #[repr(C)]
    struct TimebaseInfo {
        numer: u32,
        denom: u32,
    }

    extern "C" {
        pub fn mach_absolute_time() -> u64;
        fn mach_timebase_info(info: *mut TimebaseInfo) -> c_int;
        fn mach_host_self() -> u32;
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: u32, out: *mut i32, count: *mut u32) -> c_int;
    }

    /// The counter's nanoseconds per tick, as a fraction. Asked once.
    #[inline]
    pub fn timebase() -> (u64, u64) {
        static BASE: OnceLock<(u64, u64)> = OnceLock::new();
        *BASE.get_or_init(|| {
            let mut info = TimebaseInfo { numer: 0, denom: 0 };
            // SAFETY: a live local of the C struct's own shape.
            let ok = unsafe { mach_timebase_info(&mut info) } == 0;
            if ok && info.numer > 0 && info.denom > 0 {
                (u64::from(info.numer), u64::from(info.denom))
            } else {
                (1, 1)
            }
        })
    }

    /// `thread_selfcounts(kind, buffer, bytes)`: the calling thread's own
    /// counters. It is in the system library and not in its headers, so it is
    /// looked up by name, and a system without it is one where the split is
    /// not known.
    pub type SelfCounts = unsafe extern "C" fn(c_int, *mut c_void, usize) -> c_int;
    static SELFCOUNTS: OnceLock<Option<SelfCounts>> = OnceLock::new();
    /// Its flavour that splits the time by the kind of core: for the faster
    /// kind and then the slower, instructions, cycles, user time and kernel
    /// time, the times in the clock's ticks.
    const BY_KIND_OF_CORE: c_int = 4;

    pub fn look_up() {
        SELFCOUNTS.get_or_init(|| {
            // SAFETY: a NUL-terminated name, looked up in what is loaded.
            let at = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"thread_selfcounts".as_ptr()) };
            // SAFETY: the symbol, where there is one, is this function; its
            // shape is the system library's own.
            (!at.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, SelfCounts>(at) }).and_then(knows_the_split)
        });
    }

    /// `call`, if it answers the one flavour asked of it. A system from before
    /// that flavour has the function and refuses every call, and every block
    /// would pay for the refusal before it asked the other clock.
    pub fn knows_the_split(call: SelfCounts) -> Option<SelfCounts> {
        read(call).map(|_| call)
    }

    fn read(call: SelfCounts) -> Option<Counts> {
        let mut n = [0u64; 8];
        // SAFETY: the buffer is the length it is said to be, and the call
        // writes at most that.
        let ok = unsafe { call(BY_KIND_OF_CORE, n.as_mut_ptr().cast(), size_of_val(&n)) } == 0;
        ok.then(|| counts(&n))
    }

    pub fn selfcounts() -> Option<Counts> {
        read((*SELFCOUNTS.get()?)?)
    }

    pub fn counts(n: &[u64; 8]) -> Counts {
        Counts {
            total: n[2] + n[3] + n[6] + n[7],
            split: Some(CountsSplit { user: n[2] + n[6], kernel: n[3] + n[7], slow: n[6] + n[7], cycles: n[1] + n[5] }),
        }
    }

    /// The system's name for the slower of its two kinds of core. It is not
    /// always a slow one's: a machine whose quicker kind has a name of its own
    /// calls the other its Performance cores.
    pub fn slower_cores() -> Option<String> {
        let mut name = [0u8; 64];
        let mut len = name.len();
        // SAFETY: a NUL-terminated name, and a live local with its own size.
        let ok = unsafe {
            libc::sysctlbyname(
                c"hw.perflevel1.name".as_ptr(),
                name.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        let said = std::ffi::CStr::from_bytes_until_nul(&name).ok()?.to_str().ok()?.trim();
        (ok && !said.is_empty()).then(|| said.to_owned())
    }

    /// `kern.memorystatus_level`: how much memory the system calls free,
    /// percent.
    pub fn memory_level() -> Option<u32> {
        let mut level: c_int = 0;
        let mut len = size_of::<c_int>();
        // SAFETY: a NUL-terminated name, and a live local with its own size.
        let ok = unsafe {
            libc::sysctlbyname(
                c"kern.memorystatus_level".as_ptr(),
                (&mut level as *mut c_int).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        ok.then(|| u32::try_from(level).ok()).flatten()
    }

    /// The machine's decompressions and swap-ins since it started, in pages.
    pub fn memory_churn() -> Option<(u64, u64)> {
        // One send right for the life of the process: every call of
        // `mach_host_self` hands out another.
        static HOST: OnceLock<u32> = OnceLock::new();
        // SAFETY: takes nothing, answers a port name.
        let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
        // SAFETY: a C struct of integers, for which all zeroes is a value.
        let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut count = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: a live local of the struct the flavour fills, and its size
        // in the units the call counts in.
        let ok = unsafe {
            libc::host_statistics64(host, libc::HOST_VM_INFO64, (&mut vm as *mut libc::vm_statistics64).cast(), &mut count)
        } == 0;
        ok.then_some((vm.decompressions, vm.swapins))
    }

    /// **This app's page faults and page-ins since it started**, every thread
    /// of it: the system keeps no such count per thread. The window thread
    /// alone may ask: the call takes the task's lock.
    pub fn app_faults() -> Option<(u32, u32)> {
        const TASK_EVENTS_INFO: u32 = 2;
        // Faults, page-ins, copies on write, messages sent and received,
        // Mach and Unix system calls, context switches.
        let mut events = [0i32; 8];
        let mut count = events.len() as u32;
        // SAFETY: a live local of the flavour's size, and this task's own
        // port, which the system library sets before `main`.
        let ok = unsafe { task_info(mach_task_self_, TASK_EVENTS_INFO, events.as_mut_ptr(), &mut count) } == 0;
        ok.then_some((events[0] as u32, events[1] as u32))
    }
}

// ───────────────────────────────────────────────────────────────────────────
// What one block did
// ───────────────────────────────────────────────────────────────────────────

/// The slowest bay of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlowBay {
    /// `seat * INSERTS + bay`, the engine's own number for it.
    pub flat: u32,
    pub ns: u64,
    /// It ran on one of the pool's threads and not on the callback's, so its
    /// time is not the callback's own.
    pub on_hand: bool,
}

impl SlowBay {
    const FLAT_BITS: u32 = 25;
    const HAND: u64 = 1 << Self::FLAT_BITS;
    const NS_SHIFT: u32 = Self::FLAT_BITS + 1;

    /// The nanoseconds above the rest, so the largest word is the slowest
    /// bay whichever bay it is. The 38 bits they have are four and a half
    /// minutes, and the 25 a bay has hold every seat a desk can have.
    fn pack(self) -> u64 {
        let ns = self.ns.min((1 << (64 - Self::NS_SHIFT)) - 1);
        let hand = if self.on_hand { Self::HAND } else { 0 };
        ns << Self::NS_SHIFT | hand | u64::from(self.flat).min(Self::HAND - 1)
    }

    fn unpack(word: u64) -> Option<Self> {
        (word != 0).then_some(Self {
            flat: (word & (Self::HAND - 1)) as u32,
            ns: word >> Self::NS_SHIFT,
            on_hand: word & Self::HAND != 0,
        })
    }
}

/// What the lane pool did in one block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pool {
    pub forks: u64,
    pub parks: u64,
    pub timeouts: u64,
    pub wait_ns: u64,
    pub longest_wait_ns: u64,
}

/// One callback, in plain numbers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Block {
    /// How long the block is, played.
    pub period_ns: u64,
    /// From the callback before being entered to this one; zero for the first.
    pub gap_ns: u64,
    /// How much later than the best of the last few seconds it was called,
    /// where the device says when the block is due. The input callback's time
    /// is taken off it: where the device calls the input first, the output is
    /// entered later by all the input took, and that is ours and counted in
    /// `input_ns` already.
    pub late_ns: Option<u64>,
    /// What the input callback took on the same thread since the output
    /// callback before this one. The device runs the two in turn and which of
    /// them goes first is its own affair: where the output does, this is the
    /// input of the block before. `None` when none ran here: no input is open,
    /// or it is on a device of its own.
    pub input_ns: Option<u64>,
    pub render_ns: u64,
    /// The whole output callback, the render included.
    pub output_ns: u64,
    /// The output callback's processor time. For [`LateBlock::before`] it is
    /// measured to the next callback's entry, so it holds the system's own
    /// work between the two and the next block's input callback as well.
    pub processor: Option<Processor>,
    pub slowest: Option<SlowBay>,
    /// All the bays that were slow on the callback's own thread, together.
    pub slow_here_ns: u64,
    /// `None` until somebody measures the pool ([`BlockWatch::pool`]).
    pub pool: Option<Pool>,
}

impl Block {
    /// Everything of ours the device waited for: the input callback and the
    /// output callback, which run in turn on its thread.
    pub fn callback_ns(&self) -> u64 {
        self.input_ns.unwrap_or(0).saturating_add(self.output_ns)
    }

    /// It took longer than the system lets it.
    pub fn is_long(&self) -> bool {
        self.period_ns > 0 && self.callback_ns() > gives_up_at(self.period_ns)
    }

    /// **It ended later than the system lets it**, counted as the system
    /// counts: from when the callback was due and not from when it was called.
    /// Its own reports of 21 and 22 December say so: 252 us late with 4,793 in
    /// the callback, and 310 with 5,185 of a block of 5,805, were both given up
    /// on.
    pub fn is_over(&self) -> bool {
        self.period_ns > 0 && self.late_ns.unwrap_or(0).saturating_add(self.callback_ns()) > gives_up_at(self.period_ns)
    }

    /// **The device left us alone for longer than it should have.** Half a
    /// period more than one. After a block that was itself over its time the
    /// gap is that block's doing, up to its own length and two periods for the
    /// device to find its feet.
    pub fn is_after_a_gap(&self, before: &Block) -> bool {
        let period = self.period_ns.max(before.period_ns);
        let fair = if before.is_over() {
            before.callback_ns().saturating_add(period.saturating_mul(2))
        } else {
            period.saturating_mul(3) / 2
        };
        self.period_ns > 0 && self.gap_ns > fair
    }

    /// **Called so late that its ordinary time carried it past the limit.**
    /// Neither the callback nor the gap need be long for this. Not asked
    /// after a long block, whose lateness it would be.
    fn is_pushed_over(&self, before: &Block) -> bool {
        !before.is_long() && self.is_over()
    }

    /// Whether the block leaves a record.
    pub fn is_late(&self, before: &Block) -> bool {
        self.is_long() || self.is_after_a_gap(before) || self.is_pushed_over(before)
    }
}

/// **One late block, as the callback saw it.** Plain numbers and no strings:
/// it is written on the audio thread.
#[derive(Clone, Copy, Debug, Default)]
pub struct LateBlock {
    /// When the callback was entered ([`now_ns`]'s clock).
    pub entered_ns: u64,
    pub now: Block,
    pub before: Block,
    /// How long the stream had run at this block size.
    pub steady_ns: u64,
    pub rolling: bool,
    /// What the window thread was doing when the callback was entered, and
    /// when it was left. Both, because a wait for something the window thread
    /// held is over the moment it lets go, and by the end of the block it may
    /// be doing something else.
    pub window: [Mark; 2],
}

impl LateBlock {
    fn ended_ns(&self) -> u64 {
        self.entered_ns.saturating_add(self.now.output_ns)
    }
}

// ───────────────────────────────────────────────────────────────────────────
// What the window thread is doing
// ───────────────────────────────────────────────────────────────────────────

/// What the window thread can be marked as doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Nothing,
    DrawingAFrame,
    SavingAPluginsState,
    LoadingAPlugin,
    SavingTheProject,
    OpeningTheEngine,
    ShowingAFilePanel,
}

impl Doing {
    const ALL: [Self; 7] = [
        Self::Nothing,
        Self::DrawingAFrame,
        Self::SavingAPluginsState,
        Self::LoadingAPlugin,
        Self::SavingTheProject,
        Self::OpeningTheEngine,
        Self::ShowingAFilePanel,
    ];

    fn words(self) -> &'static str {
        match self {
            // Not "between frames": the window is painted after the mark on
            // drawing it has come down.
            Self::Nothing => "nothing marked",
            Self::DrawingAFrame => "drawing a frame",
            Self::SavingAPluginsState => "saving a plugin's state",
            Self::LoadingAPlugin => "loading a plugin",
            Self::SavingTheProject => "saving the project",
            Self::OpeningTheEngine => "opening the engine",
            Self::ShowingAFilePanel => "showing a file panel",
        }
    }
}

/// What the window thread was doing, and for how long it had been.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub what: Doing,
    pub for_ns: u64,
}

/// The window thread's mark: when it began, above three bits of what it is.
/// The other 61 bits of nanoseconds are seventy years of a machine being on.
static WINDOW: AtomicU64 = AtomicU64::new(0);
/// The window thread itself, as the last frame drawn found it. A mark from
/// any other thread is nobody's: an export loads plugins on its own.
static WINDOW_THREAD: AtomicU64 = AtomicU64::new(0);

fn window_mark(now_ns: u64) -> Mark {
    let word = WINDOW.load(Ordering::Relaxed);
    let what = Doing::ALL.get((word & 7) as usize).copied().unwrap_or_default();
    Mark { what, for_ns: if word == 0 { 0 } else { now_ns.saturating_sub(word >> 3) } }
}

/// Holds a mark up, and puts back the one it covered when it goes.
#[must_use = "the mark comes down when this is dropped"]
pub struct DoingGuard {
    was: Option<u64>,
}

/// **Mark what the window thread is doing**, until the answer is dropped.
/// Marks nest: a plugin's state saved while a frame is drawn is a save, and
/// the frame again after it. On any thread but the window's this does nothing.
pub fn doing(what: Doing) -> DoingGuard {
    let me = this_thread();
    if what == Doing::DrawingAFrame {
        WINDOW_THREAD.store(me, Ordering::Relaxed);
    } else if WINDOW_THREAD.load(Ordering::Relaxed) != me {
        return DoingGuard { was: None };
    }
    DoingGuard { was: Some(WINDOW.swap(now_ns() << 3 | what as u64, Ordering::Relaxed)) }
}

impl Drop for DoingGuard {
    fn drop(&mut self) {
        if let Some(was) = self.was {
            WINDOW.store(was, Ordering::Relaxed);
        }
    }
}

/// A plugin that takes longer than this to give its state is named in the log.
const SLOW_SAVE_NS: u64 = 20_000_000;

/// **Ask a plugin for its state, marked and timed.** A plugin may hold a lock
/// of its own while it writes itself down, and its block waits for the same
/// lock, so a save that took long is logged whether or not a block was late.
pub fn saving_state<T>(who: impl FnOnce() -> String, save: impl FnOnce() -> T) -> T {
    let from = ticks();
    let out = {
        let _mark = doing(Doing::SavingAPluginsState);
        save()
    };
    if let Some(slow) = slow_save(who, ns_of(ticks().saturating_sub(from))) {
        log::info!("{slow}");
    }
    out
}

/// What the log says of a save that took `took_ns`: nothing of a quick one.
fn slow_save(who: impl FnOnce() -> String, took_ns: u64) -> Option<String> {
    (took_ns > SLOW_SAVE_NS).then(|| format!("plugin state: {} took {} ms to give it", who(), took_ns / 1_000_000))
}

// ───────────────────────────────────────────────────────────────────────────
// The engine's shared half
// ───────────────────────────────────────────────────────────────────────────

/// **The part of the watch the engine's threads share.** On cache lines of
/// its own, as the load meter beside it is.
#[repr(align(128))]
#[derive(Debug)]
pub struct BlockWatch {
    /// The block's slowest bay so far ([`SlowBay::pack`]). One word, because
    /// several lanes can run at once.
    slowest: AtomicU64,
    /// What the block's slow bays on the callback's own thread took together.
    slow_here_ns: AtomicU64,
    /// [`SLOW_BAY_NS`] in the clock's own ticks, so a fast bay costs a
    /// subtraction and a compare.
    slow_after: u64,
    /// The thread the callback is on.
    callback: AtomicU64,
    /// When the callback running now was entered ([`ticks`]), or zero between
    /// two.
    inside: AtomicU64,
    /// The host has stopped the stream and started it again.
    started_over: AtomicBool,
    pool_told: AtomicBool,
    forks: AtomicU64,
    parks: AtomicU64,
    timeouts: AtomicU64,
    wait_ns: AtomicU64,
    longest_wait_ns: AtomicU64,
    /// Since the last report, for a dropout no block of ours was late for.
    longest_callback_ns: AtomicU64,
    longest_gap_ns: AtomicU64,
    /// Late blocks the ring had no room for.
    lost: AtomicU64,
    /// The window thread's end of the ring. The callback never touches this
    /// lock.
    late: Mutex<Option<rtrb::Consumer<LateBlock>>>,
}

impl Default for BlockWatch {
    fn default() -> Self {
        prepare();
        #[cfg(target_os = "macos")]
        let slow_after = {
            let (numer, denom) = mac::timebase();
            SLOW_BAY_NS * denom / numer
        };
        #[cfg(not(target_os = "macos"))]
        let slow_after = SLOW_BAY_NS;
        Self {
            slowest: AtomicU64::new(0),
            slow_here_ns: AtomicU64::new(0),
            slow_after,
            callback: AtomicU64::new(0),
            inside: AtomicU64::new(0),
            started_over: AtomicBool::new(false),
            pool_told: AtomicBool::new(false),
            forks: AtomicU64::new(0),
            parks: AtomicU64::new(0),
            timeouts: AtomicU64::new(0),
            wait_ns: AtomicU64::new(0),
            longest_wait_ns: AtomicU64::new(0),
            longest_callback_ns: AtomicU64::new(0),
            longest_gap_ns: AtomicU64::new(0),
            lost: AtomicU64::new(0),
            late: Mutex::new(None),
        }
    }
}

/// Raise `cell` to `to`. A plain load answers for nearly every block.
#[inline]
fn raise(cell: &AtomicU64, to: u64) {
    if to > cell.load(Ordering::Relaxed) {
        cell.fetch_max(to, Ordering::Relaxed);
    }
}

/// Take `cell`'s figure and leave nothing. As [`raise`], the load is what an
/// untouched cell costs.
#[inline]
fn take(cell: &AtomicU64) -> u64 {
    if cell.load(Ordering::Relaxed) == 0 { 0 } else { cell.swap(0, Ordering::Relaxed) }
}

impl BlockWatch {
    /// **The bay `flat` has just run its block**, begun at `began`
    /// ([`ticks`]). Called for every live bay, on whichever thread ran it.
    #[inline]
    pub fn bay(&self, flat: usize, began: u64) {
        let took = ticks().saturating_sub(began);
        if took > self.slow_after {
            self.slow_bay(flat, took);
        }
    }

    #[cold]
    fn slow_bay(&self, flat: usize, took: u64) {
        let bay = SlowBay {
            flat: u32::try_from(flat).unwrap_or(u32::MAX),
            ns: ns_of(took),
            on_hand: this_thread() != self.callback.load(Ordering::Relaxed),
        };
        if !bay.on_hand {
            self.slow_here_ns.fetch_add(bay.ns, Ordering::Relaxed);
        }
        self.slowest.fetch_max(bay.pack(), Ordering::Relaxed);
    }

    /// **What the lane pool did in the block being rendered**, told once a
    /// render. The figures add up over a callback rendered in several passes.
    #[cfg_attr(not(test), allow(dead_code, reason = "the pool's tally is another lane's; one line in the render joins the two"))]
    pub fn pool(&self, forks: u64, parks: u64, timeouts: u64, wait_ns: u64, longest_wait_ns: u64) {
        self.pool_told.store(true, Ordering::Relaxed);
        for (cell, n) in [(&self.forks, forks), (&self.parks, parks), (&self.timeouts, timeouts), (&self.wait_ns, wait_ns)] {
            if n > 0 {
                cell.fetch_add(n, Ordering::Relaxed);
            }
        }
        raise(&self.longest_wait_ns, longest_wait_ns);
    }

    /// **The host is about to stop the stream and start it again.** The
    /// callback cannot always tell by itself: where an input is open on the
    /// same device its thread may go on and call the output again. Only macOS
    /// starts a stream again (`Engine::restart_output`).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn starting_over(&self) {
        self.started_over.store(true, Ordering::Relaxed);
    }

    /// When the callback running now was entered ([`now_ns`]'s clock), or
    /// `None` between two. Its record is in the ring once this says `None`.
    fn running(&self) -> Option<u64> {
        Some(self.inside.load(Ordering::Acquire)).filter(|at| *at != 0).map(ns_of)
    }

    fn take_pool(&self) -> Option<Pool> {
        self.pool_told.load(Ordering::Relaxed).then(|| Pool {
            forks: take(&self.forks),
            parks: take(&self.parks),
            timeouts: take(&self.timeouts),
            wait_ns: take(&self.wait_ns),
            longest_wait_ns: take(&self.longest_wait_ns),
        })
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The callback's half
// ───────────────────────────────────────────────────────────────────────────

/// **How far ahead of its block the callback is usually called.** The device
/// stamps each callback with the time its block is due; the stamp less the
/// clock is the lead, and the best lead of the last few seconds is what being
/// called on time looks like.
#[derive(Clone, Copy, Debug)]
struct Lead {
    /// The best of the window being filled, and of the one before it.
    best: [i64; 2],
    since_ns: u64,
}

impl Lead {
    const WINDOW_NS: u64 = 2_000_000_000;
    const NONE: Self = Self { best: [i64::MIN; 2], since_ns: 0 };

    fn late_by(&mut self, lead: i64, now_ns: u64) -> u64 {
        if now_ns.saturating_sub(self.since_ns) > Self::WINDOW_NS {
            self.best = [i64::MIN, self.best[0]];
            self.since_ns = now_ns;
        }
        self.best[0] = self.best[0].max(lead);
        u64::try_from(self.best[0].max(self.best[1]).saturating_sub(lead)).unwrap_or(0)
    }
}

/// **The device callback's own half of the watch**, moved into the callback:
/// entered first thing, left last thing, and told of each render between.
pub struct CallbackWatch {
    late: rtrb::Producer<LateBlock>,
    /// The entry being timed, in [`ticks`], and the thread's counters at it.
    entered: u64,
    counts: Option<Counts>,
    now: Block,
    before: Block,
    frames: usize,
    /// When the block last changed size, the first block included.
    steady_from_ns: u64,
    lead: Lead,
    window: Mark,
}

impl CallbackWatch {
    /// A watch over a new stream, its reading end left in `shared` for the
    /// window thread. On the thread that opens the stream: it allocates the
    /// ring and looks up what the callback will call.
    pub fn new(shared: &BlockWatch) -> Self {
        prepare();
        let (tx, rx) = rtrb::RingBuffer::new(RING);
        *shared.late.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(rx);
        Self {
            late: tx,
            entered: 0,
            counts: None,
            now: Block::default(),
            before: Block::default(),
            frames: 0,
            steady_from_ns: 0,
            lead: Lead::NONE,
            window: Mark::default(),
        }
    }

    /// The callback has been entered, for `frames` at `rate`. `due_ns` is the
    /// device's own stamp for the block, where it carries one worth reading.
    pub fn enter(&mut self, shared: &BlockWatch, due_ns: Option<i64>, input_ns: Option<u64>, frames: usize, rate: f64) {
        let at = ticks();
        let now_ns = ns_of(at);
        shared.inside.store(at, Ordering::Relaxed);
        shared.slowest.store(0, Ordering::Relaxed);
        shared.slow_here_ns.store(0, Ordering::Relaxed);
        // **A device started again calls from a thread of its own**, whose
        // counters are not the last one's, and it is a stream starting over
        // as much as one that has just opened.
        let me = this_thread();
        let mut moved = shared.callback.load(Ordering::Relaxed) != me;
        if shared.started_over.load(Ordering::Relaxed) {
            shared.started_over.store(false, Ordering::Relaxed);
            moved = true;
        }
        if moved {
            shared.callback.store(me, Ordering::Relaxed);
            self.counts = None;
        }
        // What the input took before the stream's first block is not that
        // block's: it ran beside a stream that was closed.
        let input_ns = input_ns.filter(|_| !moved && self.entered != 0);
        let counts = Counts::now();
        if let (Some(b), Some(a)) = (counts, self.counts) {
            self.before.processor = b.since(a);
        }
        self.counts = counts;
        // One frame either way is one size, converted: the system resamples a
        // device whose rate has moved, and hands over 235 and 236 in turn.
        if moved || self.steady_from_ns == 0 || frames.abs_diff(self.frames) > 1 {
            self.steady_from_ns = now_ns;
            self.lead = Lead::NONE;
        }
        self.frames = frames;
        self.now = Block {
            period_ns: if rate > 0.0 { (frames as f64 / rate * 1e9) as u64 } else { 0 },
            gap_ns: if self.entered == 0 { 0 } else { ns_of(at.saturating_sub(self.entered)) },
            late_ns: due_ns.map(|due| {
                let clock = i64::try_from(now_ns).unwrap_or(i64::MAX);
                self.lead.late_by(due.saturating_sub(clock), now_ns).saturating_sub(input_ns.unwrap_or(0))
            }),
            input_ns,
            ..Block::default()
        };
        self.entered = at;
        self.window = window_mark(now_ns);
    }

    /// One pass of the render has ended, begun at `began` ([`ticks`]).
    pub fn rendered(&mut self, began: u64) {
        self.now.render_ns += ns_of(ticks().saturating_sub(began));
    }

    /// The callback is about to return. Judges the block, and leaves a record
    /// of it when it was late.
    pub fn leave(&mut self, shared: &BlockWatch, rolling: bool) {
        let end = ticks();
        self.now.output_ns = ns_of(end.saturating_sub(self.entered));
        self.now.slowest = SlowBay::unpack(shared.slowest.load(Ordering::Relaxed));
        self.now.slow_here_ns = shared.slow_here_ns.load(Ordering::Relaxed);
        self.now.pool = shared.take_pool();
        raise(&shared.longest_callback_ns, self.now.callback_ns());
        raise(&shared.longest_gap_ns, self.now.gap_ns);
        if self.now.is_late(&self.before) {
            if let (Some(b), Some(a)) = (Counts::now(), self.counts) {
                self.now.processor = b.since(a);
            }
            let entered_ns = ns_of(self.entered);
            let block = LateBlock {
                entered_ns,
                now: self.now,
                before: self.before,
                steady_ns: entered_ns.saturating_sub(self.steady_from_ns),
                rolling,
                window: [self.window, window_mark(ns_of(end))],
            };
            if self.late.push(block).is_err() {
                shared.lost.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.before = self.now;
        // Last, and released: who sees the callback gone finds its record.
        shared.inside.store(0, Ordering::Release);
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The verdict
// ───────────────────────────────────────────────────────────────────────────

/// **What the numbers of one late block allow to be said.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    OurOwnWork,
    InsideABay(u32),
    /// It waited in the render, and this bay may have held most of the wait or
    /// may have been computing.
    PerhapsInsideABay(u32),
    ForTheLanePool,
    ElsewhereInTheRender,
    TheMachineDidNotRunUs,
    TheDeviceWasChanging,
    CannotTell,
}

/// **Judge one late block by its own numbers and by nothing else.**
///
/// What was measured outranks what was merely going on: a block that
/// computed for its whole length is our own work in the stream's first second
/// too, and only a wait nothing here saw is put down to a device that was
/// changing.
///
/// **A block is over its time by how late it was called and by what it then
/// did**, and the system counts the two together. A callback that was too long
/// by itself is judged by itself. One that only being called late carried past
/// the limit is judged the same way, and the machine is named only when the
/// lateness was more than what the callback would be blamed for.
///
/// Places where the numbers look as if they said more than they do:
/// - Time on a processor that was mostly the kernel's is not our own work. The
///   kernel was mending something for us, and the line prints the split.
/// - A bay's own time holds its computing. What it certainly WAITED is its
///   time less everything the thread computed, and that is what must reach
///   half of the block's wait. What it MAY have waited is all its time, and a
///   bay that reaches half only by that is named with a perhaps.
/// - The wait was elsewhere in the render only when the slow bays and the pool
///   cannot have held half of it between them. A hosted plugin waiting for a
///   lock of its own is what these lines are read for, so the words that point
///   away from one are not said on a guess.
/// - A bay that ran on a pool thread did not hold the callback's thread, whose
///   processor time is the one measured here. The callback may have waited for
///   the pool that ran it, and until the pool is measured nobody knows.
/// - The input callback's processor time is not measured. A block whose lost
///   time is mostly there is one nothing can be said of, and the line prints
///   what the input took.
pub fn verdict(late: &LateBlock) -> Verdict {
    let b = &late.now;
    let otherwise = |v: Verdict| if late.steady_ns < CHANGING_NS { Verdict::TheDeviceWasChanging } else { v };
    if !b.is_over() {
        return otherwise(if b.is_after_a_gap(&late.before) { Verdict::TheMachineDidNotRunUs } else { Verdict::CannotTell });
    }
    let whole = b.callback_ns();
    let called_late = if b.is_long() { 0 } else { b.late_ns.unwrap_or(0) };
    if called_late > whole {
        return otherwise(Verdict::TheMachineDidNotRunUs);
    }
    // Asked first, because a thread that waits by spinning is on a processor.
    if b.pool.is_some_and(|p| p.wait_ns.saturating_mul(2) >= whole) {
        return Verdict::ForTheLanePool;
    }
    let Some(on) = b.processor else {
        return otherwise(Verdict::CannotTell);
    };
    let computed = on.total_ns.min(b.output_ns);
    // Nearly all of it, or enough of it to pass the limit with no wait at all.
    if computed.saturating_mul(5) >= whole.saturating_mul(4) || computed > gives_up_at(b.period_ns) {
        if called_late > computed {
            return otherwise(Verdict::TheMachineDidNotRunUs);
        }
        return match on.split {
            Some(s) if s.kernel_ns > s.user_ns => otherwise(Verdict::CannotTell),
            _ => Verdict::OurOwnWork,
        };
    }
    let waited = b.output_ns - computed;
    if b.input_ns.unwrap_or(0) > waited {
        return otherwise(Verdict::CannotTell);
    }
    if called_late > waited {
        return otherwise(Verdict::TheMachineDidNotRunUs);
    }
    let half = |held: u64| held.saturating_mul(2) >= waited;
    let here = b.slowest.filter(|s| !s.on_hand);
    if let Some(bay) = here.filter(|bay| half(bay.ns.saturating_sub(computed))) {
        return Verdict::InsideABay(bay.flat);
    }
    if b.pool.is_some_and(|p| half(p.wait_ns)) {
        return Verdict::ForTheLanePool;
    }
    let in_the_render = b.render_ns.saturating_sub(computed);
    let for_an_unmeasured_pool = b.pool.is_none() && b.slowest.is_some_and(|s| s.on_hand);
    if !half(in_the_render) || for_an_unmeasured_pool {
        return otherwise(Verdict::CannotTell);
    }
    let accounted = b.slow_here_ns.max(here.map_or(0, |s| s.ns)).saturating_add(b.pool.map_or(0, |p| p.wait_ns));
    otherwise(match here {
        _ if half(in_the_render.saturating_sub(accounted)) => Verdict::ElsewhereInTheRender,
        Some(bay) if half(bay.ns) => Verdict::PerhapsInsideABay(bay.flat),
        _ => Verdict::CannotTell,
    })
}

impl Verdict {
    /// The verdict's words. `bay` names a bay by the engine's number for it.
    pub fn words(self, bay: &dyn Fn(u32) -> String) -> String {
        match self {
            Self::OurOwnWork => "our own work".to_owned(),
            Self::InsideABay(flat) => format!("waited inside {}", bay(flat)),
            Self::PerhapsInsideABay(flat) => format!("waited in the render, perhaps inside {}", bay(flat)),
            Self::ForTheLanePool => "waited for the lane pool".to_owned(),
            Self::ElsewhereInTheRender => "waited elsewhere in the render".to_owned(),
            Self::TheMachineDidNotRunUs => "the machine did not run us".to_owned(),
            Self::TheDeviceWasChanging => "the device was changing".to_owned(),
            Self::CannotTell => "cannot tell".to_owned(),
        }
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The machine
// ───────────────────────────────────────────────────────────────────────────

/// **The machine, and this app in it, at one moment.** Every figure is `None`
/// where the system does not say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Machine {
    pub at_ns: u64,
    pub load: Option<f64>,
    /// How much memory the system calls free, percent.
    pub memory_level: Option<u32>,
    /// Pages the whole machine has decompressed and swapped in, ever.
    pub decompressions: Option<u64>,
    pub swap_ins: Option<u64>,
    /// This app's page faults and page-ins, all its threads together, ever.
    /// The system's counters are 32 bits wide and wrap.
    pub faults: Option<u32>,
    pub page_ins: Option<u32>,
}

impl Machine {
    /// Read it now. On the window thread, never on the audio thread.
    pub fn read() -> Self {
        #[cfg_attr(windows, allow(unused_mut))]
        let mut m = Self { at_ns: now_ns(), ..Self::default() };
        #[cfg(any(target_os = "macos", target_os = "freebsd"))]
        {
            let mut load = [0.0f64; 1];
            // SAFETY: room for the one figure asked for.
            if unsafe { libc::getloadavg(load.as_mut_ptr(), 1) } == 1 {
                m.load = Some(load[0]);
            }
        }
        #[cfg(target_os = "linux")]
        {
            let said = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
            m.load = said.split(' ').next().and_then(|l| l.parse().ok());
        }
        #[cfg(target_os = "macos")]
        {
            m.memory_level = mac::memory_level();
            (m.decompressions, m.swap_ins) = mac::memory_churn().unzip();
            (m.faults, m.page_ins) = mac::app_faults().unzip();
        }
        m
    }

    /// This reading in words, against the earlier `base`.
    fn say(&self, base: &Machine) -> String {
        let mut said = Vec::new();
        if let Some(l) = self.load {
            said.push(format!("load {l:.0}"));
        }
        if let Some(l) = self.memory_level {
            said.push(format!("free memory level {l}%"));
        }
        if let (Some(b), Some(a)) = (self.decompressions, base.decompressions) {
            said.push(format!("+{} decompressions", b.saturating_sub(a)));
        }
        if let (Some(b), Some(a)) = (self.swap_ins, base.swap_ins) {
            said.push(format!("+{} swap-ins", b.saturating_sub(a)));
        }
        let mut out = if said.is_empty() { "machine: not measured".to_owned() } else { format!("machine: {}", said.join(", ")) };
        if let (Some(b), Some(a)) = (self.faults, base.faults) {
            out += &format!("; the app's page faults +{}", b.wrapping_sub(a));
            if let (Some(b), Some(a)) = (self.page_ins, base.page_ins) {
                out += &format!(", page-ins +{}", b.wrapping_sub(a));
            }
        }
        if base.at_ns < self.at_ns {
            out += &format!(", over the last {} s", (self.at_ns - base.at_ns).div_ceil(1_000_000_000));
        }
        out
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The window thread's half
// ───────────────────────────────────────────────────────────────────────────

/// How often the machine is read to have something to compare a dropout with.
const BASELINE_EVERY_NS: u64 = 10_000_000_000;
/// A late block that ended this long before the system complained is one the
/// system let pass.
const LET_PASS_NS: u64 = 5_000_000_000;
/// Late blocks one line spells out.
const SPELT_OUT: usize = 4;
/// Late blocks kept for the line that is coming: five seconds of 64 frames at
/// 48 kHz with every one of them late.
const KEPT: usize = 4_096;
/// **How long the system must have been quiet before a dropout's line is
/// written.** It complains when it gives up on the block, at about 94 percent
/// of it, and the callback may run on for milliseconds after that: written at
/// once, the line said no block of ours was late and the block's record came
/// in behind it.
const SETTLED_NS: u64 = 100_000_000;
/// The longest a line waits, for a burst that goes on or for a callback that
/// does not come back.
const LONGEST_WAIT_NS: u64 = 1_000_000_000;
/// **Whole lines the log is given before it is given short ones**, and the
/// quiet it takes to have whole ones again. The worst hour in one log held 203
/// dropouts, and the log keeps half a megabyte: at two kilobytes a line, one
/// bad evening would have pushed out every line worth comparing it with.
const WHOLE_LINES: u32 = 20;
const QUIET_NS: u64 = 600_000_000_000;

/// A dropout counted and not yet written about.
#[derive(Clone, Copy, Debug)]
struct Counted {
    since_ns: u64,
    /// The count as last seen, and when it last moved.
    total: u64,
    moved_ns: u64,
}

/// What there is to do about the dropouts counted so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// There is a line to write, and it is too early to write it.
    Soon(std::time::Duration),
    Now,
}

/// **The window thread's half**: the late blocks no line has printed yet, and
/// the machine as it was a while ago.
#[derive(Debug, Default)]
pub struct Reporter {
    kept: VecDeque<LateBlock>,
    /// Late blocks whose records had no room, and when that was last found.
    lost: u64,
    lost_at_ns: u64,
    /// Late blocks since the last report that no complaint came near.
    let_pass: u64,
    /// Blocks since the last report whose render ran past the limit and whose
    /// record came in, or was counted as lost.
    long_renders: u64,
    counted: Option<Counted>,
    /// A callback the last line left running, by when it was entered.
    left_running: Option<u64>,
    /// Whole lines written since `lines_from_ns`, and when the last line of
    /// either kind was.
    lines: u32,
    lines_from_ns: u64,
    last_line_ns: u64,
    /// The machine's last reading and the one before it. Two, because the
    /// last can have been taken after the dropout it is wanted for.
    baseline: [Option<Machine>; 2],
}

/// Everything one dropout line is written from.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub at_ns: u64,
    /// Oldest first.
    pub blocks: Vec<LateBlock>,
    /// Late blocks beside those, whose records had no room.
    pub more: u64,
    /// Late blocks from well before the system complained.
    pub let_pass: u64,
    /// Renders that ran past their time and are accounted for, by a record or
    /// as one that had no room.
    pub long_renders: u64,
    /// A callback already past its time and still running, by when it was
    /// entered.
    pub running: Option<u64>,
    /// When the system first and last complained since the last report.
    pub complained: Option<(u64, u64)>,
    /// How long a block is, or zero before one has been timed.
    pub period_ns: u64,
    /// Since the last report.
    pub longest_callback_ns: u64,
    pub longest_render_ns: u64,
    pub longest_gap_ns: u64,
    pub machine: Machine,
    pub baseline: Option<Machine>,
    /// The log has had its whole lines for now.
    pub short: bool,
}

impl Reporter {
    /// **Every pass of the window's housekeeping**: empty the ring, so a
    /// burst has room, let go of the late blocks the system let pass, and read
    /// the machine now and then. `now_ns` is [`now_ns`]'s.
    pub fn poll(&mut self, watch: &BlockWatch, now_ns: u64) {
        self.collect(watch, now_ns);
        self.forget_before(self.counted.map_or(now_ns, |c| c.since_ns).saturating_sub(LET_PASS_NS));
        if self.baseline[0].is_none_or(|m| now_ns.saturating_sub(m.at_ns) >= BASELINE_EVERY_NS) {
            self.baseline = [Some(Machine::read()), self.baseline[0]];
        }
    }

    fn collect(&mut self, watch: &BlockWatch, now_ns: u64) {
        if let Some(late) = watch.late.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            while let Ok(block) = late.pop() {
                self.long_renders += u64::from(block.now.render_ns > gives_up_at(block.now.period_ns));
                self.kept.push_back(block);
            }
        }
        let lost = take(&watch.lost);
        if lost > 0 {
            self.lost += lost;
            self.long_renders += lost;
            self.lost_at_ns = now_ns;
        }
        while self.kept.len() > KEPT {
            self.kept.pop_front();
            self.lost += 1;
        }
    }

    /// Late blocks that ended before `from` were let pass: they are counted as
    /// that, and are none of the next line's.
    fn forget_before(&mut self, from: u64) {
        while self.kept.front().is_some_and(|b| b.ended_ns() < from) {
            self.kept.pop_front();
            self.let_pass += 1;
        }
        if self.lost_at_ns < from {
            self.let_pass += std::mem::take(&mut self.lost);
        }
    }

    /// **Whether to write the line now.** `total` is the dropouts counted so
    /// far and `seen` how many of them have been written about. A line waits
    /// for the system to have been quiet a moment and for the callback it
    /// complained of to have returned, and no longer than a second. One that
    /// went out with a callback still running is followed by another when the
    /// callback's record comes in.
    pub fn due(&mut self, watch: &BlockWatch, total: u64, seen: u64, now_ns: u64) -> Due {
        if self.left_running.is_some_and(|at| self.kept.iter().any(|b| b.entered_ns == at)) {
            return Due::Now;
        }
        if total <= seen {
            self.counted = None;
            return Due::Nothing;
        }
        let c = self.counted.get_or_insert(Counted { since_ns: now_ns, total, moved_ns: now_ns });
        if c.total != total {
            (c.total, c.moved_ns) = (total, now_ns);
        }
        let running = watch.running().is_some_and(|entered| entered <= c.moved_ns);
        let settled = !running && now_ns.saturating_sub(c.moved_ns) >= SETTLED_NS;
        if settled || now_ns.saturating_sub(c.since_ns) >= LONGEST_WAIT_NS {
            Due::Now
        } else {
            Due::Soon(std::time::Duration::from_nanos(SETTLED_NS))
        }
    }

    /// **A new stream has been opened**: what the last one's callback left is
    /// not this one's, and its bays are numbered by an engine that is gone.
    pub fn new_stream(&mut self) {
        *self = Self {
            lines: self.lines,
            lines_from_ns: self.lines_from_ns,
            last_line_ns: self.last_line_ns,
            baseline: self.baseline,
            ..Self::default()
        };
    }

    /// Whether the line being written at `now_ns` is a short one.
    fn is_short(&mut self, now_ns: u64) -> bool {
        let quiet = now_ns.saturating_sub(self.last_line_ns) > QUIET_NS;
        let slow = self.lines < WHOLE_LINES && now_ns.saturating_sub(self.lines_from_ns) > QUIET_NS;
        if quiet || slow {
            (self.lines, self.lines_from_ns) = (0, now_ns);
        }
        self.last_line_ns = now_ns;
        let short = self.lines >= WHOLE_LINES;
        self.lines += u32::from(!short);
        short
    }

    /// **What there is to say about the dropouts just counted**, and it is
    /// said once: the blocks and the longest figures start over.
    pub fn report(&mut self, watch: &BlockWatch, period_ns: u64, longest_render_ns: u64, complained: Option<(u64, u64)>) -> Report {
        // Asked before the ring is emptied, so the record of a callback that
        // returns between the two is found there.
        let running = watch.running();
        let machine = Machine::read();
        self.collect(watch, machine.at_ns);
        let counted = self.counted.take().map(|c| c.since_ns);
        let since = complained.map(|(first, _)| first).or(counted).unwrap_or(machine.at_ns);
        self.forget_before(since.saturating_sub(LET_PASS_NS));
        let blocks: Vec<_> = self.kept.drain(..).collect();
        let running = running.filter(|at| {
            machine.at_ns.saturating_sub(*at) > gives_up_at(period_ns) && !blocks.iter().any(|b| b.entered_ns == *at)
        });
        self.left_running = running;
        let from = blocks.first().map_or(since, |b| b.entered_ns.min(since));
        Report {
            at_ns: machine.at_ns,
            more: std::mem::take(&mut self.lost),
            let_pass: std::mem::take(&mut self.let_pass),
            long_renders: std::mem::take(&mut self.long_renders),
            running,
            complained,
            period_ns,
            longest_callback_ns: take(&watch.longest_callback_ns),
            longest_render_ns,
            longest_gap_ns: take(&watch.longest_gap_ns),
            machine,
            baseline: self.baseline.iter().flatten().find(|m| m.at_ns < from).or(self.baseline.iter().flatten().last()).copied(),
            short: self.is_short(machine.at_ns),
            blocks,
        }
    }
}

/// Nanoseconds as whole microseconds.
fn us(ns: u64) -> u64 {
    ns / 1_000
}

/// `n` of what `one` is one of.
fn many(n: u64, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// How long before `now` the moment `then` was.
fn ago(now: u64, then: u64) -> String {
    format!("{:.3} s", now.saturating_sub(then) as f64 / 1e9)
}

impl LateBlock {
    /// The block in words. `bay` names a bay by the engine's number for it,
    /// as it was at the time it is given.
    fn say(&self, bay: &dyn Fn(u32, u64) -> String) -> String {
        let b = &self.now;
        let mut said = Vec::new();
        match b.late_ns {
            Some(l) => said.push(format!("called {} us late", us(l))),
            None => said.push("no telling how late it was called".to_owned()),
        }
        if b.is_after_a_gap(&self.before) {
            said.push(format!("{} us after the callback before it", us(b.gap_ns)));
        }
        let input = b.input_ns.map_or(String::new(), |ns| format!("input {}, ", us(ns)));
        said.push(format!(
            "callback {} of {} us (the system gives up at about {}): {input}render {}",
            us(b.callback_ns()),
            us(b.period_ns),
            us(gives_up_at(b.period_ns)),
            us(b.render_ns),
        ));
        said.push(match b.processor {
            Some(p) => {
                let on = p.total_ns.min(b.output_ns);
                let split = p.split.map_or(String::new(), |s| {
                    let slow = if us(s.slow_ns) == 0 { "none".to_owned() } else { us(s.slow_ns).to_string() };
                    let speed = if p.total_ns == 0 {
                        String::new()
                    } else {
                        format!(", at {:.1} GHz", s.cycles as f64 / p.total_ns as f64)
                    };
                    let kind = slower_cores();
                    format!(" ({} in our code, {} in the kernel, {slow} on {kind} cores{speed})", us(s.user_ns), us(s.kernel_ns))
                });
                format!("on a processor {} us{split}, waiting {} us", us(on), us(b.output_ns - on))
            }
            None => "processor time: not measured".to_owned(),
        });
        said.push(match b.slowest {
            Some(s) => {
                let hand = if s.on_hand { ", on a pool thread" } else { "" };
                let others = b.slow_here_ns.saturating_sub(if s.on_hand { 0 } else { s.ns });
                let others = if us(others) == 0 { String::new() } else { format!(", and other slow bays {}", us(others)) };
                format!("slowest bay: {} {} us{hand}{others}", bay(s.flat, self.entered_ns), us(s.ns))
            }
            None => format!("no bay over {} us", us(SLOW_BAY_NS)),
        });
        said.push(match b.pool {
            Some(p) if p.forks == 0 => "pool: 0 forks".to_owned(),
            Some(p) => format!(
                "pool: {} forks, waited {} us, {} at the longest, {} parks, {} timeouts",
                p.forks,
                us(p.wait_ns),
                us(p.longest_wait_ns),
                p.parks,
                p.timeouts
            ),
            None => "pool: not measured".to_owned(),
        });
        said.push(if self.rolling { "playing" } else { "stopped" }.to_owned());
        let mark = |m: Mark| match m.what {
            Doing::Nothing => m.what.words().to_owned(),
            what => format!("{} for {} ms", what.words(), m.for_ns / 1_000_000),
        };
        let [at_entry, at_exit] = self.window;
        said.push(if at_entry.what == at_exit.what {
            format!("window: {}", mark(at_exit))
        } else {
            format!("window: {} as it began, {} as it ended", mark(at_entry), mark(at_exit))
        });
        said.push(format!("the block before: {} us", us(self.before.callback_ns())));
        said.join("; ")
    }

    /// The block's verdict in words.
    fn verdict_in_words(&self, bay: &dyn Fn(u32, u64) -> String) -> String {
        verdict(self).words(&|flat| bay(flat, self.entered_ns))
    }
}

impl Report {
    /// **What a dropout's line says after its count.** The late blocks first,
    /// oldest first, then the machine, and what the numbers allow to be said
    /// of them last. `over` is the render's own count of blocks past the limit
    /// since the last report, for those no record accounts for. `bay` names a
    /// bay by the engine's number for it, as it was at the time it is given.
    pub fn say(&self, over: u64, bay: &dyn Fn(u32, u64) -> String) -> String {
        if self.period_ns == 0 && self.blocks.is_empty() {
            return "the render has not timed a block yet; cannot tell".to_owned();
        }
        let mut said = Vec::new();
        let shown = &self.blocks[..self.blocks.len().min(SPELT_OUT)];
        let more = self.more + (self.blocks.len() - shown.len()) as u64;
        // Each verdict once, in the order the blocks came.
        let mut verdicts: Vec<String> = Vec::new();
        for w in if self.short { &self.blocks } else { shown }.iter().map(|b| b.verdict_in_words(bay)) {
            if !verdicts.contains(&w) {
                verdicts.push(w);
            }
        }
        let verdicts = if verdicts.is_empty() { Verdict::CannotTell.words(&|_| String::new()) } else { verdicts.join(", then ") };
        if self.short {
            let late = self.blocks.len() as u64 + self.more;
            let quiet = QUIET_NS / 60_000_000_000;
            return format!("in short until {quiet} minutes pass without a dropout: {}; {verdicts}", many(late, "late block"));
        }
        for block in shown {
            let mut words = format!("{} before this line: {}", ago(self.at_ns, block.entered_ns), block.say(bay));
            if self.blocks.len() > 1 {
                words += &format!(" [{}]", block.verdict_in_words(bay));
            }
            said.push(words);
        }
        if let Some(at) = self.running {
            said.push(format!("a callback entered {} before this line is still running, and its record will follow", ago(self.at_ns, at)));
        }
        if shown.is_empty() {
            let kept = match (over.saturating_sub(self.long_renders), self.let_pass, self.running) {
                (0, 0, None) => "no block of ours was late since the last report".to_owned(),
                (0, _, None) => "no block of ours was late near it".to_owned(),
                (0, _, Some(_)) => "no other block of ours was late near it".to_owned(),
                (n, ..) => format!("{} past the limit since the last report left no record", many(n, "render")),
            };
            said.push(format!(
                "{kept} (longest callback {} of {} us, longest render {}, longest gap between callbacks {})",
                us(self.longest_callback_ns),
                us(self.period_ns),
                us(self.longest_render_ns),
                us(self.longest_gap_ns),
            ));
        } else if more > 0 {
            said.push(format!("and {more} more"));
        }
        if self.let_pass > 0 {
            said.push(format!("{} the system let pass", many(self.let_pass, "earlier late block")));
        }
        if let Some((first, last)) = self.complained {
            let when = if first == last {
                ago(self.at_ns, last)
            } else {
                format!("first {} and last {}", ago(self.at_ns, first), ago(self.at_ns, last))
            };
            said.push(format!("the system complained {when} before this line"));
        }
        said.push(self.machine.say(&self.baseline.unwrap_or(self.machine)));
        said.push(verdicts);
        said.join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const US: u64 = 1_000;

    fn bay(flat: u32) -> String {
        format!("bay {flat}")
    }

    /// The same, for a line, which also says when.
    fn seat(flat: u32, _at_ns: u64) -> String {
        bay(flat)
    }

    /// Time on a processor: `user` and `kernel` microseconds.
    fn on(user: u64, kernel: u64) -> Option<Processor> {
        Some(Processor {
            total_ns: (user + kernel) * US,
            split: Some(Split { user_ns: user * US, kernel_ns: kernel * US, slow_ns: 0, cycles: user * 4_000 }),
        })
    }

    /// A block of 256 frames at 48 kHz in a stream a minute old, whose
    /// callback took `output` microseconds, all but ten of them rendering.
    fn late(output: u64, processor: Option<Processor>) -> LateBlock {
        LateBlock {
            entered_ns: 60_000_000_000,
            now: Block {
                period_ns: 5_333_333,
                gap_ns: 5_333_333,
                late_ns: Some(0),
                input_ns: Some(8 * US),
                render_ns: output.saturating_sub(10) * US,
                output_ns: output * US,
                processor,
                ..Block::default()
            },
            before: Block { period_ns: 5_333_333, output_ns: 900 * US, ..Block::default() },
            steady_ns: 60_000_000_000,
            ..LateBlock::default()
        }
    }

    fn slow(flat: u32, us: u64) -> Option<SlowBay> {
        Some(SlowBay { flat, ns: us * US, on_hand: false })
    }

    /// **The verdict says each of its things when the numbers do, and not when
    /// they fall short.** Revert check: with `CannotTell` for a mostly-kernel
    /// block taken out, the second assertion reads our own work.
    #[test]
    fn the_verdict_says_what_the_numbers_say_and_no_more() {
        // Computing for nearly all of it.
        assert_eq!(verdict(&late(6_600, on(6_300, 100))), Verdict::OurOwnWork);
        // On a processor all along, and the kernel's work, not ours.
        assert_eq!(verdict(&late(6_600, on(300, 6_100))), Verdict::CannotTell);

        // One bay held the wait.
        let mut b = late(6_660, on(410, 130));
        b.now.slowest = slow(7, 6_020);
        assert_eq!(verdict(&b), Verdict::InsideABay(7));

        // The pool held it, asleep or spinning.
        let mut b = late(6_660, on(500, 100));
        b.now.pool = Some(Pool { forks: 1, wait_ns: 5_900 * US, longest_wait_ns: 5_900 * US, ..Pool::default() });
        assert_eq!(verdict(&b), Verdict::ForTheLanePool);
        b.now.processor = on(6_500, 0);
        assert_eq!(verdict(&b), Verdict::ForTheLanePool, "a thread that waits by spinning was called our own work");
        b.now.pool = Some(Pool::default());
        assert_eq!(verdict(&b), Verdict::OurOwnWork);

        // The block of 22 December: 5,361 us of 5,333 in the render, 331 of
        // them in our code and 2,600 in the kernel, no fork. More waiting
        // than work, and nothing says for what.
        let mut b = late(5_371, on(331, 2_600));
        b.now.pool = Some(Pool::default());
        assert_eq!(verdict(&b), Verdict::ElsewhereInTheRender);

        // The time went around the render: in the input callback, or in what
        // stands between the render and the end of the callback.
        let mut b = late(1_000, on(900, 0));
        b.now.input_ns = Some(5_600 * US);
        assert_eq!(verdict(&b), Verdict::CannotTell);
        let mut b = late(6_600, on(500, 0));
        b.now.render_ns = 600 * US;
        assert_eq!(verdict(&b), Verdict::CannotTell);
        // No clock for the thread's processor time.
        assert_eq!(verdict(&late(6_600, None)), Verdict::CannotTell);

        // Left alone by the device for three periods, and quick when called.
        let mut b = late(900, None);
        b.now.gap_ns = 16_000 * US;
        assert_eq!(verdict(&b), Verdict::TheMachineDidNotRunUs);
        // The same in the stream's first second, and a wait there nothing saw.
        b.steady_ns = 1_000_000_000;
        assert_eq!(verdict(&b), Verdict::TheDeviceWasChanging);
        let mut b = late(6_600, on(500, 100));
        b.steady_ns = 1_000_000_000;
        assert_eq!(verdict(&b), Verdict::TheDeviceWasChanging);
        // What was measured stands there too.
        b.now.slowest = slow(7, 6_020);
        assert_eq!(verdict(&b), Verdict::InsideABay(7));
        b.now.processor = on(6_500, 0);
        assert_eq!(verdict(&b), Verdict::OurOwnWork);

        let said: Vec<String> = [
            Verdict::OurOwnWork,
            Verdict::InsideABay(7),
            Verdict::PerhapsInsideABay(7),
            Verdict::ForTheLanePool,
            Verdict::ElsewhereInTheRender,
            Verdict::TheMachineDidNotRunUs,
            Verdict::TheDeviceWasChanging,
            Verdict::CannotTell,
        ]
        .into_iter()
        .map(|v| v.words(&bay))
        .collect();
        assert_eq!(
            said,
            [
                "our own work",
                "waited inside bay 7",
                "waited in the render, perhaps inside bay 7",
                "waited for the lane pool",
                "waited elsewhere in the render",
                "the machine did not run us",
                "the device was changing",
                "cannot tell"
            ]
        );
    }

    /// **A bay is blamed for the wait it certainly held**, and one that may
    /// have computed all it took gets a perhaps. The rest of the render is not
    /// blamed while a bay may have held the wait: those words send somebody
    /// away from the plugin. Revert checks: with the bay's whole time taken for
    /// a wait the first reads `InsideABay(7)`; with the bays not taken off the
    /// render's wait the first and the third read `ElsewhereInTheRender`.
    #[test]
    fn a_bay_is_blamed_only_for_the_wait_it_certainly_held() {
        let mut b = late(9_000, on(3_000, 0));
        b.now.slowest = slow(7, 5_500);
        assert_eq!(verdict(&b), Verdict::PerhapsInsideABay(7), "2.5 ms of the 6 it waited are certain");
        b.now.slowest = slow(7, 2_000);
        assert_eq!(verdict(&b), Verdict::ElsewhereInTheRender);
        // Two plugins of 2.9 ms each held it between them, and neither half.
        b.now.slowest = slow(7, 2_900);
        b.now.slow_here_ns = 5_800 * US;
        assert_eq!(verdict(&b), Verdict::CannotTell);
        assert!(b.say(&seat).contains("slowest bay: bay 7 2900 us, and other slow bays 2900;"), "{}", b.say(&seat));
    }

    /// **However much the thread computed, a bay that certainly held most of
    /// the wait is named.** The block of 22 December at 06:04 with a plugin in
    /// it: 2,931 us on a processor of 5,371, and a bay of 5,200, which waited
    /// for 2,269 of the 2,440 at the least. But a thread that computed past
    /// the limit is our own work whatever it also waited for. Revert check:
    /// with a bay named only when the block computed for under half its time
    /// the first reads `PerhapsInsideABay(7)`.
    #[test]
    fn a_bay_that_held_the_wait_is_named_in_a_block_that_also_computed() {
        let mut b = late(5_371, on(331, 2_600));
        b.now.pool = Some(Pool::default());
        b.now.slowest = slow(7, 5_200);
        assert_eq!(verdict(&b), Verdict::InsideABay(7));
        let mut b = late(9_000, on(6_000, 100));
        b.now.slowest = slow(7, 8_900);
        assert_eq!(verdict(&b), Verdict::OurOwnWork, "6.1 ms of computing were over the limit by themselves");
    }

    /// **A bay that ran on a pool thread did not hold the callback's**, whose
    /// processor time is the one measured; and the callback may have waited for
    /// the pool that ran it, so the rest of the render is not blamed either
    /// until somebody has measured the pool. Revert checks: with `on_hand` not
    /// asked this reads `InsideABay(7)`, and with the unmeasured pool not asked
    /// for `ElsewhereInTheRender`.
    #[test]
    fn a_bay_on_a_pool_thread_is_not_blamed_for_the_callbacks_wait() {
        let mut b = late(6_660, on(410, 130));
        b.now.slowest = Some(SlowBay { flat: 7, ns: 6_020 * US, on_hand: true });
        assert_eq!(verdict(&b), Verdict::CannotTell);
        b.now.pool = Some(Pool { forks: 1, wait_ns: 5_000 * US, ..Pool::default() });
        assert_eq!(verdict(&b), Verdict::ForTheLanePool);
        b.now.pool = Some(Pool { forks: 1, wait_ns: 200 * US, ..Pool::default() });
        assert_eq!(verdict(&b), Verdict::ElsewhereInTheRender);
    }

    /// **The system counts from when the callback was due**, so a block that
    /// was called late is judged with its lateness and by the larger part. The
    /// two are real: 21 December at 20:23, 252 us late and 4,793 in the
    /// callback, and 22 December at 07:16, 310 and 5,185 of 5,805. The cycle
    /// the system skipped after one is that block's and leaves no record.
    /// Revert checks: with only `is_long` judged by its waits the first reads
    /// `CannotTell`; with `is_after_a_gap` asking `is_long` of the block before
    /// the last is late.
    #[test]
    fn a_block_called_late_is_judged_by_the_larger_part() {
        let pushed_in = |period_us: u64, late_us: u64, output: u64, on: Option<Processor>| {
            let mut b = late(output, on);
            (b.now.period_ns, b.before.period_ns) = (period_us * US, period_us * US);
            b.now.input_ns = None;
            b.now.late_ns = Some(late_us * US);
            assert!(b.now.is_late(&b.before) && !b.now.is_long(), "{late_us} and {output}");
            b
        };
        let pushed = |late_us: u64, output: u64, on: Option<Processor>| pushed_in(5_333, late_us, output, on);
        let mut b = pushed(252, 4_793, on(300, 1_027));
        assert_eq!(verdict(&b), Verdict::ElsewhereInTheRender);
        b.now.slowest = slow(7, 4_693);
        assert_eq!(verdict(&b), Verdict::InsideABay(7));
        let mut b = pushed_in(5_805, 310, 5_185, on(214, 0));
        b.now.slowest = slow(7, 5_085);
        assert_eq!(verdict(&b), Verdict::InsideABay(7));
        assert_eq!(verdict(&pushed(300, 4_800, on(4_700, 0))), Verdict::OurOwnWork);
        // More lateness than callback, and more than the callback waited.
        assert_eq!(verdict(&pushed(4_500, 900, None)), Verdict::TheMachineDidNotRunUs);
        assert_eq!(verdict(&pushed(2_600, 2_800, on(2_400, 0))), Verdict::TheMachineDidNotRunUs);
        assert_eq!(verdict(&pushed(2_400, 2_700, on(1_500, 0))), Verdict::TheMachineDidNotRunUs);

        let before = pushed(252, 4_900, on(300, 1_027)).now;
        let after = Block { gap_ns: 10_400 * US, output_ns: 1_578 * US, late_ns: Some(0), ..before };
        assert!(!after.is_late(&before), "the cycle skipped after a late block was the machine's");
        assert!(Block { gap_ns: 30_000 * US, ..after }.is_after_a_gap(&before));
    }

    /// **A block is late by the time the system allows, counting the input
    /// callback before it, or by the gap before it, or by being called late.**
    /// Revert check: with `input_ns` left out of `Block::callback_ns` the
    /// second block passes.
    #[test]
    fn a_block_is_late_by_all_of_ours_and_by_the_gap_before_it() {
        let before = Block { period_ns: 1_000_000, output_ns: 200 * US, ..Block::default() };
        let block = |input: u64, output: u64, gap: u64| Block {
            period_ns: 1_000_000,
            input_ns: Some(input * US),
            output_ns: output * US,
            gap_ns: gap * US,
            ..Block::default()
        };
        assert!(!block(30, 900, 1_000).is_late(&before), "93 percent is inside what the system allows");
        assert!(block(50, 900, 1_000).is_late(&before), "95 percent is not");
        assert!(!block(10, 200, 1_450).is_late(&before));
        assert!(block(10, 200, 1_550).is_after_a_gap(&before));
        // The gap after a block that was itself long is that block's.
        let long = Block { period_ns: 1_000_000, output_ns: 1_200 * US, ..Block::default() };
        assert!(!block(10, 200, 3_000).is_late(&long), "one late block left two records");
        assert!(block(10, 200, 9_000).is_after_a_gap(&long));
        // Called 300 us late with 700 to do.
        let pushed = Block { late_ns: Some(300 * US), ..block(0, 700, 1_300) };
        assert!(pushed.is_late(&before) && !pushed.is_long());
        assert!(!Block { late_ns: Some(100 * US), ..pushed }.is_late(&before));
        // Before anybody has said how long a block is, nothing is late.
        assert!(!Block { period_ns: 0, ..block(50, 9_000, 90_000) }.is_late(&before));
    }

    /// **A device that is changing is known by its block's size, by its thread
    /// or by the host's word**, and one frame either way is none of them: a
    /// system converting between two rates hands over 235 and 236 frames in
    /// turn. Each thread here ends before the next begins, as a device's does,
    /// and only Apple promises the second a number of its own; elsewhere a
    /// stream is opened anew, watch and all, and not started again.
    /// Revert checks: with `moved` not asked, or with a thread told by its
    /// handle, the callback on the second thread is as steady as the first;
    /// with `starting_over` not asked the last block is.
    #[test]
    fn a_new_size_or_a_new_thread_is_a_device_changing() {
        let shared = BlockWatch::default();
        let mut watch = CallbackWatch::new(&shared);
        // A block after which the stream is steady has a block before it whose
        // counters were this thread's, and no other has.
        let steady_after = |watch: &mut CallbackWatch, frames: usize| {
            watch.before.processor = None;
            let moved = shared.callback.load(Ordering::Relaxed) != this_thread();
            watch.enter(&shared, None, None, frames, 48_000.0);
            assert!(!moved || watch.before.processor.is_none(), "one thread's counters were taken from another's");
            watch.leave(&shared, false);
            watch.steady_from_ns < ns_of(watch.entered)
        };
        std::thread::scope(|s| {
            s.spawn(|| {
                assert!(!steady_after(&mut watch, 235), "the first block of a stream");
                assert!(steady_after(&mut watch, 236));
                assert!(steady_after(&mut watch, 235));
                assert!(!steady_after(&mut watch, 512));
                assert!(steady_after(&mut watch, 512));
            })
            .join()
            .expect("the device's first thread");
        });
        std::thread::scope(|s| {
            s.spawn(|| {
                let first = steady_after(&mut watch, 512);
                assert!(!first || cfg!(not(target_vendor = "apple")), "a device started again was taken for a steady one");
                assert!(steady_after(&mut watch, 512));
                shared.starting_over();
                assert!(!steady_after(&mut watch, 512), "started again on the thread it had, and taken for steady");
                assert!(steady_after(&mut watch, 512));
            })
            .join()
            .expect("the device's second thread");
        });
    }

    /// **The input's time is counted once.** A device that calls the input
    /// first enters the output later by all the input took: 2.6 ms of input
    /// and an on-time call were said to be called 2.6 ms late as well, and a
    /// block of 3.6 ms left a record. And the time that piled up before the
    /// stream's first block is nobody's. Revert checks: with the input not
    /// taken off the lateness the third block is 2,600 us late; with the first
    /// block's input kept it is a block of 75 ms.
    #[test]
    fn the_inputs_time_is_not_also_lateness() {
        // Asked again when the machine took this thread off its core between
        // the clock read here and the one in `enter`.
        let once = (0..20).any(|_| {
            let shared = BlockWatch::default();
            let mut watch = CallbackWatch::new(&shared);
            let mut called = |input_us: Option<u64>| {
                // Woken ten milliseconds ahead of the block, every time.
                let due = now_ns() + 10_000 * US - input_us.unwrap_or(0) * US;
                watch.enter(&shared, i64::try_from(due).ok(), input_us.map(|u| u * US), 256, 48_000.0);
                watch.leave(&shared, false);
                watch.now
            };
            let first = called(Some(75_000));
            assert_eq!(first.input_ns, None, "what ran before the stream was opened was the first block's");
            // One with no input, which is what on time looks like.
            called(None);
            let third = called(Some(2_600));
            assert_eq!(third.input_ns, Some(2_600 * US));
            third.late_ns.expect("a stamp") < 1_000 * US
        });
        assert!(once, "the input's time was lateness as well");
    }

    /// The best lead of the last few seconds is what on time looks like: a
    /// device whose stamps settle later is not late for ever after. Revert
    /// check: with the windows never turned over the last block is 2,200 late.
    #[test]
    fn how_late_is_measured_against_the_last_few_seconds() {
        let mut lead = Lead::NONE;
        let ms = 1_000_000;
        assert_eq!(lead.late_by(5_000, 10 * ms), 0);
        assert_eq!(lead.late_by(4_000, 20 * ms), 1_000);
        assert_eq!(lead.late_by(5_200, 30 * ms), 0);
        assert_eq!(lead.late_by(-300, 40 * ms), 5_500, "called after the block was due");
        // The device settles a millisecond later.
        assert_eq!(lead.late_by(3_000, 2_100 * ms), 2_200);
        assert_eq!(lead.late_by(3_000, 4_200 * ms), 0);
    }

    /// Hold this thread for `us`, computing.
    fn spin(us: u64) {
        let from = now_ns();
        while now_ns() - from < us * US {
            std::hint::spin_loop();
        }
    }

    /// **A full ring drops the block, counts it and waits for nobody.** Forty
    /// late blocks with the window thread's lock held throughout, by this very
    /// thread, so a callback that touched it would never return. Revert check:
    /// with the count left out of `leave` the report knows of 32.
    #[test]
    fn a_full_ring_drops_and_counts_and_never_waits() {
        let shared = BlockWatch::default();
        let mut watch = CallbackWatch::new(&shared);
        {
            let held = shared.late.lock().expect("the window thread's lock");
            for _ in 0..40 {
                // Eight frames at 48 kHz are 167 us.
                watch.enter(&shared, None, None, 8, 48_000.0);
                spin(200);
                watch.leave(&shared, false);
            }
            drop(held);
        }
        let mut reporter = Reporter::default();
        let report = reporter.report(&shared, 166_666, 0, None);
        assert_eq!(report.blocks.len(), RING, "the ring's own blocks");
        assert_eq!(report.more, 40 - RING as u64, "the blocks past it were not counted");
        assert!(report.blocks.windows(2).all(|w| w[0].entered_ns < w[1].entered_ns), "not oldest first");
        let said = report.say(40, &seat);
        assert_eq!(said.matches("before this line: ").count(), SPELT_OUT, "{said}");
        assert!(said.contains("and 36 more"), "{said}");
        assert!(report.longest_callback_ns >= 200 * US);
        // Said once: the next report starts from nothing.
        let next = reporter.report(&shared, 166_666, 0, None);
        assert!(next.blocks.is_empty() && next.more == 0 && next.longest_callback_ns == 0, "{next:?}");
    }

    /// **The slowest bay is one word**, so that lanes run on several threads
    /// can race for it: the longest wins whichever its number is, a quick bay
    /// leaves nothing, and one that ran on another thread says so. Revert
    /// check: with the last bay stored over the longest, bay 3 is the slowest.
    #[test]
    fn the_slowest_bay_is_the_slowest_whoever_ran_it() {
        let shared = BlockWatch::default();
        let mut watch = CallbackWatch::new(&shared);
        watch.enter(&shared, None, None, 256, 48_000.0);
        // Tried again when the machine took this thread off its core between
        // the two clock reads, which is a slow bay as far as anybody can tell.
        let quick = (0..20).any(|_| {
            shared.slowest.store(0, Ordering::Relaxed);
            shared.bay(9, ticks());
            SlowBay::unpack(shared.slowest.load(Ordering::Relaxed)).is_none()
        });
        assert!(quick, "a quick bay was written down");
        shared.slow_bay(1_000_000, 900_000);
        shared.slow_bay(3, 800_000);
        let slowest = SlowBay::unpack(shared.slowest.load(Ordering::Relaxed)).expect("a slow bay");
        assert_eq!(slowest, SlowBay { flat: 1_000_000, ns: ns_of(900_000), on_hand: false });
        let here = ns_of(900_000) + ns_of(800_000);
        assert_eq!(shared.slow_here_ns.load(Ordering::Relaxed), here, "what the callback's slow bays took together");
        std::thread::scope(|s| {
            s.spawn(|| shared.slow_bay(4, 1_000_000));
        });
        let slowest = SlowBay::unpack(shared.slowest.load(Ordering::Relaxed)).expect("a slow bay");
        assert_eq!(slowest, SlowBay { flat: 4, ns: ns_of(1_000_000), on_hand: true });
        assert_eq!(shared.slow_here_ns.load(Ordering::Relaxed), here, "a pool thread's bay was counted as the callback's");
        // Every number a bay can have, and a time past the word's.
        let far = SlowBay { flat: (1 << SlowBay::FLAT_BITS) - 1, ns: u64::MAX, on_hand: true };
        assert_eq!(SlowBay::unpack(far.pack()), Some(SlowBay { ns: (1 << 38) - 1, ..far }));
        watch.enter(&shared, None, None, 256, 48_000.0);
        assert_eq!(shared.slowest.load(Ordering::Relaxed), 0, "one block's slowest bay was still there for the next");
        assert_eq!(shared.slow_here_ns.load(Ordering::Relaxed), 0, "one block's slow bays were still there for the next");
    }

    /// **The pool's figures add up over one callback and start over with the
    /// next**, and until somebody tells them the line says nobody has. Revert
    /// check: with `pool_told` left down the first figures read `None`.
    #[test]
    fn the_pools_figures_are_one_callbacks() {
        let shared = BlockWatch::default();
        assert_eq!(shared.take_pool(), None, "a pool nobody measured was reported");
        shared.pool(1, 2, 0, 300, 200);
        shared.pool(1, 0, 1, 500, 500);
        assert_eq!(
            shared.take_pool(),
            Some(Pool { forks: 2, parks: 2, timeouts: 1, wait_ns: 800, longest_wait_ns: 500 })
        );
        assert_eq!(shared.take_pool(), Some(Pool::default()));
        let mut b = late(6_660, on(400, 100));
        assert!(b.say(&seat).contains("pool: not measured"));
        b.now.pool = Some(Pool { forks: 2, parks: 2, timeouts: 1, wait_ns: 800_000, longest_wait_ns: 500_000 });
        assert!(b.say(&seat).contains("pool: 2 forks, waited 800 us, 500 at the longest, 2 parks, 1 timeouts"), "{}", b.say(&seat));
    }

    /// **The marks nest, and only the window thread's count.** The one test
    /// that draws a frame, because the mark is the process's own. Revert
    /// check: with `Drop` clearing the mark in place of putting back the one
    /// it covered, the frame is gone after the save.
    #[test]
    fn a_mark_covers_the_one_under_it_and_puts_it_back() {
        let now = |what| assert_eq!(window_mark(now_ns()).what, what);
        now(Doing::Nothing);
        {
            let _frame = doing(Doing::DrawingAFrame);
            now(Doing::DrawingAFrame);
            let from = now_ns();
            saving_state(|| "a unit".to_owned(), || {
                now(Doing::SavingAPluginsState);
                spin(2_000);
                let for_ns = window_mark(now_ns()).for_ns;
                assert!((2_000 * US..=now_ns() - from).contains(&for_ns), "{for_ns}");
            });
            now(Doing::DrawingAFrame);
            // An export's own thread loads its own plugins.
            std::thread::scope(|s| {
                s.spawn(|| {
                    let _theirs = doing(Doing::LoadingAPlugin);
                    now(Doing::DrawingAFrame);
                });
            });
            now(Doing::DrawingAFrame);
        }
        now(Doing::Nothing);
        for what in Doing::ALL {
            assert_eq!(Doing::ALL[what as usize], what, "a mark unpacks as another");
        }
    }

    /// **A plugin slow to give its state is named with its seat**, and a quick
    /// one is not, nor is its name even made. Revert check: with the limit not
    /// asked the quick save asks for its name.
    #[test]
    fn a_slow_save_is_named_with_its_seat() {
        assert_eq!(slow_save(|| unreachable!("a quick save asked for its name"), 19_000_000), None);
        let said = slow_save(|| "a unit in Lane(3) rack 0 bay 2".to_owned(), 23_400_000).expect("23 ms is slow");
        assert_eq!(said, "plugin state: a unit in Lane(3) rack 0 bay 2 took 23 ms to give it");
    }

    /// **The thread's time is split the right way round**: a loop is our own
    /// time and a long read of zeroes is the kernel's, and neither is more
    /// than the time that passed. Revert checks: with the two fields swapped in
    /// `mac::selfcounts` the loop is the kernel's, and with the kernel's left
    /// at nought the read is ours.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_loop_is_our_time_and_a_read_is_the_kernels() {
        use std::io::Read;
        prepare();
        let measure = |work: &mut dyn FnMut()| {
            let (from, a) = (now_ns(), Counts::now().expect("the thread's counters"));
            work();
            let spent = Counts::now().and_then(|b| b.since(a)).expect("the thread's counters");
            let passed = now_ns() - from;
            assert!(spent.total_ns > 0 && spent.total_ns <= passed + 50 * US, "{spent:?} in {passed} ns");
            let split = spent.split.expect("the split");
            assert!(split.slow_ns <= spent.total_ns && split.cycles > 0, "{split:?}");
            split
        };
        let ours = measure(&mut || spin(5_000));
        assert!(ours.user_ns > ours.kernel_ns, "a loop was the kernel's time: {ours:?}");
        let mut zeroes = std::fs::File::open("/dev/zero").expect("/dev/zero");
        let mut buf = vec![0u8; 1 << 20];
        let kernels = measure(&mut || (0..64).for_each(|_| zeroes.read_exact(&mut buf).expect("zeroes")));
        assert!(kernels.kernel_ns > kernels.user_ns, "a read was our own time: {kernels:?}");
    }

    /// **No part of a thread's time is longer than the whole**, however the
    /// ticks round and wherever the first reading stood. A thread moved to the
    /// slow cores for good is where it showed: 1,899,083 ns there out of
    /// 1,899,082. Revert check: with the readings turned into nanoseconds
    /// before they are subtracted, some pair here has the same nanosecond too
    /// many.
    #[cfg(target_os = "macos")]
    #[test]
    fn no_part_of_a_threads_time_is_longer_than_the_whole() {
        for before in 0..12 {
            for user in 0..24 {
                for kernel in 0..24 {
                    let a = mac::counts(&[0, 0, before, 0, 0, 0, 1, 1]);
                    let b = mac::counts(&[0, 0, before, 0, 0, 0, 1 + user, 1 + kernel]);
                    let p = b.since(a).expect("two readings of a kind");
                    let s = p.split.expect("the split");
                    let whole = p.total_ns;
                    assert!(s.slow_ns <= whole && s.user_ns + s.kernel_ns <= whole, "{before}, {user} and {kernel} ticks: {p:?}");
                }
            }
        }
        // A reading of each kind has no difference.
        let bare = Counts { total: 900, split: None };
        assert_eq!(mac::counts(&[9; 8]).since(bare), None);
        assert_eq!(bare.since(Counts { total: 300, ..bare }), Some(Processor { total_ns: 600, split: None }));
    }

    /// **The machine is read, and a dropout is compared with a reading from
    /// before it.** The baseline taken after the dropout is passed over for
    /// the one before. The faults are the app's, and the line says so. Revert
    /// check: with the newest baseline taken whenever it was read, the first
    /// comparison is with 20.
    #[test]
    fn the_machine_is_compared_with_a_reading_from_before_the_dropout() {
        let m = Machine::read();
        #[cfg(target_os = "macos")]
        {
            assert!(m.load.is_some() && m.memory_level.is_some_and(|l| l <= 100), "{m:?}");
            assert!(m.decompressions.is_some() && m.swap_ins.is_some(), "{m:?}");
            assert!(m.faults.is_some_and(|f| f > 0) && m.page_ins.is_some(), "{m:?}");
        }
        let base = |ago_s: u64, decompressions: u64| {
            Some(Machine { at_ns: m.at_ns.saturating_sub(ago_s * 1_000_000_000), decompressions: Some(decompressions), ..m })
        };
        let shared = BlockWatch::default();
        let mut reporter = Reporter { baseline: [base(1, 20), base(9, 10)], ..Reporter::default() };
        let complained = m.at_ns.saturating_sub(3_000_000_000);
        let report = reporter.report(&shared, 5_333_333, 0, Some((complained, complained)));
        assert_eq!(report.baseline.and_then(|b| b.decompressions), Some(10), "compared with a reading from after the dropout");

        let then = Machine {
            at_ns: 1,
            load: Some(3.0),
            memory_level: Some(60),
            decompressions: Some(100),
            swap_ins: Some(7),
            faults: Some(u32::MAX - 1),
            page_ins: Some(5),
        };
        let now = Machine {
            at_ns: 7_000_000_001,
            load: Some(48.6),
            memory_level: Some(22),
            decompressions: Some(410),
            swap_ins: Some(7),
            faults: Some(10),
            page_ins: Some(5),
        };
        assert_eq!(
            now.say(&then),
            "machine: load 49, free memory level 22%, +310 decompressions, +0 swap-ins; \
             the app's page faults +12, page-ins +0, over the last 7 s"
        );
        assert_eq!(Machine::default().say(&Machine::default()), "machine: not measured");
    }

    /// **A late block from well before the system complained is not offered as
    /// the cause.** It is counted and not spelt out. Revert check: with
    /// nothing forgotten in `Reporter::report` the line spells out both.
    #[test]
    fn a_late_block_the_system_let_pass_is_not_offered_as_the_cause() {
        let shared = BlockWatch::default();
        let s = 1_000_000_000;
        let mut old = late(5_100, on(5_000, 0));
        old.entered_ns = 100 * s;
        let mut new = late(6_600, on(6_400, 0));
        new.entered_ns = 700 * s;
        let mut reporter = Reporter { kept: VecDeque::from([old, new]), ..Reporter::default() };
        let mut report = reporter.report(&shared, 5_333_333, 0, Some((700 * s + 6_000_000, 701 * s)));
        report.at_ns = 702 * s;
        let said = report.say(2, &seat);
        assert_eq!(said.matches("before this line: ").count(), 1, "{said}");
        assert!(said.starts_with("2.000 s before this line: called 0 us late"), "{said}");
        assert!(said.contains("; 1 earlier late block the system let pass;"), "{said}");
        assert!(said.contains("the system complained first 1.994 s and last 1.000 s before this line"), "{said}");
        assert!(said.ends_with("; our own work"), "{said}");
    }

    /// **A dropout's line waits for the callback it is about.** The system
    /// complains at 94 percent of the block and this one runs to twice that:
    /// the line is not due while it runs, nor for a tenth of a second after the
    /// count last moved, and then it has the block. Revert checks: with the
    /// running callback not asked for, the line is due before it has returned;
    /// with `Due::Now` for a count just seen to move, at once.
    #[test]
    fn a_dropouts_line_waits_for_the_callback_it_is_about() {
        let shared = BlockWatch::default();
        let mut watch = CallbackWatch::new(&shared);
        let mut reporter = Reporter::default();
        let ms = 1_000_000;
        assert_eq!(reporter.due(&shared, 0, 0, now_ns()), Due::Nothing);
        watch.enter(&shared, None, None, 64, 48_000.0);
        spin(1_300);
        let complained = now_ns();
        assert!(matches!(reporter.due(&shared, 1, 0, complained), Due::Soon(_)), "written with the callback still running");
        assert!(matches!(reporter.due(&shared, 1, 0, complained + 500 * ms), Due::Soon(_)), "the callback has not returned");
        spin(1_300);
        watch.leave(&shared, true);
        assert!(matches!(reporter.due(&shared, 1, 0, complained + 99 * ms), Due::Soon(_)));
        assert_eq!(reporter.due(&shared, 1, 0, complained + 100 * ms), Due::Now);
        let report = reporter.report(&shared, 1_333_333, 0, Some((complained, complained)));
        assert_eq!((report.blocks.len(), report.running), (1, None), "{report:?}");
        let said = report.say(1, &seat);
        assert!(!said.contains("no block of ours") && !said.contains("left no record"), "{said}");
        assert_eq!(reporter.due(&shared, 1, 1, complained + 200 * ms), Due::Nothing);
        // A burst is written about once a second, however it goes on.
        let soon = (0..20u64).take_while(|n| reporter.due(&shared, 2 + n, 1, complained + n * 50 * ms) != Due::Now).count();
        assert_eq!(soon, 20);
        assert_eq!(reporter.due(&shared, 22, 1, complained + 1_000 * ms), Due::Now);
    }

    /// **A callback that does not come back is said to be running still**, a
    /// second on, and its record has a line of its own when it comes in.
    /// Revert checks: with no limit to the wait the first line is never due;
    /// with `left_running` not kept the second is not, and the block is told
    /// of at the next dropout as one the system let pass.
    #[test]
    fn a_callback_still_running_is_said_to_be_and_followed_up() {
        let shared = BlockWatch::default();
        let mut watch = CallbackWatch::new(&shared);
        let mut reporter = Reporter::default();
        watch.enter(&shared, None, None, 64, 48_000.0);
        spin(1_300);
        let at = now_ns();
        assert!(matches!(reporter.due(&shared, 1, 0, at), Due::Soon(_)));
        assert_eq!(reporter.due(&shared, 1, 0, at + LONGEST_WAIT_NS), Due::Now);
        let said = reporter.report(&shared, 1_333_333, 0, Some((at, at))).say(0, &seat);
        assert!(said.contains("before this line is still running, and its record will follow"), "{said}");
        assert!(said.contains("no other block of ours was late near it") && said.ends_with("; cannot tell"), "{said}");
        reporter.poll(&shared, now_ns());
        assert_eq!(reporter.due(&shared, 1, 1, now_ns()), Due::Nothing);
        watch.leave(&shared, true);
        reporter.poll(&shared, now_ns());
        assert_eq!(reporter.due(&shared, 1, 1, now_ns()), Due::Now, "the callback's record came in and nobody was told");
        let report = reporter.report(&shared, 1_333_333, 0, None);
        assert_eq!((report.blocks.len(), report.let_pass), (1, 0), "{report:?}");
        assert_eq!(reporter.due(&shared, 1, 1, now_ns()), Due::Nothing);
    }

    /// **Late blocks the system let pass are that and nothing else**: not
    /// "more" of a dropout an hour after them, and not renders that left no
    /// record. Revert checks: with `poll` forgetting nothing the ring's own
    /// overflow is 8 more of this dropout; with the renders not taken off
    /// `over` the last line says 41 left no record.
    #[test]
    fn late_blocks_the_system_let_pass_are_no_part_of_a_later_dropout() {
        let shared = BlockWatch::default();
        let mut watch = CallbackWatch::new(&shared);
        let late_block = |watch: &mut CallbackWatch| {
            watch.enter(&shared, None, None, 8, 48_000.0);
            let began = ticks();
            spin(200);
            watch.rendered(began);
            watch.leave(&shared, false);
        };
        (0..RING + 8).for_each(|_| late_block(&mut watch));
        let mut reporter = Reporter::default();
        reporter.poll(&shared, now_ns());
        assert_eq!((reporter.kept.len(), reporter.lost, reporter.let_pass), (RING, 8, 0));
        // An hour on, with no complaint in it.
        let later = now_ns() + 3_600_000_000_000;
        reporter.poll(&shared, later);
        assert_eq!((reporter.kept.len(), reporter.lost, reporter.let_pass), (0, 0, 40));

        let mut with_one = Reporter { let_pass: 40, long_renders: 40, ..Reporter::default() };
        late_block(&mut watch);
        let report = with_one.report(&shared, 166_666, 0, None);
        assert_eq!((report.blocks.len(), report.more, report.let_pass), (1, 0, 40));
        let said = report.say(41, &seat);
        assert!(!said.contains(" more") && said.contains("; 40 earlier late blocks the system let pass;"), "{said}");

        reporter.long_renders += 1;
        let said = reporter.report(&shared, 166_666, 0, None).say(41, &seat);
        assert!(said.starts_with("no block of ours was late near it ("), "{said}");
        // One render over its time that no record accounts for is still said.
        reporter.long_renders = 40;
        let said = reporter.report(&shared, 166_666, 0, None).say(41, &seat);
        assert!(said.starts_with("1 render past the limit since the last report left no record ("), "{said}");
    }

    /// **A new stream starts with nothing of the last one's**, whose bays an
    /// engine that is gone had numbered; the log's allowance goes on. Revert
    /// check: with `new_stream` doing nothing the old block is in the report.
    #[test]
    fn a_new_stream_is_not_told_the_last_ones_blocks() {
        let shared = BlockWatch::default();
        let mut reporter = Reporter {
            kept: VecDeque::from([late(6_600, on(6_400, 0))]),
            lost: 3,
            let_pass: 5,
            left_running: Some(1),
            lines: 7,
            last_line_ns: 9,
            ..Reporter::default()
        };
        reporter.new_stream();
        assert_eq!((reporter.lines, reporter.last_line_ns), (7, 9));
        let report = reporter.report(&shared, 5_333_333, 0, Some((60_010_000_000, 60_010_000_000)));
        assert_eq!((report.blocks.len(), report.more, report.let_pass), (0, 0, 0), "{report:?}");
    }

    /// **A bad hour does not push the log's history out of it.** Twenty whole
    /// lines in ten minutes, then short ones that keep the count's words and
    /// the verdicts, until ten minutes have passed without a dropout. A line
    /// a minute is not a bad hour. Revert check: with `is_short` always no the
    /// twenty-first line is a whole one.
    #[test]
    fn a_bad_hour_is_written_about_in_short() {
        let mut reporter = Reporter::default();
        let s = 1_000_000_000;
        let from = 1_000 * s;
        let whole = (0..200).take_while(|n| !reporter.is_short(from + n * 5 * s)).count();
        assert_eq!(whole, WHOLE_LINES as usize);
        // The rest of the hour, and nine quiet minutes, are not enough.
        assert!((21..720).all(|n| reporter.is_short(from + n * 5 * s)));
        assert!(reporter.is_short(from + 3_600 * s + 540 * s));
        assert!(!reporter.is_short(from + 3_600 * s + 540 * s + 601 * s));
        let mut reporter = Reporter::default();
        assert!((0..200).all(|n| !reporter.is_short(from + n * 60 * s)), "a line a minute was cut short");

        let mut waited = late(6_660, on(410, 130));
        waited.now.slowest = slow(7, 6_020);
        let report = Report {
            at_ns: 61 * s,
            blocks: vec![waited, waited, waited, waited, waited, late(6_600, on(6_400, 0))],
            more: 2,
            period_ns: 5_333_333,
            short: true,
            ..Report::default()
        };
        assert_eq!(
            report.say(8, &seat),
            "in short until 10 minutes pass without a dropout: 8 late blocks; waited inside bay 7, then our own work"
        );
    }

    /// **A system that has the call and not its flavour is asked once**, and
    /// the callback then goes straight to the clock it does have. Revert check:
    /// with the call kept as it was looked up, the refusing one is.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_call_that_refuses_the_split_is_not_kept() {
        unsafe extern "C" fn refuses(_: std::ffi::c_int, _: *mut std::ffi::c_void, _: usize) -> std::ffi::c_int {
            -1
        }
        unsafe extern "C" fn answers(_: std::ffi::c_int, _: *mut std::ffi::c_void, _: usize) -> std::ffi::c_int {
            0
        }
        assert!(mac::knows_the_split(refuses).is_none(), "every block would ask it, and be refused");
        assert!(mac::knows_the_split(answers).is_some());
    }

    /// **The line names the cores as the system does**, and the window as
    /// marked or not: it is painted after the mark on drawing has come down,
    /// so "between frames" was said of a window being painted. Revert check:
    /// with "slow" written for the name, the line on a machine with two kinds
    /// of core says slow cores.
    #[test]
    fn the_line_uses_the_systems_name_for_the_slower_cores() {
        let said = late(6_600, on(6_400, 0)).say(&seat);
        assert!(said.contains(&format!("none on {} cores", slower_cores())), "{said}");
        assert!(said.contains("; window: nothing marked;"), "{said}");
        #[cfg(target_os = "macos")]
        assert_eq!(said.contains("slow cores"), mac::slower_cores().is_none(), "{said}");
    }

    /// Several blocks carry a verdict each and the line ends with them all,
    /// each once. Revert check: with a verdict already said not looked for,
    /// the line ends with our own work twice.
    #[test]
    fn a_line_of_several_blocks_ends_with_every_verdict_once() {
        let mut waited = late(6_660, on(410, 130));
        waited.now.slowest = slow(7, 6_020);
        waited.window = [Mark { what: Doing::SavingAPluginsState, for_ns: 4_200_000 }, Mark { what: Doing::DrawingAFrame, for_ns: 90_000 }];
        let work = late(6_600, on(6_400, 0));
        let report = Report { at_ns: 61_000_000_000, blocks: vec![work, waited, work], period_ns: 5_333_333, ..Report::default() };
        let said = report.say(3, &seat);
        assert_eq!(said.matches(" [our own work]").count(), 2, "{said}");
        assert_eq!(said.matches(" [waited inside bay 7]").count(), 1, "{said}");
        assert!(said.contains("window: saving a plugin's state for 4 ms as it began, drawing a frame for 0 ms as it ended"), "{said}");
        assert!(said.ends_with("; our own work, then waited inside bay 7"), "{said}");
        assert!(!said.contains('\u{2014}'), "{said}");
    }
}
