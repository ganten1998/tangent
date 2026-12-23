//! MIDI input: midir callback thread -> mpsc channel (spec §10), plus the
//! recorder's raw tap.
//!
//! - Auto-connect priority: "USB-MIDI" -> "Scarlett" OR ("USB" AND "MIDI") -> first.
//! - note_on vel>0 = on; note_off or note_on vel==0 = off; CC64 >= 64 = sustain down.
//! - Channels merged on the DISPLAY path (status high nibble only); the raw
//!   tap and the fast lane keep the channel, and the desk routes on it.
//! - No reconnect logic (parity) INSIDE a connection: if the port dies, its
//!   events just stop. The desk notices on its own beat and reopens — see
//!   `TangentApp::reconcile_midi_ports`, and [`MidiConnection::is_replaced`]
//!   for a device that is back before the desk has noticed.
//!
//! # Several devices, one tap, one lane
//!
//! **The app used to open exactly ONE port.** Every track's input chip already
//! named a MIDI port and nothing downstream ever read it, so two tracks could
//! not have separate keyboards while the chips said they could — the owner's
//! "the gui selector ... is lying to the user".
//!
//! There is one [`MidiConnection`] per open device now, and every message it
//! delivers is stamped with that device's SOURCE SLOT: into the fast lane, so
//! the engine can decide which lane hears it, and into the raw tap, so a take
//! lands on the track that asked for the keyboard it was played on.
//!
//! The slot is a plain `u8` captured by value when the port opens, and that is
//! not an optimisation — it is what midir's sealed callback state can hold. A
//! connection IS one device, so its slot is fixed for the connection's life;
//! anything that has to CHANGE has to be app-lifetime behind an `Arc`, which
//! is why [`RawMidiTap`] and [`MidiFastLane`] are.
//!
//! # Two consumers, one callback
//!
//! The display path above is deliberately lossy and must stay that way — its
//! three-variant alphabet is the chord engine's contract. The recorder needs the
//! opposite: channel, release velocity, continuous CC64, pitch bend, both
//! aftertouches, program change and SysEx, each with the timestamp midir has
//! always supplied and this file used to discard as `_stamp`.
//!
//! So the callback feeds both, and the raw side is teed **before**
//! `parse_message` runs rather than reconstructed after it.

/// **FreeBSD reads its own MIDI, and everything below this line is unchanged.**
///
/// midir 0.11 has no FreeBSD backend — the crate does not compile there — and
/// its only OS-agnostic arm is JACK, which would mean no keyboard works until
/// the user installs and starts a JACK server. `crate::umidi` opens
/// `/dev/umidi*` directly and offers the same five calls this file makes, so
/// the whole platform difference is this alias: `midir::MidiInput`,
/// `midir::Ignore` and `midir::MidiInputConnection` below resolve to it.
///
/// A local `use` shadows the extern crate name inside this module only, which
/// is exactly the blast radius wanted — nothing else in the app can reach the
/// FreeBSD backend by accident.
#[cfg(target_os = "freebsd")]
use crate::umidi as midir;

use crate::midi_gate::{For, Gate, Verdict};
use tangent_ui::control_map::ControlTable;
use tangent_ui::midi_event::parse_message;
use tangent_ui::midi_port_name::{self, same_port};
pub use tangent_ui::midi_event::MidiEvent;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

/// Raw timestamped MIDI, for the recorder.
///
/// # Why this is always on
///
/// midir takes its callback **by value** (`F: FnMut(u64, &[u8], &mut T) + Send +
/// 'static`) and `MidiInputConnection` exposes exactly one method, `close(self)
/// -> (MidiInput, T)`. There is no accessor for the closure or its data while
/// the connection is open, and on CoreMIDI both are sealed inside a private
/// `Arc<Mutex<HandlerData<T>>>`. So an `Option<Tap>` captured by a `move`
/// closure is **fixed for the life of the connection** and could never be
/// switched on when Record is pressed. Arming has to happen on the far side.
///
/// That constraint turns out to be what the file needs anyway. A `.mid` must
/// restate, at tick 0, the program and pedal state that was already true when
/// Record was pressed — and a tap armed at Record has by definition never seen
/// the messages that set it. See `docs/RECORDER-PLAN.md` §7 rule 8.
///
/// # Why a `Mutex` and not a lock-free ring
///
/// This is not an audio callback. It is midir's own thread, delivering a handful
/// of three-byte messages per second, and the only contender for the lock is a
/// drain on the UI thread. A lock-free SPSC ring buys nothing here and would
/// need a second allocation strategy for variable-length SysEx. The audio path
/// in step 4 is a different matter and does use one.
/// # Why each message carries an arrival `Instant` as well as its device stamp
///
/// The device stamp is what PLACES the event — see the comment in
/// `connect_by_name` for why arrival time must never be used for that. But
/// mapping the device's clock onto the host's needs *pairs*:
/// `SourceClock::observe(device_stamp, host_time)` anchors on the smallest
/// delay it has seen, and the reading has to be taken **at the same moment** as
/// the stamp for that minimum to mean anything. Taken later, on the UI thread
/// at drain time, it carries up to a frame of scheduling delay — and since the
/// anchor is a running minimum, that delay is exactly what it would converge to.
///
/// `Instant` rather than the recorder's `Nanos`, deliberately: `push` is
/// compiled into a Minimal build, where `tangent-record` is not linked at all and
/// `Timebase` does not exist. `std::time::Instant` always does, and the session
/// converts on the way out.
#[derive(Debug)]
pub struct RawMidiTap {
    /// **The slot is a FACT and not a routing decision**, which is why it is
    /// what the tap keeps. The route a track had when a message arrived can
    /// change before the take is built — somebody opens the MIDI Inputs
    /// dialog mid-session — and a decision baked into the history would then
    /// be wrong with nothing to say so. Which keyboard it came from cannot
    /// stop being true.
    queue: Mutex<VecDeque<Tapped>>,
    capacity: usize,
    dropped: AtomicU64,
    /// **The frame that will drain it is asked for already.** A knob sends
    /// hundreds of messages a second and one frame hears them all, while
    /// asking egui for one takes its lock on the port's thread.
    asked: AtomicBool,
}

/// One message off the tap.
#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "recorder"), allow(dead_code, reason = "only the recorder drains the tap"))]
pub struct Tapped {
    /// The device's source slot.
    pub src: u8,
    /// The device's own stamp, in microseconds.
    pub stamp_us: u64,
    /// When the callback had it.
    pub arrived: Instant,
    /// **Who it is for.** Decided once, in the callback, and carried: asked
    /// again at the drain, a frame later, the answer could be the other one,
    /// and a take would hold a note nobody heard.
    pub whose: For,
    pub bytes: Vec<u8>,
}

impl RawMidiTap {
    /// `capacity` messages are retained; older ones are shed. A dense piano take
    /// is a few thousand messages a minute, so a few tens of thousands is
    /// minutes of headroom against a UI that has stopped draining.
    pub fn new(capacity: usize) -> Self {
        Self {
            queue: Mutex::new(VecDeque::with_capacity(capacity.min(4096))),
            capacity,
            dropped: AtomicU64::new(0),
            asked: AtomicBool::new(false),
        }
    }

    /// Called from the midir callback thread. Never blocks for long and never
    /// fails: a poisoned lock is recovered from rather than propagated, because
    /// losing MIDI is worse than losing whatever invariant a panicking drainer
    /// broke.
    pub(crate) fn keep(&self, src: u8, stamp_us: u64, bytes: &[u8], whose: For) {
        // BEFORE the lock. Whatever this costs, it must not include however
        // long another thread held the queue — that would put the drain's
        // contention into the clock pairing this reading exists to make.
        self.keep_since(Instant::now(), src, stamp_us, bytes, whose);
    }

    /// [`Self::keep`], of a message that arrived at `arrived`.
    pub(crate) fn keep_since(&self, arrived: Instant, src: u8, stamp_us: u64, bytes: &[u8], whose: For) {
        let mut q = match self.queue.lock() {
            Ok(q) => q,
            Err(poisoned) => poisoned.into_inner(),
        };
        // Shed the OLDEST, not the newest. A tap that stops accepting new
        // messages when it fills would silently record the first minute of a
        // take and nothing after it.
        while q.len() >= self.capacity {
            q.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        q.push_back(Tapped { src, stamp_us, arrived, whose, bytes: bytes.to_vec() });
    }

    /// [`Self::keep`] as every message was kept before a knob could be
    /// assigned: heard by the instruments too.
    #[cfg(all(test, feature = "recorder"))]
    pub(crate) fn push(&self, src: u8, stamp_us: u64, bytes: &[u8]) {
        self.keep(src, stamp_us, bytes, For::Everybody);
    }

    /// Take everything captured so far.
    ///
    /// Gated on `recorder` along with `dropped`, because these two are the
    /// recorder's readers and nothing else calls them. `push` stays
    /// unconditional so `connect_by_name` keeps ONE signature across both build
    /// variants — a Minimal build fills a small ring that nobody drains, which
    /// costs a few hundred bytes and is worth more than a second code path
    /// through the MIDI callback.
    #[cfg(feature = "recorder")]
    pub fn drain(&self) -> Vec<Tapped> {
        // BEFORE the lock: a message kept after this one is emptied finds it
        // down and asks, and one kept before is in what is about to be taken.
        self.asked.store(false, Ordering::Relaxed);
        let mut q = match self.queue.lock() {
            Ok(q) => q,
            Err(poisoned) => poisoned.into_inner(),
        };
        q.drain(..).collect()
    }

    /// **Whether a frame has to be asked for**, for what was just kept. `false`
    /// when one is asked for and has not drained yet: it will find this too.
    pub(crate) fn is_to_ask(&self) -> bool {
        !self.asked.swap(true, Ordering::Relaxed)
    }

    /// How many messages were shed because nothing drained in time. Belongs in
    /// the take's report: a non-zero value means the `.mid` is incomplete, and
    /// silently shipping an incomplete file is worse than saying so.
    #[cfg(feature = "recorder")]
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// The HARDWARE FAST LANE: the midir callback's direct line to the audio
/// callback, with no UI frame in between.
///
/// For every release before this one, a hardware note took the scenic route:
/// midir thread -> [`RawMidiTap`] -> a once-per-UI-frame drain at the END of
/// the egui pass -> `Engine::send_midi` -> the audio callback. Typical cost
/// 3-10 ms, worst a whole repaint interval — stacked on top of the audio
/// buffer, and the reason a keyboard felt slower than the audio round trip.
/// The engine's own module docs named this defect and this fix.
///
/// The lane is created ONCE PER APP (like the tap, and for the same reason:
/// midir seals its callback's captured state when the port opens, so the
/// closure must hold something app-lifetime it can look through). Each engine
/// seats its ring's write end here at start via [`MidiFastLane::install`];
/// a dead engine's producer just goes nowhere until the next one replaces it.
///
/// Events are pushed with **stamp 0 — the far past — on purpose**: `place()`
/// puts a past stamp at the block's first frame, which for live input is the
/// soonest anything can sound. A device stamp converted naively could land in
/// the future and be HELD for a block; the recording path still gets real
/// stamps from the tap, which is unchanged.
///
/// The pads' channel-10 mirror lives here too (it used to ride the UI drain):
/// while the drumpad is up with its MIDI chip lit, a note inside the pads'
/// sixteen also strikes its pad, as a copy on channel 10. A note already on
/// channel 10 reached the pads with the original push and is not doubled.
pub struct MidiFastLane {
    /// A `Mutex`, not a lock-free cell, for the tap's own reason: this is
    /// midir's thread, not an audio callback, and the only contention is the
    /// desktop seating a new producer at engine start. `try_lock` on the push
    /// side so a mid-install collision drops one event instead of blocking.
    #[cfg(feature = "recorder")]
    slot: Mutex<Option<rtrb::Producer<crate::instrument::MidiEvent>>>,
    /// Whether the drumpad is up with MIDI live — pushed by the desktop each
    /// frame. Frame-stale by nature; so was the UI-drain mirror it replaces.
    pads_live: AtomicBool,
    /// **What is assigned to a control** (`TangentApp::control_table`), which
    /// is not played, and what was played before it was. App-lifetime, as the
    /// lane is, and for the same reason.
    gate: Gate,
}

impl MidiFastLane {
    pub fn new(assigned: Arc<ControlTable>) -> Self {
        Self {
            gate: Gate::new(assigned),
            #[cfg(feature = "recorder")]
            slot: Mutex::new(None),
            pads_live: AtomicBool::new(false),
        }
    }

    /// Seat a fresh engine's ring. The old producer is dropped here, on the
    /// UI thread, never in a callback.
    #[cfg(feature = "recorder")]
    pub fn install(&self, tx: rtrb::Producer<crate::instrument::MidiEvent>) {
        if let Ok(mut g) = self.slot.lock() {
            *g = Some(tx);
        }
    }

    pub fn set_pads_live(&self, live: bool) {
        self.pads_live.store(live, Ordering::Relaxed);
    }

    /// From the midir callback thread: sound this message NOW.
    ///
    /// Channel messages only — SysEx and realtime have nothing to sound and
    /// would bloat the ring. A full ring or a mid-install collision sheds the
    /// event silently: the tap still has it, so the RECORD is whole either
    /// way, and a shed here only costs the monitor one note.
    ///
    /// **An assigned knob or button is not played**, and the answer says so.
    /// It is asked here, before the ring, so that nothing past it (an
    /// instrument, a hosted plugin's own controller map, the pads' mirror) has
    /// to know that controls can be assigned. Atomics and nothing else.
    pub fn play(&self, src: u8, bytes: &[u8]) -> Verdict {
        let verdict = self.gate.ask(src, bytes);
        match verdict {
            Verdict::Played => self.sound(src, bytes),
            Verdict::Withheld { first: Some(first) } => self.sound(src, &first),
            Verdict::Withheld { first: None } => {}
        }
        verdict
    }

    fn sound(&self, src: u8, bytes: &[u8]) {
        #[cfg(feature = "recorder")]
        {
            let Some(&status) = bytes.first() else {
                return;
            };
            if status >= 0xF0 {
                return;
            }
            let event = crate::instrument::MidiEvent {
                stamp: 0,
                src,
                status,
                data1: bytes.get(1).copied().unwrap_or(0),
                data2: bytes.get(2).copied().unwrap_or(0),
            };
            let Ok(mut g) = self.slot.try_lock() else {
                return;
            };
            let Some(tx) = g.as_mut() else {
                return;
            };
            let _ = tx.push(event);
            // The pads' mirror. Bounds and channel checks exactly as the UI
            // drain did them: DRUM_PAD_BASE and the identity grammar's pad
            // count (`desk_id::PADS`), which no desk width moves.
            let kind = status & 0xF0;
            let base = tangent_ui::recorder::DRUM_PAD_BASE;
            let top = base.saturating_add(u8::try_from(tangent_ui::desk_id::PADS).unwrap_or(u8::MAX));
            if self.pads_live.load(Ordering::Relaxed)
                && (kind == 0x90 || kind == 0x80)
                && status & 0x0F != 9
                && (base..top).contains(&(event.data1 & 0x7F))
            {
                let _ = tx.push(crate::instrument::MidiEvent {
                    stamp: 0,
                    src,
                    status: kind | 9,
                    data1: event.data1,
                    data2: event.data2,
                });
            }
        }
        #[cfg(not(feature = "recorder"))]
        let _ = (src, bytes);
    }
}

/// A lane with nothing assigned, for a listener that has no app.
impl Default for MidiFastLane {
    fn default() -> Self {
        Self::new(Arc::default())
    }
}

/// **What one open port does with a message**, on the MIDI library's own
/// thread. Everything in it is fixed for the connection's life or lives as
/// long as the app (see [`RawMidiTap`]).
struct PortEars {
    src: u8,
    tx: mpsc::Sender<MidiEvent>,
    ctx: egui::Context,
    tap: Arc<RawMidiTap>,
    lane: Arc<MidiFastLane>,
}

impl PortEars {
    fn hear(&self, stamp_us: u64, message: &[u8]) {
        // SOUND before bookkeeping: the fast lane is why the note is
        // audible this block instead of after the next UI frame.
        let verdict = self.lane.play(self.src, message);
        // `stamp_us` is MICROSECONDS on every midir backend (the CoreMIDI
        // one is literally `AudioConvertHostTimeToNanos(t) / 1000`), so it is
        // handed on unscaled and `tangent_record::clock::SourceClock`
        // applies MIDIR_SCALE_NS. Scaling here would put the unit in two
        // places and they would disagree.
        //
        // Use the DEVICE stamp, never `Instant::now()`. `now()` in a
        // callback is arrival time, which carries OS delivery latency
        // and its jitter, and on ALSA the sequencer queue's own
        // scheduling on top.
        let shown = match verdict {
            Verdict::Played => {
                self.tap.keep(self.src, stamp_us, message, For::Everybody);
                parse_message(message)
            }
            // An assigned pad is a button and not a note, so the chord
            // display is not told of it either.
            Verdict::Withheld { first } => {
                if let Some(first) = first {
                    self.tap.keep(self.src, stamp_us, &first, For::Players);
                }
                self.tap.keep(self.src, stamp_us, message, For::Controls);
                None
            }
        };
        // **After the tap has it**, so the frame this asks for finds it
        // there. And only for these: a wheel somebody is playing must not
        // redraw the window for each of its steps. What the chord display
        // shows asks each time, because it is read at the start of a frame
        // and the tap at its end.
        let asks = if let Some(event) = shown {
            let _ = self.tx.send(event);
            true
        } else {
            self.lane.gate.assigned.wakes(self.src, message) && self.tap.is_to_ask()
        };
        if asks {
            self.ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

/// **What the open ports heard since the last frame**: to the app's controls,
/// which move here, and to `played` for whatever keeps what was played.
///
/// An assigned knob or button is a control and nothing else. The instruments
/// did not get it (`MidiFastLane::play`), and `played` is not told of it.
#[cfg(feature = "recorder")]
pub(crate) fn hear_the_ports(
    app: &mut tangent_ui::app::TangentApp,
    session: &mut crate::record::Session,
    ctx: &egui::Context,
    mut played: impl FnMut(u8, tangent_record::clock::Nanos, &[u8]),
) {
    session.pump_midi(|m| {
        if m.whose.is_a_hand() {
            app.hear_control(m.src, m.at, &m.bytes, m.waited);
        }
        if m.whose.is_played() {
            played(m.src, m.at, &m.bytes);
        }
    });
    app.move_controls(ctx);
}

/// Holds the open connection; dropping it closes the port.
pub struct MidiConnection {
    _conn: midir::MidiInputConnection<()>,
    pub port_name: String,
    /// Which port it was, by [`port_id`], when it was opened.
    id: String,
}

impl MidiConnection {
    /// **Whether this connection is dead although its device is there**, going
    /// by a reading of the ports: the device was pulled out and put back.
    ///
    /// Only what is certain. A device that is not in the reading is not asked
    /// about, since there is nothing to open again. On Windows a device that
    /// is put back into the same socket has the id it had, and so has one on
    /// macOS, since the system keeps it while it is away. The library says
    /// nothing of a device that went, so there it is not known.
    pub fn is_replaced(&self, seen: &[SeenPort]) -> bool {
        let there = seen.iter().any(|p| same_port(&self.port_name, &p.name));
        there && (self.has_ended() || another_has_the_name(&self.port_name, &self.id, seen))
    }

    /// Whether the reading of the port is over, which it is when its device
    /// goes. FreeBSD's own reader knows; the library does not say.
    fn has_ended(&self) -> bool {
        #[cfg(target_os = "freebsd")]
        return self._conn.has_ended();
        #[cfg(not(target_os = "freebsd"))]
        false
    }
}

/// Whether the port `id` is not there any more and another one has its name.
/// Two alike have one name, and either of them may be it.
fn another_has_the_name(name: &str, id: &str, seen: &[SeenPort]) -> bool {
    let mut alike = seen.iter().filter(|p| same_port(name, &p.name)).peekable();
    alike.peek().is_some() && alike.all(|p| p.id != id)
}

fn new_input(client_name: &str) -> Option<midir::MidiInput> {
    midir::MidiInput::new(client_name).ok()
}

/// A port opened for listening, with the noise filtered at the source.
///
/// **midir's default is to ignore nothing** (`Ignore::None`, `common.rs:68-69`)
/// and this file never called `.ignore()`. That was invisible while the only
/// consumer was `parse_message`, which returns `None` for a heartbeat — but the
/// recorder keeps everything it is given, and many keyboards send Active Sensing
/// (`0xFE`) every ~300 ms forever. Left in, a twenty-minute take carries roughly
/// four thousand meaningless messages and the file grows about tenfold.
///
/// `TimeAndActiveSense` drops MIDI Clock and Active Sensing and **keeps SysEx**,
/// which the recorder does want. Filtering here rather than in the tap means the
/// bytes are never allocated.
fn listening_input(client_name: &str) -> Option<midir::MidiInput> {
    let mut input = new_input(client_name)?;
    input.ignore(midir::Ignore::TimeAndActiveSense);
    Some(input)
}

/// One input port, as one reading of the ports found it.
pub struct SeenPort {
    /// What a person sees and a file keeps (`tangent_ui::midi_port_name`).
    pub name: String,
    /// Which port it is, by [`port_id`]. For this session and no longer.
    id: String,
}

/// The ports that say their name, with the name as the system has it.
fn ports_by_name(input: &midir::MidiInput) -> (Vec<midir::MidiInputPort>, Vec<String>) {
    input.ports().into_iter().filter_map(|p| input.port_name(&p).ok().map(|n| (p, n))).unzip()
}

/// **Which port this is**, so that another one with the same name is known to
/// be another. The library's own id everywhere but on Linux.
///
/// There it is the port's address, and a card that is pulled out and put back
/// mostly gets its old one. So the number of the card's folder in `/sys` is
/// part of it, which the kernel gives anew each time a card is registered.
fn port_id(port: &midir::MidiInputPort) -> String {
    let id = port.id();
    #[cfg(target_os = "linux")]
    if let Some(card) = midi_port_name::card_at(&id) {
        use std::os::unix::fs::MetadataExt as _;
        if let Ok(folder) = std::fs::metadata(format!("/sys/class/sound/card{card}")) {
            return format!("{id} {}", folder.ino());
        }
    }
    id
}

/// All available MIDI input ports.
pub fn read_ports() -> Vec<SeenPort> {
    let Some(input) = new_input("tangent-scan") else {
        return Vec::new();
    };
    let (ports, names) = ports_by_name(&input);
    let seen = ports.iter().zip(midi_port_name::shown(names));
    seen.map(|(port, name)| SeenPort { name, id: port_id(port) }).collect()
}

/// Names of all available MIDI input ports.
pub fn list_port_names() -> Vec<String> {
    read_ports().into_iter().map(|p| p.name).collect()
}

/// Print the `--list` output with the parity strings (spec §2.1).
pub fn print_port_list() {
    let names = list_port_names();
    println!("Available MIDI Input Ports:");
    if names.is_empty() {
        println!("  No MIDI input ports found!");
    } else {
        for (i, name) in names.iter().enumerate() {
            println!("  {i}: {name}");
        }
    }
}

/// Open the port with this name, as [`read_ports`] gives it. The egui context is woken by every
/// event it shows and every assigned controller, so repaints are event-driven
/// rather than busy-looped (D-UI-3): see [`PortEars::hear`].
///
/// `tap` is cloned into the callback and receives every message with its device
/// timestamp, always. Switching ports drops this connection and builds a new
/// closure holding a clone of the **same** `Arc`, so a port switch mid-session
/// keeps both the pre-roll and the controller-state history.
///
/// # `src`, and why a plain byte is exactly what midir can carry
///
/// The app used to open ONE port, app-wide, so nothing downstream ever had to
/// ask which keyboard a note came from — and two tracks therefore could not
/// have separate inputs while the input chip on every track said they could.
/// The fix is one connection per device, each stamping its own SLOT onto
/// every message it delivers.
///
/// A slot rather than the name, and captured by value rather than looked up:
/// midir takes its callback by value and seals the captured state the moment
/// the port opens (see [`RawMidiTap`]), so anything the closure needs must be
/// either app-lifetime behind an `Arc` — which is why the tap and the lane are
/// — or **fixed for the connection's life**, which a device's slot is, because
/// a connection IS one device. A `u8` copied into the closure costs nothing on
/// the callback thread and cannot go stale.
pub fn connect_by_name(
    name: &str,
    src: u8,
    tx: mpsc::Sender<MidiEvent>,
    ctx: egui::Context,
    tap: Arc<RawMidiTap>,
    lane: Arc<MidiFastLane>,
) -> Result<MidiConnection, String> {
    let input = listening_input("tangent").ok_or_else(|| "MIDI system unavailable".to_string())?;
    let (mut ports, names) = ports_by_name(&input);
    let at = midi_port_name::find(name, names).ok_or_else(|| format!("no port named '{name}'"))?;
    let port = ports.swap_remove(at);
    let port_name = name.to_owned();
    let id = port_id(&port);
    let ears = PortEars { src, tx, ctx, tap, lane };
    let conn = input
        .connect(
            &port,
            "tangent-in",
            move |stamp_us, message, _| ears.hear(stamp_us, message),
            (),
        )
        .map_err(|e| e.to_string())?;
    Ok(MidiConnection {
        _conn: conn,
        port_name,
        id,
    })
}

/// Startup auto-connect (spec §10 priority chain). Returns None when there are
/// no ports or opening fails — the app runs without MIDI, silently.
///
/// **Still one port, and that is deliberate.** This is the desk with no MIDI
/// track on it: nothing has named a device, so there is nothing to honour, and
/// the priority chain's guess is what has always fed the chord display. The
/// moment a MIDI track exists, `DeviceMidi::reconcile` takes over and opens
/// whatever the desk asks for — see `wanted_midi_ports`.
pub fn auto_connect(
    tx: mpsc::Sender<MidiEvent>,
    ctx: egui::Context,
    tap: Arc<RawMidiTap>,
    lane: Arc<MidiFastLane>,
) -> Option<MidiConnection> {
    let names = list_port_names();
    let chosen = pick_auto_port(&names)?;
    connect_by_name(&chosen, 0, tx, ctx, tap, lane).ok()
}

/// Developer probe: open a port and print the raw tap until interrupted.
///
/// Gated on `recorder`: it reads `tangent_record::clock`, which a Minimal build
/// does not link. The tap itself is NOT gated — it is a few hundred bytes and
/// keeping it unconditional means `connect_by_name` has one signature rather
/// than two, which is worth more than the bytes.
///
/// The unit tests prove the arithmetic; only a real keyboard proves the wire.
/// What this is for, specifically — each of these is a claim in
/// `docs/RECORDER-PLAN.md` that deserves checking against hardware rather than
/// against a document:
///
/// * the stamp really is **microseconds** and really is monotonic
/// * the pedal really does send a continuous sweep rather than 0 and 127
/// * note-offs really do carry release velocity on this instrument
/// * Active Sensing really is filtered before it reaches the tap
/// * the anchor really does converge (watch `t=` settle against `+`)
///
/// `t=` is the device stamp converted into the timebase and expressed relative
/// to the first message; `+` is the raw delta from the previous message.
#[cfg(feature = "recorder")]
pub fn dump_raw(port: Option<String>) {
    let names = list_port_names();
    let Some(chosen) = port.or_else(|| pick_auto_port(&names)) else {
        eprintln!("no MIDI input ports found");
        return;
    };

    let tap = Arc::new(RawMidiTap::new(100_000));
    let (tx, _rx) = mpsc::channel();
    let lane = Arc::new(MidiFastLane::default());
    let conn = match connect_by_name(
        &chosen,
        0,
        tx,
        egui::Context::default(),
        Arc::clone(&tap),
        lane,
    ) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("could not open {chosen:?}: {e}");
            return;
        }
    };

    println!(
        "listening on {:?} - play something; Ctrl-C to stop",
        conn.port_name
    );
    println!(
        "{:>12}  {:>10}  {:>9}  bytes",
        "t (ms)", "delta (ms)", "stamp"
    );

    let epoch = Instant::now();
    let mut clock =
        tangent_record::clock::SourceClock::new(tangent_record::clock::MIDIR_SCALE_NS, 2_000_000_000);
    let mut first: Option<i64> = None;
    let mut prev_stamp: Option<u64> = None;

    loop {
        for Tapped { stamp_us: stamp, arrived, bytes, .. } in tap.drain() {
            // The tap's own arrival reading, not `epoch.elapsed()` here. This
            // loop runs on a sleep, so a reading taken now would be up to a
            // whole poll interval late — and `SourceClock` anchors on the
            // SMALLEST delay it sees, so a uniformly late reading is exactly
            // the thing it cannot see through.
            let arrived_ns = arrived.duration_since(epoch).as_nanos() as i64;
            clock.observe(stamp, arrived_ns);
            let t = clock.to_timebase(stamp).unwrap_or(arrived_ns);
            let base = *first.get_or_insert(t);
            let delta_ms = prev_stamp.map_or(0.0, |p| (stamp - p) as f64 / 1_000.0);
            prev_stamp = Some(stamp);
            println!(
                "{:>12.3}  {:>10.3}  {:>9}  {}",
                (t - base) as f64 / 1e6,
                delta_ms,
                stamp,
                bytes
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        if tap.dropped() > 0 {
            eprintln!("WARNING: shed {} messages", tap.dropped());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The parity priority chain, split out for testing.
pub fn pick_auto_port(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    if let Some(n) = names.iter().find(|n| n.contains("USB-MIDI")) {
        return Some(n.clone());
    }
    if let Some(n) = names
        .iter()
        .find(|n| n.contains("Scarlett") || (n.contains("USB") && n.contains("MIDI")))
    {
        return Some(n.clone());
    }
    names.first().cloned()
}

/// The whole road of a controller: docs/design/midi-assign.md.
#[cfg(all(test, feature = "recorder"))]
#[path = "midi_road_tests.rs"]
mod road_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn v(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    /// The tap has to be reachable from a callback thread and drained from the
    /// UI thread, so it must be `Send + Sync` behind an `Arc`. Stated as a test
    /// because the failure otherwise appears as a wall of trait errors at the
    /// `connect` call site, which reads as a midir problem.
    #[test]
    fn the_tap_can_cross_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Arc<RawMidiTap>>();
    }

    #[cfg(feature = "recorder")]
    #[test]
    fn the_tap_keeps_everything_the_display_path_throws_away() {
        let tap = RawMidiTap::new(16);
        // Pitch bend, poly aftertouch and a non-64 CC all parse to None on the
        // display path (`midi_event.rs:36`), and CC64 is collapsed to a bool at
        // 64. The recorder must see all of it, verbatim, with the timestamp.
        tap.push(0, 10, &[0xE5, 0x00, 0x40]);
        tap.push(0, 20, &[0xA0, 60, 70]);
        tap.push(0, 30, &[0xB3, 1, 64]);
        tap.push(0, 40, &[0xB0, 64, 63]);
        tap.push(0, 50, &[0x83, 60, 33]);

        let got: Vec<(u64, Vec<u8>)> = tap
            .drain()
            .into_iter()
            .map(|m| (m.stamp_us, m.bytes))
            .collect();
        assert_eq!(
            got,
            vec![
                (10, vec![0xE5, 0x00, 0x40]),
                (20, vec![0xA0, 60, 70]),
                (30, vec![0xB3, 1, 64]),
                (40, vec![0xB0, 64, 63]),
                (50, vec![0x83, 60, 33]),
            ]
        );
        assert!(tap.drain().is_empty(), "draining twice must not repeat");
    }

    #[cfg(feature = "recorder")]
    #[test]
    fn a_full_tap_sheds_the_oldest_and_says_how_many() {
        let tap = RawMidiTap::new(3);
        for i in 0..6u64 {
            tap.push(0, i, &[0x90, 60, 100]);
        }
        let got = tap.drain();
        assert_eq!(
            got.iter().map(|m| m.stamp_us).collect::<Vec<_>>(),
            vec![3, 4, 5],
            "a tap that shed the NEWEST would record the start of a take and \
             silently nothing after it"
        );
        assert_eq!(tap.dropped(), 3, "the loss has to be reportable");
    }

    #[cfg(feature = "recorder")]
    #[test]
    fn a_fresh_tap_has_dropped_nothing() {
        let tap = RawMidiTap::new(4);
        tap.push(0, 1, &[0x90, 60, 1]);
        assert_eq!(tap.dropped(), 0);
        assert_eq!(tap.drain().len(), 1);
    }

    /// **The fast lane delivers, mirrors the pads, and never panics bare.**
    ///
    /// The seated ring gets every channel message; with the drumpad live, a
    /// pad-range note also arrives as its channel-10 copy (but a note already
    /// on channel 10 is not doubled); realtime/SysEx stay out; and playing
    /// into a lane no engine has seated is a quiet no-op.
    #[cfg(feature = "recorder")]
    #[test]
    fn the_fast_lane_delivers_and_mirrors_the_pads() {
        let lane = MidiFastLane::default();
        // Bare: no producer seated. Must simply do nothing.
        lane.play(0, &[0x90, 60, 100]);

        let (tx, mut rx) = rtrb::RingBuffer::<crate::instrument::MidiEvent>::new(16);
        lane.install(tx);

        // A plain note, pads down: one event, stamp 0 (the far past).
        lane.play(0, &[0x90, 60, 100]);
        let e = rx.pop().expect("the note was not delivered");
        assert_eq!((e.stamp, e.status, e.data1, e.data2), (0, 0x90, 60, 100));
        assert!(rx.pop().is_err(), "a note was doubled with pads down");

        // Realtime never sounds.
        lane.play(0, &[0xF8]);
        assert!(rx.pop().is_err(), "a realtime byte reached the ring");

        // Pads live: a note inside 36..52 arrives twice — itself, then its
        // channel-10 copy.
        lane.set_pads_live(true);
        lane.play(0, &[0x90, 40, 90]);
        let a = rx.pop().expect("the original vanished");
        let b = rx.pop().expect("the pad mirror vanished");
        assert_eq!(a.status, 0x90);
        assert_eq!(b.status, 0x99, "the mirror is not on channel 10");
        assert_eq!((b.data1, b.data2), (40, 90));

        // Already channel 10: no double.
        lane.play(0, &[0x99, 40, 90]);
        assert!(rx.pop().is_ok());
        assert!(
            rx.pop().is_err(),
            "a channel-10 note was mirrored onto itself"
        );

        // EVERY key is a pad now: high notes mirror too.
        lane.play(0, &[0x90, 72, 90]);
        assert!(rx.pop().is_ok());
        assert!(
            rx.pop().is_ok_and(|e| e.status == 0x99),
            "a high note stopped mirroring - the pads cover the keyboard now"
        );
    }

    /// One open port with `assigned` on it, in slot 3, and everything it
    /// feeds. No device: a message is handed to the ears themselves.
    #[cfg(feature = "recorder")]
    struct Bench {
        table: Arc<ControlTable>,
        tap: Arc<RawMidiTap>,
        lane: Arc<MidiFastLane>,
        rx: rtrb::Consumer<crate::instrument::MidiEvent>,
    }

    /// What one message did.
    #[cfg(feature = "recorder")]
    #[derive(Debug, PartialEq, Eq, Default)]
    struct Did {
        /// The statuses that reached the audio thread's ring.
        played: Vec<u8>,
        withheld: bool,
        /// What the take was given beside it, that no hand sent.
        first: Vec<Vec<u8>>,
        shown: bool,
        woke: bool,
    }

    #[cfg(feature = "recorder")]
    impl Bench {
        fn new(assigned: &[(u8, tangent_ui::control_name::Source)]) -> Self {
            let table = Arc::new(ControlTable::default());
            table.fill(assigned.iter().map(|&(channel, source)| (3, channel, source)));
            let lane = Arc::new(MidiFastLane::new(Arc::clone(&table)));
            let (tx, rx) = rtrb::RingBuffer::new(16);
            lane.install(tx);
            Self { table, tap: Arc::new(RawMidiTap::new(16)), lane, rx }
        }

        fn hear(&mut self, message: &[u8]) -> Did {
            // A context of its own for each message: requests for one frame
            // merge, and the second would not be counted.
            let ctx = egui::Context::default();
            // And at rest: a new one asks for its first frames itself, and a
            // request on top of a request is not counted either.
            for _ in 0..4 {
                let _ = ctx.run(egui::RawInput::default(), |_| {});
            }
            let woke = Arc::new(AtomicU64::new(0));
            let seen = Arc::clone(&woke);
            ctx.set_request_repaint_callback(move |_| {
                seen.fetch_add(1, Ordering::Relaxed);
            });
            let (tx, shown) = mpsc::channel();
            let ears = PortEars { src: 3, tx, ctx, tap: Arc::clone(&self.tap), lane: Arc::clone(&self.lane) };
            ears.hear(7, message);
            let mut tapped = self.tap.drain();
            let m = tapped.pop().expect("the tap keeps every message");
            let first: Vec<Vec<u8>> = tapped.into_iter().map(|m| (m.whose == For::Players).then_some(m.bytes).expect("a message kept twice")).collect();
            assert_eq!((m.src, m.stamp_us, &m.bytes[..]), (3, 7, message));
            Did {
                played: std::iter::from_fn(|| self.rx.pop().ok()).map(|e| e.status).collect(),
                withheld: m.whose == For::Controls,
                first,
                shown: shown.try_recv().is_ok(),
                woke: woke.load(Ordering::Relaxed) > 0,
            }
        }
    }

    /// **An assigned knob wakes the window and reaches no instrument**, and
    /// one that is not assigned plays as it always did and wakes nothing.
    ///
    /// Bites: with nothing withheld it was played, and with the table not asked the window slept.
    #[cfg(feature = "recorder")]
    #[test]
    fn an_assigned_controller_wakes_the_window_and_is_not_played() {
        use tangent_ui::control_name::Source;
        // The pedal is there as a file edited by hand might have it.
        let mut b = Bench::new(&[(0, Source::Cc(21)), (0, Source::Bend), (0, Source::Cc(64))]);
        let taken = || Did { withheld: true, woke: true, ..Did::default() };
        let played = |status: u8| Did { played: vec![status], ..Did::default() };
        for message in [[0xB0, 21, 0], [0xB0, 21, 127], [0xE0, 0, 64]] {
            assert_eq!(b.hear(&message), taken(), "{message:x?}");
        }
        // The next controller, the next channel, the wheel under a hand.
        for message in [[0xB0, 22, 5], [0xB1, 21, 5], [0xB0, 1, 5], [0xE1, 0, 64]] {
            assert_eq!(b.hear(&message), played(message[0]), "{message:x?}");
        }
        // The three pedals reach the instrument whatever a list says.
        for pedal in [64, 66, 67] {
            let did = b.hear(&[0xB0, pedal, 127]);
            assert!(!did.withheld && did.played == [0xB0], "pedal {pedal}: {did:?}");
        }
        // While a person is assigning, any knob wakes the window and is the
        // controls', or the instrument would keep what its turn said.
        b.table.set_learning(true);
        assert_eq!(b.hear(&[0xB0, 22, 5]), taken());
        b.table.set_learning(false);
        assert_eq!(b.hear(&[0xB0, 22, 5]), played(0xB0));
    }

    /// **An assigned pad is a button**: it strikes no pad, plays no note and
    /// is no part of the chord, and neither is its release. One that was down
    /// when it was assigned is let go of everywhere it sounds.
    ///
    /// Bites: with every release passed on, an assigned pad's end was played,
    /// shown and taped, though nobody had been given its start.
    #[cfg(feature = "recorder")]
    #[test]
    fn an_assigned_pad_strikes_nothing_and_ends_nothing() {
        use tangent_ui::control_name::Source;
        let mut b = Bench::new(&[(0, Source::Note(40))]);
        b.lane.set_pads_live(true);
        let taken = || Did { withheld: true, woke: true, ..Did::default() };
        for message in [[0x90, 40, 90], [0x80, 40, 0], [0x90, 40, 90], [0x90, 40, 0]] {
            assert_eq!(b.hear(&message), taken(), "{message:x?}");
        }
        let played = |two: [u8; 2]| Did { played: two.to_vec(), shown: true, woke: true, ..Did::default() };
        assert_eq!(b.hear(&[0x90, 41, 90]), played([0x90, 0x99]));
        // Assigned while it is down.
        b.table.fill([(3, 0, Source::Note(41))]);
        assert_eq!(b.hear(&[0x80, 41, 0]), played([0x80, 0x89]));
        assert_eq!(b.hear(&[0x90, 41, 90]), taken());
    }

    /// **The wheel that is taken in mid-bend is put back for whoever was
    /// playing**: the instrument, and the take, before the message itself,
    /// which is the control's. The app is not told of it as a hand's.
    ///
    /// Bites: without `first`, the instrument stayed a tone sharp.
    #[cfg(feature = "recorder")]
    #[test]
    fn a_wheel_that_is_taken_is_put_back_first() {
        use tangent_ui::control_name::Source;
        let mut b = Bench::new(&[]);
        assert_eq!(b.hear(&[0xE0, 0, 127]), Did { played: vec![0xE0], ..Did::default() });
        b.table.fill([(3, 0, Source::Bend)]);
        let did = b.hear(&[0xE0, 0, 126]);
        let taken = Did { withheld: true, woke: true, ..Did::default() };
        assert_eq!(did, Did { played: vec![0xE0], first: vec![vec![0xE0, 0, 64]], ..taken });
        assert_eq!(b.hear(&[0xE0, 0, 125]), Did { withheld: true, woke: true, ..Did::default() });
    }

    /// **A knob asks for one frame until that frame has drained the tap**, and
    /// what the chord display shows asks every time.
    ///
    /// Bites: with every message asking, three did; with the drain leaving
    /// `asked` up, the knob after it did not.
    #[cfg(feature = "recorder")]
    #[test]
    fn a_knob_asks_for_a_frame_once() {
        let tap = RawMidiTap::new(16);
        let asks = |n: u8| {
            tap.keep(0, 1, &[0xB0, 21, n], For::Controls);
            tap.is_to_ask()
        };
        assert_eq!([asks(1), asks(2), asks(3)], [true, false, false]);
        assert_eq!(tap.drain().len(), 3);
        assert_eq!([asks(4), asks(5)], [true, false]);
        let ctx = egui::Context::default();
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput::default(), |_| {});
        }
        let woke = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&woke);
        ctx.set_request_repaint_callback(move |_| {
            seen.fetch_add(1, Ordering::Relaxed);
        });
        let lane = Arc::new(MidiFastLane::default());
        let ears = PortEars { src: 0, tx: mpsc::channel().0, ctx: ctx.clone(), tap: Arc::new(tap), lane };
        // The knob's frame is asked for already, and a note asks all the same.
        ears.hear(1, &[0x90, 60, 90]);
        assert_eq!(woke.load(Ordering::Relaxed), 1);
    }

    /// **A device that was put back is another port with the name it had**,
    /// and the one that is open is known by its id to be gone. Two alike in
    /// another order are the two they were, and a device that is not there has
    /// not been put back.
    ///
    /// Bites: by the names alone, as it was, nothing had changed in any of
    /// the readings.
    #[test]
    fn a_port_with_another_id_under_the_same_name_is_another_port() {
        let seen = |list: &[(&str, &str)]| -> Vec<SeenPort> {
            list.iter().map(|(name, id)| SeenPort { name: (*name).to_owned(), id: (*id).to_owned() }).collect()
        };
        let replaced = |list| another_has_the_name("Keys", "a", &seen(list));
        assert!(replaced(&[("Pads", "c"), ("Keys", "b")]));
        assert!(replaced(&[("Keys", "b"), ("Keys", "c")]));
        assert!(!replaced(&[("Pads", "c"), ("Keys", "a")]));
        assert!(!replaced(&[("Keys", "b"), ("Keys", "a")]));
        assert!(!replaced(&[("Pads", "b")]));
        assert!(!replaced(&[]));
    }

    #[test]
    fn auto_connect_priority_chain() {
        assert_eq!(pick_auto_port(&v(&[])), None);
        assert_eq!(
            pick_auto_port(&v(&["Foo", "USB-MIDI 1", "Scarlett 2i2"])),
            Some("USB-MIDI 1".into())
        );
        assert_eq!(
            pick_auto_port(&v(&["Foo", "Scarlett 2i2", "Bar USB MIDI"])),
            Some("Scarlett 2i2".into())
        );
        assert_eq!(
            pick_auto_port(&v(&["Foo", "Bar USB MIDI thing"])),
            Some("Bar USB MIDI thing".into())
        );
        assert_eq!(pick_auto_port(&v(&["Alpha", "Beta"])), Some("Alpha".into()));
    }
}
