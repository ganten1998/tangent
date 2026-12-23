//! The recording session: what happens between pressing Record and having a
//! folder full of files.
//!
//! `tangent-record` owns every piece of machinery this uses — the timebase, the
//! ring, the rate fit, the WAV writer, the SMF writer, the take directory — and
//! deliberately owns no policy. This module is the policy: when to arm, what a
//! pre-roll does, which clock a take is built on when there is no audio device
//! at all, and what the band is told while it is happening.
//!
//! It lives in the binary rather than in `tangent-record` for two reasons. It
//! needs [`crate::midi::RawMidiTap`], which is a `midir` thing and therefore a
//! desktop thing. And `cpal::Stream` is `!Send` on every platform
//! (`cpal-0.16.0/src/platform/mod.rs:755`), so the stream has to be built, held
//! and dropped on the UI thread — which makes "the thing that owns the stream"
//! the same object as "the thing the GUI talks to", and that object belongs
//! here.
//!
//! # The two threads, and why the split is where it is
//!
//! The **UI thread** owns the `cpal` stream, the MIDI tap drain, the session
//! state machine and the take directory. It touches no audio samples.
//!
//! The **writer thread** owns the ring's read end, the rate fit, the level
//! tracker and the WAV file. It runs whenever the Recorder band is open, not
//! only during a take, because **the meter has to be live before arming** —
//! that is what kills the "I recorded silence" failure class, and it is the
//! single most valuable thing in the band (RECORDER-PLAN §5).
//!
//! Nothing crosses between them except a command channel, a report channel, and
//! one `Mutex<Meters>` the UI reads at frame rate. The mutex is right and a
//! channel would be wrong: a meter wants the LATEST value, and a channel makes
//! it lag by however far behind the UI has fallen.
//!
//! # What this does not do yet
//!
//! No video. The camera preview is live but nothing encodes it, so a take
//! writes `.wav` and `.mid` and says so. The Export dialog's video rows are
//! disabled for the same reason. See `docs/RECORDER-PLAN.md` §12 steps 6-7.

use crate::midi::RawMidiTap;
use tangent_record::audio::{
    self, ClockTap, FrameCursor, InputSelection, InputStream, LevelTracker, Meters as AudioMeters,
    Timebase,
};
use tangent_record::background::{self, Class};
use tangent_record::camera;
use tangent_record::clock::{Nanos, RateFit, SourceClock, Timeline, MIDIR_SCALE_NS};
use tangent_record::smf::{Captured, MidiTake};
use tangent_record::take::{self, Manifest, Take, WallTime};
use tangent_record::wav::{Bext, SampleFormat, WavSpec, WavWriter};
use tangent_ui::recorder::{ExportSpec, Level, Meters as UiMeters, RecordState};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the MIDI clock is given to settle before its offset is trusted.
///
/// Two seconds, matching the audio path. A keyboard that has been sitting idle
/// contributes nothing until it is played, so in practice this settles on the
/// first few notes of the take rather than on the first two seconds of it.
const MIDI_SETTLE_NS: Nanos = 2_000_000_000;

/// How much MIDI history is kept behind the present.
///
/// Not for the take itself — the take starts at T0 — but for the tick-0 state
/// restatement a correct `.mid` needs: the sustain pedal that went down before
/// Record was pressed is still down, and a file that does not say so plays back
/// dry (RECORDER-PLAN §7 rule 8). Sixty seconds is far more than that needs and
/// costs a few hundred kilobytes.
const MIDI_HISTORY_NS: Nanos = 60_000_000_000;

/// The writer thread's poll interval.
///
/// Short enough that a 60 Hz meter never sees the same window twice, long
/// enough that the thread is asleep essentially all the time. The ring is sized
/// in seconds, so this is nowhere near the deadline that matters.
const POLL: Duration = Duration::from_millis(4);

/// Sample format for the take's WAV.
///
/// 24-bit fixed, not 32-bit float. It is what every DAW and every collaborator
/// expects, it is two thirds of the size, and the headroom argument for float
/// does not apply to a file that is written once from a live input and never
/// summed into anything.
const TAKE_FORMAT: SampleFormat = SampleFormat::Int24;

// ───────────────────────────────────────────────────────────────────────────
// The writer thread
// ───────────────────────────────────────────────────────────────────────────

/// What the UI thread asks the writer to do.
enum Cmd {
    /// Begin writing to this file. The writer replies with nothing; a failure
    /// to create the file arrives in the report at Stop, because there is
    /// nothing useful the UI could do about it mid-take that it will not also
    /// do at the end.
    Start(Box<StartArgs>),
    /// Close the file and send a report.
    Stop,
    /// Install or remove the monitor engine's recorder tap.
    ///
    /// Boxed and sent rather than shared: the tap is the read end of a
    /// lock-free ring and belongs to exactly one thread, which is this one.
    Plugin(Option<Box<crate::instrument::RecorderTap>>),
    /// Put out the clip latch on the writer's OWN tracker.
    ///
    /// **The half of "clear the clip" that was missing.** `Session::clear_clip`
    /// cleared the published `AudioMeters` — the copy the UI reads — and the
    /// writer's `pump()` copied its own still-latched `clipped[]` straight back
    /// over it on the very next cycle, roughly every 4 ms. So the lamp could
    /// not be cleared while an input was open, and not for one frame: a 60 fps
    /// capture of two clicks caught zero dark frames.
    ///
    /// A command and not a shared flag because the channel is already here and
    /// the tracker lives on THIS thread, not in the audio callback — there is
    /// nothing to make lock-free.
    ClearClip,
    /// Choose different inputs on the OPEN stream.
    ///
    /// **A command rather than a reopen.** The rings carry whole device
    /// frames, so which inputs a take contains is decided where the ring is
    /// read — here, on the writer's own thread — and choosing one no longer
    /// costs a device cycle. See `CaptureSink::set_picks`.
    Picks(audio::Picks),
    Quit,
}

struct StartArgs {
    path: PathBuf,
    spec: WavSpec,
    bext: Bext,
    /// Where to copy every sample that reaches the `.wav`, for the video's
    /// audio track. `None` for a take with no video in it.
    ///
    /// **This is the sync guarantee, and it is a copy rather than a second
    /// read of the device on purpose.** Anything that re-derived the samples —
    /// a second tap, a second cursor, a re-read of the file — would be a second
    /// chance to disagree with the `.wav` about which frame is which. Sending
    /// what was just written, with the index it was written at, cannot.
    audio_tx: Option<mpsc::Sender<AudioChunk>>,
}

/// Samples on their way to the video's audio track.
///
/// The `allow(dead_code)` off macOS is not a shrug: the encoder and the
/// compositor are macOS-only, so on Windows and Linux this really is written
/// and never read. Keeping the plumbing compiled on every platform is what
/// stops it rotting between now and the day those platforms get an encoder —
/// the alternative is a second `cfg` maze through the writer.
///
///
/// Sent to the UI thread, where the encoder lives. That direction is
/// deliberate and it is a 600-fold difference in traffic: audio is 384 kB a
/// second, and composited 1080p frames are 250 MB a second — so the audio
/// crosses the thread boundary and the video never has to.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) struct AudioChunk {
    /// Index of the first frame here, counted from the start of the take —
    /// which is exactly its index in the `.wav`.
    pub first_frame: u64,
    pub samples: Vec<f32>,
}

/// Everything the UI needs from the writer once a take has stopped.
///
/// The `RateFit` is in here rather than the `Timeline` because the timeline
/// needs T0 and T1, which are the UI thread's to decide — the writer does not
/// know when the user pressed the button, only what the device did.
struct AudioReport {
    frames: u64,
    fit: RateFit,
    /// Marks that arrived with no usable device timestamp. Non-zero means the
    /// backend is not giving us a clock, and the take's report has to say so
    /// rather than presenting a fit made from a handful of points.
    unstamped: u64,
    /// Frames the ring could not hold. **The meter never saw these**, so a
    /// clean clip latch is only as trustworthy as this number is zero — which
    /// is precisely why the two are reported side by side.
    frames_dropped: u64,
    clipped_samples: u64,
    take_peak: f32,
    channels: u16,
    /// **The rate the file was actually WRITTEN at.**
    ///
    /// Reported rather than re-derived, because it was re-derived and the two
    /// answers disagreed. `take.json`'s `nominal_rate_hz` read the CAPTURE
    /// device's rate and fell back to a hard-coded 48000 when no microphone
    /// was chosen — while the take itself is the desk OUTPUT and is written at
    /// the tap's rate. On a machine whose output came up at 44100 with no input
    /// selected, which is a fresh install, the manifest claimed 48000 over a
    /// 44100 file: `duration_seconds` came out 8% short and the clock fitter
    /// dutifully reported the difference as -81894 ppm of drift. Measured on
    /// Zorin OS 18.1; the files were all correct and only the manifest lied.
    sample_rate: u32,
    /// When file sample 0 happened, in the timebase. The take's real T0.
    first_frame_ns: Option<Nanos>,
    /// Whether the device was still running when the take stopped.
    running: bool,
    /// Read from the source clock, not rebuilt: the anchor, the jitter and the
    /// latency term all belong to the object that measured them.
    source: take::SourceReport,
    /// How far ahead of its callback the backend said this audio would be
    /// heard. `None` where it declined to say. See `take::AudioReport` for why
    /// this is here and not in `source.latency_ns`, which means the opposite.
    output_delay_ns: Option<Nanos>,
    /// Frames per output callback, counted; and the ring that was asked for.
    /// Two numbers because on Linux they differ by four — see
    /// `take::AudioReport`.
    output_block_frames: Option<u32>,
    output_ring_frames: Option<u32>,
    /// The same pair for the INPUT leg, where the two numbers have an entirely
    /// different reason to differ: the delivered cadence is the graph's
    /// quantum, not ours. `None` on a take with no capture device.
    input_block_frames: Option<u32>,
    input_ring_frames: Option<u32>,
    /// Whatever went wrong, in words meant for the user.
    error: Option<String>,
}

/// Which sources a take is made of.

/// Where a take's audio comes from.
///
/// **There is one answer and this type is the note that says so**: the DESK.
/// The tap carries `Renderer::mix` — every strip that is not muted, at its
/// fader, through its sends, under the master's limiter — and that is what
/// the file gets, always.
///
/// It used to be a choice of three, `input`, `plugin` or `both`, and the
/// choice was the bug. `input` meant the dry capture ring, so a microphone
/// recorded that way arrived with none of the effects that had been audible
/// while it was played; `both` summed the dry ring INTO the desk mix, which
/// wrote a monitored microphone twice, six decibels up and comb-filtered
/// against its own monitor latency. Every arm of it needed a rule about the
/// other arms, and the rules were where the bugs lived.
///
/// The mixer made the choice unnecessary. A strip that should not be in the
/// take has a mute, which is a control the user can see, in a place that shows
/// them what it did — and "what is in the file" now has exactly one answer to
/// look up rather than a setting nobody ever had a control for.
///
/// **The input device is still the take's CLOCK.** It is the only source with
/// device timestamps, so it is the only one that can measure the crystal, and
/// a take of a piano still has to not drift. Its samples are popped and
/// dropped; its marks drive the timeline. See `Writer::pump`.

/// The writer thread's own state.
/// The rate `take.json` should call the take's, given what wrote it.
///
/// **The writer's rate wins, because the writer wrote the file.** This was an
/// inline expression that read the CAPTURE device and fell back to a
/// hard-coded 48000 — a different fact from the one in the file, since a take
/// is the desk OUTPUT and is written at the tap's rate. With no microphone
/// chosen, which is a fresh install, `take.json` claimed 48000 over a 44100
/// file: `duration_seconds` came out 8% short and the clock fitter reported the
/// gap as -81894 ppm of drift. Measured on Zorin OS 18.1, where every file was
/// correct and only the manifest disagreed with them.
///
/// The capture device stays the fallback for a take with no writer, and 48000
/// behind that, because a number has to be chosen — and a guess should be
/// recognisable as one rather than dressed as a measurement.
fn nominal_rate(wrote_at: Option<u32>, capture: Option<u32>) -> f64 {
    wrote_at
        .filter(|r| *r > 0)
        .or(capture.filter(|r| *r > 0))
        .map_or(48_000.0, f64::from)
}

struct Writer {
    sink: audio::CaptureSink,
    /// The rate this writer's file is written at. See
    /// `AudioReport::sample_rate` for why the manifest may not re-derive it.
    sample_rate: u32,
    tracker: LevelTracker,
    clock: ClockTap,
    cursor: FrameCursor,
    meters: Arc<Mutex<AudioMeters>>,
    wav: Option<WavWriter>,
    error: Option<String>,
    buf: Vec<f32>,
    /// Scratch for the plugin's audio, kept so the steady state allocates
    /// nothing.
    plugin_buf: Vec<f32>,
    plugin: Option<crate::instrument::RecorderTap>,
    silence: Vec<f32>,
    /// Timebase instant of the first frame written to the current file.
    /// `None` until the take's first mark arrives. See `pump`.
    first_frame_ns: Option<Nanos>,
    /// Frames the ring could not supply against a mark that promised them.
    /// Padded, and counted here so the padding is never silent.
    short_frames: u64,
    /// Counter readings at the moment this take was armed.
    ///
    /// `CaptureStats` counts since the DEVICE opened, not since the take
    /// started — the band opens the input, and a user may record ten takes
    /// through one stream. Reporting the raw counter makes take two inherit
    /// take one's dropouts, and print "48 frames were lost" for a take that
    /// lost nothing. Subtracting a baseline is preferred to `stats().reset()`
    /// because the callback writes those counters concurrently and the device
    /// state must survive being re-armed.
    dropped_at_arm: u64,
    unstamped_at_arm: u64,
    /// The instrument ring's own loss counter at arm. Same reasoning as
    /// `dropped_at_arm`, and it needs its own baseline because the two rings
    /// fill for completely different reasons.
    plugin_dropped_at_arm: u64,
    /// See [`StartArgs::audio_tx`]. Cleared at Stop, so a take with no video
    /// does not go on copying samples to a receiver nobody is draining.
    audio_tx: Option<mpsc::Sender<AudioChunk>>,
    /// **The file frame where the desk's engine was found gone, mid-take** -
    /// see [`tap_lost_problem`]. Set by `mix_plugin`, reported at Stop,
    /// cleared at Start.
    plugin_lost_at: Option<u64>,
}

/// **Every tap still queued for a writer that is being told to stop.**
///
/// Both writer threads loop `while alive { try_recv; pump; sleep }`, and both
/// owners' `Drop` clears `alive` BEFORE sending `Quit`. So a thread that wakes
/// after the drop leaves at the `alive` check without reading its queue, and a
/// `Cmd::Plugin` that was sent just before the drop is thrown away with the
/// channel - while the thread hands home the tap it was ALREADY holding.
///
/// That is exactly the order every audio-path rebuild runs in: `close_input`
/// parks the old engine's tap in a `PluginAudio`, `start_engine` takes the new
/// engine's once-only tap and can only queue it there, and `open_input` drops
/// that `PluginAudio` a fraction of a millisecond later. The new input writer
/// was then handed the OLD engine's tap, whose write end had gone with its
/// engine: every take after a buffer change, a "went quiet" recovery or a
/// rate move was exact digital silence, with `frames_dropped: 0` and nothing
/// anywhere saying why. The owner's Linux box lost all twelve rebuilds of one
/// session that way, and a Mac take after three rebuilds went the same way.
///
/// Draining the queue on the way out makes the handoff order-proof: the
/// newest tap anyone gave this writer is the one it hands home, whether or not
/// the thread got round to reading it. `Cmd::Plugin(None)` is honoured too -
/// it means "no tap", and the loop body treats it that way.
fn adopt_queued_taps(
    cmds: &mpsc::Receiver<Cmd>,
    tap: &mut Option<crate::instrument::RecorderTap>,
) {
    while let Ok(cmd) = cmds.try_recv() {
        if let Cmd::Plugin(t) = cmd {
            *tap = t.map(|t| *t);
        }
    }
}

/// What a take says when the desk it was given cannot reach it any more.
///
/// A take through a dead tap is silence when an input writer carries it (it
/// writes the desk's zeros at the input's pace) and an EMPTY file when the
/// instrument writer does (no frames arrive, and the manifest leaves the file
/// out of `files`), though this message says "silence" for both. A silent take
/// used to be only a WARNING on an otherwise ordinary "Recorded 0:15 of audio"
/// line - true, and no help at all, because the file is silent or empty for a
/// reason that has nothing to do with what was played.
const DEAD_TAP: &str = "nothing from the desk reached this take - the audio engine it \
     was listening to is no longer running, so the file is silence";

/// The same take with no engine ever behind it: the input writer records
/// only the desk, so with no desk the file is silence too.
const NO_TAP: &str = "nothing from the desk reached this take - no audio engine was \
     running when it started, so the file is silence";

/// What a take says when the desk stopped reaching it HALF WAY: the fault
/// watch dropped a dead or stalled engine mid-take, and the reopen that
/// brings one back waits for the take to end (`open_audio_path_now`).
/// [`tap_problem`] asks only at Start, so the take was filed as an ordinary
/// one - an input-driven file going on in the desk's zeros, an
/// instrument-only file simply ending - and a realtime export over it as a
/// success. `at_s` is where in the FILE the engine's last frame landed.
fn tap_lost_problem(at_s: f64, file_goes_on: bool) -> String {
    format!(
        "the audio engine this take was listening to stopped {} into it, so {}",
        tangent_ui::recorder::timecode(at_s),
        if file_goes_on {
            "everything after that in the file is silence"
        } else {
            "the file ends there"
        }
    )
}

/// The first problem a take start can see about its own tap: a live one is
/// fine, a dead one is the silent take above.
fn tap_problem(tap: Option<&crate::instrument::RecorderTap>) -> Option<&'static str> {
    tap.filter(|t| !t.is_live()).map(|_| DEAD_TAP)
}

/// The INPUT writer's version, which also refuses to be quiet about having
/// no tap at all: it discards the capture and writes only the desk, so a take
/// with no engine behind it is exact zeros. (The instrument writer cannot
/// have none - it exists because it was given one.)
fn input_tap_problem(tap: Option<&crate::instrument::RecorderTap>) -> Option<&'static str> {
    match tap {
        None => Some(NO_TAP),
        t => tap_problem(t),
    }
}

impl Writer {
    /// One pass: absorb whatever the device has produced since the last one.
    ///
    /// The idle and recording paths differ, and the difference is not an
    /// optimisation. Idle drains everything available and only reads marks for
    /// the clock anchor. Recording drives the drain FROM the marks through
    /// [`FrameCursor`], so that a dropout becomes padded silence at the right
    /// place in the file rather than a gap that slides every note after it
    /// earlier — which is the exact drift this whole feature exists to prevent.
    fn pump(&mut self) {
        if self.wav.is_some() {
            while let Some(mark) = self.sink.next_mark() {
                self.clock.observe(&mark);
                // WHEN file sample 0 actually happened, recorded from the first
                // mark of the take rather than assumed to be `T_arm`.
                //
                // RECORDER-PLAN §3: `T0 = max(T_audio_sample_0, T_arm)`. The
                // first draft used `T_arm` alone, which is wrong by up to a
                // buffer period in whichever direction the poll happened to
                // land — a fixed, per-take MIDI-versus-audio offset of several
                // milliseconds, which is exactly the error this feature exists
                // to remove.
                if self.first_frame_ns.is_none() {
                    self.first_frame_ns = Some(
                        mark.device_ns
                            .and_then(|s| self.clock.source().to_timebase(s))
                            .unwrap_or(mark.host_ns),
                    );
                }
                let plan = self.cursor.plan(&mark);
                self.buf.clear();
                let got = if plan.frames > 0 {
                    self.sink.pop_frames(plan.frames as usize, &mut self.buf)
                } else {
                    0
                };
                // **The capture ring is popped and thrown away, every time.**
                //
                // The input reaches the file through the DESK (`mix_plugin`,
                // below; the `TakeSource` setting that once offered another
                // road is gone), where it has already been given its fader, its
                // send and the master's limiter. Adding these samples too would
                // be the same microphone twice.
                //
                // Popped rather than skipped, because the ring has to keep
                // moving and its marks are the take's clock: this device is the
                // only one with timestamps, so it measures the crystal whether
                // or not it is the content.
                //
                // **And the block is rebuilt at the DESK's width, not the
                // device's.** They were the same number for as long as the
                // capture was the content; they are not now, and a mono
                // microphone must not decide that a stereo piano is written to
                // one channel.
                let out_ch = self.tracker.channels().max(1);
                self.buf.clear();
                self.buf.resize(got * out_ch, 0.0);
                // The desk, into the block it now owns.
                //
                // The INPUT is the rate master here and the desk follows it:
                // the file's length is decided by the device whose timestamps
                // built the timeline. When the input and the output are the
                // same interface — the ordinary one-box piano rig — they share
                // a crystal and this is exact. On two separate devices they
                // drift, which is why `take.json` records which source was the
                // master.
                self.mix_plugin(got);
                self.tracker.absorb(&self.buf);
                // The ring can hold fewer frames than the mark promised — the
                // idle path drains marks and samples in two statements, so a
                // callback landing between them leaves an orphan mark whose
                // samples are already gone. Discarding the shortfall would
                // break `file sample N == device frame N` permanently and
                // silently; padding it keeps the invariant and counts the loss.
                let short = plan.frames as u64 - got as u64;
                self.short_frames += short;
                self.write_plan(plan.silence_before, plan.silence_after + short as u32);
            }
        } else {
            while let Some(mark) = self.sink.next_mark() {
                self.clock.observe(&mark);
            }
            // The capture, drained and dropped: between takes it is the clock
            // and nothing else, exactly as it is during one.
            self.buf.clear();
            self.sink.drain_samples(&mut self.buf);
            let ch_in = self.sink.channels().max(1);
            let frames = self.buf.len() / ch_in;
            // **And the meter shows what WOULD be recorded**, which is the desk
            // — so the needle before the take and the file after it are the
            // same signal. It used to show the dry input, which was true when
            // the dry input was the take and became a lie the day it stopped
            // being.
            //
            // The tap has to be drained here regardless. Nothing drained it
            // between takes once, so it filled within a few seconds of the
            // engine starting and then counted every frame as dropped for the
            // rest of the session — 440,832 of them in one probe run, and the
            // next take reported "440832 frames were lost to the system",
            // which is both alarming and false.
            let out_ch = self.tracker.channels().max(1);
            self.buf.clear();
            self.buf.resize(frames * out_ch, 0.0);
            self.mix_plugin(frames);
            self.tracker.absorb(&self.buf);
        }
        if let Ok(mut m) = self.meters.lock() {
            self.tracker.publish(&mut m);
        }
    }

    /// Write silence, then the samples, then more silence.
    ///
    /// The first error is kept and the rest are swallowed: a disk that filled
    /// up produces one error a second for the rest of the take otherwise, and
    /// the first one is the only one that says anything.
    /// Written out plainly as three steps rather than as a loop over
    /// `[before, after]` with the samples emitted inside it.
    ///
    /// That loop was the first version and it wrote the buffer **twice**
    /// whenever `before == after`, which is every ordinary block, because both
    /// are zero and `if pad == before` is then true on both iterations. The
    /// result was a file exactly twice as long as the take, with every sample
    /// duplicated — and nothing in the unit tests noticed, because they all
    /// exercise the dropout path where the two differ. It was caught by
    /// `--record-test` against a real device: 292,864 frames reported for a
    /// 3.03-second take that should hold 145,632.
    fn write_plan(&mut self, before: u64, after: u32) {
        let channels = self.tracker.channels() as u64;
        self.write_silence(before.saturating_mul(channels));
        let samples = std::mem::take(&mut self.buf);
        self.write_samples(&samples);
        self.buf = samples;
        self.write_silence(u64::from(after).saturating_mul(channels));
    }

    /// Throw away everything the ring is holding, and the marks that describe
    /// it, without writing any of it.
    fn discard_ring(&mut self) {
        while let Some(mark) = self.sink.next_mark() {
            self.clock.observe(&mark);
        }
        self.buf.clear();
        self.sink.drain_samples(&mut self.buf);
        self.buf.clear();
    }

    /// Sum `frames` of instrument audio into `self.buf`, in place.
    ///
    /// Channel counts are reconciled here rather than upstream because they can
    /// differ and both are outside our control: a mono interface with a stereo
    /// piano is an ordinary setup. A mono source is sent to every output
    /// channel; a wider source is folded down to the channels there are, which
    /// keeps a stereo piano audible on a mono take instead of silently dropping
    /// its right hand.

    fn mix_plugin(&mut self, frames: usize) {
        let Some(tap) = self.plugin.as_mut() else {
            return;
        };
        let out_ch = self.tracker.channels().max(1);
        let in_ch = tap.channels().max(1);
        // **Asked BEFORE the drain.** A tap abandoned before it already holds
        // every frame its engine will ever write, so a drain that comes up
        // short after that has reached the end of them - not a callback that
        // is merely late, which is the ordinary short block below.
        let live = tap.is_live();
        self.plugin_buf.clear();
        let got = tap.drain_frames(frames, &mut self.plugin_buf);
        if !live && got < frames && self.plugin_lost_at.is_none() {
            // Where in the file the engine's last frame lands. Only a take
            // has a file, so only a take is told.
            self.plugin_lost_at = self.wav.as_ref().map(|w| w.frames() + got as u64);
        }
        // Short is not an error: the output device is free-running and may not
        // have produced this block yet. The missing frames stay silent rather
        // than shifting everything after them, which is the same rule the input
        // path's dropout padding follows.
        for f in 0..got.min(frames) {
            for c in 0..out_ch {
                let src = if in_ch == 1 {
                    self.plugin_buf[f * in_ch]
                } else if c < in_ch {
                    self.plugin_buf[f * in_ch + c]
                } else {
                    // More output channels than the plugin has: repeat the last
                    // one rather than leaving silence in it.
                    self.plugin_buf[f * in_ch + in_ch - 1]
                };
                let dst = f * out_ch + c;
                if dst < self.buf.len() {
                    self.buf[dst] += src;
                }
            }
        }
    }
    fn write_samples(&mut self, samples: &[f32]) {
        let Some(wav) = self.wav.as_mut() else {
            return;
        };
        // The index BEFORE the write, which is the index of the first frame in
        // `samples`. Read here rather than tracked separately so that the
        // encoder's idea of "frame N" is the wav's own, not a parallel count
        // that could drift from it.
        let first_frame = wav.frames();
        if let Err(e) = wav.write_interleaved(samples) {
            if self.error.is_none() {
                self.error = Some(format!("could not write the audio file: {e}"));
            }
        }
        // **Every sample the file gets, the video gets, at the same index** —
        // including the silence a dropout is padded with, because this is the
        // single funnel both go through. That is the entire reason the video's
        // audio cannot drift from the `.wav`: there is no second path for it to
        // drift along.
        if let Some(tx) = self.audio_tx.as_ref() {
            // A fresh Vec per block, and measured rather than assumed: a block
            // is a poll interval of audio, so this is one small allocation
            // every few milliseconds on a thread that is already writing to a
            // file. Recycling buffers through a return channel was written and
            // then removed — it was more machinery than the thing it saved.
            let buf = samples.to_vec();
            // A send that fails means the UI thread has stopped listening,
            // which happens at Stop and on the frame a video take is abandoned.
            // Not an error: the `.wav` is unaffected and it is the master.
            let _ = tx.send(AudioChunk {
                first_frame,
                samples: buf,
            });
        }
    }

    /// `count` SAMPLES of silence, in chunks of the reusable zero buffer.
    ///
    /// Chunked rather than allocated: a dropout can be seconds long, and
    /// allocating a pad that size would allocate megabytes on the writer thread
    /// at the exact moment the machine is already struggling.
    fn write_silence(&mut self, mut count: u64) {
        // A zero-length scratch would make `count.min(0)` zero forever: an
        // unbreakable loop on the writer thread, which would then make
        // `Drop for Audio`'s join() hang the app on quit. Only reachable via a
        // device claiming zero channels, which `Audio::open` now refuses — this
        // is the second lock on the same door.
        if self.silence.is_empty() {
            return;
        }
        while count > 0 {
            let n = count.min(self.silence.len() as u64) as usize;
            let chunk = std::mem::take(&mut self.silence);
            self.write_samples(&chunk[..n]);
            self.silence = chunk;
            count -= n as u64;
        }
    }

    fn stop(&mut self) -> AudioReport {
        // One last pass, so the frames the device produced between the user
        // pressing Stop and this thread noticing are in the file rather than
        // discarded. Without it every take is short by up to a poll interval.
        self.pump();
        let mut frames = 0;
        if let Some(wav) = self.wav.take() {
            frames = wav.frames();
            if let Err(e) = wav.finish() {
                if self.error.is_none() {
                    self.error = Some(format!("could not close the audio file: {e}"));
                }
            }
        }
        // **The desk went half way**, and the file kept the input's pace in
        // its zeros - only this can say so. A tap dead from the start has
        // said so already (`input_tap_problem`).
        if let Some(at) = self.plugin_lost_at.take() {
            if self.error.is_none() {
                let p = tap_lost_problem(at as f64 / f64::from(self.sample_rate.max(1)), true);
                log::error!("take: {p}");
                self.error = Some(p);
            }
        }
        let mut m = AudioMeters::new(self.tracker.channels());
        self.tracker.publish(&mut m);
        AudioReport {
            frames,
            sample_rate: self.sample_rate,
            fit: self.clock.fit().clone(),
            // Per-take, by subtracting the reading taken at arm. The fit itself
            // is deliberately NOT reset: the stream is continuous and the
            // crystal is the same one, so a longer fit is strictly a better
            // measurement of it. It is the counters that would lie, not the fit.
            unstamped: self.clock.unstamped().saturating_sub(self.unstamped_at_arm),
            // The desk's ring is always part of the take now, so its losses
            // always count. They did not always: for as long as a take could
            // leave the instrument out, a ring nobody was reading reported
            // every frame it refused as a dropout — "1,608,192 frames were
            // lost" on a take that lost nothing.
            frames_dropped: self
                .sink
                .stats()
                .frames_dropped()
                .saturating_sub(self.dropped_at_arm)
                + self.short_frames
                + {
                    let armed = self.plugin_dropped_at_arm;
                    self.plugin
                        .as_ref()
                        .map_or(0, |t| t.dropped().saturating_sub(armed))
                },
            // Taken, not copied. It is reset on `Cmd::Start`, and a take that
            // writes no `.wav` at all never sends one — so without this the
            // NEXT report would carry the previous take's first frame. Today
            // `t0.max(first)` makes a stale value harmless, because a stale one
            // is always in the past and always loses; that is a property of the
            // consumer, not of this, and it is not one to rely on.
            first_frame_ns: self.first_frame_ns.take(),
            running: self.sink.stats().device_state().is_running(),
            clipped_samples: m.clipped_samples,
            take_peak: m.loudest_take_peak(),
            channels: self.tracker.channels() as u16,
            source: take::SourceReport::from_clock("audio input", self.clock.source())
                .with_fit(self.clock.fit()),
            // The desk's ring is always part of this take too — see
            // `frames_dropped` above — so the delay its half was heard at
            // belongs in the manifest even when the file is mostly microphone.
            // `None` when nothing is playing back or the backend declined.
            output_delay_ns: self.plugin.as_ref().and_then(|t| t.output_delay_ns()),
            output_block_frames: self.plugin.as_ref().and_then(|t| t.output_block_frames()),
            output_ring_frames: self.plugin.as_ref().and_then(|t| t.output_ring_frames()),
            input_block_frames: self.sink.stats().block_seen(),
            // **Only where it is a different number from the block.** The ring
            // is asked for at open and the block is not known until a callback
            // has run, so the rule cannot live at the store the way the
            // output's does — a CoreAudio device buffer would otherwise be
            // reported as a ring standing behind itself.
            input_ring_frames: {
                let stats = self.sink.stats();
                stats
                    .ring_asked()
                    .filter(|ring| Some(*ring) != stats.block_seen())
            },
            error: self.error.take(),
        }
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The audio half, as the session sees it
// ───────────────────────────────────────────────────────────────────────────

/// The input block a ring is handed over with while nobody can say what it
/// is: the largest the app offers, because a monitor told too small a block
/// throws away audio that was still on its way.
const UNSAID_BLOCK: u32 = 1024;

/// **How many frames the input brings at a time**, which is how much the
/// monitor lets stand in its ring before the rest is late: the size the
/// stream was opened at, or, where the driver was left to choose, the size
/// its callbacks have been seen to bring. `None` while neither is known.
///
/// Only ASIO is left to choose (BUFFER SIZE on "Device", see
/// `audio::open_input`), and its size was taken for 1,024: after any hiccup
/// a guitar could be heard up to that many frames late, on a driver running
/// at 128, until the audio was opened again. An ASIO driver has one buffer
/// set for as long as it is open, so its first callback says the size for
/// good, and the ring waits the moment that takes. Every other system is
/// opened at a stated size and is answered as it always was.
pub(crate) fn input_block(asked: Option<u32>, delivered: Option<u32>) -> Option<u32> {
    asked.or(delivered)
}

/// An open input device plus the thread draining it.
struct Audio {
    /// `!Send`; this is why the whole struct lives on the UI thread.
    ///
    /// It was `_stream` — held only for its `Drop`, which stops the device —
    /// until the status panel started needing the number the CALLBACK is
    /// really running at. That lives on the stream's [`CaptureStats`] and
    /// nowhere else, so the field is read as well as held now, and the name
    /// says so.
    stream: InputStream,
    device_name: String,
    /// **The TAKE's width, not the device's** — `TAP_CHANNELS`, because the
    /// file is the desk and the desk is stereo whatever the microphone is.
    /// This is what the WAV header declares (see `Audio::spec`), and it is
    /// deliberately NOT what the status panel reports: a 20-input interface
    /// that says "2 ch" on one line and "all 20, as one device" on another is
    /// two halves of a panel talking about different things. See
    /// [`Session::input_stats`], which publishes `dev_channels`.
    channels: u16,
    sample_rate: u32,
    /// Frames per callback, when the device accepted a fixed size. `None` is
    /// cpal's `BufferSize::Default`: the device chose and did not say what.
    buffer_frames: Option<u32>,
    cmds: mpsc::Sender<Cmd>,
    reports: mpsc::Receiver<AudioReport>,
    meters: Arc<Mutex<AudioMeters>>,
    running: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The device's channel count — what the rings carry, and what the status
    /// panel means when it says how wide the input is.
    dev_channels: usize,
    /// The live tap, until the engine takes it. See `Session::take_monitor`.
    monitor: Option<crate::instrument::MonitorTap>,
}

impl Audio {
    fn open(
        selection: &InputSelection,
        picks: audio::Picks,
        timebase: Timebase,
        tap_home: mpsc::Sender<Box<crate::instrument::RecorderTap>>,
        buffer_frames: Option<u32>,
        sample_rate: Option<u32>,
        duplex_with: Option<&cpal::Device>,
    ) -> Result<Self, String> {
        // The user's buffer choice, or the device's own. Both streams get the
        // same one: they are two halves of one path, and a round-trip figure
        // made of a 64-frame input and a 1024-frame output is a number nobody
        // can act on. The rate is the same bargain for the same reason — two
        // devices at two rates make a take that drifts.
        //
        // **That sentence was false on macOS for as long as it has been
        // written here**, and the panel wore the consequences: `open_input`
        // asked the device for a QUARTER of this, on a property CoreAudio
        // keeps per DEVICE rather than per stream, so the output the engine
        // had already opened was dragged down with it and the whole DSP graph
        // ran at a quarter of the chosen size. See
        // `tangent_record::audio::input_ask_frames` for the measurement and
        // for the one case where the quarter is still right — a microphone in
        // a genuinely different box, where the two properties really are
        // two.
        let wish = audio::ConfigWish {
            buffer_frames,
            sample_rate,
            // NOT `channels`. Asking for one channel would take the FIRST one;
            // this opens everything the device has and keeps the ones that were
            // asked for. See `ConfigWish::picks`.
            picks,
            ..audio::ConfigWish::default()
        };
        // Three seconds of ring. The writer thread wakes every 4 ms, so this is
        // absurd headroom — and that is the point: the one thing that must
        // never happen is the ring filling because the machine hiccuped while
        // somebody was recording a take they cannot play again.
        let (stream, sink, monitor) =
            audio::open_input(selection, &wish, 3.0, timebase, duplex_with)
                .map_err(|e| e.to_string())?;
        let config = stream.config().clone();
        let channels = config.channels as usize;
        // Read off the SINK, which knows what the device actually honoured —
        // an interface narrower than it was drops a pick, and a layout taken
        // from what was asked for would then point every strip at the wrong
        // column of the block.
        // One width per pick the stream honours, however many that is: the
        // monitor's layout is as long as the desk binds (`audio::Picks`).
        let sink_widths = sink.widths().into_boxed_slice();
        let dev_channels = sink.device_channels();
        let monitor_picks = sink.picks().clone();
        // **The device's own block, for the monitor's backlog ceiling.**
        // `Default` means cpal did not say, and nor can anybody before the
        // first callback: the host asks [`Session::input_block`] before it
        // hands the ring on, and what the ring carries until then is the
        // largest there is.
        let in_block = match config.buffer_size {
            cpal::BufferSize::Fixed(n) => n,
            cpal::BufferSize::Default => UNSAID_BLOCK,
        };
        // `capture_channel` asserts this, and an assert on the UI thread goes
        // through the panic hook to a dialog and exit(1) — a device claiming
        // zero channels would kill the app the moment the band opened.
        if channels == 0 {
            return Err(format!(
                "the input '{}' reports zero channels and cannot be recorded",
                config.device
            ));
        }
        // **What the device actually gave us, in one line.**
        //
        // What was ASKED for is nothing like what arrives: on Linux `default`
        // is plug-routed, so PipeWire will happily hand back a 2-channel
        // 44.1 kHz stream for a genuinely mono 48 kHz source and neither the
        // band nor the log said so. A field investigation into a clip lamp
        // spent half its length establishing this line by inspecting the graph
        // from outside the app. It costs one `debug!` and it pays for itself in
        // the first bug report that mentions channels or rate.
        log::debug!(
            "input open: {} - {} ch, {} Hz, {:?}, buffer {}",
            config.device,
            config.channels,
            config.sample_rate,
            config.sample_format,
            match config.buffer_size {
                cpal::BufferSize::Fixed(f) => f.to_string(),
                cpal::BufferSize::Default => "device default".to_owned(),
            }
        );
        // **The take's width, not the device's.** The file is the desk and the
        // desk is stereo, whatever the microphone is — see `TAP_CHANNELS`. The
        // device's own count is still checked above, because a device claiming
        // zero channels is one that cannot be recorded at all.
        let take_channels = crate::instrument::TAP_CHANNELS;
        let meters = Arc::new(Mutex::new(AudioMeters::new(take_channels)));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (report_tx, report_rx) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));

        // The clip latch is held off for the first few milliseconds, because a
        // stream that has just opened has a converter chain warming up under
        // it and one garbage buffer is enough to latch a clip on a source that
        // was silent. See `audio::CLIP_WARMUP_MS`.
        let mut tracker = LevelTracker::new(take_channels, f64::from(config.sample_rate));
        tracker.warm_up(audio::CLIP_WARMUP_MS);
        let mut writer = Writer {
            sink,
            sample_rate: config.sample_rate,
            tracker,
            clock: ClockTap::new(2_000_000_000),
            cursor: FrameCursor::new(),
            meters: Arc::clone(&meters),
            wav: None,
            error: None,
            plugin_buf: Vec::new(),
            plugin: None,
            first_frame_ns: None,
            short_frames: 0,
            dropped_at_arm: 0,
            unstamped_at_arm: 0,
            plugin_dropped_at_arm: 0,
            audio_tx: None,
            plugin_lost_at: None,
            buf: Vec::with_capacity(channels * 4096),
            // One block of zeros, reused. Allocating a pad the size of the
            // dropout would allocate megabytes on the worst possible thread at
            // the worst possible moment.
            silence: vec![0.0; channels * 1024],
        };
        let alive = Arc::clone(&running);
        let thread =
            background::spawn("tangent-writer", Class::UserInitiated, move || {
                while alive.load(Ordering::Relaxed) {
                    match cmd_rx.try_recv() {
                        Ok(Cmd::Start(args)) => {
                            // Drain FIRST. The ring holds everything captured
                            // since the last idle poll — up to a poll interval
                            // of audio from BEFORE Record was pressed — and
                            // `FrameCursor::new()` deliberately never pads for
                            // a stream that started earlier, so without this
                            // the file opens with pre-T0 audio and every note
                            // in the .mid lands late against it.
                            writer.discard_ring();
                            writer.cursor = FrameCursor::new();
                            writer.error = None;
                            writer.first_frame_ns = None;
                            writer.short_frames = 0;
                            writer.plugin_lost_at = None;
                            writer.dropped_at_arm = writer.sink.stats().frames_dropped();
                            // `arm()`, not just a baseline: the instrument's
                            // ring has been filling since the device opened —
                            // right through the five-second plugin warm-up —
                            // so it starts a take holding audio from before
                            // anybody played anything. Arming discards that AND
                            // resets the counter, so the take begins with the
                            // note being played now.
                            if let Some(t) = writer.plugin.as_mut() {
                                t.arm();
                            }
                            writer.plugin_dropped_at_arm =
                                writer.plugin.as_ref().map_or(0, |t| t.dropped());
                            writer.unstamped_at_arm = writer.clock.unstamped();
                            writer.tracker.arm();
                            writer.audio_tx = args.audio_tx;
                            match WavWriter::create(&args.path, args.spec, &args.bext) {
                                Ok(w) => writer.wav = Some(w),
                                Err(e) => {
                                    writer.error =
                                        Some(format!("could not create the audio file: {e}"));
                                }
                            }
                            if let Some(p) = input_tap_problem(writer.plugin.as_ref()) {
                                log::error!("take: {p}");
                                writer.error.get_or_insert_with(|| p.to_owned());
                            }
                        }
                        Ok(Cmd::Stop) => {
                            let report = writer.stop();
                            // Dropped AFTER the final pump, so the last block —
                            // the one `stop` flushes — reaches the video too.
                            // Dropping it before would leave the video's audio
                            // a poll interval short of the `.wav`'s.
                            writer.audio_tx = None;
                            let _ = report_tx.send(report);
                        }
                        Ok(Cmd::Plugin(tap)) => writer.plugin = tap.map(|t| *t),
                        // `clear_clip`, never `arm`: arming also forgets the
                        // take peak and the frame count, which are the take's
                        // history. Acknowledging a red light must not erase the
                        // evidence that the take was silent.
                        Ok(Cmd::ClearClip) => writer.tracker.clear_clip(),
                        // **Refused while a file is open**, and the guard is
                        // here as well as at the caller: the WAV header names
                        // a channel count, and a layout that changed halfway
                        // would leave the second half of the file interleaved
                        // differently from the first, with nothing downstream
                        // able to notice.
                        Ok(Cmd::Picks(p)) => {
                            if writer.wav.is_none() {
                                writer.sink.set_picks(p);
                            }
                        }
                        Ok(Cmd::Quit) | Err(mpsc::TryRecvError::Disconnected) => break,
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    writer.pump();
                    std::thread::sleep(POLL);
                }
                // A take still open when the app quits is finished rather than
                // abandoned: the header is patched, the file plays, and the
                // recording someone left running survives being closed.
                if writer.wav.is_some() {
                    let _ = writer.stop();
                }
                // Whatever tap was queued behind the Quit wins - see
                // `adopt_queued_taps`, which is the whole of the silent take.
                adopt_queued_taps(&cmd_rx, &mut writer.plugin);
                // Hand the instrument tap back on the way out, so it can be
                // given to whichever writer runs next. See `Session::tap_tx`.
                if let Some(t) = writer.plugin.take() {
                    let _ = tap_home.send(Box::new(t));
                }
            })
            .map_err(|e| format!("could not start the recording thread: {e}"))?;

        Ok(Self {
            stream,
            device_name: config.device.clone(),
            channels: take_channels as u16,
            sample_rate: config.sample_rate,
            buffer_frames: match config.buffer_size {
                cpal::BufferSize::Fixed(n) => Some(n),
                cpal::BufferSize::Default => None,
            },
            cmds: cmd_tx,
            reports: report_rx,
            meters,
            running,
            thread: Some(thread),
            // The ring's own width, how it is shared out between the input
            // strips, and the device's BLOCK — which is what tells the monitor
            // how much of the ring is legitimately in flight and how much is
            // history to be thrown away. NOT the take's width: those parted
            // company when the take became the desk.
            // **The monitor ring's width is the DEVICE's, not the take's.**
            // The rings carry whole device frames now so that choosing an
            // input costs nothing (see `capture_channel_monitored`); the
            // picks travel alongside so the renderer can find each strip's
            // columns in them.
            dev_channels,
            monitor: monitor
                .map(|m| (m, dev_channels as u16, sink_widths, in_block, monitor_picks)),
        })
    }

    fn spec(&self) -> WavSpec {
        WavSpec {
            sample_rate: self.sample_rate,
            channels: self.channels,
            format: TAKE_FORMAT,
        }
    }

    fn levels(&self) -> UiMeters {
        levels_of(&self.meters)
    }
}

/// One meter reading, shared by both writers.
///
/// A function rather than a method on each, so the band cannot end up showing
/// the instrument's level in a different SHAPE from the input's — mono/stereo,
/// hold, and the clip latch are all decisions, and two copies of them would
/// drift.
fn levels_of(meters: &Arc<Mutex<AudioMeters>>) -> UiMeters {
    let Ok(m) = meters.lock() else {
        return UiMeters::SILENT;
    };
    let at = |c: usize| Level {
        peak: m.peak.get(c).copied().unwrap_or(0.0),
        rms: m.rms.get(c).copied().unwrap_or(0.0),
        hold: m.hold.get(c).copied().unwrap_or(0.0),
        // The needle's ballistics are the app's to apply — see `Level::vu`.
        vu: 0.0,
    };
    UiMeters {
        left: at(0),
        right: at(if m.channels > 1 { 1 } else { 0 }),
        mono: m.channels <= 1,
        clipped: m.any_clipped(),
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = self.cmds.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            // Joined, not detached. The thread may be holding a half-written
            // WAV whose header has not been patched, and a detached thread
            // racing process exit is how that file stays broken.
            let _ = t.join();
        }
    }
}

// ───────────────────────────────────────────────────────────────────────────
// The session
// ───────────────────────────────────────────────────────────────────────────

/// What a finished take produced, for the message under the transport.
pub struct Summary {
    pub folder: String,
    pub seconds: f64,
    pub wrote_audio: bool,
    pub wrote_midi: bool,
    pub clipped: bool,
    pub silent: bool,
    /// The take did not happen, or did not finish. Replaces the whole message.
    pub problem: Option<String>,
    /// The take worked, but something is worth knowing. Appended to it.
    ///
    /// Separate from `problem` because dropped frames are not a failure — the
    /// file is complete and sample-accurate — and reporting them as one would
    /// both hide the folder name and, in the manifest, send the next launch
    /// into crash recovery for a take that is fine.
    pub note: Option<String>,
}

impl Summary {
    /// One line, and it has to survive being the only thing the user reads.
    /// Whether this take hit a real problem, as opposed to simply finishing.
    ///
    /// What makes the report unsuppressable: "the disk filled" is not a
    /// message anybody meant to stop seeing. A silent take counts — it is the
    /// failure the meter exists to prevent and the one nobody notices until
    /// they open the file.
    /// Whether this take FAILED, as opposed to being worth a remark.
    ///
    /// **A silent take is not a failure.** It used to be, and the consequence
    /// was a MODAL dialog over a working app: every event is dropped while one
    /// is open, and on the owner's Linux box it opened behind the main window
    /// and swallowed ten minutes of clicks and keystrokes. Tangent looked
    /// hung and was not.
    ///
    /// It is still worth saying — "I recorded silence" is the failure class
    /// this whole recorder exists to prevent — so it says it in the band's
    /// status row, which is a line you can read and dismiss. See
    /// `silent`, and `DesktopApp::take_note`.
    pub fn is_problem(&self) -> bool {
        self.problem.is_some()
    }

    /// The take produced no sound. Worth a line, not a modal.
    pub fn is_silent(&self) -> bool {
        self.silent
    }

    pub fn message(&self) -> String {
        if let Some(p) = &self.problem {
            // The folder still comes first when there IS one. A disk that
            // filled at 6:00 of a 10:00 take leaves six perfectly good minutes
            // on disk, and reporting only "No space left on device" sends the
            // user looking for a take they think was lost.
            return if self.folder.is_empty() {
                p.clone()
            } else {
                format!("{p}  -  what was recorded is in {}", self.folder)
            };
        }
        let mins = tangent_ui::recorder::timecode(self.seconds);
        let what = match (self.wrote_audio, self.wrote_midi) {
            (true, true) => "audio + MIDI",
            (true, false) => "audio",
            (false, true) => "MIDI",
            (false, false) => "nothing",
        };
        let mut s = format!("Recorded {mins} of {what} to {}", self.folder);
        if self.silent {
            s.push_str("  -  WARNING: the audio is silent");
        } else if self.clipped {
            s.push_str("  -  the audio clipped");
        }
        if let Some(n) = &self.note {
            s.push_str("  -  ");
            s.push_str(n);
        }
        s
    }
}

/// One message out of [`Session::pump_midi`], on the take's clock.
pub struct Drained {
    /// The device's source slot. See `midi::MidiEvent::src`.
    pub src: u8,
    /// When it was played.
    pub at: Nanos,
    /// When the port had it.
    arrived: Nanos,
    /// **No frame came for it for a while** ([`WAITED`]).
    pub waited: bool,
    /// See `midi::Tapped::whose`.
    pub whose: crate::midi_gate::For,
    pub bytes: Vec<u8>,
}

/// **How long a message may lie before it is an old one.** A file panel of
/// the system's holds the window's thread for as long as it is up, and a
/// minimised window is given no frames. What was pressed meanwhile was pressed
/// into silence, several times over, and is not to be done all at once when
/// the frames come back. Far longer than any frame, a slow one too.
const WAITED: Nanos = 1_000_000_000;

/// The recorder, as the app holds it.
pub struct Session {
    timebase: Timebase,
    /// The inputs the open stream is honouring. Kept here because it survives
    /// the writer thread and is what the monitor's layout is derived from.
    picks: audio::Picks,
    tap: Arc<RawMidiTap>,
    /// **The microphone fader.** `f32` bits, shared with whatever writer thread
    /// is currently draining the input.
    ///
    /// It lives on the Session rather than on [`Audio`] because it outlives the
    /// device: changing the input rebuilds `Audio`, and a fader that reset to
    /// unity every time somebody picked a different microphone would be a
    /// setting that quietly stops being true.
    ///
    /// It had no consumer at all until 4.20.0. The fader was drawn, dragged and
    /// persisted, and nothing in the app's source ever read it — the owner
    /// reported it as "moving it changes neither the VUs nor the recorded
    /// level", which was exactly right.
    audio: Option<Audio>,
    /// Why the audio device is not open, if it is not.
    audio_error: Option<String>,
    /// The open camera. `!Send`, like the audio stream and for the same
    /// reason — `AVCaptureSession` and its delegate are tied to the thread
    /// that built them — which is what keeps this whole struct on the UI
    /// thread.
    camera: Option<camera::CameraStream>,
    camera_error: Option<String>,
    /// The window capture, open only while a video take with the window in
    /// it is rolling. A second stream rather than a mode on the camera's,
    /// because the camera stays open for the pane while this one comes and
    /// goes with the take, and the two deliver into different slots.
    window: Option<camera::CameraStream>,
    window_error: Option<String>,
    /// The region the capture was last told, and the one seen the sample
    /// before — see `set_window_region`.
    window_applied: Option<camera::WindowRegion>,
    window_seen: Option<camera::WindowRegion>,
    midi_clock: SourceClock,
    midi: MidiTake,
    /// **What the end of a take drained**, for the next frame's listener:
    /// see [`Session::pump_midi`]. Empty but for the frame after a stop.
    late: Vec<Drained>,
    state: RecordState,
    /// Timebase instant of the moment the take started writing.
    t0: Nanos,
    /// Wall-clock at the same moment, for the folder name and the BWF chunk.
    started_at: WallTime,
    started_instant: Option<Instant>,
    /// When the count-in started, and how many beats it runs for.
    count_in_from: Option<Instant>,
    count_in_of: u32,
    take: Option<Take>,
    /// The spec the RUNNING take was started with.
    ///
    /// Frozen at T0 rather than read at Stop, because the Export dialog can be
    /// opened mid-take and a take that changed what it was writing halfway
    /// through would produce a directory matching neither answer.
    spec: ExportSpec,
    /// Something noticed at `begin` that the summary at `stop` should say.
    pending_note: Option<String>,
    /// A T0 supplied from outside; see [`arm_at`](Session::arm_at).
    arm_override: Option<Nanos>,
    /// The next take's placement facts, pushed by the host every frame:
    /// (timeline start s, transport rolling, head s, muted mask, soloed
    /// mask). Read once, at `begin`, which is the only moment they are true
    /// OF anything.
    take_facts: (f64, bool, f64, u32, u32),
    /// The same five, latched at `begin` for the manifest `stop` writes.
    manifest_facts: (f64, bool, f64, u32, u32),
    last: Option<Summary>,
    /// Latched across the take, because the meter's own latch is reset when the
    /// next one is armed and the user may not have looked yet.
    clipped: bool,
    /// The take's time signature, for the `.mid`'s tempo map.
    meter: tangent_ui::recorder::TimeSignature,
    /// Where a writer thread puts the instrument tap when it shuts down.
    ///
    /// **The tap is a single object that has to move between two writers.** It
    /// is the read end of a lock-free ring, so exactly one thread may hold it,
    /// and which thread that is depends on whether an input device is open —
    /// switching the input to "None" mid-session has to carry it from one
    /// writer to the other. Without this the tap simply died with the thread
    /// that owned it, and the instrument became unrecordable until the plugin
    /// was reloaded.
    tap_tx: mpsc::Sender<Box<crate::instrument::RecorderTap>>,
    tap_rx: mpsc::Receiver<Box<crate::instrument::RecorderTap>>,
    /// The instrument's own writer, for takes with no input device.
    ///
    /// Mutually exclusive with `audio` in practice: when an input is open it
    /// drives the take and mixes the instrument in, and when there is none this
    /// records the instrument alone off the output device's clock.
    plugin_audio: Option<PluginAudio>,
    /// The take's audio on its way to the video encoder. See
    /// [`StartArgs::audio_tx`] for why it goes THIS way across the threads.
    audio_for_video: Option<mpsc::Receiver<AudioChunk>>,
    /// The rate and channel count the writer is actually using, which the
    /// encoder needs to describe its input and which the UI thread cannot
    /// assume — the device decides it, not the settings.
    video_audio_spec: Option<(u32, u16)>,
    /// The last take's manifest, kept in memory after `stop` wrote it.
    ///
    /// The video is the one report that cannot be in the manifest at Stop:
    /// the encoder is the app's, not the session's, and it finishes AFTER
    /// `stop` returns. Keeping the written manifest is what lets
    /// [`record_video`](Session::record_video) fold the video in without
    /// parsing `take.json` back off disk — this crate writes JSON and
    /// deliberately does not read it.
    finished: Option<(PathBuf, Manifest)>,
}

/// **Which region, if any, to hand the screen capture this sample.**
///
/// The window's rectangle is sampled every painted frame and was handed to
/// `AVCaptureScreenInput.cropRect` every time — 240 sets a second on the
/// owner's display. Measured 2026-09-05 with a probe (`AVCaptureScreenInput`,
/// 1600x1000 at 30 fps, `tools`-style, not kept): a set to the SAME rect is
/// free — 898 of them in four seconds, thirty frames a second delivered — but
/// a set that CHANGES the rect costs about 100 ms of no frames, and a rect
/// changed every few milliseconds delivers nothing at all: 228 changes in
/// four seconds, zero frames, and delivery resumed only once the changes
/// stopped. So a drag of the window mid-take was a video frozen for the
/// length of the drag, and every one of those sets was the picture the take
/// wanted anyway.
///
/// The rule: a region is applied when it differs from the one applied and
/// matches the sample before it — held still for one sample. A drag applies
/// nothing until the hand pauses, then follows in one set; a window that
/// never moves costs nothing. Pure, so the sequence is tested without a
/// display.
fn settle_region(
    applied: Option<camera::WindowRegion>,
    seen: Option<camera::WindowRegion>,
    sample: camera::WindowRegion,
) -> Option<camera::WindowRegion> {
    if applied == Some(sample) {
        return None;
    }
    (seen == Some(sample)).then_some(sample)
}

impl Session {
    /// A session with no device open. Opening one is [`open_input`], which the
    /// app calls when the band appears rather than when Record is pressed.
    ///
    /// [`open_input`]: Session::open_input
    pub fn new(tap: Arc<RawMidiTap>, timebase: Timebase) -> Self {
        let (tap_tx, tap_rx) = mpsc::channel();
        Self {
            timebase,
            picks: audio::Picks::EVERYTHING,
            tap,
            audio: None,
            audio_error: None,
            camera: None,
            camera_error: None,
            window: None,
            window_error: None,
            window_applied: None,
            window_seen: None,
            midi_clock: SourceClock::new(MIDIR_SCALE_NS, MIDI_SETTLE_NS),
            midi: MidiTake::new(),
            late: Vec::new(),
            state: RecordState::Idle,
            meter: tangent_ui::recorder::TimeSignature::default(),
            tap_tx,
            tap_rx,
            plugin_audio: None,
            audio_for_video: None,
            video_audio_spec: None,
            t0: 0,
            started_at: WallTime::now_utc(),
            started_instant: None,
            count_in_from: None,
            count_in_of: 0,
            take: None,
            spec: ExportSpec::default(),
            pending_note: None,
            arm_override: None,
            take_facts: (0.0, false, 0.0, 0, 0),
            manifest_facts: (0.0, false, 0.0, 0, 0),
            last: None,
            clipped: false,
            finished: None,
        }
    }

    /// The app's single time origin, shared with the monitor engine.
    ///
    /// One `Timebase` across the MIDI tap, the input stream and the output
    /// stream. Two would put the click, the notes and the recording in
    /// different worlds and every take would carry an offset nobody could
    /// account for.
    pub fn timebase(&self) -> Timebase {
        self.timebase
    }

    pub fn state(&self) -> RecordState {
        self.state
    }

    pub fn is_recording(&self) -> bool {
        self.state.is_active()
    }

    pub fn last_summary(&self) -> Option<&Summary> {
        self.last.as_ref()
    }

    /// Choose different inputs on the OPEN device.
    ///
    /// **The whole point of the device-wide rings**: this used to be a close
    /// and a reopen, which is tens of milliseconds of silence in the middle
    /// of a session on the gesture people make most while building a desk.
    /// Now it is a message to the writer thread.
    ///
    /// Returns whether it was taken. `false` means the caller must fall back
    /// to reopening — there is no device, or a take is running and the file's
    /// channel count is already written down.
    pub fn set_picks(&mut self, picks: audio::Picks) -> bool {
        if self.state.is_active() {
            return false;
        }
        let Some(a) = self.audio.as_ref() else {
            return false;
        };
        if a.cmds.send(Cmd::Picks(picks.clone())).is_err() {
            return false;
        }
        self.picks = picks;
        true
    }

    /// The open device's own channel count — the width the capture rings
    /// carry. `None` when nothing is open.
    pub fn device_channels(&self) -> Option<usize> {
        self.audio.as_ref().map(|a| a.dev_channels)
    }

    /// The picks the open stream is honouring, for the monitor's layout.
    ///
    /// The monitor takes them from `take_monitor` below instead, which hands
    /// the ring and its layout over together so the two cannot disagree.
    /// This is the accessor for anyone who wants the standing answer: the
    /// picks as ASKED, which the device then fits (`Picks::fitted`). The
    /// bridge reads it every frame to lay a desk that names no input out
    /// along the stream (`Bridge::sync_inputs`).
    pub fn picks(&self) -> &audio::Picks {
        &self.picks
    }

    /// Hand the live-monitor tap to whoever will play it, once.
    ///
    /// Taken rather than borrowed: the ring's read end belongs to exactly one
    /// consumer, and that is the engine's render thread.
    pub fn take_monitor(&mut self) -> Option<crate::instrument::MonitorTap> {
        self.audio.as_mut().and_then(|a| a.monitor.take())
    }

    /// **The open input's block**, for the monitor: see [`input_block`].
    /// `None` with nothing open, or before the driver has said.
    pub fn input_block(&self) -> Option<u32> {
        let a = self.audio.as_ref()?;
        input_block(a.buffer_frames, a.stream.stats().block_seen())
    }

    /// Put out every clip latch the band can show, because the user just said
    /// they have seen it.
    ///
    /// **All of them, or the light does not go out.** The indicator is an OR
    /// across latches that arrive by different paths — the live input tracker,
    /// the instrument bus's own, and the take summary — and clearing all but
    /// one is a dismiss button that appears not to work.
    /// The engine's is cleared by the caller, which is the only one holding it.
    ///
    /// **Each of them is TWO latches, and that is the bug this comment used to
    /// describe wrongly.** The `AudioMeters` behind these mutexes are a
    /// published COPY. The original lives in the `LevelTracker` on the writer
    /// thread, and `Writer::pump` copies it over the published one every cycle
    /// — so clearing the copies alone was undone within about 4 ms, forever,
    /// for as long as the stream stayed open. The symptom was precise and
    /// bizarre: the lamp could be cleared only while NO input was selected,
    /// because unselecting one destroys the thread that owns the latch.
    ///
    /// So the copies are cleared here — that is what makes the lamp go dark on
    /// this frame rather than the next poll — and the command clears the
    /// sources, so it stays dark.
    pub fn clear_clip(&mut self) {
        self.clipped = false;
        for (m, cmds) in [
            self.audio.as_ref().map(|a| (&a.meters, &a.cmds)),
            self.plugin_audio.as_ref().map(|p| (&p.meters, &p.cmds)),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(mut m) = m.lock() {
                m.clear_clip();
            }
            // A dead writer thread is not an error here: the send fails, the
            // meters are already cleared, and there is nothing left to
            // republish over them.
            let _ = cmds.send(Cmd::ClearClip);
        }
    }

    pub fn clipped(&self) -> bool {
        self.clipped
    }

    /// What the INPUT stream is running at, for the status panel.
    pub fn input_stats(&self) -> Option<(String, tangent_ui::recorder::StreamStats)> {
        let a = self.audio.as_ref()?;
        Some((
            a.device_name.clone(),
            tangent_ui::recorder::StreamStats {
                sample_rate: a.sample_rate,
                channels: a.dev_channels as u16,
                buffer_frames: a.buffer_frames,
                // **What the input callback is really handed**, counted by
                // `CaptureSource::accept` rather than requested.
                //
                // This was a hardcoded `None`, with a note arguing that the
                // output's measurement was the one that mattered — and the
                // note was true about the ROUND TRIP and beside the point
                // about the panel. A `None` here is not "we decided not to
                // say"; it renders as a line that cannot contradict itself,
                // so an input running at a size nobody asked for looked
                // exactly like one running at the size it was given. On the
                // owner's interface those were four times apart. The number
                // was already being counted one field away.
                observed_frames: a.stream.stats().block_seen(),
                // An output-side concept; the input stream keeps no ring of
                // ours to name here.
                buffer_ring: None,
            },
        ))
    }

    /// Whether anything is feeding the band's VU at all.
    ///
    /// **False is the ordinary case, not an error.** With no audio interface
    /// selected and the built-in instrument playing, neither of the two
    /// sources this type meters exists — so `meters()` answers SILENT and the
    /// VU sits still and never latches a clip, however hard the FM is driven.
    /// That is a Mac with a piano plugged into it, which is most of them; the
    /// caller falls back to the engine's own device-mix meters when this is
    /// false. See `DesktopApp::push_state`.
    pub fn has_meter_source(&self) -> bool {
        self.audio.is_some() || self.plugin_audio.is_some()
    }

    pub fn audio_device_name(&self) -> Option<&str> {
        self.audio.as_ref().map(|a| a.device_name.as_str())
    }

    pub fn audio_error(&self) -> Option<&str> {
        self.audio_error.as_deref()
    }

    /// What the band's meter shows.
    ///
    /// The input's level when there is one, and otherwise the INSTRUMENT's —
    /// because with no input open the instrument is what is being recorded, and
    /// a dead meter over a take that is capturing audio is the single most
    /// alarming thing this band can display.
    pub fn meters(&self) -> UiMeters {
        match (&self.audio, &self.plugin_audio) {
            (Some(a), _) => a.levels(),
            (None, Some(p)) => levels_of(&p.meters),
            (None, None) => UiMeters::SILENT,
        }
    }

    /// Where the take being recorded is being written, while one is.
    ///
    /// The video file goes beside the `.wav` and the `.mid`, so the compositor
    /// needs the folder — and it has to be the folder of the take that is
    /// ACTUALLY running, not one recomputed from the settings, or a take
    /// started before somebody changed the destination would write its video
    /// somewhere else.
    ///
    /// The gate was `not(macos)` while the compositor asked for the folder;
    /// it asks `take_video` now, which knows the name, so the accessor is
    /// read by its own test on every platform and by nothing else.
    #[allow(dead_code)]
    pub fn take_dir(&self) -> Option<&std::path::Path> {
        self.take.as_ref().map(|t| t.dir())
    }

    /// Where the take being recorded writes its VIDEO, while one is running.
    ///
    /// `{take name}.mp4`, beside the `.wav` and the `.mid` and named the same
    /// way — see `Take::media`. Asked of the take rather than joined onto
    /// `take_dir` by the caller, so there is one place that knows the name.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn take_video(&self) -> Option<PathBuf> {
        self.take.as_ref().map(Take::video)
    }

    /// Seconds since the take started writing.
    pub fn elapsed(&self) -> f64 {
        match (self.state.is_writing(), self.started_instant) {
            (true, Some(at)) => at.elapsed().as_secs_f64(),
            _ => 0.0,
        }
    }

    /// Open (or re-open) the audio input.
    ///
    /// Called when the Recorder band opens and whenever the device selection
    /// changes — never at Record. RECORDER-PLAN §3: a device opened at Record
    /// costs warm-up time inside the take, and a meter that only comes alive
    /// once recording has begun cannot prevent the mistake it exists to prevent.
    pub fn open_input(
        &mut self,
        selection: &InputSelection,
        picks: audio::Picks,
        buffer_frames: Option<u32>,
        sample_rate: Option<u32>,
        duplex_with: Option<&cpal::Device>,
    ) {
        if self.state.is_active() {
            return; // never swap the device out from under a running take
        }
        self.audio = None; // close the old one FIRST; some drivers refuse two
                           // And stop the instrument's own writer, which was only running because
                           // there was no input. Both drops join their threads, and each hands the
                           // instrument tap back on the way out — so after this line the tap is in
                           // the channel rather than lost with the thread.
        self.plugin_audio = None;
        let tap = self.recover_tap();
        // **A saved device that will not open is stood in for, and by what
        // is decided in one place** (`devices::stand_in`): the input side of
        // the interface the output is on, else the system's default input
        // unless that is a virtual device, else nothing. A saved key lives
        // in ONE host's namespace: switch WASAPI and ASIO, or unplug the
        // interface, and the name resolves nowhere, and a sticky "is not
        // connected" that captured nothing until somebody re-picked a device
        // by hand was the old answer. The banner still tells the truth about
        // the device that was asked for, and now says what stands in.
        let mut fallback_note = None;
        let opened = Audio::open(
            selection,
            picks.clone(),
            self.timebase,
            self.tap_tx.clone(),
            buffer_frames,
            sample_rate,
            duplex_with,
        )
        .or_else(|e| {
            use crate::devices::StandIn;
            use cpal::traits::DeviceTrait;
            let inputs = audio::input_devices().unwrap_or_default();
            let default_input = inputs.iter().find(|d| d.is_default).map(|d| d.key.name.clone());
            let keys: Vec<audio::DeviceKey> = inputs.into_iter().map(|d| d.key).collect();
            let output = duplex_with.and_then(|d| d.name().ok());
            let (stand_in, said) = match crate::devices::stand_in(
                selection,
                output.as_deref(),
                &keys,
                default_input.as_deref(),
                crate::outpath::is_virtual,
            ) {
                StandIn::OwnBox(key) => {
                    let said = format!("{e} - using the input of {} instead, the interface the output is on", key.name);
                    (InputSelection::Key(key), said)
                }
                StandIn::Default => (InputSelection::Default, format!("{e} - using the default input instead")),
                StandIn::Virtual(name) => {
                    return Err(format!(
                        "{e} - and the default input, {name}, is a virtual device, which is \
                         opened only when it is chosen"
                    ));
                }
                StandIn::Nothing => return Err(e),
            };
            Audio::open(
                &stand_in,
                picks.clone(),
                self.timebase,
                self.tap_tx.clone(),
                buffer_frames,
                sample_rate,
                duplex_with,
            )
            .map(|a| {
                fallback_note = Some(said);
                a
            })
            .map_err(|_| e)
        });
        match opened {
            Ok(a) => {
                self.picks = picks;
                if let Some(t) = tap {
                    let _ = a.cmds.send(Cmd::Plugin(Some(Box::new(t))));
                }
                self.audio = Some(a);
                self.audio_error = fallback_note;
            }
            Err(e) => {
                // The device would not open, so the instrument goes back to
                // recording itself rather than being silently dropped along
                // with the microphone nobody got.
                if let Some(t) = tap {
                    self.plugin_audio =
                        Some(PluginAudio::start(t, self.timebase, self.tap_tx.clone()));
                }
                self.audio_error = Some(e);
            }
        }
    }

    /// The × on the status row, reaching the INPUT error. The dismiss
    /// handler cleared the take note and the engine's error and left this
    /// one — the highest-priority message of the three — so the × looked
    /// dead whenever an input had failed. Dismissal is acknowledgement,
    /// not repair: the error returns if the next reopen fails again.
    pub fn dismiss_audio_error(&mut self) {
        self.audio_error = None;
    }

    /// Collect the instrument tap from whichever writer has just released it.
    ///
    /// Only meaningful immediately after dropping one: `Drop` joins the thread,
    /// and the thread sends the tap as its last act, so by the time the drop
    /// returns the channel is holding it.
    fn recover_tap(&mut self) -> Option<crate::instrument::RecorderTap> {
        let mut last = None;
        // Drained rather than read once: a session that has opened and closed
        // several devices can have more than one in flight, and the NEWEST is
        // the one that matches the engine that is running now.
        while let Ok(t) = self.tap_rx.try_recv() {
            last = Some(*t);
        }
        last
    }

    /// Hand the monitor engine's recorder tap to the writer thread.
    ///
    /// Taken once and moved, because it is the read end of a lock-free ring and
    /// belongs to exactly one thread. `None` removes it.
    pub fn set_plugin_tap(&mut self, tap: Option<crate::instrument::RecorderTap>) {
        if let Some(audio) = &self.audio {
            // An input is open, so IT drives the take and mixes the instrument
            // in. Its writer owns the tap.
            self.plugin_audio = None;
            let _ = audio.cmds.send(Cmd::Plugin(tap.map(Box::new)));
            return;
        }
        // No input. The instrument records itself, on the output device's own
        // clock — see `PluginAudio`.
        match tap {
            Some(t) => match self.plugin_audio.as_ref() {
                // Already running: hand the new tap over rather than tearing
                // down a thread that is mid-take.
                Some(p) => {
                    let _ = p.cmds.send(Cmd::Plugin(Some(Box::new(t))));
                }
                None => {
                    self.plugin_audio =
                        Some(PluginAudio::start(t, self.timebase, self.tap_tx.clone()));
                }
            },
            None => self.plugin_audio = None,
        }
    }

    /// Whether a take can be recorded at all — with an input, or with an
    /// instrument on its own.
    pub fn can_record_audio(&self) -> bool {
        self.audio.is_some() || self.plugin_audio.is_some()
    }

    /// The next take's placement facts, pushed each frame so `begin` can
    /// latch them at the one moment they are true of anything: where the
    /// playhead is, whether the transport is rolling (a take no longer rolls
    /// it, so a playhead that is standing still places nothing), how much
    /// count-in its head will carry, and the desk masks it is cut under.
    pub fn set_take_facts(
        &mut self,
        timeline_start_s: f64,
        rolling: bool,
        head_s: f64,
        muted: u32,
        soloed: u32,
    ) {
        self.take_facts = (timeline_start_s, rolling, head_s, muted, soloed);
    }

    /// The head alone, set at the press - which can be inside the same call
    /// that begins the take, before the host's next per-frame push. See
    /// `Manifest::head_seconds`.
    pub fn set_take_head(&mut self, head_s: f64) {
        self.take_facts.2 = head_s;
    }

    /// Where the take begins on the timeline and whether the transport rolls
    /// under it, set by a press that MOVES the transport in the same call
    /// that begins the take: the realtime export locates to its span's head
    /// and rolls after this frame's facts were pushed, and its manifest kept
    /// the parked playhead and a stopped transport.
    pub fn set_take_place(&mut self, timeline_start_s: f64, rolling: bool) {
        self.take_facts.0 = timeline_start_s;
        self.take_facts.1 = rolling;
    }

    /// **The song started on the downbeat this take was counting toward**,
    /// from `from_s` on the timeline - Play pressed during the count, or the
    /// arrangement record beginning on its downbeat, rolled the transport
    /// there. A take whose count goes INTO its file is writing from the
    /// press, over a stopped song, so `begin` latched a transport standing
    /// still; the song then started `head_seconds` into the file and nothing
    /// wrote it down. This amends the latched placement of a take that is
    /// writing; see `Manifest::timeline_rolling` for how the facts combine.
    pub fn song_started_at_head(&mut self, from_s: f64) {
        if matches!(self.state, RecordState::Rolling) {
            self.manifest_facts.0 = from_s;
            self.manifest_facts.1 = true;
        }
    }

    /// **The count-in began earlier than the press** - it is the
    /// arrangement's, and this take joined it. Counted from there, the take
    /// begins on the same downbeat the arrangement record does; counted from
    /// the press it began a bar or so later, with the rest of the other
    /// count in its file. Only meaningful while counting in.
    pub fn count_in_began_at(&mut self, from: Instant) {
        if matches!(self.state, RecordState::CountIn { .. }) {
            self.count_in_from = Some(from);
        }
    }

    /// The take's time signature: how long a count-in beat lasts on the wall
    /// clock, how the glass folds that count into bars, and the meter the
    /// `.mid` is written with. Ignored while a take is active, count-in
    /// included: a `.mid` whose bar lines changed halfway through is a file
    /// nobody can edit.
    pub fn set_meter(&mut self, meter: tangent_ui::recorder::TimeSignature) {
        if !self.state.is_active() {
            self.meter = meter;
        }
    }

    pub fn close_input(&mut self) {
        if !self.state.is_active() {
            self.audio = None;
            self.audio_error = None;
            // The input's writer has just handed the instrument tap back. Give
            // it a writer of its own, so choosing "None" as the input leaves a
            // loaded instrument recordable rather than mute — which is the
            // whole point of the None row saying what it now says.
            if let Some(t) = self.recover_tap() {
                self.plugin_audio = Some(PluginAudio::start(t, self.timebase, self.tap_tx.clone()));
            }
        }
    }

    // ── The camera ─────────────────────────────────────────────────────────

    /// Open a camera by uid, or close whatever is open when `uid` is `None`.
    ///
    /// **This blocks for 300-800 ms**, and over two seconds for a Continuity
    /// Camera: `AVCaptureSession.startRunning` is synchronous. That is exactly
    /// why it is called from the host's after-frame drain and never from a
    /// repaint — and exactly why it happens when the band OPENS rather than
    /// when Record is pressed, because it is warm-up the take must not contain.
    pub fn open_camera(&mut self, uid: Option<&str>) {
        if self.state.is_active() {
            return;
        }
        self.camera = None;
        self.camera_error = None;
        let Some(uid) = uid.filter(|u| !u.is_empty()) else {
            return;
        };
        // `hd()`, NOT `default()`. An all-`None` wish makes every candidate
        // miss on both size and rate, so the pick collapses to "largest under
        // the cap, then fastest" — 1080p60 on any modern webcam. That is 4.5x
        // the pixels to convert on the capture queue and 4.5x the texture to
        // upload, every frame, while a synth is running on the same machine,
        // for a preview whose job is framing.
        match camera::open_camera(uid, &camera::FormatWish::hd(), self.timebase) {
            Ok(stream) => self.camera = Some(stream),
            // **A platform with no camera backend is not an ERROR to nag
            // about.** On Windows the camera is unimplemented, and a settings
            // file synced from a Mac (Dropbox) names a camera UID no Windows
            // enumeration could produce — so every launch tried to open it,
            // failed with `Unsupported`, and parked a banner that read like a
            // permission problem. `Unsupported` is a fact about the build, not
            // an actionable failure: swallow it, and the pane simply shows
            // "no camera". Real errors (a denied permission, a disconnected
            // device on a platform that HAS a camera) still surface.
            Err(camera::CameraError::Unsupported) => {}
            Err(e) => self.camera_error = Some(e.to_string()),
        }
    }

    /// Open the window capture for a take. See
    /// `camera::open_window_capture`; a platform without one is not an error
    /// to nag about, for the reason `open_camera` gives — the take goes on
    /// with the composited video and `window_running` says which it got.
    pub fn open_window_capture(&mut self, region: camera::WindowRegion, fps: f64) {
        self.window = None;
        self.window_error = None;
        self.window_applied = Some(region);
        self.window_seen = Some(region);
        match camera::open_window_capture(region, fps, self.timebase) {
            Ok(stream) => self.window = Some(stream),
            Err(camera::CameraError::Unsupported) => {}
            Err(e) => self.window_error = Some(e.to_string()),
        }
    }

    pub fn close_window_capture(&mut self) {
        self.window = None;
        self.window_error = None;
        self.window_applied = None;
        self.window_seen = None;
    }

    /// The window moved or resized: the capture follows — **once the region
    /// has held still for a sample.** See [`settle_region`] for why.
    pub fn set_window_region(&mut self, region: camera::WindowRegion) {
        let apply = settle_region(self.window_applied, self.window_seen, region);
        self.window_seen = Some(region);
        if let Some(r) = apply {
            self.window_applied = Some(r);
            if let Some(w) = self.window.as_ref() {
                w.set_region(r);
            }
        }
    }

    pub fn window_running(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.state().is_running())
    }

    pub fn window_error(&self) -> Option<&str> {
        self.window_error.as_deref()
    }

    /// The window capture's newest frame, consuming and newest-wins, like
    /// `next_frame` for the camera.
    pub fn next_window_frame(&self) -> Option<camera::Frame> {
        self.window.as_ref()?.latest()
    }

    pub fn recycle_window_frame(&self, pixels: Vec<u8>) {
        if let Some(w) = self.window.as_ref() {
            w.recycle(pixels);
        }
    }

    pub fn close_camera(&mut self) {
        if !self.state.is_active() {
            self.camera = None;
            self.camera_error = None;
        }
    }

    /// The take's audio, on its way to the video encoder.
    ///
    /// Drained by the UI thread every frame while a video take is rolling. See
    /// [`StartArgs::audio_tx`] for why the samples travel in this direction.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn video_audio(&self) -> Option<&mpsc::Receiver<AudioChunk>> {
        self.audio_for_video.as_ref()
    }

    /// The rate and channel count the input device settled on.
    ///
    /// The encoder needs this to describe what it is being handed, and it
    /// cannot be taken from the settings: the device decides it. A take at
    /// 44.1 kHz described as 48 would play back a semitone and a bit sharp.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn video_audio_spec(&self) -> Option<(u32, u16)> {
        self.video_audio_spec
    }

    pub fn camera_error(&self) -> Option<&str> {
        self.camera_error.as_deref()
    }

    pub fn camera_format(&self) -> Option<camera::Format> {
        self.camera.as_ref().map(|c| c.format())
    }

    /// The camera is open and running but has never delivered a frame.
    ///
    /// The failure this exists for is specific and otherwise undiagnosable: a
    /// camera that is denied, or whose pixel format did not take, **does not
    /// error** — it produces a running session that delivers nothing, forever.
    /// What the user reports is "the camera is broken". Without this the band
    /// shows an empty preview box and says nothing at all.
    pub fn camera_silent(&self) -> bool {
        self.camera
            .as_ref()
            .is_some_and(|c| c.state().is_running() && c.stats().frames_delivered() == 0)
    }

    /// Whether the camera is open AND still answering.
    ///
    /// Distinct from `camera_format().is_some()`, which stays true for a
    /// device that has been unplugged — the format is cached at open. Anything
    /// deciding whether to keep showing a picture has to ask this one.
    pub fn camera_running(&self) -> bool {
        self.camera.as_ref().is_some_and(|c| c.state().is_running())
    }

    /// Whether the camera is delivering materially less than it agreed to.
    ///
    /// The condition is the camera's, not the app's, and saying so is the whole
    /// point: those frames were never captured, so counting them as frames the
    /// take *lost* sends anyone looking in exactly the wrong place.
    pub fn camera_rate_limited(&self) -> Option<camera::RateLimited> {
        self.camera.as_ref()?.rate_limited()
    }

    /// The newest frame, if one has arrived since the last call.
    ///
    /// **Consuming, and newest-wins.** `None` means "nothing new", not "no
    /// camera" — the caller keeps showing the last texture it uploaded, which
    /// is what makes a 30 fps camera look right in a 60 fps window instead of
    /// flickering black on every other frame.
    pub fn next_frame(&self) -> Option<camera::Frame> {
        self.camera.as_ref()?.latest()
    }

    /// Give a finished frame's buffer back to the capture thread.
    ///
    /// See `camera::FrameSlot::recycle`: without this the zero-allocation
    /// steady state only held while the preview was LOSING frames.
    pub fn recycle_frame(&self, pixels: Vec<u8>) {
        if let Some(c) = self.camera.as_ref() {
            c.recycle(pixels);
        }
    }

    /// Camera frames delivered since the camera OPENED — a counter, not a
    /// per-take figure. The camera outlives the take (it opens with the band),
    /// so a per-take number is this read at Stop minus the same read at start;
    /// `TakeVideo` keeps the baseline.
    /// Who is looking at the camera.
    ///
    /// The host decides between the three: a take with video wants every
    /// frame, a preview box wants whatever the machine can afford, and a
    /// camera open with nothing on screen showing it wants none. How fast
    /// "afford" is is measured on the capture thread, not decided here — see
    /// `camera::FrameWant`.
    pub fn set_camera_want(&self, want: camera::FrameWant) {
        if let Some(c) = self.camera.as_ref() {
            c.want(want);
        }
    }

    pub fn camera_frames_delivered(&self) -> u64 {
        self.camera
            .as_ref()
            .map_or(0, |c| c.stats().frames_delivered())
    }

    /// Frames produced that nobody read — the preview took a newer one first.
    pub fn camera_frames_superseded(&self) -> u64 {
        self.camera
            .as_ref()
            .map_or(0, |c| c.stats().frames_superseded())
    }

    /// Frames that arrived and could not be converted.
    pub fn camera_frames_unreadable(&self) -> u64 {
        self.camera
            .as_ref()
            .map_or(0, |c| c.stats().frames_unreadable())
    }

    /// Frames deliberately not converted, on the preview's own budget.
    pub fn camera_frames_skipped(&self) -> u64 {
        self.camera
            .as_ref()
            .map_or(0, |c| c.stats().frames_skipped())
    }

    /// Frames the driver overwrote before anyone read them.
    ///
    /// Counted from gaps in V4L2's own `sequence` on Linux and from the
    /// backend's own report on macOS. Zero beside a non-zero
    /// `camera_frames_delivered` is the capture path keeping up.
    pub fn camera_frames_dropped_late(&self) -> u64 {
        self.camera
            .as_ref()
            .map_or(0, |c| c.stats().frames_dropped_late())
    }

    /// Fold the finished video into the last take's manifest.
    ///
    /// `stop` wrote `take.json` without a video section, because the encoder
    /// belongs to the app and was still finishing the file. This sets the
    /// report, appends the file name, and rewrites the manifest atomically.
    /// A no-op when there is no finished take to amend — a video that
    /// finalises after the NEXT take has started must not write into it,
    /// which is why `begin` clears the retained manifest.
    pub fn record_video(&mut self, report: take::VideoReport, file_name: &str) {
        let Some((dir, manifest)) = self.finished.as_mut() else {
            return;
        };
        manifest.video = Some(report);
        manifest.files.push(file_name.to_owned());
        let _ = manifest.write(dir);
    }

    /// Drain the always-on MIDI tap into the take buffer.
    ///
    /// Called every frame, recording or not. The tap is always on because midir
    /// seals a connection's callback the moment the port opens, so there is no
    /// way to arm it later (see `midi.rs`) — and that turns out to be what a
    /// correct `.mid` needs anyway.
    /// `on_event` sees every message as it is drained, in the timebase, **with
    /// the SOURCE SLOT it arrived on** — see `midi::MidiEvent::src`. The take
    /// needs it for the same reason the live path does: with several devices
    /// open, a note from one keyboard must be written onto the track that
    /// asked for that keyboard and no other, and a drain that had thrown the
    /// identity away could only ever write it onto all of them.
    ///
    /// A fan-out rather than a second drain, because the tap is a QUEUE: two
    /// consumers means one of them gets each message and the other gets none.
    /// The monitor engine needs the same notes the take does — that is the
    /// whole point of hosting an instrument — so they come from one drain.
    ///
    /// **`Drained::whose` says who it is for.** The take holds what was
    /// played, so it is not given what was kept from the instruments because
    /// its knob is assigned to a control. The listener is, since the control
    /// is theirs to move.
    ///
    /// **Every message reaches `on_event` once, in the order it came.** The
    /// end of a take drains the tap as well ([`Session::stop`]), in the
    /// middle of a frame and with nobody listening, so what it finds is kept
    /// and is the first thing the next frame hears. It used to be lost to
    /// everybody but the take: a button pressed in that instant did nothing.
    pub fn pump_midi(&mut self, mut on_event: impl FnMut(&Drained)) {
        let now = self.timebase.now();
        let mut hand_on = |mut m: Drained| {
            m.waited = now - m.arrived > WAITED;
            on_event(&m);
        };
        std::mem::take(&mut self.late).into_iter().for_each(&mut hand_on);
        self.drain_tap(hand_on);
    }

    /// The tap's one drain: into the take, and to `on_event`.
    fn drain_tap(&mut self, mut on_event: impl FnMut(Drained)) {
        let now = self.timebase.now();
        for crate::midi::Tapped { src, stamp_us: stamp, arrived, whose, bytes } in self.tap.drain() {
            let arrived = self.timebase.at(arrived);
            // Pair the device stamp with the arrival reading taken in the midir
            // callback, not with `now`: this loop runs at frame rate, and a
            // uniformly late reading is exactly what a running-minimum anchor
            // cannot see through.
            self.midi_clock.observe(stamp, arrived);
            let t = self
                .midi_clock
                .to_timebase(stamp)
                .unwrap_or(arrived);
            if whose.is_played() {
                self.midi.push(Captured::new(t, bytes.as_slice()));
            }
            on_event(Drained { src, at: t, arrived, waited: false, whose, bytes });
        }
        // A rolling window BEHIND the present, and — critically — behind T0 as
        // well once a take is running.
        //
        // The first version pruned to `self.t0` during a take. That deletes
        // exactly the events `MidiTake::build` needs: its tick-0 snapshot pass
        // is `filter(|e| e.t < t0)`, so pruning at T0 made it empty on every
        // take and the whole rule-8 machinery unreachable. The symptom is a
        // `.mid` that never restates the sustain pedal or the program change
        // that were already true when Record was pressed — hold the pedal,
        // press Record, and the file plays dry.
        let horizon = if self.state.is_active() { self.t0 } else { now };
        self.midi.prune(horizon - MIDI_HISTORY_NS);
    }

    /// Capture a MIDI event this APP made, so a take carries it too.
    ///
    /// **The audio always had it and the `.mid` never did.** Anything the app
    /// sounds — a clicked key, a chord on the fretboard, a note placed on the
    /// lattice, the Space strike, the re-strike when a transpose moves a
    /// latched chord — goes to the instrument through `Engine::send_midi`, so
    /// it reaches the mix, the monitor and the recorded AUDIO. None of it went
    /// anywhere near [`pump_midi`], which drains the input device, so the
    /// `.mid` beside the audio was missing every note that was not played on a
    /// keyboard.
    ///
    /// Same stamp and same bytes as the engine was given, so the two cannot
    /// drift: what is written is what was heard, to the sample.
    pub fn capture_app_midi(&mut self, at: Nanos, bytes: [u8; 3]) {
        self.midi.push(Captured::new(at, bytes));
    }

    /// Press the one button. Starts a pre-roll, starts a take, or stops one.
    ///
    /// One button rather than arm-then-record, per RECORDER-PLAN §5: the second
    /// state exists in DAWs because a DAW has tracks to arm, and this does not.
    pub fn toggle(
        &mut self,
        root: &std::path::Path,
        name: Option<&str>,
        count_in_beats: u32,
        spec: ExportSpec,
    ) {
        match self.state {
            RecordState::Idle => {
                self.spec = spec;
                // An instant offered before this press can never be this
                // take's. See `arm_at`.
                self.forget_arm();
                if count_in_beats == 0 {
                    self.begin(root, name);
                } else {
                    self.count_in_from = Some(Instant::now());
                    self.count_in_of = count_in_beats;
                    self.state = RecordState::CountIn {
                        beat: 1,
                        of: count_in_beats,
                    };
                }
            }
            // Pressing it during the count-in cancels, which is what anyone who
            // has just realised they came in wrong will try.
            RecordState::CountIn { .. } => {
                self.count_in_from = None;
                self.state = RecordState::Idle;
            }
            RecordState::Rolling => self.stop(),
            RecordState::Finishing => {}
        }
    }

    /// How long one beat of the take's SIGNATURE lasts, at its tempo.
    ///
    /// **Of the signature.** This returned `60 / bpm` — a quarter note, always
    /// — while the click the player actually hears comes from
    /// `instrument::period_frames`, which multiplies by `4 / unit`. In 6/8 the
    /// two disagreed by a factor of two: the clicks came at eighths and the
    /// number on screen advanced at quarters, so a twelve-beat count-in was
    /// still showing "6" as the last click sounded.
    ///
    /// One function owns the answer now, and it is
    /// [`TimeSignature::beat_seconds`] — the same one the engine's period is
    /// derived from.
    fn beat(&self) -> Duration {
        Duration::from_secs_f64(self.meter.beat_seconds(self.spec.tempo_bpm).max(1e-6))
    }

    /// Advance the count-in. Called once a frame.
    ///
    /// Returns true when something changed, so the caller knows to repaint —
    /// the count is the one part of this that animates without any input.
    ///
    /// **The beat number comes from the wall clock, not from the audio
    /// thread's sample count**, and the click the user hears comes from the
    /// audio thread. They are two clocks counting the same thing - `beats`
    /// beats of the signature, which the engine's count is at every click
    /// division - and the go the host arms T0 (`arm_at`) and Play-on-go from
    /// is the ENGINE's. They land within about a buffer of each other - the
    /// engine starts its count at its next callback and latches the go when
    /// it renders it - so whichever a UI frame sees first decides whether T0
    /// is the heard downbeat or that frame's `now` (in one frame, the host's
    /// handover runs first).
    pub fn tick(&mut self, root: &std::path::Path, name: Option<&str>) -> bool {
        let Some(from) = self.count_in_from else {
            return false;
        };
        let beat = self.beat();
        let elapsed = Instant::now().saturating_duration_since(from);
        let done = elapsed.as_secs_f64() / beat.as_secs_f64();
        if done >= f64::from(self.count_in_of) {
            self.count_in_from = None;
            self.begin(root, name);
            return true;
        }
        // **The beat WITHIN THE BAR, and the bar's own length.**
        //
        // Two bars of 6/8 is "1 2 3 4 5 6, 1 2 3 4 5 6" — never "1 of 12". A
        // beat in a measure is a beat in a measure, and nobody counting a band
        // in has ever said "seven". This used to show the running total against
        // the total, which is a progress bar wearing a musician's clothes.
        //
        // The engine accents the same beat, because it takes the modulo of the
        // same number — so the "1" on screen is the click that sounds different.
        let per_bar = u32::from(self.meter.beats.max(1));
        let now = RecordState::CountIn {
            beat: (done as u32) % per_bar + 1,
            of: per_bar,
        };
        let changed = self.state != now;
        self.state = now;
        changed
    }

    /// T0 for the next `begin`, when something knows better than "now".
    ///
    /// The count-in sets it to the instant the downbeat is HEARD, which the
    /// audio thread knows exactly and the UI thread can only estimate — a frame
    /// late, plus the output device's own delay. Recording from the beat the
    /// player heard is the difference between a take that starts on the bar and
    /// one that starts a few milliseconds after it.
    ///
    /// **Only while THIS take is counting in.** The engine has one count-in
    /// and the arrangement's red button uses it too, and a take whose count
    /// goes into the file is already writing when its downbeat lands. Either
    /// way the downbeat is not this take's start - and an instant accepted
    /// here outside a count-in is consumed by the NEXT `begin`, which is a
    /// take timestamped from a downbeat minutes old: its `.mid` minutes away
    /// from its `.wav`. That was reachable once a take stopped owning the
    /// transport and the two recordings could run in any order.
    pub fn arm_at(&mut self, t0: Nanos) {
        if matches!(self.state, RecordState::CountIn { .. }) {
            self.arm_override = Some(t0);
        }
    }

    /// Forget a T0 that was offered and never used.
    ///
    /// Belt and braces beside the caller's own edge-detection: an override that
    /// outlives the count-in it came from is a take timestamped from a downbeat
    /// that happened minutes ago, and the failure is invisible until somebody
    /// opens the `.mid` beside the `.wav`.
    fn forget_arm(&mut self) {
        self.arm_override = None;
    }

    fn begin(&mut self, root: &std::path::Path, name: Option<&str>) {
        self.clipped = false;
        self.last = None;
        // **The three facts only THIS moment can capture.** Where on the
        // timeline the take begins, how much count-in the file's head will
        // carry, and what desk it is being cut from — all latched into the
        // manifest here, because a take placed on a lane afterwards has
        // nothing else to ask. See `Manifest::timeline_start_seconds`.
        let (timeline_start, rolling, head, muted, soloed) = self.take_facts;
        // The previous take's manifest must not be amendable once a new take
        // exists, or a slow encoder could write take N's video into take N+1.
        self.finished = None;
        self.pending_note = None;
        let at = WallTime::now_utc();
        let slug = name.and_then(take::sanitise_slug);
        if let Err(e) = take::prepare_root(root) {
            self.fail(format!("could not use the output folder: {e}"));
            return;
        }
        let take = match Take::create(root, &at, slug.as_deref()) {
            Ok(t) => t,
            Err(e) => {
                self.fail(format!("could not create the take folder: {e}"));
                return;
            }
        };

        // T0 is read AFTER the directory exists. Creating a folder can block on
        // a slow or networked volume, and a T0 taken before it would put that
        // delay at the head of the file as silence the MIDI does not know about.
        self.t0 = self
            .arm_override
            .take()
            .unwrap_or_else(|| self.timebase.now());
        self.started_at = at;
        self.manifest_facts = (timeline_start, rolling, head, muted, soloed);
        self.started_instant = Some(Instant::now());
        // Keep the minute BEFORE T0: that is where the pedal-down and the
        // program change the .mid has to restate at tick 0 live.
        self.midi.prune(self.t0 - MIDI_HISTORY_NS);

        // `self.spec.audio` is the Export dialog's "write the .wav" tick, and
        // it has to be honoured HERE. Sending Start regardless meant unticking
        // audio still produced a microphone recording — and the summary still
        // said "audio + MIDI", so nothing revealed it.
        // No input device means no writer thread, and the writer thread is
        // what writes the WAV — even for a plugin-only take, because the input
        // is the only source with a device clock to measure. Somebody who
        // turned the input off and loaded a piano would otherwise get a take
        // with a .mid and no audio, and nothing saying why.
        // A take that can write no audio at all, and why. This used to fire
        // whenever there was no input device, because the input was the only
        // thing that could drive a writer — so somebody with a piano loaded and
        // "None" chosen was told to go and pick a microphone in order to record
        // an instrument the microphone would not be recording. Now the only
        // case left is the real one: nothing to record from at all.
        if self.spec.audio && !self.can_record_audio() {
            self.pending_note = Some(
                "no audio input is open and no instrument is loaded, so the \
                 take is MIDI only. Choose an input, or load an instrument, in \
                 the Recorder band."
                    .to_owned(),
            );
        }
        if let (Some(audio), true) = (&self.audio, self.spec.audio) {
            let spec = audio.spec();
            // The video's audio track, when the take has video. A channel per
            // take rather than one for the session's life: a receiver left over
            // from the last take would deliver its tail into this one.
            let (audio_tx, audio_rx) = if self.spec.video.wants_video() {
                let (tx, rx) = mpsc::channel();
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
            self.audio_for_video = audio_rx;
            self.video_audio_spec = Some((spec.sample_rate, spec.channels));
            let args = StartArgs {
                path: take.wav(),
                spec,
                bext: Bext::new(at, spec),
                audio_tx,
            };
            let _ = audio.cmds.send(Cmd::Start(Box::new(args)));
        } else if let (Some(p), true) = (&self.plugin_audio, self.spec.audio) {
            // No input device: the instrument records itself. Same file, same
            // folder, same manifest — only the clock is different.
            let spec = p.spec();
            let (audio_tx, audio_rx) = if self.spec.video.wants_video() {
                let (tx, rx) = mpsc::channel();
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
            self.audio_for_video = audio_rx;
            self.video_audio_spec = Some((spec.sample_rate, spec.channels));
            let args = StartArgs {
                path: take.wav(),
                spec,
                bext: Bext::new(at, spec),
                audio_tx,
            };
            let _ = p.cmds.send(Cmd::Start(Box::new(args)));
        }
        self.take = Some(take);
        self.state = RecordState::Rolling;
    }

    fn fail(&mut self, problem: String) {
        self.state = RecordState::Idle;
        self.count_in_from = None;
        self.last = Some(Summary {
            folder: String::new(),
            seconds: 0.0,
            wrote_audio: false,
            wrote_midi: false,
            clipped: false,
            silent: false,
            problem: Some(problem),
            note: None,
        });
    }

    /// Stop, finish every file, and write the manifest.
    ///
    /// Synchronous: it blocks the UI thread for as long as the writer takes to
    /// patch a header and close a file, which is milliseconds. The alternative
    /// — returning to Idle while a 2 GB file is still flushing — is how a user
    /// learns that quitting immediately after Stop loses the take.
    pub fn stop(&mut self) {
        if !self.state.is_writing() {
            return;
        }
        self.state = RecordState::Finishing;
        let t1 = self.timebase.now();
        // The last few milliseconds of playing. `after_frame` drains the tap at
        // the top and handles Stop at the bottom, so without this the release
        // of the final chord is still in the tap — and it IS in the .wav, which
        // makes it an audio-versus-MIDI asymmetry rather than a rounding error.
        // `MidiTake::build` already filters to `<= t1`, so nothing past the end
        // can leak in.
        let mut late = std::mem::take(&mut self.late);
        self.drain_tap(|m| late.push(m));
        self.late = late;
        let Some(take) = self.take.take() else {
            self.state = RecordState::Idle;
            return;
        };

        let spec = self.spec;
        let mut problem: Option<String> = None;
        // Something worth saying about a take that nonetheless worked.
        let mut note: Option<String> = self.pending_note.take();

        // ── audio ───────────────────────────────────────────────────────────
        let mut report: Option<AudioReport> = None;
        // Whichever writer is running this take. `audio` wins when both exist,
        // which matches `begin`: an open input drives the take.
        if let Some(p) = self.plugin_audio.as_ref().filter(|_| self.audio.is_none()) {
            while p.reports.try_recv().is_ok() {}
            let _ = p.cmds.send(Cmd::Stop);
            match p.reports.recv_timeout(Duration::from_secs(2)) {
                Ok(r) => report = Some(r),
                Err(_) => {
                    problem = Some(
                        "the instrument's recording thread did not finish in \
                         time; the audio file may be incomplete"
                            .to_owned(),
                    );
                }
            }
        }
        if let Some(audio) = &self.audio {
            // Drain anything the channel is still holding BEFORE asking for a
            // new report. A previous Stop that timed out at two seconds leaves
            // its report queued; without this the next take reads it and every
            // take from then on is attributed the one before it — frames, clip
            // latch, rate fit and all.
            while audio.reports.try_recv().is_ok() {}
            let _ = audio.cmds.send(Cmd::Stop);
            // Bounded, because a wedged writer thread must not hang the app
            // forever. Two seconds is far beyond a header patch and far short
            // of anything a user would read as a freeze.
            match audio.reports.recv_timeout(Duration::from_secs(2)) {
                Ok(r) => report = Some(r),
                Err(_) => {
                    problem = Some(
                        "the recording thread did not finish in time; \
                         the audio file may be incomplete"
                            .to_owned(),
                    );
                }
            }
        }
        if let Some(r) = &report {
            if let Some(e) = &r.error {
                problem.get_or_insert_with(|| e.clone());
            }
            if r.clipped_samples > 0 {
                self.clipped = true;
            }
        }

        // ── the timeline every file agrees on ───────────────────────────────
        //
        // A measured fit when there was a device to measure, and `synthetic`
        // when there was not. The distinction is the whole reason `synthetic`
        // exists: 0 ppm measured and 0 ppm assumed must not look alike in
        // `take.json`.
        // **The rate the file was WRITTEN at**, taken from the writer that
        // wrote it — see `AudioReport::sample_rate`. This read the CAPTURE
        // device and fell back to a hard-coded 48000, which is a different fact
        // from the one in the file: a take is the desk output and is written at
        // the tap's rate. With no microphone chosen — a fresh install — the
        // manifest said 48000 over a 44100 file, `duration_seconds` came out 8%
        // short, and the fitter reported the gap as -81894 ppm of drift.
        //
        // The capture device is still the fallback for a take with no writer at
        // all, and 48000 behind that, because a number has to be chosen and
        // this file's own rule is that a guess must be recognisable as one.
        let nominal = nominal_rate(
            report.as_ref().map(|r| r.sample_rate),
            self.audio.as_ref().map(|a| a.sample_rate),
        );
        // **T0 is where the audio actually starts, not where the button was
        // pressed.** RECORDER-PLAN §3: `T0 = max(T_audio_sample_0, T_arm)`.
        //
        // The writer reports the timebase instant of the frame it wrote first;
        // the ring was discarded at Start, so that frame is the first one
        // captured after arming — up to one buffer period after `T_arm`. Using
        // `T_arm` here instead would place every MIDI event that many
        // milliseconds early against the audio, identically for the whole take,
        // which is precisely the fixed offset this feature exists to remove.
        let t0 = report
            .as_ref()
            .and_then(|r| r.first_frame_ns)
            .map_or(self.t0, |first| self.t0.max(first));
        // And T1 stretches to cover the audio that is actually in the file.
        //
        // The writer does one last pass after Stop, so the `.wav` runs a poll
        // interval or so past the instant the button was pressed — measured at
        // about 11 ms. Left alone, `duration_seconds` and the SMF's end-of-track
        // describe a take slightly shorter than the file beside them, and the
        // three deliverables disagree about where the take ends.
        //
        // **Extended, never shortened.** `max` is the whole point: audio that
        // ran LONG is the writer's tail and the timeline should cover it, while
        // audio that ran SHORT is a device that stopped — and pulling T1 back to
        // meet it would silently truncate the MIDI to match a fault instead of
        // reporting one. The short case is already reported through `running`
        // and the frame count.
        let t1 = match &report {
            Some(r) if r.frames > 0 => {
                let secs = r.frames as f64 / nominal;
                t1.max(t0 + (secs * 1_000_000_000.0) as Nanos)
            }
            _ => t1,
        };
        let timeline = match &report {
            Some(r) => Timeline::from_fit(t0, t1, nominal, &r.fit),
            None => Timeline::synthetic(t0, t1, nominal),
        };

        // ── MIDI ────────────────────────────────────────────────────────────
        let mut wrote_midi = false;
        if spec.midi && !self.midi.is_empty() {
            // With the take's signature, so a DAW's bar lines land where the
            // click did. `Meter` carries the unit as a POWER of two, because
            // that is what the file stores and converting in two places is how
            // the two come to disagree.
            let meter = tangent_record::smf::Meter {
                beats: self.meter.beats,
                unit_power: self.meter.unit_power(),
            };
            match self
                .midi
                .write_with_meter(&timeline, spec.tempo_bpm, &take.midi(), meter)
            {
                Ok(()) => wrote_midi = true,
                Err(e) => {
                    problem.get_or_insert_with(|| format!("could not write the MIDI file: {e}"));
                }
            }
        }

        // ── the manifest ────────────────────────────────────────────────────
        //
        // Filled rather than left at its defaults, because `take.json` is the
        // only place the numbers that explain a bad take exist: how many frames
        // the ring lost, how many marks arrived with no device timestamp, what
        // the crystal actually measured. A manifest of defaults looks exactly
        // like a perfect take.
        let mut manifest = Manifest::starting(take.name(), self.started_at, t0);
        // The placement facts latched at `begin` — see `Manifest`'s own docs
        // for why each is irrecoverable after the fact.
        let (timeline_start, rolling, head, muted, soloed) = self.manifest_facts;
        manifest.timeline_start_seconds = timeline_start;
        manifest.timeline_rolling = rolling;
        manifest.head_seconds = head;
        manifest.heard_muted = muted;
        manifest.heard_soloed = soloed;
        manifest.apply_timeline(&timeline);
        let frames = report.as_ref().map_or(0, |r| r.frames);
        if let Some(r) = &report {
            // Fields set INDIVIDUALLY rather than by replacing the struct.
            // `apply_timeline` is documented as the only thing allowed to set
            // `clock` and `epsilon_ppm`, so that a synthetic clock can never be
            // reported alongside a non-zero ppm; a struct literal here would
            // quietly take that guarantee back and leave the two agreeing only
            // by coincidence.
            manifest.audio.nominal_rate = nominal;
            manifest.audio.true_rate = r.fit.true_rate();
            manifest.audio.channels = r.channels;
            manifest.audio.bits = TAKE_FORMAT.bits();
            manifest.audio.frames = r.frames;
            // **What the take's own clock says should be in the file, beside
            // what is.** The video half has reported this pair since §7; the
            // audio half never has, and a take that came back 19 s long out of
            // 30 s went out marked `complete: true` because no field could say
            // otherwise. Same clock as `duration_seconds` — deliberately, so
            // the two cannot disagree about the length of a second — and the
            // check below is then a subtraction rather than a judgement.
            manifest.audio.frames_expected =
                (manifest.duration_seconds * nominal).max(0.0) as u64;
            manifest.audio.frames_dropped = r.frames_dropped;
            manifest.audio.peak_dbfs = f64::from(audio::dbfs(r.take_peak));
            manifest.audio.clipped = r.clipped_samples > 0;
            manifest.audio.output_delay_ns = r.output_delay_ns;
            manifest.audio.output_block_frames = r.output_block_frames;
            manifest.audio.output_ring_frames = r.output_ring_frames;
            manifest.audio.input_block_frames = r.input_block_frames;
            manifest.audio.input_ring_frames = r.input_ring_frames;
            manifest.sources.push(r.source.clone());
            // The device stopped answering. RECORDER-PLAN §4's policy is to
            // finalise what exists and mark it incomplete — a `.wav` of eight
            // minutes beside a `.mid` of twenty, with a manifest claiming
            // `complete: true`, is the worst possible outcome because nothing
            // anywhere says the two disagree.
            if !r.running {
                problem.get_or_insert_with(|| {
                    "the audio device stopped during the take; the recording \
                     ends where it stopped"
                        .to_owned()
                });
            }
            // A NOTE, not a problem, and the difference matters twice over.
            //
            // A dropout is padded with silence so the file stays
            // sample-accurate, which means it is inaudible as a gap — the only
            // trace it leaves is this line. But the take is complete, so
            // calling `abort` here would mark the manifest incomplete and send
            // the next launch into the crash-recovery path for a file that is
            // perfectly fine.
            // **A file SHORTER than the take is not a dropout, and must not be
            // reported as one.** Dropouts are padded, so they leave the length
            // right and only this note wrong. Frames that never arrived and
            // were never padded shorten the file, and that is the fault which
            // went unnoticed: a take whose `duration_seconds` was 30.17 and
            // whose WAV held 19.17, complete and unremarked.
            //
            // A PROBLEM rather than a note, unlike a dropout, because the file
            // no longer matches the take: anything aligning the `.wav` against
            // the `.mid` or the video by the manifest's duration will be wrong
            // by the whole shortfall, and silently.
            //
            // The tolerance is a quarter-second rather than zero. The fit is a
            // fit, `frames_expected` is derived through it, and the last block
            // is a partial one — demanding exactness would put a problem on
            // every honest take.
            const SHORT_TOLERANCE_FRAMES: f64 = 0.25;
            let short = manifest
                .audio
                .frames_expected
                .saturating_sub(manifest.audio.frames);
            // **Only against a clock that was actually fitted.**
            //
            // `frames_expected` is `duration_seconds` through the timeline, and
            // `duration_seconds` is only a MEASUREMENT when something was being
            // sampled by a crystal — which is exactly the distinction
            // `ClockKind` exists to keep, and which its own doc puts better
            // than this comment can: "0 ppm from a real fit and 0 ppm from no
            // fit at all look identical in a number and mean opposite things."
            //
            // The same is true one field over. Against a synthetic clock the
            // duration is not a span anybody measured, and comparing frames to
            // it produces a confident number about nothing: it reported a take
            // as 23 s short of a take that lasted a tenth of a second. A
            // problem raised on that basis would be worse than the silence it
            // replaced, because it would be believed.
            // **And only for a take a DEVICE fed.** "The audio stopped
            // arriving" is a claim about a capture stream. A desk-only take's
            // audio is rendered by the engine, and the one context where its
            // frames legitimately diverge from the take's span is a test
            // driving the tap by hand — which also sometimes fits a clock
            // from those hand stamps, which is why gating on `Fitted` alone
            // FLAKED: same test, green one run, red the next, on timing.
            // **A fitted rate far from nominal is not drift — it is the
            // device not delivering its rate, and the whole take is wrong by
            // the ratio.** A crystal lies by parts per million; the failure
            // this catches lies by factors. Measured on the machine it was
            // written for: a capture ring smaller than the PipeWire graph's
            // cycle delivered exactly half the frames — stamps honest, every
            // drop counter clean — and the fit reported −500,000 ppm while a
            // fifteen-second performance was written as a "7.5-second" take
            // whose audio plays at double speed against its own video. The
            // fit measured the fault perfectly and nothing read the number.
            // `open_input` now sizes the ring so that particular cause is
            // gone; this alarm is for whatever finds the next way, because
            // the fit will see that one too. One percent is orders of
            // magnitude beyond any honest clock and far below any delivery
            // fault worth waking someone for.
            if rate_is_a_fault(
                self.audio.is_some(),
                manifest.clock,
                manifest.audio.epsilon_ppm,
            ) {
                problem.get_or_insert_with(|| {
                    format!(
                        "the input delivered {:.0} Hz against its nominal {:.0} Hz. \
                         The take's timeline is wrong by that ratio: its duration, \
                         its audio speed and its sync against the video are all \
                         off together. Something between the device and the app \
                         is discarding or inventing frames",
                        manifest
                            .audio
                            .true_rate
                            .unwrap_or(manifest.audio.nominal_rate),
                        manifest.audio.nominal_rate,
                    )
                });
            }
            // The incident this check exists for (19 s of audio in a 30 s
            // take, `complete: true`) was device-backed, and stays caught.
            // A desk-side stall still lands in the manifest as data —
            // `frames_expected` against `frames` — where the audit reads it;
            // it just does not raise this particular alarm.
            if self.audio.is_some()
                && manifest.clock == take::ClockKind::Fitted
                && short as f64 > SHORT_TOLERANCE_FRAMES * nominal
            {
                problem.get_or_insert_with(|| {
                    format!(
                        "the recording is {:.2} s shorter than the take: {} frames \
                         were expected and {} were written. The audio stopped \
                         arriving and was not padded, so the file does not line \
                         up with the MIDI or the video",
                        short as f64 / nominal,
                        manifest.audio.frames_expected,
                        manifest.audio.frames,
                    )
                });
            }
            if r.frames_dropped > 0 {
                note = Some(format!(
                    "{} frames were lost to the system and padded with silence",
                    r.frames_dropped
                ));
            } else if r.unstamped > 0 && r.fit.observations() == 0 {
                // The backend handed us no device timestamps at all, so there
                // is no fit and the take is on the nominal rate. Worth saying:
                // it is the difference between drift that was measured and
                // corrected and drift that was assumed away.
                note = Some(
                    "the audio device reported no timestamps, so the take is \
                     on its nominal rate rather than a measured one"
                        .to_owned(),
                );
            }
        }
        // Which sources this take was made of, so a file that sounds like a
        // piano and a file that sounds like a room can be told apart later.
        manifest.sources.push(take::SourceReport::from_clock(
            "take_source",
            &self.midi_clock,
        ));
        if let Some(last) = manifest.sources.last_mut() {
            last.name = "sources: the desk".to_owned();
        }
        manifest.midi = take::MidiReport {
            tempo_bpm: spec.tempo_bpm,
            ppq: tangent_record::smf::PPQ,
            events: self.midi.len(),
        };
        manifest
            .sources
            .push(take::SourceReport::from_clock("midi", &self.midi_clock));
        if frames > 0 {
            manifest.files.push(
                take.wav()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        }
        if wrote_midi {
            manifest.files.push(
                take.midi()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        }
        if let Some(p) = &problem {
            manifest.abort(p.clone());
        } else {
            manifest.finish();
        }
        let _ = manifest.write(take.dir());
        // Retained for `record_video`: the encoder finishes after this returns
        // and the manifest is the only place its report can live.
        self.finished = Some((take.dir().to_path_buf(), manifest.clone()));

        let silent = report
            .as_ref()
            .is_some_and(|r| r.frames > 0 && r.take_peak < 1e-5);
        self.last = Some(Summary {
            folder: take.name().to_owned(),
            seconds: timeline.duration_seconds(),
            wrote_audio: frames > 0,
            wrote_midi,
            clipped: self.clipped,
            silent,
            problem,
            note,
        });
        self.started_instant = None;
        self.forget_arm();
        self.state = RecordState::Idle;
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Free space
// ───────────────────────────────────────────────────────────────────────────

/// **A desk's strip flags as the take manifest keeps them**: one bit per
/// strip of the first thirty-two, the shape `take.json`'s `muted` and
/// `soloed` have always had. The manifest's own format, so it is spelled
/// here and not by the host; a wider desk is the manifest's to grow.
pub fn manifest_mask(flags: &[bool]) -> u32 {
    flags.iter().take(32).enumerate().fold(0u32, |m, (i, on)| if *on { m | 1 << i } else { m })
}

/// Bytes available to this user on the volume holding `path`.
///
/// **Available, not free.** On every Unix filesystem some blocks are reserved
/// for root (5% is the ext4 default), so `f_bfree` is a number the user cannot
/// actually write into and `f_bavail` is. Reporting the first is how a
/// recorder promises eight more minutes and stops after six.
///
/// Walks up to the nearest existing ancestor, because the take root usually
/// does not exist yet the first time this is asked — that is the whole point of
/// showing the estimate before the first take.
pub fn available_bytes(path: &std::path::Path) -> Option<u64> {
    let mut probe = path;
    loop {
        if probe.exists() {
            break;
        }
        probe = probe.parent()?;
    }
    platform_available_bytes(probe)
}

/// Whether a take's measured rate is a delivery fault rather than a clock.
///
/// The gate in `Session::stop` in a shape a test can hold still. All three
/// conditions are load-bearing: only a DEVICE-fed take has a delivery to be at
/// fault (`device_fed` — the desk cannot halve); only a FITTED clock measured
/// anything (a synthetic epsilon is zero by definition, and alarming on filler
/// would alarm on every desk-only take); and the threshold sits where no
/// honest clock can reach and no delivery fault can hide. Crystals drift by
/// parts per million — hundreds at the very worst — while the fault family
/// this catches works in ratios of small integers: the measured incident was
/// −499,993 ppm, a capture ring keeping exactly half of every graph cycle.
const RATE_ALARM_PPM: f64 = 10_000.0;

fn rate_is_a_fault(device_fed: bool, clock: take::ClockKind, epsilon_ppm: f64) -> bool {
    device_fed && clock == take::ClockKind::Fitted && epsilon_ppm.abs() > RATE_ALARM_PPM
}

#[cfg(unix)]
fn platform_available_bytes(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `stat` is a plain POD struct with no invariants, `zeroed` is a
    // valid bit pattern for it, and `statvfs` either fills it and returns 0 or
    // leaves it alone and returns -1 — which is the branch below. `c_path` is a
    // NUL-terminated C string that outlives the call.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    // `f_frsize` is the fragment size, which is what the block counts are in.
    // `f_bsize` is the preferred I/O size and is NOT the same number on macOS.
    let unit = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    Some((stat.f_bavail as u64).saturating_mul(unit))
}

#[cfg(windows)]
fn platform_available_bytes(path: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut free_to_caller: u64 = 0;
    // SAFETY: `wide` is NUL-terminated and outlives the call; the two output
    // pointers are valid for writes of `u64` and the API accepts null for the
    // other two out-parameters.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_to_caller,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free_to_caller)
}

// ───────────────────────────────────────────────────────────────────────────
// The developer probe
// ───────────────────────────────────────────────────────────────────────────

/// Record one take from the real default input, with no GUI, and report it.
///
/// ```text
/// tangent --record-test 5
/// ```
///
/// RECORDER-PLAN §12 step 4 asks for this, and it earns its place: it is the
/// only way to exercise the whole capture chain — device, ring, rate fit,
/// meters, WAV writer, BWF chunk, take directory, manifest — **against real
/// hardware**, which no unit test can do. It is also how the entitlements get
/// proven: run it from the signed `.app` bundle and a missing microphone
/// entitlement shows up as an empty device list rather than as a mystery
/// months later.
///
/// Undocumented in `--help`, like `--dump-midi`, because it is a probe rather
/// than a feature.
pub fn record_test(seconds: Option<String>) {
    let seconds: f64 = seconds
        .and_then(|s| s.parse().ok())
        .unwrap_or(5.0_f64)
        .clamp(0.5, 600.0);

    match audio::input_devices() {
        Ok(devices) if devices.is_empty() => {
            eprintln!(
                "no audio inputs found.\n\
                 If an interface is connected, this build may be missing the\n\
                 microphone entitlement - run the probe from the signed .app:\n\
                 dist/Tangent.app/Contents/MacOS/tangent --record-test"
            );
            return;
        }
        Ok(devices) => {
            println!("inputs:");
            for d in &devices {
                println!(
                    "  {:<40} {} ch  {} Hz{}",
                    d.key.to_string(),
                    d.channels.map_or_else(|| "?".into(), |c| c.to_string()),
                    d.sample_rate.map_or_else(|| "?".into(), |r| r.to_string()),
                    if d.is_default { "  (default)" } else { "" },
                );
            }
        }
        Err(e) => {
            eprintln!("could not enumerate audio inputs: {e}");
            return;
        }
    }

    let timebase = Timebase::new();
    let tap = Arc::new(RawMidiTap::new(60_000));
    let mut session = Session::new(Arc::clone(&tap), timebase);
    session.open_input(
        &InputSelection::Default,
        audio::Picks::EVERYTHING,
        None,
        None,
        None,
    );
    match (session.audio_device_name(), session.audio_error()) {
        (Some(name), _) => println!("\nopen: {name}"),
        (None, Some(e)) => {
            eprintln!("could not open the default input: {e}");
            return;
        }
        (None, None) => {
            eprintln!("no input opened and no error reported - that is a bug");
            return;
        }
    }

    // Meter for a moment BEFORE arming, which is the behaviour that kills the
    // "I recorded silence" failure class — so it is the behaviour the probe
    // shows you rather than one it takes on trust.
    println!("\nlevel check (2s) - play something:");
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(100));
        let m = session.meters();
        let bar = |v: f32| "#".repeat((v.clamp(0.0, 1.0) * 40.0) as usize);
        println!("  L {:<40} R {:<40}", bar(m.left.peak), bar(m.right.peak));
    }

    let root = std::env::temp_dir().join("Tangent");
    println!("\nrecording {seconds:.1}s to {}", root.display());
    session.toggle(&root, Some("record test"), 0, ExportSpec::default());
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        session.pump_midi(|_| {});
    }
    session.stop();

    let Some(summary) = session.last_summary() else {
        eprintln!("the take produced no summary - that is a bug");
        return;
    };
    println!("\n{}", summary.message());
    if let Some(p) = &summary.problem {
        eprintln!("PROBLEM: {p}");
    }
    let dir = root.join(&summary.folder);
    match std::fs::read_dir(&dir) {
        Ok(entries) => {
            for e in entries.flatten() {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                println!("  {:<40} {size:>12} bytes", e.file_name().to_string_lossy());
            }
            // The wav is named after the take, not "audio.wav" — printing a
            // hardcoded name gives a command that fails.
            if let Some(wav) = std::fs::read_dir(&dir).ok().and_then(|mut e| {
                e.find_map(|x| {
                    let p = x.ok()?.path();
                    (p.extension()? == "wav").then_some(p)
                })
            }) {
                println!("\nplay it:  afplay {}", wav.display());
            }
            println!("read it:  cat {}", dir.join("take.json").display());
        }
        Err(e) => eprintln!("could not read {}: {e}", dir.display()),
    }
}

#[cfg(test)]
mod tests {
    /// **A moving region applies nothing; a region held for a sample applies
    /// once.** Revert-check, performed: return `Some(sample)` whenever it
    /// differs from `applied` and the drag row applies every sample.
    #[test]
    fn the_capture_follows_the_window_once_it_has_held_still_for_a_sample() {
        use super::settle_region;
        use super::camera::WindowRegion;
        let r = |x: f32| WindowRegion { x, y: 0.0, w: 100.0, h: 50.0, scale: 1.0 };
        // Never moved: nothing to apply, sample after sample.
        assert_eq!(settle_region(Some(r(0.0)), Some(r(0.0)), r(0.0)), None);
        // A drag: every sample differs from the last, none is applied.
        assert_eq!(settle_region(Some(r(0.0)), Some(r(0.0)), r(1.0)), None);
        assert_eq!(settle_region(Some(r(0.0)), Some(r(1.0)), r(2.0)), None);
        assert_eq!(settle_region(Some(r(0.0)), Some(r(2.0)), r(3.0)), None);
        // The hand pauses: the same region twice, applied once.
        assert_eq!(settle_region(Some(r(0.0)), Some(r(3.0)), r(3.0)), Some(r(3.0)));
        assert_eq!(settle_region(Some(r(3.0)), Some(r(3.0)), r(3.0)), None);
        // Nothing applied yet (no capture open): the first held sample counts.
        assert_eq!(settle_region(None, None, r(5.0)), None);
        assert_eq!(settle_region(None, Some(r(5.0)), r(5.0)), Some(r(5.0)));
    }


    /// **The manifest reports the rate the file was WRITTEN at.**
    ///
    /// It re-derived it instead, from the CAPTURE device, falling back to a
    /// hard-coded 48000 when no microphone was chosen. A take is the desk
    /// OUTPUT and is written at the tap's rate, so on a machine whose output
    /// came up at 44100 with no input selected — a fresh install — `take.json`
    /// claimed 48000 over a 44100 file. `duration_seconds` came out 8% short
    /// (6.597 s against a real 7.189) and the clock fitter dutifully reported
    /// the difference as -81894 ppm of drift, which reads as a catastrophically
    /// broken crystal when the crystal is fine and the label is wrong.
    ///
    /// Found on Zorin OS 18.1, where every file was correct and only the
    /// manifest disagreed with them.
    #[test]
    fn the_manifest_reports_the_rate_the_writer_used() {
        // A writer that ran at 44100 while no capture device was open at all —
        // the exact shape of the Zorin take.
        assert_eq!(
            nominal_rate(Some(44_100), None),
            44_100.0,
            "the manifest ignored the rate its own writer reported"
        );
        // With a capture device open the writer still wins: it wrote the file.
        assert_eq!(nominal_rate(Some(44_100), Some(48_000)), 44_100.0);
        // No writer falls back to the capture device, then to 48000 — and a
        // guess stays recognisable as one.
        assert_eq!(nominal_rate(None, Some(96_000)), 96_000.0);
        assert_eq!(nominal_rate(None, None), 48_000.0);
        // A zero from either side is not a rate.
        assert_eq!(nominal_rate(Some(0), Some(44_100)), 44_100.0);
        assert_eq!(nominal_rate(Some(0), Some(0)), 48_000.0);
    }
    use super::*;

    /// A `Writer` wired to a synthetic ring, with no device anywhere.
    ///
    /// This exists because the writer is the one part of the recorder that
    /// cannot be checked by inspection: it turns a stream of `TimingMark`s into
    /// bytes, and the only question that matters — "does the file contain
    /// exactly the frames the device produced?" — is invisible until you count
    /// them.
    /// A `PluginWriter` over a ring the test owns the other end of.
    fn plugin_writer(
        channels: usize,
        slots: usize,
    ) -> (PluginWriter, rtrb::Producer<f32>, impl Fn(u64)) {
        let (tap, tx, note) = crate::instrument::RecorderTap::for_test(slots, channels);
        let w = PluginWriter {
            tap: Some(tap),
            timebase: Timebase::new(),
            tracker: LevelTracker::new(channels, 48_000.0),
            meters: Arc::new(Mutex::new(AudioMeters::new(channels))),
            wav: None,
            buf: Vec::new(),
            frames: 0,
            fit: RateFit::new(),
            first_frame_ns: None,
            dropped_at_arm: 0,
            error: None,
            audio_tx: None,
            channels: channels as u16,
            sample_rate: 48_000,
            tap_lost_at: None,
        };
        (w, tx, note)
    }

    /// **A take with no input device records the instrument.**
    ///
    /// The whole point of `PluginAudio`: before it, this take produced a `.mid`
    /// and nothing else, and the band told the user to go and choose a
    /// microphone in order to record an instrument the microphone would not
    /// have been recording.
    #[test]
    fn an_instrument_records_itself_with_no_input_device() {
        let dir = std::env::temp_dir().join(format!("tangent-plugin-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("t.wav");

        const CH: usize = 2;
        const FRAMES: usize = 4096;
        let (mut w, mut tx, _note) = plugin_writer(CH, FRAMES * CH * 2);
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        w.begin(StartArgs {
            path: path.clone(),
            spec,
            bext: Bext::new(WallTime::from_unix(1_786_804_327, 0), spec),
            audio_tx: None,
        });

        for i in 0..FRAMES {
            let v = (i as f32 / FRAMES as f32) * 0.5;
            for _ in 0..CH {
                let _ = tx.push(v);
            }
            // Pump periodically, as the thread does, so the ring never fills.
            if i % 512 == 511 {
                w.pump();
            }
        }
        let report = w.finish();

        assert_eq!(
            report.frames, FRAMES as u64,
            "every rendered frame should have reached the file"
        );
        assert_eq!(report.channels, CH as u16);
        assert_eq!(
            report.frames_dropped, 0,
            "nothing was lost, so nothing may be reported as lost"
        );
        assert!(report.error.is_none(), "{:?}", report.error);
        assert!(
            report.first_frame_ns.is_some(),
            "a take that wrote audio knows when its first frame was"
        );
        assert!(report.take_peak > 0.0, "the file is silent");
        // And the file is real.
        let size = std::fs::metadata(&path).expect("stat").len();
        // 24-bit stereo: 3 bytes a sample, plus a header.
        assert!(
            size >= (FRAMES * CH * 3) as u64,
            "a {size}-byte file cannot hold {FRAMES} frames"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The manifest's `instrument` source reports the fit that MEASURED
    /// the take.** Struct fields evaluate in the order they are written, and
    /// `finish` moved the fit into the report BEFORE building the source
    /// entry from `self.fit` — which by then was the freshly-constructed
    /// empty one. Every plugin-only take.json swore the clock was never
    /// measured (`fitted_rate_hz: null`, `observations: 0`) while
    /// `audio.true_rate` in the same file came from hundreds of points.
    #[test]
    fn the_instrument_source_reports_the_fit_that_measured_the_take() {
        let dir = std::env::temp_dir().join(format!("tangent-plugin-fit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        const CH: usize = 2;
        const FRAMES: usize = 4096;
        let (mut w, mut tx, _note) = plugin_writer(CH, FRAMES * CH * 2);
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        w.begin(StartArgs {
            path: dir.join("t.wav"),
            spec,
            bext: Bext::new(WallTime::from_unix(1_786_804_327, 0), spec),
            audio_tx: None,
        });
        for i in 0..FRAMES {
            for _ in 0..CH {
                let _ = tx.push(0.25);
            }
            // Pump periodically, as the thread does — each pump with audio in
            // the ring is one point on the fit.
            if i % 512 == 511 {
                w.pump();
            }
        }
        let report = w.finish();

        assert!(
            report.fit.observations() > 0,
            "the take ran and pumped, so the fit measured SOMETHING"
        );
        assert_eq!(
            report.source.observations,
            report.fit.observations(),
            "the source entry must describe the fit that rode the take, \
             not the fresh one `finish` leaves behind"
        );
        assert_eq!(
            report.source.fitted_rate,
            report.fit.true_rate(),
            "take.json's fitted_rate_hz contradicted audio.true_rate in the \
             same file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Rendered audio has no dropouts, so nothing is ever padded.**
    ///
    /// The input path pads a gap with silence because the device produced
    /// frames nobody read. Nothing produces frames here except the engine, and
    /// the engine's frames all arrive — so a loss can only be a ring overflow,
    /// which is a fault to report rather than a hole to fill.
    #[test]
    fn an_overflowing_ring_is_reported_and_not_padded_over() {
        let dir = std::env::temp_dir().join(format!("tangent-plugin-overflow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        const CH: usize = 2;
        // Deliberately tiny, and never pumped, so it fills.
        let (mut w, mut tx, note) = plugin_writer(CH, 256);
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        w.begin(StartArgs {
            path: dir.join("t.wav"),
            spec,
            bext: Bext::new(WallTime::from_unix(1_786_804_327, 0), spec),
            audio_tx: None,
        });
        for _ in 0..4096 {
            if tx.push(0.25).is_err() {
                note(1);
            }
        }
        let report = w.finish();
        assert!(
            report.frames_dropped > 0,
            "the ring overflowed and the take said nothing about it"
        );
        // What DID arrive is still in the file — an overflow loses the frames
        // it refused, not the ones it took.
        assert!(report.frames > 0, "the file should hold what did fit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The rate alarm fires on delivery faults and never on clocks.**
    ///
    /// Every arm of the gate, pinned: the measured incident (a capture ring
    /// keeping half of every PipeWire cycle read −499,993 ppm on a device-fed,
    /// fitted take) must alarm; every honest crystal — which lies by parts per
    /// million, hundreds at the very worst — must not; a synthetic clock's
    /// epsilon is zero by definition and even a garbage value there is filler,
    /// not measurement; and a take with no input device has no delivery to be
    /// at fault, however strange its numbers. The last two arms are the
    /// short-take gate's lesson written down before it has to be relearned:
    /// each guard looks redundant beside its neighbours right up until one of
    /// them is removed.
    #[test]
    fn a_halved_delivery_raises_the_rate_alarm_and_a_crystal_never_does() {
        use tangent_record::take::ClockKind;
        assert!(rate_is_a_fault(true, ClockKind::Fitted, -499_992.6));
        assert!(rate_is_a_fault(true, ClockKind::Fitted, 499_992.6));
        assert!(!rate_is_a_fault(true, ClockKind::Fitted, 180.0));
        assert!(!rate_is_a_fault(true, ClockKind::Fitted, -3_000.0));
        assert!(!rate_is_a_fault(true, ClockKind::Synthetic, -499_992.6));
        assert!(!rate_is_a_fault(false, ClockKind::Fitted, -499_992.6));
    }

    /// The ring is drained even when no take is running, for the reason the
    /// input path had to learn: a ring nobody reads fills up, and then every
    /// frame it refuses is counted against the next take that IS recording.
    #[test]
    fn the_instrument_ring_is_drained_between_takes() {
        const CH: usize = 2;
        let (mut w, mut tx, note) = plugin_writer(CH, 1024);
        for _ in 0..40 {
            for _ in 0..512 {
                if tx.push(0.5).is_err() {
                    note(1);
                }
            }
            // No wav: this is the idle path.
            w.pump();
        }
        let overflowed = w.tap.as_ref().expect("tap").dropped();
        assert_eq!(
            overflowed, 0,
            "the ring overflowed {overflowed} times while idle - it is not \
             being drained, so the next take inherits the loss"
        );
    }

    /// `channels` is what the DEVICE delivers. The take is always
    /// `TAP_CHANNELS`, which is the real shape: the file is the desk, and a
    /// mono microphone does not decide how wide the desk is.
    fn writer_with_ring(channels: usize) -> (audio::CaptureSource, Writer) {
        let stats = Arc::new(audio::CaptureStats::new());
        let (source, sink) = audio::capture_channel(channels, 48_000, 512, Arc::clone(&stats));
        let take = crate::instrument::TAP_CHANNELS;
        let writer = Writer {
            sink,
            sample_rate: 48_000,
            tracker: LevelTracker::new(take, 48_000.0),
            clock: ClockTap::new(2_000_000_000),
            cursor: FrameCursor::new(),
            meters: Arc::new(Mutex::new(AudioMeters::new(take))),
            wav: None,
            error: None,
            plugin_buf: Vec::new(),
            plugin: None,
            first_frame_ns: None,
            short_frames: 0,
            dropped_at_arm: 0,
            unstamped_at_arm: 0,
            plugin_dropped_at_arm: 0,
            audio_tx: None,
            plugin_lost_at: None,
            buf: Vec::new(),
            silence: vec![0.0; take * 1024],
        };
        (source, writer)
    }

    /// **The regression test for the doubling bug.**
    ///
    /// The first `write_plan` looped over `[silence_before, silence_after]` and
    /// emitted the samples inside the loop under `if pad == before`. On an
    /// ordinary block both pads are zero, so that condition held on BOTH
    /// iterations and every sample was written twice — a file exactly twice as
    /// long as the take, with the performance duplicated end to end.
    ///
    /// Every unit test at the time passed, because they all drove the dropout
    /// path where the two pads differ. Real hardware found it in one run.
    #[test]
    fn the_file_holds_exactly_the_frames_the_device_produced() {
        let dir = std::env::temp_dir().join(format!("tangent-writer-frames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("t.wav");

        const CH: usize = 2;
        const BLOCK: usize = 256;
        const BLOCKS: usize = 40;
        let (mut source, mut writer) = writer_with_ring(CH);
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        let at = WallTime::from_unix(1_786_804_327, 0);
        writer.wav = Some(WavWriter::create(&path, spec, &Bext::new(at, spec)).expect("create"));

        // A ramp, so a duplicated block is visible as a value repeating rather
        // than only as a count — a test that counted frames alone would pass on
        // a writer that wrote half the blocks twice and dropped the others.
        let mut host_ns: Nanos = 1_000_000;
        for b in 0..BLOCKS {
            let block: Vec<f32> = (0..BLOCK * CH)
                .map(|i| (b * BLOCK * CH + i) as f32 / 1e6)
                .collect();
            source.accept(&block, Some(host_ns), host_ns);
            host_ns += (BLOCK as Nanos * 1_000_000_000) / 48_000;
            writer.pump();
        }
        let report = writer.stop();

        assert_eq!(
            report.frames,
            (BLOCK * BLOCKS) as u64,
            "the file must hold exactly the frames the device produced - \
             double this number is the write_plan doubling bug"
        );
        assert!(report.error.is_none(), "{:?}", report.error);

        // And confirm against the bytes on disk, not just the writer's own
        // count: a writer that miscounted in the same direction as it wrote
        // would agree with itself.
        let size = std::fs::metadata(&path).expect("stat").len();
        let audio_bytes =
            u64::from(TAKE_FORMAT.bytes_per_sample()) * CH as u64 * (BLOCK * BLOCKS) as u64;
        assert!(
            size > audio_bytes && size < audio_bytes + 4096,
            "file is {size} bytes; expected {audio_bytes} of audio plus a header"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A mono microphone must not make a stereo desk mono.**
    ///
    /// The take used to be as wide as the input, which was right for exactly as
    /// long as the take WAS the input. Choose a mono mic today and a stereo
    /// piano would be folded to one channel in the file — a loss nobody could
    /// see in the app, on a take they cannot play again.
    #[test]
    fn a_mono_input_still_writes_a_stereo_take() {
        const BLOCK: usize = 128;
        // ONE channel from the device.
        let (mut source, mut writer) = writer_with_ring(1);
        assert_eq!(
            writer.tracker.channels(),
            crate::instrument::TAP_CHANNELS,
            "the take's width comes from the desk, not the device"
        );
        // A desk with something different on each side, so a fold to mono is
        // visible in the numbers rather than merely plausible.
        let (tap, mut tap_tx, _note) = crate::instrument::RecorderTap::for_test(1 << 14, 2);
        writer.plugin = Some(tap);
        for _ in 0..(BLOCK * 8) {
            let _ = tap_tx.push(0.5);
            let _ = tap_tx.push(-0.25);
        }
        let block = vec![0.1f32; BLOCK];
        let mut host_ns: Nanos = 1_000_000;
        for _ in 0..4 {
            source.accept(&block, Some(host_ns), host_ns);
            host_ns += (BLOCK as Nanos * 1_000_000_000) / 48_000;
            writer.pump();
        }
        // The idle path fills `buf` with the desk, so the two sides are still
        // two sides by the time anything downstream sees them.
        let left = writer
            .buf
            .iter()
            .step_by(2)
            .fold(0.0f32, |a, s| a.max(s.abs()));
        let right = writer
            .buf
            .iter()
            .skip(1)
            .step_by(2)
            .fold(0.0f32, |a, s| a.max(s.abs()));
        assert!(
            (left - 0.5).abs() < 1.0e-4 && (right - 0.25).abs() < 1.0e-4,
            "the desk arrived folded: left {left}, right {right} - a mono \
             device decided how wide the take is"
        );
    }

    /// **What you hear is what you get, asserted on the samples.**
    ///
    /// The capture ring carries the raw microphone at 0.25 and the desk's tap
    /// carries 0.5. A take is the DESK, so the file must peak at 0.5 exactly:
    ///
    ///   0.75 is the microphone written twice — once dry from the ring and once
    ///         more inside the mix it was already part of. That was `Both`, and
    ///         it was six decibels and a comb filter.
    ///   0.25 is the dry ring alone, which is a microphone with none of the
    ///         effects that were audible while it was played. That was `Input`.
    ///   0.5  is the desk.
    ///
    /// And the ring still has to be DRAINED, which is the other half: it was
    /// not once, so it filled, and every frame it then refused was counted as a
    /// take loss — a 37-second take reporting "1,608,192 frames were lost to
    /// the system and padded with silence".
    #[test]
    fn the_take_is_the_desk_and_not_the_capture_ring() {
        let dir = std::env::temp_dir().join(format!("tangent-writer-nodrain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        const CH: usize = 2;
        const BLOCK: usize = 256;
        let (mut source, mut writer) = writer_with_ring(CH);
        // A REAL tap, deliberately tiny, and one the test keeps filling. The
        // first version of this test had `plugin: None` and passed with the fix
        // removed, which is no test at all: with nothing to drain there is
        // nothing to leave undrained.
        let (tap, mut tap_tx, note_overflow) = crate::instrument::RecorderTap::for_test(1024, 2);
        writer.plugin = Some(tap);
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        let at = WallTime::from_unix(1_786_804_327, 0);
        writer.wav = Some(
            WavWriter::create(&dir.join("t.wav"), spec, &Bext::new(at, spec)).expect("create"),
        );

        let block = vec![0.25f32; BLOCK * CH];
        let mut host_ns: Nanos = 1_000_000;
        for _ in 0..40 {
            source.accept(&block, Some(host_ns), host_ns);
            host_ns += (BLOCK as Nanos * 1_000_000_000) / 48_000;
            // Push more instrument audio than a 1024-slot ring can hold, every
            // block, so a writer that does not drain it WILL overflow and count
            // losses.
            for _ in 0..(BLOCK * 2) {
                if tap_tx.push(0.5).is_err() {
                    note_overflow(1);
                }
            }
            writer.pump();
        }
        let report = writer.stop();
        assert_eq!(
            report.frames_dropped, 0,
            "the desk's ring is drained every pump, so a take that lost nothing \
             must report nothing"
        );
        assert_eq!(report.frames, (BLOCK * 40) as u64);
        // THE assertion. See the doc comment for what each other value means.
        let peak = report.take_peak;
        assert!(
            (peak - 0.5).abs() < 1.0e-4,
            "the take peaked at {peak}, and the desk was at 0.5: 0.75 is the \
             microphone written twice, 0.25 is the dry ring with no effects on \
             it, and either one is a take that is not what was heard"
        );

        // And the other half: the ring was actually kept MOVING. Reporting zero
        // losses is easy to get right by accident — the conditional above does
        // it — while still leaving the ring to fill up and stay full, which is
        // the state the user's 1,608,192 phantom losses came from.
        //
        // Measured through the tap's own overflow counter rather than by
        // draining what is left over. Draining was the first thing tried and it
        // proves nothing: an empty result reads the same whether the ring was
        // kept empty or merely could not be read.
        let overflowed = writer
            .plugin
            .as_ref()
            .expect("the tap is still installed")
            .dropped();
        assert_eq!(
            overflowed, 0,
            "the desk's ring overflowed {overflowed} times during a take - it is \
             not being drained, so it backs up and every later take inherits \
             the loss"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The dropout path, which is what the doubling bug was hiding behind:
    /// when the two pads DIFFER the old code was accidentally correct.
    #[test]
    fn a_dropout_is_padded_so_file_frames_still_equal_device_frames() {
        let dir = std::env::temp_dir().join(format!("tangent-writer-dropout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("t.wav");

        const CH: usize = 2;
        // A ring far too small to hold what is pushed, so the source is forced
        // to drop and the marks carry a real `frames_dropped`.
        let stats = Arc::new(audio::CaptureStats::new());
        let (mut source, sink) = audio::capture_channel(CH, 1024, 64, Arc::clone(&stats));
        let mut writer = Writer {
            sample_rate: 48_000,
            sink,
            tracker: LevelTracker::new(CH, 48_000.0),
            clock: ClockTap::new(2_000_000_000),
            cursor: FrameCursor::new(),
            meters: Arc::new(Mutex::new(AudioMeters::new(CH))),
            wav: None,
            error: None,
            plugin_buf: Vec::new(),
            plugin: None,
            first_frame_ns: None,
            short_frames: 0,
            dropped_at_arm: 0,
            unstamped_at_arm: 0,
            plugin_dropped_at_arm: 0,
            audio_tx: None,
            plugin_lost_at: None,
            buf: Vec::new(),
            silence: vec![0.0; CH * 1024],
        };
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        let at = WallTime::from_unix(1_786_804_327, 0);
        writer.wav = Some(WavWriter::create(&path, spec, &Bext::new(at, spec)).expect("create"));

        // Push several blocks WITHOUT pumping, so the ring overflows.
        let block = vec![0.5f32; 512 * CH];
        let mut host_ns: Nanos = 1_000_000;
        for _ in 0..8 {
            source.accept(&block, Some(host_ns), host_ns);
            host_ns += (512 * 1_000_000_000) / 48_000;
        }
        writer.pump();
        let report = writer.stop();

        assert!(
            report.frames_dropped > 0,
            "the ring was meant to overflow; without a dropout this test proves \
             nothing"
        );
        assert_eq!(
            report.frames,
            8 * 512,
            "a dropout must be PADDED, not closed: the file stays sample-\
             accurate and the loss is audible as silence rather than sliding \
             every note after it earlier"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn session() -> Session {
        Session::new(Arc::new(RawMidiTap::new(1024)), Timebase::new())
    }

    /// The state machine has to be right without a device, because that is the
    /// configuration every test machine and every first launch is in.
    /// **The instrument tap survives the writer that was holding it.**
    ///
    /// It is the read end of a lock-free ring, so exactly one thread may own
    /// it, and which thread that is depends on whether an input device is open.
    /// Switching the input to "None" tears down one writer and starts another,
    /// and without the hand-back the tap died with the thread — leaving the
    /// instrument unrecordable until the plugin was reloaded, which is a bug
    /// nobody would ever connect to the device they had just changed.
    #[test]
    fn the_instrument_tap_survives_its_writer_being_torn_down() {
        let (tap, _tx, _note) = crate::instrument::RecorderTap::for_test(1024, 2);
        let (tap_tx, tap_rx) = mpsc::channel();
        let writer = PluginAudio::start(tap, Timebase::new(), tap_tx);
        assert_eq!(writer.channels, 2);
        // Dropping joins the thread, and the thread's last act is to send the
        // tap back — so by the time this returns it is in the channel.
        drop(writer);
        assert!(
            tap_rx.try_recv().is_ok(),
            "the tap was lost with the thread that held it"
        );
    }

    /// **An audio-path rebuild hands the take the NEW engine's tap.**
    ///
    /// The exact sequence `open_audio_path_now` runs, minus the devices:
    /// `close_input` has parked the old engine's tap in a `PluginAudio`,
    /// `start_engine` queues the new engine's tap to it, the old engine goes,
    /// and `open_input` drops the `PluginAudio` and recovers whatever it hands
    /// home. That used to be the OLD tap nearly every time - the thread leaves
    /// at its `alive` check without reading its queue - so every take after a
    /// buffer change was silence. See `adopt_queued_taps`.
    #[test]
    fn a_rebuild_hands_the_take_the_new_engines_tap_and_not_the_dead_one() {
        for round in 0..20 {
            let mut s = session();
            let (old, old_write, _) = crate::instrument::RecorderTap::for_test(1024, 2);
            s.set_plugin_tap(Some(old));
            let (new, new_write, _) = crate::instrument::RecorderTap::for_test(1024, 2);
            s.set_plugin_tap(Some(new));
            // The old engine is dropped with its output stream, and its end of
            // the ring with it.
            drop(old_write);
            // `open_input`: the parked writer goes, and what it hands home is
            // what the next writer records through.
            s.plugin_audio = None;
            let home = s.recover_tap().expect("a tap comes home");
            assert!(
                home.is_live(),
                "round {round}: the take was handed the dead engine's tap, so it records silence"
            );
            drop(new_write);
        }
    }

    /// The drain itself: the NEWEST queued tap wins, other commands are
    /// ignored on the way out, and a queued `None` means no tap.
    #[test]
    fn the_last_tap_queued_behind_a_quit_is_the_one_kept() {
        let (tx, rx) = mpsc::channel();
        let (a, _a_write, _) = crate::instrument::RecorderTap::for_test(64, 1);
        let (b, _b_write, _) = crate::instrument::RecorderTap::for_test(64, 2);
        let (held, held_write, _) = crate::instrument::RecorderTap::for_test(64, 4);
        drop(held_write);
        tx.send(Cmd::Plugin(Some(Box::new(a)))).unwrap();
        tx.send(Cmd::ClearClip).unwrap();
        tx.send(Cmd::Plugin(Some(Box::new(b)))).unwrap();
        tx.send(Cmd::Quit).unwrap();
        let mut tap = Some(held);
        adopt_queued_taps(&rx, &mut tap);
        let kept = tap.expect("a tap was queued, so one is kept");
        assert_eq!(kept.channels(), 2, "the newest queued tap wins");
        assert!(kept.is_live());

        let (c, _c_write, _) = crate::instrument::RecorderTap::for_test(64, 2);
        tx.send(Cmd::Plugin(None)).unwrap();
        let mut tap = Some(c);
        adopt_queued_taps(&rx, &mut tap);
        assert!(tap.is_none(), "a queued None removes the tap, as the loop does");
    }

    /// **A take through a dead tap says so.** It records the silence it was
    /// given - the file and the timeline stay honest - but the report is a
    /// problem naming the cause, not an ordinary take with a warning on it.
    #[test]
    fn a_take_through_a_dead_tap_is_a_problem_and_not_just_a_quiet_take() {
        let dir = std::env::temp_dir().join(format!("tangent-dead-tap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: 2,
            format: TAKE_FORMAT,
        };
        let start = |path: PathBuf| StartArgs {
            path,
            spec,
            bext: Bext::new(WallTime::from_unix(1_786_804_327, 0), spec),
            audio_tx: None,
        };

        let (mut dead, write_end, _) = plugin_writer(2, 4096);
        drop(write_end);
        dead.begin(start(dir.join("dead.wav")));
        let report = dead.finish();
        assert_eq!(report.error.as_deref(), Some(DEAD_TAP));

        // And a live one is not accused of anything.
        let (mut live, _write_end, _) = plugin_writer(2, 4096);
        live.begin(start(dir.join("live.wav")));
        let report = live.finish();
        assert!(report.error.is_none(), "{:?}", report.error);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A tap that dies HALF WAY is reported too, and where.** `tap_problem`
    /// asks once, at Start. An engine the fault watch drops mid-take - the
    /// output unplugged, or gone quiet - leaves the instrument writer's file
    /// ending where the engine did, and the reopen that brings one back
    /// waits for the take to end; the take was filed as an ordinary one,
    /// under a manifest saying `complete: true`.
    #[test]
    fn a_tap_that_dies_mid_take_is_reported_at_stop() {
        let dir = std::env::temp_dir().join(format!("tangent-mid-dead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: 2,
            format: TAKE_FORMAT,
        };
        let (mut w, mut write_end, _) = plugin_writer(2, 4096);
        w.begin(StartArgs {
            path: dir.join("mid.wav"),
            spec,
            bext: Bext::new(WallTime::from_unix(1_786_804_327, 0), spec),
            audio_tx: None,
        });
        assert!(w.error.is_none(), "a live tap was accused at Start");
        // One second of the engine, a hundredth at a time, as the thread pumps.
        for _ in 0..100 {
            for _ in 0..960 {
                let _ = write_end.push(0.5f32);
            }
            w.pump();
        }
        assert_eq!(w.frames, 48_000, "the second before the engine died reached the file");
        drop(write_end); // the engine goes, mid-take
        let report = w.finish();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(report.frames, 48_000);
        let error = report
            .error
            .expect("a take whose engine died half way is filed as an ordinary take");
        assert_ne!(error, DEAD_TAP, "a tap that was live at Start was called dead from the start");
        assert!(error.contains("0:01"), "the report does not say where the engine went: {error}");
    }

    /// **And the input writer says so too.** It goes on at the input's pace
    /// once the desk's engine has gone, writing the desk's zeros, so its file
    /// keeps the take's whole length - and only the report can say that
    /// everything after the engine went is not what was played.
    #[test]
    fn an_input_take_whose_engine_dies_half_way_says_where() {
        let dir = std::env::temp_dir().join(format!("tangent-mid-dead-input-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        const CH: usize = 2;
        // A tenth of a second a block, so ten of them are one second.
        const BLOCK: usize = 4_800;
        let (mut source, mut writer) = writer_with_ring(CH);
        let (tap, tap_tx, _) = crate::instrument::RecorderTap::for_test(BLOCK * 2 * 2, 2);
        writer.plugin = Some(tap);
        let spec = WavSpec {
            sample_rate: 48_000,
            channels: CH as u16,
            format: TAKE_FORMAT,
        };
        let at = WallTime::from_unix(1_786_804_327, 0);
        writer.wav = Some(
            WavWriter::create(&dir.join("t.wav"), spec, &Bext::new(at, spec)).expect("create"),
        );
        let block = vec![0.25f32; BLOCK * CH];
        let mut host_ns: Nanos = 1_000_000;
        let mut tap_tx = Some(tap_tx);
        for i in 0..20 {
            if i == 10 {
                tap_tx = None; // the engine goes, one second in
            }
            source.accept(&block, Some(host_ns), host_ns);
            host_ns += (BLOCK as Nanos * 1_000_000_000) / 48_000;
            if let Some(tx) = tap_tx.as_mut() {
                for _ in 0..(BLOCK * 2) {
                    let _ = tx.push(0.5);
                }
            }
            writer.pump();
        }
        let report = writer.stop();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(report.frames, (BLOCK * 20) as u64, "the input no longer decides the take's length");
        let error = report
            .error
            .expect("an input take whose engine died half way is filed as an ordinary take");
        assert!(error.contains("0:01"), "the report does not say where the engine went: {error}");
    }

    /// The input writer runs the same exit as the instrument writer, and it
    /// cannot be driven here without a device - so it is read instead. Bounded
    /// to the input thread's own closure: from its thread name to the next
    /// `.map_err`, which is where `Audio::open` ends the spawn.
    #[test]
    fn the_input_writer_also_keeps_the_newest_tap_on_the_way_out() {
        let src = include_str!("record.rs");
        let body = src
            .rsplit_once("background::spawn(\"tangent-writer\",")
            .and_then(|(_, rest)| rest.split_once(".map_err("))
            .map(|(body, _)| body)
            .expect("the input writer's thread is spawned in Audio::open");
        let drain = body
            .find("adopt_queued_taps(&cmd_rx, &mut writer.plugin)")
            .expect("the input writer does not drain its queue before it exits");
        let home = body
            .find("tap_home.send(")
            .expect("the input writer hands its tap home");
        let quit = body
            .find("Ok(Cmd::Quit)")
            .expect("the input writer has a quit arm");
        assert!(
            quit < drain && drain < home,
            "the drain has to run after the loop and before the hand-home"
        );
        let checked = body
            .find("input_tap_problem(writer.plugin.as_ref())")
            .expect("the input writer does not check its tap - or its lack of one - at Start");
        assert!(checked < quit, "the tap check belongs to the Start arm");
    }

    /// A session with no input device gives the instrument a writer of its own,
    /// and a take then records audio rather than only MIDI.
    #[test]
    fn a_session_with_no_input_still_records_a_loaded_instrument() {
        let dir = std::env::temp_dir().join(format!("tangent-session-plugin-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        assert!(!s.can_record_audio(), "nothing is loaded yet");

        let (tap, mut tx, _note) = crate::instrument::RecorderTap::for_test(1 << 16, 2);
        s.set_plugin_tap(Some(tap));
        assert!(
            s.can_record_audio(),
            "an instrument with no input device should still be recordable"
        );

        s.toggle(&dir, Some("plugin"), 0, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Rolling);
        // Wait for the writer thread to have PROCESSED Start before pushing.
        // `begin` arms the tap, and arming discards the ring — so audio pushed
        // in the window between the button press and the thread noticing is
        // thrown away, which is correct (it is audio from before T0) and which
        // made the first version of this test record nothing at all.
        //
        // **Waited for on the file, not on a clock.** `PluginWriter::begin`
        // arms the tap and only then creates the take's .wav, so the file
        // being there is the writer having armed. It was a 40 ms sleep, and
        // under a full suite at background priority the writer could take
        // longer than that to be scheduled at all: the audio landed before
        // the arm emptied the ring, and the take came out with none of it.
        let wav = s.take.as_ref().map(Take::wav).expect("a rolling take has a folder");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !wav.exists() {
            assert!(Instant::now() < deadline, "the writer never began the take");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..4096 {
            let _ = tx.push(0.25);
            let _ = tx.push(0.25);
        }
        // And until it has taken every sample, rather than for 60 ms.
        while tx.slots() < 1 << 16 {
            assert!(Instant::now() < deadline, "the writer never drained the ring");
            std::thread::sleep(Duration::from_millis(1));
        }
        s.stop();

        let summary = s.last_summary().expect("a take produces a summary");
        assert!(summary.problem.is_none(), "{:?}", summary.problem);
        assert!(
            summary.wrote_audio,
            "the instrument was loaded and its audio should be in the take"
        );
        // And the old advice is gone: nothing should be telling the user to go
        // and choose a microphone.
        let msg = summary.message();
        assert!(
            !msg.contains("MIDI only"),
            "the take still claims to be MIDI only: {msg}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **During a count-in there is no take folder, and nothing may assume
    /// there is.**
    ///
    /// This pair is what the video lifecycle keys off, and getting it wrong
    /// cost every user with a count-in their video, silently: the host asked
    /// `is_recording()`, which is TRUE through the count-in, went looking for a
    /// folder to write an `.mp4` into, found none, and set the flag that stops
    /// it trying again. By the time the take actually started there was a
    /// folder and nothing left that would look at it.
    ///
    /// `is_writing()` is the honest question, and it is also right on its own
    /// terms: the bars before the downbeat are deliberately not in the audio,
    /// so they have no business being in the video.
    #[test]
    fn a_count_in_is_not_a_take_and_has_no_folder_yet() {
        let dir = std::env::temp_dir().join(format!("tangent-countin-nofolder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.toggle(&dir, Some("counted"), 4, ExportSpec::default());

        assert!(
            matches!(s.state(), RecordState::CountIn { .. }),
            "a count-in was asked for and not entered"
        );
        assert!(
            s.is_recording(),
            "a count-in IS active - this is the half that misleads"
        );
        assert!(
            !s.state().is_writing(),
            "a count-in is not writing, and that is the half to ask"
        );
        assert!(
            s.take_dir().is_none(),
            "there is no folder until the downbeat, so nothing may look for one"
        );
        s.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`take.json` records the video, and the video's own file.**
    ///
    /// The regression this exists for ran the whole life of the recorder and
    /// was never noticed on a Mac, because a Mac encodes fine and nobody reads
    /// the manifest when the `.mp4` is sitting right there. `stop` writes the
    /// manifest before the encoder has finished the file, so the video section
    /// was always `null` and `take.mp4` was never in `files`. The session now
    /// keeps what it wrote and folds the report in afterwards.
    ///
    /// Asserted through the FILE rather than the in-memory manifest: what is
    /// on disk is the only thing anybody ever reads, and an amend that updated
    /// the struct and forgot to rewrite would pass any weaker test.
    #[test]
    fn the_manifest_gains_the_video_after_the_encoder_finishes() {
        let dir = std::env::temp_dir().join(format!("tangent-session-test-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.toggle(&dir, Some("filmed"), 0, ExportSpec::default());
        s.stop();
        let folder = s
            .last_summary()
            .expect("a take produces a summary")
            .folder
            .clone();
        let manifest = dir.join(&folder).join("take.json");

        // At Stop the encoder is still writing, so there is no video yet.
        let before: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest).expect("take.json"))
                .expect("valid json");
        assert!(
            before["video"].is_null(),
            "a video before the encoder finished"
        );

        s.record_video(
            take::VideoReport {
                container: "mp4".into(),
                video_codec: "h264".into(),
                audio_codec: "aac".into(),
                width: 1920,
                height: 1080,
                fps: 30.0,
                frames_expected: 300,
                frames_received: 297,
                frames_superseded: 0,
                frames_unreadable: 0,
                frames_skipped: 0,
                frames_dropped_late: 0,
                // The band showed "5 video frames lost"; the manifest must
                // record the same 5, not a silent zero — the discrepancy a
                // Windows camera take surfaced.
                frames_encoder_dropped: 5,
                frames_padded: 2,
                frames_still: 7,
            },
            "2026-08-15_143207_filmed.mp4",
        );

        let after: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest).expect("take.json"))
                .expect("valid json");
        assert_eq!(after["video"]["video_codec"], "h264", "{after:#}");
        assert_eq!(after["video"]["width"], 1920);
        assert_eq!(after["video"]["frames_received"], 297);
        assert_eq!(
            after["video"]["frames_encoder_dropped"], 5,
            "the manifest did not record the frames the band reported lost: {after:#}"
        );
        assert_eq!(after["video"]["frames_padded"], 2);
        // The repeats a still screen made, kept APART from the ones a late
        // machine made: only the second is a fault, and only the second
        // raises the take's "lower the video size" note.
        assert_eq!(after["video"]["frames_still"], 7);
        assert!(
            after["files"]
                .as_array()
                .expect("files is a list")
                .iter()
                .any(|f| f == "2026-08-15_143207_filmed.mp4"),
            "the video is not in files: {after:#}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video that finalises after the NEXT take has started must not write
    /// into it. `begin` clears the retained manifest, and this is that rule.
    #[test]
    fn a_late_video_does_not_land_in_the_following_take() {
        let dir = std::env::temp_dir().join(format!("tangent-session-test-late-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.toggle(&dir, Some("first"), 0, ExportSpec::default());
        s.stop();
        let first = s.last_summary().expect("summary").folder.clone();
        s.toggle(&dir, Some("second"), 0, ExportSpec::default());
        s.record_video(
            take::VideoReport {
                container: "mp4".into(),
                video_codec: "h264".into(),
                audio_codec: "aac".into(),
                width: 640,
                height: 360,
                fps: 30.0,
                frames_expected: 10,
                frames_received: 10,
                frames_superseded: 0,
                frames_unreadable: 0,
                frames_skipped: 0,
                frames_dropped_late: 0,
                frames_encoder_dropped: 0,
                frames_padded: 0,
                frames_still: 0,
            },
            "2026-08-15_143207_second.mp4",
        );
        s.stop();
        let second = s.last_summary().expect("summary").folder.clone();
        assert_ne!(first, second);
        for folder in [first, second] {
            let m: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(&folder).join("take.json")).expect("take.json"),
            )
            .expect("valid json");
            assert!(m["video"].is_null(), "{folder} was amended by a late video");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **It had no `#[test]`.** It has never run, in any release, since it was
    /// written. Third of its kind found in this file's neighbourhood; the two
    /// before it were loops whose variable was unused.
    #[test]
    fn a_session_with_no_device_still_starts_and_stops_a_take() {
        let dir = std::env::temp_dir().join(format!("tangent-session-test-basic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        assert_eq!(s.state(), RecordState::Idle);
        s.toggle(&dir, Some("test"), 0, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Rolling);
        s.stop();
        assert_eq!(s.state(), RecordState::Idle);

        let summary = s.last_summary().expect("a take produces a summary");
        assert!(summary.problem.is_none(), "{:?}", summary.problem);
        assert!(!summary.wrote_audio, "there was no audio device");
        // The take directory exists and holds a manifest even with no media,
        // because a folder that appears and stays empty is indistinguishable
        // from a crash.
        let take_dir = dir.join(&summary.folder);
        assert!(take_dir.is_dir(), "{} was not created", take_dir.display());
        assert!(take_dir.join("take.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_count_in_delays_the_take_and_can_be_cancelled() {
        let dir = std::env::temp_dir().join(format!("tangent-session-test-countin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.toggle(&dir, None, 3, ExportSpec::default());
        assert!(
            matches!(s.state(), RecordState::CountIn { .. }),
            "a count-in must not start writing immediately"
        );
        assert!(
            !dir.exists(),
            "nothing may be created until the countdown finishes - a cancelled \
             count-in must leave no empty folder behind"
        );
        s.toggle(&dir, None, 3, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Idle, "pressing again cancels");
        assert!(!dir.exists());
    }

    /// **The number on screen advances at the rate of the clicks.**
    ///
    /// The countdown is driven by `Session::beat` and the audible click by
    /// `instrument::period_frames`. They are two clocks and they must agree
    /// about how long a beat is — and they did not: `beat` returned a QUARTER
    /// note whatever the signature said, so in 6/8 the clicks came at eighths
    /// while the screen counted at half that. A twelve-beat count-in was still
    /// showing "6" as the last click sounded.
    #[test]
    fn the_countdown_advances_at_the_same_rate_as_the_click() {
        use tangent_ui::recorder::TimeSignature;
        for (sig, bpm, want_secs) in [
            (TimeSignature { beats: 4, unit: 4 }, 120.0, 0.5),
            // The one that was wrong: an eighth at 120 is a quarter of a second.
            (TimeSignature { beats: 6, unit: 8 }, 120.0, 0.25),
            (TimeSignature { beats: 7, unit: 8 }, 90.0, 60.0 / 90.0 * 0.5),
            // A half-note beat gets two quarters.
            (TimeSignature { beats: 2, unit: 2 }, 120.0, 1.0),
        ] {
            let mut s = session();
            s.set_meter(sig);
            s.spec = ExportSpec {
                tempo_bpm: bpm,
                ..ExportSpec::default()
            };
            // Through a `Duration`, which is quantised to NANOSECONDS — so the
            // tolerances below are a nanosecond and not an epsilon. 7/8 at 90
            // is 0.3333... seconds, which no exact comparison will ever match
            // after that round trip.
            let shown = s.beat().as_secs_f64();
            assert!(
                (shown - want_secs).abs() < 1e-9,
                "{} at {bpm}: the screen counts a beat as {shown}s, the click plays {want_secs}s",
                sig.label()
            );
            // And it IS the engine's own answer, not a second derivation that
            // happens to match today.
            let engine = sig.beat_seconds(bpm);
            assert!(
                (shown - engine).abs() < 1e-9,
                "{}: the screen and the engine derive a beat differently",
                sig.label()
            );
        }
    }

    /// **A two-bar count-in in 6/8 counts 1 2 3 4 5 6, 1 2 3 4 5 6.**
    ///
    /// Never "1 of 12". A beat in a measure is a beat in a measure, and nobody
    /// counting a band in has ever said "seven". It used to show the running
    /// total against the total, which is a progress bar wearing a musician's
    /// clothes.
    #[test]
    fn the_count_in_counts_beats_within_the_bar() {
        use tangent_ui::recorder::TimeSignature;
        let dir = std::env::temp_dir().join(format!("tangent-countin-in-bar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let sig = TimeSignature { beats: 6, unit: 8 };
        let mut s = session();
        s.set_meter(sig);
        // Two bars of 6/8 = twelve beats, at 120 bpm = 0.25s each.
        s.toggle(&dir, None, sig.beats_in(2), ExportSpec::default());

        let beat_len = sig.beat_seconds(120.0);
        let mut seen = Vec::new();
        for n in 0..12 {
            // Park the start so that exactly `n` beats have elapsed, plus a
            // sliver so we are inside beat n+1 rather than on its edge.
            let elapsed = Duration::from_secs_f64(beat_len * (n as f64 + 0.5));
            s.count_in_from = Some(Instant::now() - elapsed);
            s.tick(&dir, None);
            match s.state() {
                RecordState::CountIn { beat, of } => {
                    assert_eq!(of, 6, "the bar is six beats long, not twelve");
                    seen.push(beat);
                }
                other => panic!("beat {n} left the count-in: {other:?}"),
            }
        }
        assert_eq!(seen, vec![1, 2, 3, 4, 5, 6, 1, 2, 3, 4, 5, 6]);

        // And it still ENDS after all twelve, which is the half that must not
        // regress while fixing the numbers.
        s.count_in_from = Some(Instant::now() - Duration::from_secs(60));
        assert!(s.tick(&dir, None), "an expiring count-in is a change");
        assert_eq!(s.state(), RecordState::Rolling);
        s.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A signature cannot change under a take that is already running.**
    ///
    /// The session refuses it, and the ENGINE has to refuse it too — that pair
    /// is the point. The engine's copy was pushed every frame with no take
    /// check, so a right-click during a take moved the click and the accent
    /// while the countdown and the `.mid` kept the old meter: one setting with
    /// two live values, and a file whose bar lines do not match what was heard.
    #[test]
    fn the_signature_is_fixed_once_a_take_is_under_way() {
        use tangent_ui::recorder::TimeSignature;
        let dir = std::env::temp_dir().join(format!("tangent-meter-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();

        let four = TimeSignature { beats: 4, unit: 4 };
        let six = TimeSignature { beats: 6, unit: 8 };
        s.set_meter(four);
        s.toggle(&dir, Some("locked"), 0, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Rolling);

        s.set_meter(six);
        assert_eq!(s.meter, four, "the signature moved under a rolling take");
        // The beat length the countdown and the file use is the OLD one too.
        assert!((s.beat().as_secs_f64() - four.beat_seconds(120.0)).abs() < 1e-9);

        s.stop();
        // And once it is over, it takes the new one.
        s.set_meter(six);
        assert_eq!(s.meter, six, "a stopped session should accept a change");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A T0 offered by one take must not be used by the next.**
    ///
    /// `arm_at` is how the engine hands over the instant the downbeat was
    /// HEARD, which is more accurate than the UI frame that noticed it. But
    /// `count_in_done` is a latch — it stays true until the next count-in
    /// starts — so the caller offered the same instant on every frame for the
    /// rest of the session, and a take that began without a count-in took it.
    /// With "record the count-in into the take" on, every take starts with a
    /// count-in length of zero, so every take after the first would have been
    /// stamped from the first one's downbeat.
    #[test]
    fn a_stale_downbeat_cannot_time_stamp_the_next_take() {
        let dir = std::env::temp_dir().join(format!("tangent-stale-arm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();

        // A take that WAS armed from its own count-in's downbeat.
        s.toggle(&dir, Some("first"), 3, ExportSpec::default());
        let downbeat = s.timebase.now();
        s.arm_at(downbeat);
        s.count_in_from = Some(Instant::now() - Duration::from_secs(60));
        s.tick(&dir, Some("first"));
        assert_eq!(s.state(), RecordState::Rolling);
        assert_eq!(s.t0, downbeat, "the armed instant is what a take starts at");
        s.stop();

        // The offer is not renewed, and the next take must not inherit it.
        let before = s.timebase.now();
        s.toggle(&dir, Some("second"), 0, ExportSpec::default());
        assert!(
            s.t0 >= before,
            "the second take was stamped from the first take's downbeat"
        );
        s.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A take that joins the arrangement's count-in counts from when THAT
    /// count began**, so both recordings start on its downbeat. Counted from
    /// the press, the take began a bar or so late - or, as the first draft of
    /// the join did, at the press itself, with the rest of the other count in
    /// its file.
    #[test]
    fn a_joined_count_in_is_counted_from_when_it_began() {
        let dir = std::env::temp_dir().join(format!("tangent-joined-count-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        // Idle: nothing to rewind.
        s.count_in_began_at(Instant::now() - Duration::from_secs(60));
        assert_eq!(s.state(), RecordState::Idle);

        // A four-beat count pressed now is still counting a moment later...
        s.toggle(&dir, Some("joined"), 4, ExportSpec::default());
        s.tick(&dir, Some("joined"));
        assert!(matches!(s.state(), RecordState::CountIn { .. }));
        // ...but joined to one that began a minute ago, it is over.
        s.count_in_began_at(Instant::now() - Duration::from_secs(60));
        s.tick(&dir, Some("joined"));
        assert_eq!(s.state(), RecordState::Rolling, "the joined count was counted from the press");
        s.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The head and the transport's state are the ones the PRESS decided**,
    /// and they reach `take.json`. The head used to be recomputed every frame
    /// from the settings, so a take that skipped its count (the song already
    /// playing) was written with a bar of head it did not have.
    #[test]
    fn the_press_decides_the_head_and_the_manifest_says_whether_the_song_rolled() {
        let dir = std::env::temp_dir().join(format!("tangent-take-head-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        // What the per-frame push would say from the settings alone...
        s.set_take_facts(83.0, true, 2.0, 0, 0);
        // ...and what the press actually did.
        s.set_take_head(0.0);
        s.toggle(&dir, Some("head"), 0, ExportSpec::default());
        s.stop();
        let folder = s.last_summary().expect("a summary").folder.clone();
        let json = std::fs::read_to_string(dir.join(&folder).join("take.json")).expect("take.json");
        assert!(json.contains("\"head_seconds\": 0"), "the settings' head reached the manifest: {json}");
        assert!(json.contains("\"timeline_start_seconds\": 83"), "{json}");
        assert!(json.contains("\"timeline_rolling\": true"), "{json}");

        // Over a stopped song the playhead places nothing, and says so.
        s.set_take_facts(12.0, false, 0.0, 0, 0);
        s.toggle(&dir, Some("still"), 0, ExportSpec::default());
        s.stop();
        let folder = s.last_summary().expect("a summary").folder.clone();
        let json = std::fs::read_to_string(dir.join(&folder).join("take.json")).expect("take.json");
        assert!(json.contains("\"timeline_rolling\": false"), "{json}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A take with its count in the file says so when the song started on
    /// that count's downbeat.** It writes from the press, over a stopped
    /// song, so `begin` latched a transport standing still - and a Play
    /// pressed during the count started the song on the downbeat,
    /// `head_seconds` into the file, with `timeline_rolling` still saying
    /// false and the manifest's own doc saying the fact was not carried.
    /// The song's start amends the placement: rolling, from where the song
    /// started (a locate during the count moves it), the head kept.
    #[test]
    fn a_song_started_on_the_downbeat_of_a_count_in_the_file_places_the_take() {
        let dir = std::env::temp_dir().join(format!("tangent-take-head-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        let manifest = |s: &Session| {
            let folder = s.last_summary().expect("a summary").folder.clone();
            std::fs::read_to_string(dir.join(&folder).join("take.json")).expect("take.json")
        };
        // The press: two seconds of count into the file, the song parked at
        // 12 s; a locate during the count put it at 20 s; then the downbeat.
        s.set_take_facts(12.0, false, 2.0, 0, 0);
        s.toggle(&dir, Some("in-file"), 0, ExportSpec::default());
        s.song_started_at_head(20.0);
        s.stop();
        let json = manifest(&s);
        assert!(json.contains("\"timeline_rolling\": true"), "the song's start on the downbeat is lost: {json}");
        assert!(json.contains("\"timeline_start_seconds\": 20"), "not placed where the song started: {json}");
        assert!(json.contains("\"head_seconds\": 2"), "the head went with it: {json}");
        // A take whose song nobody started on its downbeat stays still.
        s.set_take_facts(12.0, false, 2.0, 0, 0);
        s.toggle(&dir, Some("still"), 0, ExportSpec::default());
        s.stop();
        let json = manifest(&s);
        assert!(json.contains("\"timeline_rolling\": false"), "{json}");
        assert!(json.contains("\"timeline_start_seconds\": 12"), "{json}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A press that moves the transport as it begins its take places the
    /// take where it moved it.** The realtime export locates to its span's
    /// head and rolls after the frame's facts were pushed, so its manifest
    /// kept the parked playhead, a stopped transport and the last cassette
    /// press's head.
    #[test]
    fn a_press_that_moves_the_transport_places_its_take_where_it_moved_it() {
        let dir = std::env::temp_dir().join(format!("tangent-take-place-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        // What the frame's push said: parked at 12 s, stopped, a 2 s head
        // left over from the last take's count.
        s.set_take_facts(12.0, false, 2.0, 0, 0);
        // What the export did before it began its take.
        s.set_take_head(0.0);
        s.set_take_place(30.0, true);
        s.toggle(&dir, Some("bounce"), 0, ExportSpec::default());
        s.stop();
        let folder = s.last_summary().expect("a summary").folder.clone();
        let json = std::fs::read_to_string(dir.join(&folder).join("take.json")).expect("take.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(json.contains("\"timeline_start_seconds\": 30"), "{json}");
        assert!(json.contains("\"timeline_rolling\": true"), "{json}");
        assert!(json.contains("\"head_seconds\": 0"), "{json}");
    }

    /// **A downbeat that is not this take's count-in's is never its T0.**
    ///
    /// The engine has one count-in, and two things now land a downbeat on a
    /// session that is not counting in: the arrangement's red button (a take
    /// can run beside an arrangement record), and a take whose count goes
    /// INTO the file, which is already writing when its own downbeat sounds.
    /// Either instant used to be kept and consumed by the NEXT take's
    /// `begin`, stamping it from a downbeat minutes old.
    #[test]
    fn a_downbeat_outside_a_count_in_is_not_kept_for_the_next_take() {
        let dir = std::env::temp_dir().join(format!("tangent-foreign-arm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();

        // Idle: the arrangement counted in and started its record.
        let early = s.timebase.now();
        s.arm_at(early);
        // Writing: this take's count is in the file, and its go lands now.
        s.toggle(&dir, Some("counted-in-the-file"), 0, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Rolling);
        s.arm_at(s.timebase.now());
        assert!(
            s.arm_override.is_none(),
            "a downbeat was kept while the take was already writing"
        );
        s.stop();

        let before = s.timebase.now();
        s.toggle(&dir, Some("next"), 0, ExportSpec::default());
        assert!(
            s.t0 >= before,
            "the next take was stamped from a downbeat that was not its own"
        );
        s.stop();

        // **A count-in cancelled after its downbeat was offered.** The offer
        // was legitimate - the session WAS counting in - and it is the fresh
        // press that has to let go of it, not the guard.
        s.toggle(&dir, Some("cancelled"), 4, ExportSpec::default());
        s.arm_at(s.timebase.now());
        s.toggle(&dir, Some("cancelled"), 4, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Idle, "the second press cancels the count");
        let before = s.timebase.now();
        s.toggle(&dir, Some("after-a-cancel"), 0, ExportSpec::default());
        assert!(
            s.t0 >= before,
            "a take was stamped from the downbeat of a count-in that was cancelled"
        );
        s.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The countdown has to actually count. A `tick` that never reaches zero is
    /// a record button that does nothing, and it would pass any test that only
    /// checked the state right after pressing it.
    #[test]
    fn a_count_in_that_elapses_starts_the_take() {
        let dir = std::env::temp_dir().join(format!("tangent-session-test-elapse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        s.toggle(&dir, None, 0, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Rolling);
        s.stop();

        // And through the countdown path, forced to expire.
        s.toggle(&dir, None, 3, ExportSpec::default());
        s.count_in_from = Some(Instant::now() - Duration::from_secs(60));
        assert!(s.tick(&dir, None), "an expiring count-in is a change");
        assert_eq!(s.state(), RecordState::Rolling);
        s.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two takes in a row must not collide, because "type a name once and press
    /// record five times" is the workflow the naming scheme exists to support.
    #[test]
    fn five_takes_with_the_same_name_make_five_folders() {
        let dir = std::env::temp_dir().join(format!("tangent-session-test-five-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = session();
        let mut names = std::collections::HashSet::new();
        for _ in 0..5 {
            s.toggle(&dir, Some("nocturne"), 0, ExportSpec::default());
            s.stop();
            let summary = s.last_summary().expect("summary");
            assert!(summary.problem.is_none(), "{:?}", summary.problem);
            names.insert(summary.folder.clone());
        }
        assert_eq!(names.len(), 5, "a take overwrote another: {names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A destination that cannot be written to has to say so rather than
    /// silently returning to Idle, which reads as "the button is broken".
    #[test]
    fn an_unusable_output_folder_is_reported_and_not_swallowed() {
        let mut s = session();
        // A path under a regular FILE, which cannot be a directory.
        let file = std::env::temp_dir().join(format!("tangent-session-test-file-{}", std::process::id()));
        std::fs::write(&file, b"not a directory").expect("write");
        let root = file.join("takes");
        s.toggle(&root, None, 0, ExportSpec::default());
        assert_eq!(s.state(), RecordState::Idle);
        let summary = s.last_summary().expect("a failure is still a summary");
        assert!(
            summary.problem.is_some(),
            "a take that could not start must say why"
        );
        assert!(!summary.message().is_empty());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn stopping_when_nothing_is_running_does_nothing() {
        let mut s = session();
        s.stop();
        assert_eq!(s.state(), RecordState::Idle);
        assert!(s.last_summary().is_none());
    }

    /// The summary is the only thing most users read, so every branch of it has
    /// to be a sentence rather than a debug print.
    #[test]
    fn a_summary_reads_as_a_sentence_in_every_state() {
        // A builder rather than `..base`: `Summary` owns two `String`s and a
        // struct-update expression moves them, so the second variant would not
        // compile against the first.
        let make = |clipped, silent, problem: Option<&str>, note: Option<&str>| Summary {
            folder: "nocturne-2026-08-16-141203".into(),
            seconds: 252.0,
            wrote_audio: true,
            wrote_midi: true,
            clipped,
            silent,
            problem: problem.map(str::to_owned),
            note: note.map(str::to_owned),
        };
        assert_eq!(
            make(false, false, None, None).message(),
            "Recorded 4:12 of audio + MIDI to nocturne-2026-08-16-141203"
        );
        assert!(make(true, false, None, None).message().contains("clipped"));
        let silent = make(true, true, None, None).message();
        assert!(
            silent.contains("silent") && !silent.contains("clipped"),
            "silence is the worse news and must not be buried under the clip note"
        );
        // A take that failed BEFORE a folder existed reports only the problem.
        let never_started = Summary {
            folder: String::new(),
            seconds: 0.0,
            wrote_audio: false,
            wrote_midi: false,
            clipped: false,
            silent: false,
            problem: Some("the disk is full".into()),
            note: None,
        };
        assert_eq!(
            never_started.message(),
            "the disk is full",
            "a take that did not happen must not also claim to have recorded 4:12"
        );
        // But a take that failed PART WAY has files on disk, and the folder
        // name is the one thing the user needs in order to find them. A disk
        // that filled at 6:00 of a 10:00 take leaves six good minutes; a
        // message of "No space left on device" alone sends the user looking
        // for a take they think was lost.
        let partial = make(false, false, Some("the disk is full"), None).message();
        assert!(
            partial.starts_with("the disk is full") && partial.contains("nocturne-"),
            "{partial}"
        );
        // A note is an addition, not a replacement: the folder name is the one
        // thing the user needs from this line and it must survive every warning.
        let noted = make(false, false, None, Some("48 frames were lost")).message();
        assert!(
            noted.contains("nocturne-2026-08-16-141203") && noted.contains("48 frames were lost"),
            "{noted}"
        );
    }

    /// The estimate is shown before the first take, when the take root does
    /// not exist yet — so a function that only answered for existing paths
    /// would return nothing at exactly the moment it is wanted.
    #[test]
    fn free_space_is_reported_for_a_folder_that_does_not_exist_yet() {
        let root = std::env::temp_dir().join("tangent-not-created/deeper/still");
        let bytes = available_bytes(&root).expect("the temp volume has a size");
        assert!(
            bytes > 0,
            "a writable volume with zero bytes free is not one"
        );
        assert!(
            available_bytes(&std::env::temp_dir()).is_some(),
            "and an existing folder answers too"
        );
    }

    /// **The pedal that went down before Record was pressed must survive into
    /// the take**, because that is the entire reason the MIDI tap is always on.
    ///
    /// `MidiTake::build` writes its tick-0 state restatement from
    /// `filter(|e| e.t < t0)`. Pruning to T0 — which the first version did, in
    /// both `begin` and `pump_midi` — makes that set empty on every take, so
    /// the `.mid` never restates the sustain pedal or the program change and
    /// plays back dry. The bug was locked in by the earlier version of THIS
    /// test, which asserted the pre-T0 event was correctly dropped.
    #[test]
    fn the_pedal_pressed_before_record_survives_into_the_take() {
        let mut s = session();
        // A pedal-down a second before the take, and a note inside it.
        let pedal_at = 5_000_000_000 - 1_000_000_000;
        s.midi.push(Captured::new(pedal_at, [0xB0, 64, 127]));
        s.state = RecordState::Rolling;
        s.t0 = 5_000_000_000;
        s.midi.push(Captured::new(6_000_000_000, [0x90, 60, 90]));
        s.pump_midi(|_| {});
        assert_eq!(
            s.midi.len(),
            2,
            "the pre-T0 pedal must still be there for the tick-0 snapshot"
        );
    }

    /// **An assigned knob is no part of the performance, and is still heard**
    /// by the one listener that moves the control. What puts the wheel back is
    /// the other way round.
    ///
    /// Bites: with `whose` not looked at, the take held four messages and not three.
    #[test]
    fn a_withheld_message_reaches_the_listener_and_not_the_take() {
        use crate::midi_gate::For;
        let mut s = session();
        let tap = Arc::clone(&s.tap);
        tap.push(2, 10, &[0x90, 60, 90]);
        tap.keep(2, 15, &[0xE0, 0, 64], For::Players);
        tap.keep(2, 20, &[0xB0, 21, 5], For::Controls);
        tap.push(1, 30, &[0x80, 60, 0]);
        let mut heard = Vec::new();
        s.pump_midi(|m| heard.push((m.src, m.bytes.clone(), m.whose)));
        assert_eq!(
            heard,
            [
                (2, vec![0x90, 60, 90], For::Everybody),
                (2, vec![0xE0, 0, 64], For::Players),
                (2, vec![0xB0, 21, 5], For::Controls),
                (1, vec![0x80, 60, 0], For::Everybody)
            ],
            "each once, in the order they came"
        );
        assert_eq!(s.midi.len(), 3, "the take holds a controller that is assigned, or lost a note");
    }

    /// **What lay in the tap for a while says so**, by when the port had it
    /// and not by the device's own stamp, which says nothing between two
    /// devices.
    ///
    /// Bites: with `waited` never set, a button pressed while a file panel was
    /// up was as good as one pressed now.
    #[test]
    fn a_message_that_waited_for_a_frame_says_so() {
        use crate::midi_gate::For;
        let mut s = session();
        let tap = Arc::clone(&s.tap);
        std::thread::sleep(Duration::from_millis(5));
        let now = Instant::now();
        for (ago, stamp) in [(30_000, 1), (1_500, 2), (300, 3), (0, 4)] {
            let arrived = now.checked_sub(Duration::from_millis(ago)).unwrap_or(now);
            tap.keep_since(arrived, 0, stamp, &[0x90, 60, 90], For::Controls);
        }
        let mut waited = Vec::new();
        s.pump_midi(|m| waited.push(m.waited));
        assert_eq!(waited, [true, true, false, false]);
    }

    /// **A button pressed in the frame a take ends is not lost.** Stop drains
    /// the tap for the take's last notes, in the middle of a frame.
    ///
    /// Bites: with what the stop drained let go of, the next frame heard one of three.
    #[test]
    fn what_the_end_of_a_take_drains_is_heard_by_the_next_frame_once() {
        let mut s = session();
        let tap = Arc::clone(&s.tap);
        s.state = RecordState::Rolling;
        tap.keep(2, 10, &[0xB0, 21, 127], crate::midi_gate::For::Controls);
        tap.push(2, 20, &[0x80, 60, 0]);
        s.stop();
        tap.keep(2, 30, &[0xB0, 21, 0], crate::midi_gate::For::Controls);
        let mut heard = Vec::new();
        s.pump_midi(|m| heard.push(m.bytes.clone()));
        assert_eq!(heard, [vec![0xB0, 21, 127], vec![0x80, 60, 0], vec![0xB0, 21, 0]]);
        s.pump_midi(|m| panic!("{:x?} was heard twice", m.bytes));
        assert_eq!(s.midi.len(), 1, "the take has the note's end once");
    }

    /// The window is bounded, though — an always-on tap that never forgot
    /// anything would grow for as long as the app is open.
    #[test]
    fn midi_history_older_than_the_window_is_still_dropped() {
        let mut s = session();
        s.state = RecordState::Rolling;
        s.t0 = MIDI_HISTORY_NS * 3;
        // Two minutes before T0, against a one-minute window.
        s.midi
            .push(Captured::new(s.t0 - MIDI_HISTORY_NS * 2, [0xB0, 64, 127]));
        // And one second before it, which is inside the window.
        s.midi
            .push(Captured::new(s.t0 - 1_000_000_000, [0xB0, 64, 127]));
        s.pump_midi(|_| {});
        assert_eq!(
            s.midi.len(),
            1,
            "the window is bounded behind T0, not unbounded"
        );
    }
}

// ───────────────────────────────────────────────────────────────────────────
// A take with no input device
// ───────────────────────────────────────────────────────────────────────────

/// The instrument recorded on its OWN clock, with no audio input open.
///
/// **Why this exists.** The writer above is driven by an input device's marks,
/// so a take needed one even when the only thing being recorded was a hosted
/// instrument — the microphone was there purely to supply a clock. That is
/// backwards: somebody who has loaded a piano and chosen "None" as their input
/// wants the piano in the file, and being told "record MIDI only" is being told
/// the app cannot do the obvious thing.
///
/// **Why it is simpler than the input path, rather than a copy of it.** Captured
/// audio can be LOST — the device produces frames whether or not anyone is
/// reading, so a dropout is real and has to become padded silence at exactly
/// the right place, which is what [`FrameCursor`] and [`WritePlan`] are for.
/// Rendered audio cannot be lost that way. The engine's callback produces every
/// frame of it, in order, and the only way to lose one is to let the ring
/// overflow — which is a fault to report, not a hole to pad. So there is no
/// cursor here, no plan, and no padding: drain the ring, write what it gave.
///
/// The clock is the output device's, measured the same way the input's is: a
/// [`RateFit`] over (frames written, timebase instant) pairs. It is a real
/// measurement of a real crystal, not the nominal rate.
struct PluginAudio {
    channels: u16,
    sample_rate: u32,
    cmds: mpsc::Sender<Cmd>,
    reports: mpsc::Receiver<AudioReport>,
    meters: Arc<Mutex<AudioMeters>>,
    running: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl PluginAudio {
    /// Take ownership of the tap and start a writer thread around it.
    fn start(
        tap: crate::instrument::RecorderTap,
        timebase: Timebase,
        tap_home: mpsc::Sender<Box<crate::instrument::RecorderTap>>,
    ) -> Self {
        let channels = tap.channels().max(1);
        let sample_rate = tap.sample_rate().max(1);
        let meters = Arc::new(Mutex::new(AudioMeters::new(channels)));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (report_tx, report_rx) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let alive = Arc::clone(&running);
        let meters_for_thread = Arc::clone(&meters);

        let thread =
            background::spawn("tangent-instrument-writer", Class::UserInitiated, move || {
                let mut w = PluginWriter {
                    tap: Some(tap),
                    timebase,
                    tracker: LevelTracker::new(channels, f64::from(sample_rate)),
                    meters: meters_for_thread,
                    wav: None,
                    buf: Vec::with_capacity(channels * 4096),
                    frames: 0,
                    fit: RateFit::new(),
                    first_frame_ns: None,
                    dropped_at_arm: 0,
                    error: None,
                    audio_tx: None,
                    channels: channels as u16,
                    sample_rate,
                    tap_lost_at: None,
                };
                while alive.load(Ordering::Relaxed) {
                    match cmd_rx.try_recv() {
                        Ok(Cmd::Start(args)) => w.begin(*args),
                        Ok(Cmd::Stop) => {
                            let report = w.finish();
                            w.audio_tx = None;
                            let _ = report_tx.send(report);
                        }
                        // The tap can be replaced — a plugin swap does not
                        // rebuild the engine, but losing the engine does.
                        Ok(Cmd::Plugin(t)) => w.tap = t.map(|t| *t),
                        // Meaningless here: with no input there is only one
                        // thing this can be recording.
                        // Meaningful here for exactly the same reason it is
                        // meaningful on the input writer: this thread's `pump`
                        // republishes its own latch every cycle, so clearing
                        // the shared meters alone would be undone in 4 ms.
                        Ok(Cmd::ClearClip) => w.tracker.clear_clip(),
                        // The instrument-only writer has no input to choose:
                        // it exists precisely because there is no device.
                        Ok(Cmd::Picks(_)) => {}
                        Ok(Cmd::Quit) | Err(mpsc::TryRecvError::Disconnected) => break,
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    w.pump();
                    std::thread::sleep(POLL);
                }
                // A take still open when the app quits is finished rather than
                // abandoned, exactly as the input writer does it.
                if w.wav.is_some() {
                    let _ = w.finish();
                }
                // And the same last look at the queue. This is the writer the
                // rebuild race actually ran through: `close_input` parks the
                // old tap HERE, the new engine's tap is queued HERE, and
                // `open_input` drops this thread a moment later.
                adopt_queued_taps(&cmd_rx, &mut w.tap);
                // Same hand-back as the input writer's: the tap outlives the
                // thread that was holding it.
                if let Some(t) = w.tap.take() {
                    let _ = tap_home.send(Box::new(t));
                }
            })
            .ok();

        Self {
            channels: channels as u16,
            sample_rate,
            cmds: cmd_tx,
            reports: report_rx,
            meters,
            running,
            thread,
        }
    }

    fn spec(&self) -> WavSpec {
        WavSpec {
            sample_rate: self.sample_rate,
            channels: self.channels,
            format: TAKE_FORMAT,
        }
    }
}

impl Drop for PluginAudio {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = self.cmds.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The writer thread's state, for a take with no input device.
struct PluginWriter {
    tap: Option<crate::instrument::RecorderTap>,
    timebase: Timebase,
    tracker: LevelTracker,
    meters: Arc<Mutex<AudioMeters>>,
    wav: Option<WavWriter>,
    buf: Vec<f32>,
    frames: u64,
    fit: RateFit,
    first_frame_ns: Option<Nanos>,
    dropped_at_arm: u64,
    error: Option<String>,
    audio_tx: Option<mpsc::Sender<AudioChunk>>,
    channels: u16,
    sample_rate: u32,
    /// **The file frame where the engine was found gone, mid-take** - see
    /// [`tap_lost_problem`]. Set by `pump`, reported at `finish`, cleared at
    /// `begin`.
    tap_lost_at: Option<u64>,
}

impl PluginWriter {
    fn begin(&mut self, args: StartArgs) {
        // Arm FIRST. The ring has been filling since the engine started —
        // right through the five-second plugin warm-up — so it holds audio from
        // before anybody played anything. Arming discards that AND resets the
        // loss counter, so the take begins with the note being played now.
        if let Some(tap) = self.tap.as_mut() {
            tap.arm();
        }
        self.dropped_at_arm = self.tap.as_ref().map_or(0, |t| t.dropped());
        self.tracker.arm();
        self.frames = 0;
        self.fit = RateFit::new();
        self.first_frame_ns = None;
        self.error = None;
        self.tap_lost_at = None;
        self.audio_tx = args.audio_tx;
        match WavWriter::create(&args.path, args.spec, &args.bext) {
            Ok(w) => self.wav = Some(w),
            Err(e) => self.error = Some(format!("could not create the audio file: {e}")),
        }
        if let Some(p) = tap_problem(self.tap.as_ref()) {
            log::error!("take: {p}");
            self.error.get_or_insert_with(|| p.to_owned());
        }
    }

    /// Drain the ring; write what came out if a take is running.
    ///
    /// **Drained either way**, which is the same rule the input path learned
    /// the hard way: a ring nobody reads fills up, and every frame it then
    /// refuses is counted as a loss forever after.
    fn pump(&mut self) {
        let Some(tap) = self.tap.as_mut() else {
            return;
        };
        // Asked BEFORE the drain, as `Writer::mix_plugin` does: abandoned
        // before it, the drain below takes the engine's last frames.
        let live = tap.is_live();
        self.buf.clear();
        tap.drain(&mut self.buf);
        if !self.buf.is_empty() {
            self.tracker.absorb(&self.buf);
            if self.wav.is_some() {
                // The instant the FIRST frame of the file happened. Read here
                // rather than at Start, because Start is when the button was
                // pressed and this is when audio actually began.
                if self.first_frame_ns.is_none() {
                    self.first_frame_ns = Some(self.timebase.now());
                }
                let frames = (self.buf.len() / usize::from(self.channels).max(1)) as u64;
                let first_frame = self.frames;
                // Taken out and put back so `write_samples` can borrow `self`
                // mutably while the samples are read.
                let block = std::mem::take(&mut self.buf);
                self.write_samples(&block, first_frame);
                self.buf = block;
                self.frames += frames;
                // One point per poll, which is 250 a second — the same order
                // the input's fit gets, and enough to measure a crystal.
                self.fit.push(self.frames, self.timebase.now());
            }
        }
        // **The engine has gone, and its last frame is in the file now.**
        // Nothing more will come: the file ends here.
        if !live && self.wav.is_some() && self.tap_lost_at.is_none() {
            self.tap_lost_at = Some(self.frames);
        }
        if let Ok(mut m) = self.meters.lock() {
            self.tracker.publish(&mut m);
        }
    }

    fn write_samples(&mut self, samples: &[f32], first_frame: u64) {
        let Some(wav) = self.wav.as_mut() else {
            return;
        };
        if let Err(e) = wav.write_interleaved(samples) {
            if self.error.is_none() {
                self.error = Some(format!("could not write the audio file: {e}"));
            }
        }
        // Same funnel, same guarantee as the input path: what the file gets,
        // the video gets, at the index the file wrote it at.
        if let Some(tx) = self.audio_tx.as_ref() {
            let _ = tx.send(AudioChunk {
                first_frame,
                samples: samples.to_vec(),
            });
        }
    }

    fn finish(&mut self) -> AudioReport {
        // One last pass, so the frames the engine rendered between the user
        // pressing Stop and this thread noticing are in the file.
        self.pump();
        if let Some(w) = self.wav.take() {
            if let Err(e) = w.finish() {
                if self.error.is_none() {
                    self.error = Some(format!("could not finish the audio file: {e}"));
                }
            }
        }
        // **The engine went half way**, and the file ends where it did. A tap
        // dead from the start has said so already (`tap_problem`).
        if let Some(at) = self.tap_lost_at.take() {
            if self.error.is_none() {
                let p = tap_lost_problem(at as f64 / f64::from(self.sample_rate.max(1)), false);
                log::error!("take: {p}");
                self.error = Some(p);
            }
        }
        let (clipped_samples, take_peak) = match self.meters.lock() {
            Ok(m) => (m.clipped_samples, m.loudest_take_peak()),
            Err(_) => (0, 0.0),
        };
        // **Read the fit BEFORE it is moved.** Struct fields evaluate in the
        // order they are written, and the `fit:` line below replaces
        // `self.fit` with a fresh one — so the `source` lines under it used
        // to read the EMPTY fit, and every plugin-only take's manifest swore
        // the clock was never measured (`observations: 0`) while
        // `audio.true_rate` in the same file said otherwise. A diagnostic lie
        // in the one file that exists to explain bad takes.
        let fitted_rate = self.fit.true_rate();
        let observations = self.fit.observations();
        AudioReport {
            frames: self.frames,
            sample_rate: self.sample_rate,
            fit: std::mem::replace(&mut self.fit, RateFit::new()),
            // There is no such thing here: every frame carries its position by
            // construction, because this thread counts them as it writes them.
            unstamped: 0,
            // ONLY ring overflow. Rendered audio has no dropouts — the engine
            // produces every frame of it — so a non-zero number here means the
            // ring filled, which is a fault worth reporting and not a hole that
            // padding could have hidden.
            frames_dropped: self
                .tap
                .as_ref()
                .map_or(0, |t| t.dropped().saturating_sub(self.dropped_at_arm)),
            clipped_samples,
            take_peak,
            channels: self.channels,
            first_frame_ns: self.first_frame_ns,
            running: self.tap.is_some(),
            source: take::SourceReport {
                name: "instrument".to_owned(),
                anchor_ns: self.first_frame_ns,
                fitted_rate,
                latency_ns: 0,
                latency_source: take::LatencySource::AssumedZero,
                observations,
                jitter_ns: None,
            },
            // The engine's own measurement, carried by the tap because the tap
            // and the engine share one `Shared`. Read here rather than at Start
            // because it is stored by every callback and Start is before the
            // first one.
            output_delay_ns: self.tap.as_ref().and_then(|t| t.output_delay_ns()),
            output_block_frames: self.tap.as_ref().and_then(|t| t.output_block_frames()),
            output_ring_frames: self.tap.as_ref().and_then(|t| t.output_ring_frames()),
            // No capture device on this path at all, which is a stronger
            // statement than "nobody measured it" and is why both are None
            // rather than plumbed from somewhere plausible.
            input_block_frames: None,
            input_ring_frames: None,
            error: self.error.take(),
        }
    }
}
