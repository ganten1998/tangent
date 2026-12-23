//! Where notes come from, when the app is the one choosing.
//!
//! The desktop app opens a MIDI device itself: it enumerates ports, picks one
//! at startup, and lets the user switch with a dialog. Whether a host may do
//! that at all is what `Caps::midi_ports` says.
//!
//! So the app holds an `Option<Box<dyn MidiPorts>>`: `Some` on the desktop,
//! `None` in a test that hands none over. A trait rather than a `cfg`, because
//! the alternative is `midir` in the shared crate, and the whole point of
//! `tangent-ui`'s dependency list is that `midir` cannot be reached from here
//! at all.
//!
//! Note what is NOT behind this trait: the `mpsc` channel the events arrive
//! on. That is `std` and host-agnostic: `midir`'s callback thread sends into
//! it and the app drains it on the next frame.

/// One clip's picture, made by the host after decoding.
///
/// **The wave is MIN/MAX pairs, and it covers a SPAN rather than the whole
/// clip.**
///
/// Pairs because a waveform drawn as one number per column is a bar chart:
/// audio is not symmetric about zero and the shape people read is the
/// outline of both sides. A span because the resolution has to follow the
/// zoom — a picture computed once at import is sharp at one zoom and blocky
/// at every other, and computing the whole of a five-minute clip at
/// screen resolution every time the view moves is a pass over fourteen
/// million frames for the part of it nobody can see.
///
/// So the host draws only what is on screen, at the pixels it occupies, and
/// says which seconds it drew.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipInfo {
    pub id: u64,
    /// `[min, max, min, max, …]`, each in −1..=1. May be empty.
    pub wave: Vec<f32>,
    /// The whole FILE's length, which is what a trim is measured against.
    pub file_s: f64,
    /// The first second `wave` covers, in the clip's own drawn timeline.
    pub wave_from_s: f64,
    /// How many seconds it covers. Zero means there is no picture.
    pub wave_span_s: f64,
    /// **The file's picture at every zoom** — a min/max pyramid the host
    /// builds once per decode (see [`crate::peaks::Peaks`]) and shares for
    /// the life of the file. `None` until the file is decoded, or for a file
    /// that would not decode. A painter that has this needs nothing above:
    /// it reads any window at draw time, so the view never waits on the host
    /// and the host never re-walks samples for a zoom. The `wave*` fields
    /// are the older, host-drawn picture and stay until every reader has
    /// moved over.
    pub peaks: Option<std::sync::Arc<crate::peaks::Peaks>>,
}

use crate::midi_event::MidiEvent;
use std::sync::mpsc;

/// A device the user can pick from a list.
///
/// Two fields and the distinction between them is the whole point. `uid` is
/// what gets written to the settings file; `name` is what gets drawn. Storing
/// the name would break for two identical webcams — which is not a hypothetical,
/// it is what happens the moment somebody adds a second camera for a side angle
/// — and again when the OS language changes and "Built-in Microphone" comes
/// How far an export has got, and what it has heard so far.
///
/// **The waveform is the point.** A percentage says a render is moving; a
/// waveform says what it is rendering, which is the difference between
/// waiting and watching. Buckets are (min, max) pairs in -1..1, one per
/// column of the drawn wave, filled left to right as the render walks the
/// timeline - so the picture grows the way REAPER's does.
#[derive(Debug, Clone, Default)]
pub struct ExportProgress {
    /// 0..=1, and 1 from the END on: how long what rings on after it is
    /// nobody knows until it is over.
    pub fraction: f32,
    /// **Seconds of tail so far**, once the render is past its END: the
    /// reverbs and echoes ringing out to digital silence. The line says these
    /// in place of a percentage that would stand at a hundred while the wave
    /// is still being drawn.
    pub tail_s: Option<f64>,
    /// What is happening, in words: rendering, encoding, writing.
    pub label: String,
    pub peaks: Vec<(f32, f32)>,
    /// **One named wave per file a stems pass writes**, in desk order, each
    /// filled the same way as `peaks` from its own lane. Empty for a
    /// single-file export, which draws `peaks` alone exactly as it always
    /// has; when it is not empty the window draws THESE and not `peaks`, and
    /// a pass that also writes the master mix says so with a row of its own
    /// at the head of the list. The owner: "we need to show all waveforms
    /// being drawn, not just the one".
    pub rows: Vec<ExportRow>,
}

/// One file's wave in the export window: what it is called on the desk, and
/// what it has heard so far. See [`ExportProgress::rows`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExportRow {
    pub name: String,
    /// [`EXPORT_PEAKS`] (min, max) columns, filled as the render walks.
    pub peaks: Vec<(f32, f32)>,
}

/// How many columns an export's waveform is drawn in.
pub const EXPORT_PEAKS: usize = 480;

/// What a project export writes, in which shape, and how fast.
///
/// Assembled by the export dialog, carried whole to the host. FULL SPEED is
/// the default by the owner's word: an offline engine renders the song as
/// fast as the machine goes; realtime is the option for the day a plugin
/// misbehaves offline.
#[derive(Debug, Clone, PartialEq)]

pub struct ProjectExportSpec {
    /// The master mix lands in a file.
    pub master: bool,
    /// Every used lane lands in a stems folder.
    pub stems: bool,
    /// Sample rate of the rendered files (offline). A realtime pass runs at
    /// the interface's rate whatever this says.
    pub rate: u32,
    /// Fold to one channel.
    pub mono: bool,
    /// Where the files land. Empty = the project's own export folder.
    pub dir: String,
    /// The file stem — "mix" makes mix.wav / mix.mp3.
    pub name: String,
    /// The formats: a primary, and an optional second copy.
    pub primary: ExportFormat,
    pub secondary: Option<ExportFormat>,
    /// A realtime pass through the live engine instead of the offline one.
    pub realtime: bool,
    /// The span to render, in song seconds. `None` is the whole project.
    pub span: Option<(f64, f64)>,
    /// The WAV word size.
    pub depth: ExportDepth,
    /// Show the folder when the render finishes. A long export is a thing
    /// somebody walks away from, and the first thing they want on returning
    /// is the file — not the app that made it.
    pub open_when_done: bool,
    /// **APPENDED — take the stems DRY: every strip's own inserts left out
    /// of its file.**
    ///
    /// Read only when `stems` is on, and the dialog cannot set it without
    /// `stems` (see `set_export_source`, which clears it whenever it clears
    /// `stems`) — so the fourth combination of the two bools is unreachable
    /// rather than merely unused, and `an_export_cannot_ask_for_dry_
    /// stems_with_stems_off` holds that end.
    ///
    /// **False is PROCESSED; the dialog arrives on DRY.** Moving SOURCE to
    /// stems sets this (`set_export_source`, the owner's ruling), and a spec
    /// carries dry only with stems on, so false is the default only of a
    /// spec with stems off. Processed is what the tap has always produced for
    /// an instrument, an input, a drum lane and a group - the old single
    /// "Stems" option was never dry for any of those - and what it now
    /// produces for an audio track as well, since a clip finally reaches its
    /// lane's rack: the files sum to the record. Dry is for a re-mix
    /// somewhere else.
    ///
    /// Appended last because the struct is append-only and because, if this
    /// spec is ever written to settings, a missing field must read back
    /// false and mean "processed" — the behaviour every project saved
    /// before today already had.
    pub stems_dry: bool,
    /// **APPENDED - which tracks the export takes.** `None` is everything,
    /// the behaviour every export had before the TRACKS row. `Some` names
    /// the checked tracks by identity, so a reorder between the press and
    /// the render moves nothing: a stems pass writes a file for these alone,
    /// and a mixdown hears these alone (the rest left out of the export's
    /// mix only - the desk's own mutes and solos are never touched, see
    /// `engine_bridge::export_left_out`). Folders are never in it: a folder's
    /// stem would be its children twice over.
    pub tracks: Option<Vec<crate::desk_id::TrackId>>,
    /// **APPENDED - which TIME chip the dialog last ran with**, remembered
    /// with the rest of the spec for the session. `span` is what the host
    /// renders; this is only what the row comes back showing.
    pub time: ExportTime,
}

/// **The TIME row's choice**: the whole song, the time selection (which in
/// this app IS the loop region - `TangentApp::loop_region` reads it), or a
/// START and END typed into the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportTime {
    #[default]
    Whole,
    Selection,
    Custom,
}

/// The subfolder name for a stems pass, from the mode alone.
///
/// A free function as well as the method above because the REALTIME pass
/// does not hold a spec — it is handed the two bools and writes its files
/// as it goes, while the spec only reappears at the finish to say where they
/// are copied. Both ends must produce the same name or the copies are filed
/// under the other mode's folder, so there is exactly one place the name is
/// spelled.
pub fn stems_folder_name(dry: bool) -> &'static str {
    if dry {
        "stems-dry"
    } else {
        "stems"
    }
}

impl ProjectExportSpec {
    /// **What this export writes, in one word for a notification.**
    ///
    /// One function rather than the two inline `match (master, stems)`
    /// arms that used to live in the host — they were three-armed, they
    /// disagreed about their separator ("master and stems" against
    /// "master+stems"), and adding a fourth state to two copies of a match
    /// is how one of them ends up calling a dry export "stems" for ever.
    pub fn source_label(&self) -> &'static str {
        match (self.master, self.stems, self.stems_dry) {
            (_, false, _) => "master",
            (false, true, false) => "stems",
            (false, true, true) => "dry stems",
            (true, true, false) => "master+stems",
            (true, true, true) => "master+dry stems",
        }
    }

    /// **The subfolder a stems pass writes into, named for what is in it.**
    ///
    /// Two exports of one project must not overwrite each other with
    /// different-sounding files of identical names — the collision
    /// `export_out_dir` was written to prevent, one level down. And a year
    /// later the folder itself is the only thing left that says which mode
    /// produced the WAVs inside it.
    pub fn stems_folder(&self) -> &'static str {
        stems_folder_name(self.stems_dry)
    }
}

impl Default for ProjectExportSpec {
    fn default() -> Self {
        Self {
            master: true,
            stems: false,
            rate: 48_000,
            mono: false,
            dir: String::new(),
            name: "mix".to_owned(),
            primary: ExportFormat::Wav,
            secondary: None,
            open_when_done: true,
            realtime: false,
            span: None,
            depth: ExportDepth::Pcm24,
            stems_dry: false,
            tracks: None,
            time: ExportTime::Whole,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Wav,
    Mp3,
}

/// WAV word size. 24-bit PCM is the go-to for mixing and mastering hand-
/// offs; 32-float keeps headroom above 0 dB for stems and heavy bounces;
/// 16-bit exists for CD burns and the platforms that demand it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportDepth {
    Pcm16,
    Pcm24,
    Float32,
}

impl ExportFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Wav => "wav",
            ExportFormat::Mp3 => "mp3",
        }
    }
}

/// back as "Micrófono integrado".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Stable, opaque, platform-supplied. Never shown to the user.
    pub uid: String,
    /// What the user calls it.
    pub name: String,
    /// The one the platform would pick if nobody chose. Marked in the list
    /// rather than auto-selected, so "System Default" stays a visible choice.
    pub default: bool,
}

/// A source of capture devices — cameras, or audio inputs.
///
/// One trait for both because the app does exactly the same three things with
/// each of them: list what is there, open one by uid, ask which is open. The
/// alternative was two traits differing only in their doc comments.
///
pub trait CaptureDevices: Send {
    /// Everything present right now. Re-read each time a picker opens, because
    /// devices are plugged and unplugged while the app runs — and on macOS a
    /// Continuity Camera appears and disappears as the phone comes and goes.
    fn list(&self) -> Vec<DeviceInfo>;

    /// Open this device by uid, closing whatever was open. `Err` carries a
    /// message written for the user.
    ///
    /// An empty uid means "close whatever is open and select nothing", which is
    /// how the None row in the picker is expressed without a second method.
    fn open(&mut self, uid: &str) -> Result<(), String>;

    /// The uid currently open, if any.
    fn current(&self) -> Option<String>;

    /// The display name of the device currently open.
    ///
    /// Separate from `current` because the band needs to *draw* something, and
    /// looking the uid back up through `list()` every frame means enumerating
    /// hardware sixty times a second.
    fn current_name(&self) -> Option<String>;
}

/// What the audio system itself can be asked, for the Setup panel.
///
/// A third port beside [`MidiPorts`] and [`CaptureDevices`], and not a method
/// on either: a system is not a device, and the two questions here are asked
/// once when a panel opens rather than every frame — which is the whole reason
/// they are not on [`crate::recorder::AudioStatus`], the struct the host
/// pushes sixty times a second. `rates` in particular re-enumerates hardware.
pub trait AudioSetup: Send {
    /// Every audio system this build can open, in the backend's own order.
    ///
    /// One on macOS and Windows; two on Linux and FreeBSD, where JACK is
    /// compiled in beside ALSA. (It costs those artifacts no dependency:
    /// libjack is `dlopen`ed on demand. ASIO is the one extra that genuinely
    /// needs a library present when the release is BUILT, which is why it is
    /// still behind a cargo feature.) Listed from the real enumeration either
    /// way, so the panel says what this build has rather than what was hoped.
    fn systems(&self) -> Vec<String>;

    /// **The system the streams are running under NOW**, by name — the
    /// chosen one when it opened, the platform's default otherwise — or
    /// `None` when nothing can say.
    ///
    /// What the panel marks as active. The setting cannot: it is empty on
    /// the platform default, and a panel that marked only what the setting
    /// NAMED showed a fresh install playing through WASAPI with neither
    /// WASAPI nor ASIO lit.
    fn active_system(&self) -> Option<String>;

    /// **Every audio OUTPUT the system named `system` offers** (`None`: the
    /// platform's default), in the backend's own order, empty when they
    /// cannot be reached - or `None` when this host cannot answer for THAT
    /// system yet.
    ///
    /// **Asked by the system, because the list is the CHOSEN system's.**
    /// The host lists through the process-wide system
    /// (`tangent_record::audio::system`), and the desktop moves that a frame
    /// after the setting: a Setup panel asking straight after a SYSTEM press
    /// got the old system's names, and a no-argument question could not say
    /// so. Unanswerable is `None`, never another system's list, so a panel
    /// cannot offer a WASAPI endpoint as an ASIO output - which ASIO cannot
    /// open.
    ///
    /// **Under ASIO it is always answerable**: every registered driver by
    /// name, read from the registry with none loaded, so the list is the
    /// same whether or not a stream holds one, and whether or not the
    /// process is standing in on the platform default after a fallback - the
    /// moment somebody most needs to pick their interface's driver. A driver
    /// listed there with no hardware behind it fails at the open, which
    /// falls back.
    ///
    /// Asked when the panel OPENS, like [`Self::systems`] and
    /// [`Self::rates`], and once a frame only while an open panel waits on a
    /// switch (`Dialog::AudioSetup::outputs_stale`) - so a `None` answer must
    /// cost nothing: no enumeration until the host agrees, after which the
    /// panel stops asking.
    ///
    /// **This exists because ASIO has no default.** cpal's ASIO host
    /// implements `default_output_device` as, verbatim, "ASIO has no concept
    /// of a default device, so just use the first" - the first key under
    /// `HKLM\SOFTWARE\ASIO` that loads. A machine with FL Studio ASIO or
    /// ASIO4ALL registered beside an interface therefore opened the wrapper
    /// and never the interface, with no control anywhere to say otherwise.
    /// Reported by a user whose Komplete Audio 6 MK2 was invisible here while
    /// FL Studio offered it from a dropdown.
    fn outputs(&self, system: Option<&str>) -> Option<Vec<String>>;

    /// The rates the input device now selected will actually open at.
    ///
    /// Empty when nothing is selected or the device cannot be reached, and the
    /// panel then offers only "the device's own" — which is what every build
    /// before this one did unconditionally.
    fn rates(&self) -> Vec<u32>;

    /// How many inputs the selected device has. 0 when nothing is selected.
    fn input_channels(&self) -> u16;

    /// Which inputs of the selected device the microphone picker offers as
    /// rows of their own.
    ///
    /// **A set, not a choice.** `(a, None)` is input `a` on its own; `(a,
    /// Some(b))` is the pair. Any number of them, mono and stereo together —
    /// the piano on 1/2 and a room mic on 6 are two microphones, not two
    /// settings of one, and the picker is where you say which one to record.
    ///
    /// Zero-based, like every index. What the UI prints is one-based, because
    /// that is what is on the front of the interface.
    fn exposed(&self) -> Vec<(u16, Option<u16>)>;

    /// Offer exactly these, and hand back what has to be remembered.
    ///
    /// **The uid grammar stays on the host's side of the firewall.** A choice
    /// is a pair of numbers here and a string there; `tangent-ui` cannot spell
    /// the string and must not learn to — so the return is opaque, stored
    /// verbatim in the settings file and handed straight back at startup,
    /// exactly as the chosen device's own uid already is.
    fn set_exposed(&mut self, picks: Vec<(u16, Option<u16>)>) -> Vec<String>;

    /// **What the monitor is really playing into**, for the device opened
    /// under `device` (`None` being the system default).
    ///
    /// Enumerates hardware, so it is snapshotted when the panel opens and
    /// never pushed per frame — the same rule `rates` follows.
    fn output_path(&self, device: Option<&str>) -> OutputPath;

    /// **The smallest buffer the machine's audio graph will actually serve**,
    /// or `None` where the question does not apply.
    ///
    /// A PipeWire graph runs one period for every client at once, clamped to a
    /// floor set in its configuration. A client asking for less is not refused —
    /// it is quietly given the floor. So the buffer control could ask for 256,
    /// be handed 512, and have nothing true to say about why.
    ///
    /// What it said instead was "another app owns this device", which is the
    /// CoreAudio explanation: on that platform another host holding the
    /// interface really does dictate the size. Here it is the graph, and no
    /// second app need exist. The panel told one user that about their own
    /// machine while nothing else was running, and the number that actually
    /// decided the outcome was one line in a config file the app never
    /// mentioned.
    ///
    /// A plain number, because the firewall means this side cannot ask a graph
    /// anything and should not learn how.
    fn graph_floor_frames(&self) -> Option<u32> {
        None
    }

    /// **Every output the DEVICE SEND can open**, by name, in the host's
    /// order: WASAPI's on Windows WHATEVER the engine's system is (so a
    /// virtual cable is offered while the interface plays through ASIO), the
    /// platform default host's elsewhere. Not [`Self::outputs`], which
    /// follows the engine's system and under ASIO is a list of drivers.
    ///
    /// Asked when the send's dialog OPENS and never per frame, like
    /// [`Self::outputs`]. Empty by default: a host with no send has nothing
    /// to offer, and the dialog says so.
    fn send_outputs(&self) -> Vec<String> {
        Vec::new()
    }
}

/// **What the device send is doing**, pushed by the host every frame for the
/// send's dialog to print. Plain data for the firewall's sake, exactly like
/// [`OutputPath`]: the stream lives in `tangent-record`, which this crate may
/// not see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum DeviceSendStatus {
    /// The setting is off.
    #[default]
    Off,
    /// On, with no device chosen.
    NoDevice,
    /// On, and waiting for the audio engine to start.
    Waiting,
    /// Draining into `device`. The two rates are the engine's and the
    /// device's; when they differ the send converts between them.
    Sending {
        device: String,
        engine_rate: u32,
        device_rate: u32,
    },
    /// On, and no output goes by that name. Tried again when the dialog is
    /// closed or the engine restarts.
    Missing { device: String },
    /// It opened, sent, and stopped: its device went away or the backend
    /// faulted. Off until it is asked again.
    Failed { device: String, reason: String },
    /// It is there and would not open, so nothing was ever sent. Apart
    /// from [`Self::Failed`] because "Stopped sending to" a device that
    /// never started is a status line that lies. Off until asked again.
    Refused { device: String, reason: String },
}

impl DeviceSendStatus {
    /// One line for the dialog. No em dashes: user-visible copy.
    pub fn line(&self) -> String {
        match self {
            DeviceSendStatus::Off => "Off.".to_owned(),
            DeviceSendStatus::NoDevice => "Pick a device to send to.".to_owned(),
            DeviceSendStatus::Waiting => "Waiting for the audio engine to start.".to_owned(),
            DeviceSendStatus::Sending { device, .. } => format!("Sending to {device}."),
            DeviceSendStatus::Missing { device } => {
                format!("{device} is not connected. Plug it in and press Retry.")
            }
            DeviceSendStatus::Failed { device, reason } => format!(
                "Stopped sending to {device}: {}. Press Retry or pick another device.",
                reason.trim_end_matches('.')
            ),
            DeviceSendStatus::Refused { device, reason } => format!(
                "Could not open {device}: {}. Press Retry or pick another device.",
                reason.trim_end_matches('.')
            ),
        }
    }

    /// **The cog's SEND chip**: one short word for what the send is DOING.
    ///
    /// Not the setting. A send that faulted or found its device missing is
    /// off for the session while `device_send_enabled` stays true, so a chip
    /// that read the setting said "on" over a cable carrying silence; the
    /// ReaStream chip it was copied from has no such state. Short words,
    /// because the chip is half a row and fits its text by shrinking it.
    pub fn chip(&self) -> &'static str {
        match self {
            DeviceSendStatus::Off => "To device: off",
            DeviceSendStatus::NoDevice => "To device: none",
            DeviceSendStatus::Waiting => "To device: waiting",
            DeviceSendStatus::Sending { .. } => "To device: on",
            DeviceSendStatus::Missing { .. } => "To device: missing",
            DeviceSendStatus::Failed { .. } => "To device: stopped",
            DeviceSendStatus::Refused { .. } => "To device: failed",
        }
    }

    /// **The rate warning**, when the send is converting rates. A big-ratio
    /// conversion is a lower-quality road than the few-ppm drift trim every
    /// send does anyway, so the user is told how to avoid it.
    pub fn rate_warning(&self) -> Option<String> {
        match self {
            DeviceSendStatus::Sending {
                device,
                engine_rate,
                device_rate,
            } if engine_rate != device_rate => Some(format!(
                "Tangent runs at {engine_rate} Hz and {device} at {device_rate} Hz, so the send \
                 is resampled. Set both to the same rate for the cleanest copy."
            )),
            _ => None,
        }
    }

    /// Whether Retry means anything.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            DeviceSendStatus::Missing { .. }
                | DeviceSendStatus::Failed { .. }
                | DeviceSendStatus::Refused { .. }
        )
    }
}

/// The index of the output whose name a caller asked for: exact first, then the
/// loose substring a human would type. Pure, so it can be tested without a sound
/// card: cpal has no stable device identifier on any backend, `name()` is the
/// only identity method there is (`tangent-record`'s `audio.rs` documents the dig
/// through the backends), so a name and a substring are all a caller has.
///
/// **One rule for three askers**, which is why it lives on this side of the
/// firewall: the host's open (`instrument::resolve_output`), its reprobe
/// (`desktop::OutputReturn`, so the plug it waits for is the device the open
/// would find), and Setup's OUTPUT row, which lights the chip this picks. The
/// row matched exactly on its own, so a saved "Komplete Audio 6" opened the
/// "Komplete Audio 6 MK2" with no chip lit.
pub fn match_output_name(names: &[String], want: &str) -> Option<usize> {
    if let Some(i) = names.iter().position(|n| n == want) {
        return Some(i);
    }
    let lower = want.to_lowercase();
    names.iter().position(|n| n.to_lowercase().contains(&lower))
}

/// **What the OS says about the device the monitor plays into.**
///
/// The panel could always say how many milliseconds the two buffers hold. It
/// could not say the thing that actually costs the time: that the "device" is
/// not hardware, and another application is standing between the mix and the
/// speakers. That gap cost the owner a week of believing the code had
/// regressed, while every measurement the app can take of ITSELF came back
/// clean — because with the device to itself there was nothing to find.
///
/// Plain data on purpose. Asking the OS needs CoreAudio on macOS and will
/// need something else on each other platform, and none of that may cross the
/// firewall into `tangent-ui`; the host fills this in and the panel only
/// prints it, exactly as it already does for device names and rates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputPath {
    /// The device was found and answered. **`false` prints nothing at all** —
    /// a build or a machine that cannot check must not imply the path is
    /// clear.
    pub known: bool,
    /// The device is published by SOFTWARE, not by hardware
    /// (`kAudioDeviceTransportTypeVirtual`). True of every interposer rather
    /// than of one product, which is why the transport is what gets asked
    /// about and not a list of vendor names to keep up to date.
    pub virtualised: bool,
    /// The device is an aggregate. Not a warning — it is how anyone with two
    /// interfaces runs them on one clock — but it is worth naming, because an
    /// aggregate has a drift-correction cost a single device does not.
    pub aggregate: bool,
    /// The transport in a word: "virtual", "USB", "built-in". Empty when the
    /// device reports one this build has no word for.
    pub transport: String,
    /// Who publishes it, so the line can say WHOSE — the difference between a
    /// warning and an instruction. Empty when unreported.
    pub maker: String,
    /// `kAudioDevicePropertyLatency + kAudioDevicePropertySafetyOffset`, in
    /// frames. **cpal reads neither on any platform**, so this is real delay
    /// the round-trip estimate has never included, whatever kind of device is
    /// open. Zero when unreported.
    pub extra_frames: u32,
}

impl OutputPath {
    /// Those frames as milliseconds at `rate`, when there are any.
    pub fn extra_ms(&self, rate: u32) -> Option<f64> {
        (self.known && self.extra_frames > 0 && rate > 0)
            .then(|| f64::from(self.extra_frames) * 1000.0 / f64::from(rate))
    }

    /// **Is there anything to SAY?**
    ///
    /// A USB interface reporting a normal safety offset is the ordinary case
    /// and deserves no line. The panel speaks when the path holds something
    /// the owner did not put there, or when it is holding time the round-trip
    /// figure does not include.
    pub fn worth_saying(&self) -> bool {
        self.known && (self.virtualised || self.aggregate || self.extra_frames > 0)
    }
}

/// A folder the app has asked the host to choose.
///
/// The **request pattern**, not a blocking call. `rfd`'s native panel runs a
/// nested run loop, and raising one from inside an egui frame means re-entering
/// the frame that is already on the stack. So `tangent-ui` records that it wants
/// a folder, the host drains it *after* `frame()` returns, and a host refuses
/// simply by never draining.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirRequest {
    /// Where the picker should open. `None` means the platform decides.
    pub start_at: Option<std::path::PathBuf>,
    /// Title for the panel.
    pub title: String,
    /// What the chosen folder is FOR.
    ///
    /// One request type with a purpose on it rather than two nearly identical
    /// ones: the host's job is the same either way — raise the native panel
    /// after the frame — and the only thing that differs is which of the app's
    /// setters gets the answer.
    pub purpose: DirPurpose,
}

/// Every extension a project document may wear: the canonical first, the
/// legacy forever. The Open panels and the fallback browser both consume
/// this, so both accept both.
pub const PROJECT_EXTENSIONS: &[&str] = &["tan", "tangent"];

/// A file the app has asked the host to choose.
///
/// The same request pattern as [`DirRequest`], and for the same reason: a
/// native panel cannot be raised from inside an egui frame. A host refuses
/// simply by never draining it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRequest {
    pub start_at: Option<std::path::PathBuf>,
    pub title: String,
    /// Extensions to offer, without dots, and the name of the group. Empty
    /// means every file.
    pub extensions: Vec<String>,
    pub extension_label: String,
    pub purpose: FilePurpose,
    /// Whether the panel may return MORE THAN ONE file.
    pub multi: bool,
}

/// The backing track, as the band needs to draw it.
///
/// **The waveform is precomputed by the host**, because the samples are on the
/// other side of the firewall and there are a hundred million of them.
/// `tangent-ui` gets an outline it can draw and a length it can label; what a
/// peak envelope is, and how many megabytes it came from, is the recorder's
/// business.
/// What the host learned decoding one drumpad slot, pushed after every kit
/// reload — the pad's picture of itself, from the side that can read files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PadStatus {
    /// Decoded and handed to the engine: this pad will sound.
    pub loaded: bool,
    /// The document names a file the host could not read.
    pub missing: bool,
    /// A peak envelope, 0..=1, left to right across the sample.
    pub wave: Vec<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackInfo {
    /// The file's name, or empty when nothing is loaded.
    pub name: String,
    /// How long the file is, in seconds.
    pub seconds: f64,
    /// A peak envelope, 0..=1, left to right across the whole file.
    pub wave: Vec<f32>,
    /// Why the last import did not work, if it did not.
    pub error: String,
}

impl TrackInfo {
    /// Nothing loaded, as a borrowable constant — the band's `EMPTY` view is a
    /// `const` and cannot build a `String`.
    pub const NONE: &'static TrackInfo = &TrackInfo {
        name: String::new(),
        seconds: 0.0,
        wave: Vec::new(),
        error: String::new(),
    };

    /// Whether anything is loaded at all.
    pub fn is_empty(&self) -> bool {
        self.name.is_empty()
    }
}

/// What the effects ship as, pushed in by the host.
///
/// **The DSP owns these numbers, and it is on the other side of the firewall.**
/// `tangent-ui` draws a panel of sliders and has no idea what a comb filter's
/// feedback should be; writing a second copy of the defaults here to draw the
/// sliders at the right place would be two tables to keep in step, and the
/// symptom of them drifting is a panel that reads 62% while the audio does
/// something else. So the host hands them over once, the same way it hands
/// over the device list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectDefaults {
    /// Parameter key to its default, as the settings file would store it.
    pub values: serde_json::Map<String, serde_json::Value>,
    /// How a knob's position reads out, keyed by its mix key (`hpf_mix`).
    ///
    /// Anything not named here reads as a percentage, which is what a wet/dry
    /// send is and what a filter corner is not.
    pub units: Vec<(String, KnobUnit)>,
    /// Every parameter that is a list of names rather than a number.
    ///
    /// **General, because there are three of them now.** The delay's time was
    /// the only one, and it was two dedicated fields; a filter slope is the
    /// same shape of thing — a short list a row steps through — and a second
    /// and third copy of "divisions / default_division" is how the two drift.
    pub choices: Vec<ChoiceParam>,
}

/// What a knob's number means, for the one line of text under its name.
///
/// **The host decides, because the host owns the sweep.** `tangent-ui` cannot
/// name `HPF_HZ` — it is a DSP constant on the other side of the firewall —
/// but it can be handed two ends and told the shape between them, which is a
/// display mapping and not a filter.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum KnobUnit {
    /// 0..=1 as a whole-number percentage. The default for everything.
    #[default]
    Percent,
    /// A frequency, swept **exponentially** from `low` to `high` — which is
    /// what a frequency control is, and why an octave is the same distance
    /// everywhere on the dial.
    Hertz { low: f32, high: f32 },
    /// A level, swept **linearly in decibels** from `low` to `high`, because
    /// decibels already are the logarithm and taking it twice would put the
    /// useful half of a threshold in the last eighth of the travel.
    Decibels { low: f32, high: f32 },
}

/// One parameter whose values are named rather than continuous.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChoiceParam {
    /// The settings key, e.g. `delay_division`.
    pub key: String,
    /// `(key, label)`, in the order a row steps through them.
    pub options: Vec<(String, String)>,
    /// Which option applies when the settings file says nothing.
    pub default: String,
}

/// **One automatable parameter of a plugin in a bay**, as plain data.
///
/// The host reads these off the edit controller on the main thread and pushes
/// them in; `tangent-ui` cannot see a VST3 type and must not — the firewall
/// (`scripts/check-firewall.sh`) is what keeps it that way. So a parameter is
/// an id, a word and a unit, and everything COM about it stays behind the
/// boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct FxParam {
    /// The plugin's own id. **Not an index**: ids survive a plugin update and
    /// positions do not, and this is what an automation curve stores.
    pub id: u32,
    pub title: String,
    /// "dB", "Hz", "%" — empty when the plugin does not say.
    pub units: String,
    /// Where the knob rests, normalised. A lane with no points reads as this.
    pub default_normalised: f64,
    /// 0 for a continuous parameter, otherwise how many steps it has.
    pub step_count: i32,
}

/// **Where one parameter of a hosted plugin stands**, from the host, for the
/// parameters somebody watches (`app_hosted.rs`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostedReading {
    /// 0 to 1: the setting, not what a curve is making of it.
    pub value: f32,
    pub hold: HostedHold,
}

/// What keeps a hosted plugin's parameter from being turned from outside its
/// own window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedHold {
    /// Nothing does.
    Free,
    /// A drawn curve plays it.
    Curve,
    /// So many different parameters of this one plugin have been moved since
    /// it was loaded that it has no place left for another. Loading it again
    /// makes room.
    Full,
}

/// What one insert bay offers an automation lane.
///
/// Kept per BAY rather than as one flat list, because the menu is read that
/// way — a plugin's name and then its parameters under it — and because two
/// bays can hold the same plugin, whose ids would then collide in a flat list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FxParams {
    /// The plugin's short name, for the menu row the parameters hang under.
    pub name: String,
    pub params: Vec<FxParam>,
    /// Whether the tenant can take a sidechain key — a VST3 reporting an aux
    /// input bus with channels. Pushed by the host because only it can read
    /// the plugin's bus list; the UI uses it to gate the bay menu's
    /// "Sidechain" row. Appended, defaulting false, so every other
    /// construction site keeps meaning what it meant.
    pub has_sidechain: bool,
}

/// One editable parameter of a patch.
///
/// **Untyped on purpose, like every other thing the host pushes in.**
/// `tangent-ui` cannot name a `Voice` and has no business knowing what keyboard
/// level scaling is; it draws a row with a name and a number in it and reports
/// which number changed. What that means to six operators is the DSP's problem,
/// on the other side of the firewall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchParam {
    pub name: String,
    pub value: i32,
    pub max: i32,
    /// Names for each value, when the parameter is a CHOICE rather than a
    /// number: an LFO wave is "triangle", not 0. Empty means a plain number.
    pub choices: Vec<String>,
    /// A word after the number — "Hz", "semitones". Empty for most.
    pub unit: String,
}

/// One page of the patch editor: the six operators, and the patch itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchGroup {
    pub title: String,
    pub params: Vec<PatchParam>,
}

/// Everything the patch editor shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchEdit {
    /// The patch's own name, ten characters in the format.
    pub name: String,
    /// 0..=31. Shown as 1..=32, the way every chart prints it.
    pub algorithm: usize,
    /// Where each operator's output goes: 0 is the speaker, 1..=6 is the
    /// operator it modulates. Pushed in because the routing table lives with
    /// the synth, and the diagram is the one thing this editor draws.
    pub routing: [u8; 6],
    /// Which operator the feedback loop is taken from, 1-based.
    pub feedback_op: u8,
    pub groups: Vec<PatchGroup>,
    /// Where a Save would write, for the editor to say so. Empty until the
    /// host knows.
    pub bank_path: String,
    /// It has been changed, it came from no staged slot, and the staged bank
    /// is full: going to another patch would have nowhere to put it.
    pub stuck: bool,
}

/// What the host found in a DX7 cartridge, for the picker to show.
///
/// **Names, not voices.** `tangent-ui` cannot parse SysEx and has no business
/// knowing what an operator is; it draws a list and reports an index, and the
/// host turns that index back into a patch. That is the same firewall the
/// plugin picker keeps by holding paths rather than modules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CartridgeInfo {
    /// What the cartridge calls itself. Empty means none is loaded.
    pub bank: String,
    /// It failed its own checksum. Loaded anyway; worth showing.
    pub bad_checksum: bool,
    /// The patch names, in cartridge order.
    pub voices: Vec<String>,
    /// Why the last attempt failed, if it did. Empty on success, and on
    /// failure everything above is left as it was.
    pub error: String,
    /// The strip is on its DEFAULT bank: the one an empty setting selects,
    /// which is `default.syx` on the SYSEX shelf when the user has saved one
    /// there and the bank compiled into the binary when they have not.
    ///
    /// A flag rather than comparing `bank` to a known string: the shipped
    /// bank has a name like any other, the user's default is called whatever
    /// its file is called, and an empty name never meant either. The picker
    /// uses it to decide whether there is anything to go back FROM — and
    /// `tangent-ui` may not name the constant, which lives on the other side
    /// of the firewall. It was called `factory` until the shelf existed; the
    /// old name became a lie the moment a user's own file could be the answer.
    pub on_default: bool,
    /// **The places that hold nobody's patch**, in cartridge order: the sound
    /// an instrument starts from, under whatever name, or no sound at all.
    /// The arrows pass over them. By the voice and not by its name, which
    /// only the host can say: a patch somebody made and never named is still
    /// a patch. Appended at the END, append-only.
    pub blank: Vec<usize>,
}

/// Why a file is being asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePurpose {
    /// A DX7 cartridge to load into the built-in FM instrument.
    Cartridge,
    /// **A sound for the metronome.** Any file the decoder reads; it is
    /// resampled and used for both the beat and the accent. Empty means the
    /// bundled click, which is always one button away.
    ClickSample,
    /// An audio file to play along to.
    BackingTrack,
    /// A project document (`project.tan`; the legacy `.tangent` reads forever).
    Project,
    /// Media to stand on the timeline at the playhead. The lane is the one
    /// the menu was opened on; anything picked past the first goes to a
    /// lane of its own.
    InsertMedia(usize),
    /// **A saved drum kit to load onto the showing lane.** Every sample it
    /// names is copied into the open project, exactly as dragging the files
    /// in one at a time would — see [`crate::drumpad::KitPreset`].
    KitPreset,
}

/// A place the app has asked the host to raise a SAVE panel for.
///
/// The same request pattern as [`FileRequest`]; the answer comes back
/// through `TangentApp::finish_save_choice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveRequest {
    pub title: String,
    /// The name the panel opens with.
    pub suggested: String,
    pub purpose: SavePurpose,
}

/// Why a save location is being asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavePurpose {
    /// Duplicate the whole open project — document and media — to the
    /// chosen place, and open the copy.
    ProjectCopy,
    /// Save the open project as a TEMPLATE. Only the NAME is honoured:
    /// templates live under `Projects/Templates/<name>` wherever the panel
    /// was pointed, and saving one called `default` replaces the session
    /// every New Project clones.
    ///
    /// **The host opens the panel ON that shelf**, which is a courtesy this
    /// crate cannot arrange and should not be surprised by: the name is
    /// still the only thing that travels, but a panel showing the templates
    /// somebody is about to overwrite beats one showing the projects. See
    /// `DesktopApp::save_start`.
    Template,
    /// **Write the showing lane's kit out as a preset.** Unlike a template,
    /// the whole path is honoured — a kit is a file you keep wherever you
    /// keep files.
    KitPreset,
    /// **Write the selected MIDI clips out as `.mid` files, one per TRACK.**
    /// Appended at the END, this enum's law.
    ///
    /// A track's selected clips merge into a single file whether or not they
    /// are glued — that is the whole verb: a track is a part, and a part is a
    /// file. So one save panel can answer for several files, and the naming
    /// contract has to say which.
    ///
    /// # The naming contract
    ///
    /// **One track: the answered path is honoured whole**, exactly as
    /// [`Self::KitPreset`] is, with `.mid` appended if the user typed no
    /// extension. That is the name the panel confirmed, so it is also the one
    /// case allowed to overwrite.
    ///
    /// **Several tracks: the answered path is a STEM.** Every file is written
    /// beside it as `<stem>-<NN>-<track name>.mid`, `NN` being the lane
    /// number as `{:02}` — the same shape the stems export gives its WAVs
    /// (`01-Drums.wav`), so the two exports name their per-track files alike
    /// and a folder holding both reads as one set. ALL of them get the
    /// suffix, the first included: `song.mid` sitting beside `song-05-Bass.mid`
    /// reads as one odd file plus some siblings rather than as a set.
    ///
    /// So the answered path is not literally written when several tracks go
    /// out. That is a small lie unless it is told BEFORE the click, which is
    /// why the request's title says "Export MIDI - N tracks" in that case;
    /// [`Self::Template`] is the precedent for a purpose that honours only
    /// part of the answer, and it is documented here for the same reason.
    ///
    /// **Siblings are never clobbered.** The panel confirmed one name, not
    /// the others, so an existing sibling makes the new file `<name> 2` —
    /// the Finder's own suffix, and the same rule `desktop::unique_ir_stem`
    /// follows. The stems export overwrites instead, and deliberately is not
    /// copied here: a stems folder is the app's own and an export folder is
    /// the user's.
    ExportMidi,
    /// **The FIRST save of a session nobody has saved yet.** Appended at the
    /// END, this enum's law.
    ///
    /// Not a copy: the session has no home, and the answer is where it will
    /// live. The app moves the scratch there whole — document, `media/`,
    /// the kit's sidecar, the plugin-state shelf — so nothing called
    /// Untitled is left behind to be reclaimed or to litter; see
    /// `TangentApp::save_project_first`. The owner's rule: a new project's
    /// Save AND Save As open the system panel until the project has been
    /// saved once, and only then does Save write in place.
    ///
    /// The host opens the panel among the projects, as it does for
    /// [`Self::ProjectCopy`] — see `DesktopApp::save_start` — and covers
    /// the move the way it covers the copy, since a rename refused across
    /// volumes falls back to copying every take.
    ProjectFirst,
    /// **Write the DX7 picker's staged bank out as a `.syx`.** Appended at
    /// the END, this enum's law.
    ///
    /// The panel opens on the SYSEX shelf under the media root and suggests
    /// `default.syx`, because that is the file the instrument opens on when
    /// a strip names no bank of its own — see `dialogs::DEFAULT_BANK_FILE`.
    /// Overwriting is ALLOWED, on purpose and unlike a kit: replacing the
    /// default bank with a better one is the whole workflow, and a panel that
    /// refused the name would send the owner to the Finder to delete the old
    /// file first. The host appends `.syx` to a bare name; the whole path is
    /// honoured otherwise, and the answer comes back to the host as
    /// `RecorderRequest::SaveBank` for the strip whose picker asked.
    Bank,
}

/// A project action the HOST must run whole — it owns the plugin states
/// and the template shelf, so the app only asks.
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectRequest {
    /// Clone the `default` template into a fresh Untitled and open it.
    ///
    /// **Asks first if the scratch it would reclaim holds recordings.** The
    /// reclaim rule — an Untitled nobody SAVED is taken back, so New lands on
    /// "Untitled" instead of minting a pile — used to run `remove_dir_all`
    /// over that folder, `media/` and all, with no warning. A take you
    /// recorded and did not name is still a take you played, and it is the
    /// one thing in this app that cannot be made again.
    ///
    /// The host answers this with [`ScratchWarning`] instead of acting when
    /// there is something to lose; the two variants below are what the
    /// dialog's buttons send back.
    New,
    /// New, and leave the unsaved scratch exactly where it is — a fresh
    /// "Untitled 2" rather than a reclaim. The SAFE answer, and the default.
    NewKeeping,
    /// New, and reclaim the scratch, recordings included. Reachable only from
    /// the confirmation.
    NewDiscarding,
    /// Write everything down now: plugin states to the project's shelf,
    /// the desk into the document.
    Save,
    /// `Save`, then copy the whole session folder to
    /// `Projects/Templates/<name>`, replacing what was there.
    Template(String),
    /// A full export by SPEC: sources, rate, formats, and whether it runs
    /// offline (default) or as a realtime pass.
    Export(ProjectExportSpec),
    /// **Freeze this lane**: render it through its rack, post-insert and
    /// pre-fader, into the project's media folder, and hand the file back
    /// through `TangentApp::note_frozen`. The host does the render because
    /// the host owns the engines; the app owns the fact.
    Freeze(usize),
    /// **Quantize the audio clips `ask.ids` names onto the grid** - one
    /// gesture, however many clips.
    ///
    /// The host does the work because the UI cannot reach the samples: it
    /// detects the attacks, asks where each should land, and writes the
    /// result into each clip's `warp` map, one undo moment for the batch -
    /// and for the knobs the Apply moved, which `apply_quantize_window`
    /// leaves for that moment to record. The audio is re-rendered from that
    /// map, so the edit is undoable and survives the document like any
    /// other. Each clip is detected and warped on its own attacks, so the
    /// mics of one kit quantized together are not moved as one (see the
    /// `warp` module's header).
    ///
    /// Carries the whole question - grid, strength, window, detection
    /// sensitivity and fit - because the grid a quantize aims at is the one
    /// the window showed when Apply was pressed; see [`QuantizeAsk`].
    QuantizeClips(QuantizeAsk),
    /// **Put the default template's DESK back to the one Tangent ships
    /// with.**
    ///
    /// The template lives in the user's Projects folder, not in the app, so
    /// a template that has been written over survives every reinstall. The
    /// host deletes the stencil's document and its plugin-state shelf — and
    /// any whole project that has been copied inside it — and lets
    /// `seed_template` write a fresh one. The kit and its samples stay: a
    /// person's default drum kit is theirs and is not what went wrong.
    ///
    /// The session on screen is then replaced by a fresh one from it, as New
    /// replaces it, so the app asks about unsaved work before raising this
    /// and the host carries the answer out (`take_outgoing_discarded`).
    ResetTemplate,
}

/// **One quantize, exactly as the window put it.**
///
/// One struct rather than seven loose arguments, and it crosses the
/// firewall twice: as the REQUEST, when Apply is pressed, and as the
/// PREVIEW, every frame the window is open. That is the whole reason it is
/// a type - the marks drawn on a waveform while somebody turns a dial have
/// to be made from the same numbers the Apply will use, or the preview is a
/// second implementation that drifts.
///
/// It is also what stopped the knobs going missing: the request carried
/// four of these seven as loose fields and `window`, `sensitivity` and
/// `fit` were simply never passed, so three dials in the window reached
/// nothing on the audio side. A field added here is a compile error at
/// every site.
///
/// Plain data, the grid included: it holds copies of the song's tempo and
/// meter maps, not a handle on the document.
#[derive(Debug, Clone, PartialEq)]
pub struct QuantizeAsk {
    /// **Ids, not one id**, because `project_request` carries one request a
    /// frame and a marquee over eight takes is one gesture.
    pub ids: Vec<u64>,
    /// **The grid itself, as the window built it**: its rung, triplet and
    /// swing on the song's tempo and meter maps, so the host aims each
    /// attack, and draws each tick, on the lines the arrangement draws. A
    /// step in seconds could not: after a tempo or a meter change the lines
    /// are not evenly spaced, and a step counted from 0:00 aimed at lines
    /// nobody could see.
    pub grid: crate::quantize::Grid,
    /// 0..=1. A partial move, not a switch.
    pub strength: f64,
    /// **Leave an attack further than this from every line alone**, in
    /// seconds; `None` is off. A grace note is not a late note.
    pub window: Option<f64>,
    /// How readily the detector calls a rise an attack, 0..=1.
    pub sensitivity: f64,
    /// How a warped segment gets where it belongs, by key; empty is auto.
    /// Written onto the clip, so the render uses the fit that was asked for.
    pub fit: String,
}

/// What the host found in the scratch project New would reclaim.
///
/// Plain data across the firewall, like everything else a panel displays
/// about the disk: the host counts, the app asks the question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScratchWarning {
    /// The folder's name, so the question can say which session it means.
    pub name: String,
    /// How many files are sitting in its `media/`.
    pub takes: usize,
}

/// Why a folder is being asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirPurpose {
    /// The export dialog's destination folder.
    ExportDir,
    /// Where takes are written.
    RecordRoot,
    /// Another place to look for VST3 bundles.
    PluginFolder,
    /// Where PROJECTS are written — the settings panel's Project tier, and a
    /// standing choice rather than one export's destination.
    ProjectRoot,
    /// Where an export lands when the export dialog names no folder. The
    /// standing default; [`DirPurpose::ExportDir`] is this one export.
    ExportRoot,
    /// Where saved presets live — the fourth standing folder. Appended at
    /// the end, like every variant this enum gains.
    PresetRoot,
    /// Where captured impulse responses live — the fifth standing folder.
    /// Appended at the end, like every variant this enum gains.
    IrsRoot,
}

// ── presets ─────────────────────────────────────────────────────────────────
//
// The preset road, end to end: the host scans `Presets/<unit's folder>/` and
// pushes rows of plain data (the cartridge-list pattern); a panel asks for a
// save, a load or a delete through `RecorderRequest`; the host does the disk
// work and answers a load with [`PresetLoaded`]. `tangent-ui` never touches
// the files — see `crate::preset` for the file format itself, which lives in
// this crate only as data and serialization.

/// One saved preset the host found for a unit. Names and paths, never file
/// contents: the UI draws a list and hands the path back, exactly as the
/// plugin picker holds bundle paths rather than modules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresetRow {
    /// What the preset calls itself — the file's own `name`, or its stem
    /// when the file does not say.
    pub name: String,
    /// The file, absolute, for a later `LoadPreset`/`DeletePreset` to name.
    pub path: String,
    /// What the preset says about itself in a line, for the menu to show on
    /// hover. Every factory preset has one; the user's own have none unless
    /// they write it into the file.
    pub about: String,
    /// **The category it stands under**, from its file or, for a preset the
    /// build ships, from the build. Empty for one that has none, which is
    /// the group [`crate::preset::YOURS`]. The rows arrive in the order the
    /// menu shows and a step walks: the one a fresh unit opens on, then the
    /// unit's own categories in the unit's order, then any a file brought
    /// with it, by name, then the ones with none. So the rows of a category
    /// always stand together. Appended at the END, append-only.
    pub category: String,
}

/// A preset the host has read back, for the app to apply to `unit`.
///
/// The values are `(symbol, value)` pairs rather than a struct per unit:
/// symbols are the append-only address space every built-in already persists
/// by (see `builtin_fx`'s `ParamSpec` in the binary), so a preset from a
/// newer build carries symbols this build skips. A built-in's arrive with
/// every knob of the unit, those its file does not name at their defaults
/// (`builtin_fx::preset_values`), so a preset from an older build lands
/// those at their defaults rather than leaving them where the bay had them;
/// a Keys sound's are filled where it lands (`preset::keys_knobs`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresetLoaded {
    /// The unit the FILE says it belongs to — "@tangent-eq", "keys:2". The
    /// applying side compares this against the unit it asked for, so a file
    /// moved into the wrong folder moves nothing.
    pub unit: String,
    pub name: String,
    pub values: Vec<(String, f64)>,
    /// **The file a sampler preset plays**, absolute as the preset names it
    /// so that it works in any project; empty for every other unit and for a
    /// preset saved with nothing loaded. The app copies it into the project
    /// and binds the copy on the bay that asked, after the knobs.
    pub sample: String,
    /// **The impulse a convolver preset plays**, by the absolute path the
    /// preset names; empty for every other unit, for a preset saved with
    /// nothing loaded, and for anything shaped like one of the IR road's
    /// asks rather than a file (`desktop::preset_impulse`). The app binds it
    /// on the bay that asked, after the knobs.
    pub impulse: String,
    /// **The pedals an amp preset stands in front of the amp**, place by
    /// place, or `None` for a preset that says nothing about them (one saved
    /// before the board was, and every other unit's), which leaves them
    /// alone. Resolved by the host (`desktop::preset_board`): a built-in has
    /// every one of its knobs, and a place whose pedal this machine does not
    /// have is empty, which the host has said.
    pub board: Option<Vec<SeatLoaded>>,
    /// The bay that asked for it (`RecorderRequest::LoadPreset`), the only one
    /// it lands on; `None` for one of a list, which nobody has asked for.
    /// Appended at the END, this struct's law.
    pub bay: Option<crate::desk_id::SeatBay>,
    /// The file it was read from, which is its row on the menu; empty for the
    /// one a fresh unit opens on, which is the build's own. Appended at the
    /// END, this struct's law.
    pub path: String,
    /// The line to say as it lands about the pedals it asks for that are not
    /// on this machine, or nothing. Only one of a list carries it: of a
    /// preset the host was asked to read, the host has said it. Appended at
    /// the END, this struct's law.
    pub missing: String,
    /// **What the unit keeps that is no knob, sample or impulse**: a
    /// denoiser's learned levels, by their own symbols, as they are to be
    /// heard. Empty for every other unit, and for a preset saved before
    /// anything was learned, which leaves the bay's own alone. Appended at the
    /// END, this struct's law.
    pub extra: Vec<(String, String)>,
}

/// **Where every one of a unit's presets stands**, pushed with its rows, for
/// the strip to say which of them the panel is on: each is what loading it
/// would answer with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresetSounds {
    /// The one a fresh unit opens on, for a unit that has one. The build's
    /// own, so it is here whatever became of the file.
    pub start: Option<PresetLoaded>,
    /// The ones in the folder, in the order of the rows.
    pub saved: Vec<PresetLoaded>,
}

/// One place of the board a preset carries: see [`PresetLoaded::board`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeatLoaded {
    /// What stands there; empty for an empty place.
    pub path: String,
    /// In circuit.
    pub on: bool,
    /// Every knob, by symbol; none for a hosted plugin, which keeps its own.
    pub values: Vec<(String, f64)>,
    /// What it keeps that is no knob, as [`BuiltinFace::extra`].
    pub extra: Vec<(String, String)>,
}

/// **Where one built-in's settings stand, or are to stand**, by the bay it is
/// in: what a preset lands, and what its undo puts back. The app names
/// them and the host lands them on what is playing, or hands them to the
/// plugin on its way in (`TangentApp::take_bay_settings`).
#[derive(Debug, Clone, PartialEq)]
pub struct BaySettings {
    pub bay: crate::desk_id::SeatBay,
    pub path: String,
    /// Where each knob stands, by symbol.
    pub values: Vec<(String, f32)>,
    pub extra: Vec<(String, String)>,
}

/// A source of MIDI the app picks for itself.
pub trait MidiPorts: Send {
    /// Every input port that could be opened, right now. Re-read each time the
    /// dialog opens: devices are unplugged while the app is running.
    fn list(&self) -> Vec<String>;

    /// **Open exactly this SET of devices, closing anything not in it.**
    ///
    /// This replaced `connect(&str)`, and the replacement IS the feature. One
    /// connection app-wide is why every track's input chip could name a port
    /// and no track could actually listen to one: the owner's report was
    /// "the gui selector ... is lying to the user". A track holds a SET now,
    /// several tracks hold several sets, and the union of them is what has to
    /// be open — so the door the app pushes on is a set and not a name.
    ///
    /// Reconciling rather than rebuilding is part of the contract: a device
    /// already open and still wanted must keep the connection it has, or
    /// adding a second keyboard on another track cuts the first one off
    /// mid-note.
    ///
    /// Returns the devices that would NOT open, each with a message meant for
    /// the user. An empty vector is complete success. Nothing is returned for
    /// a device that is simply not plugged in — the caller only ever asks for
    /// ports it has just seen.
    fn open_set(&mut self, names: &[String], tx: mpsc::Sender<MidiEvent>) -> Vec<(String, String)>;

    /// The devices open right now.
    fn open_ports(&self) -> Vec<String>;

    /// **The open devices whose connection is known to be dead although the
    /// device is there**: it was pulled out and put back between two readings
    /// of the list, which look the same. By the last [`MidiPorts::list`], and
    /// only what is certain. A system that cannot tell says nothing.
    fn replaced_ports(&self) -> Vec<String> {
        Vec::new()
    }

    /// **Source slot -> device name.** `slots[i]` is the device whose
    /// messages arrive stamped with source slot `i`; see
    /// `crate::recorder::MIDI_SOURCES`. Append-only for the session, so a
    /// device that is unplugged and plugged back in keeps its slot and every
    /// route compiled against the table goes on meaning the same keyboard.
    fn source_slots(&self) -> Vec<String>;

    /// Open whatever the startup priority chain picks — **deferred, and that
    /// is the point.**
    ///
    /// Doing this while the window is being built cost 695 ms of the 790 ms
    /// before the first frame: opening a MIDI client is the first CoreMIDI
    /// call in the process and it pays for the whole subsystem coming up.
    /// The app looked like it hung, and the splash — which is painted by the
    /// app — could not appear until it was over, so the splash was proof the
    /// load had FINISHED rather than cover for it happening.
    ///
    /// Default is a no-op, so a source with no chain and the test fake say
    /// nothing.
    fn auto_connect(&mut self, _tx: mpsc::Sender<MidiEvent>) {}
}

// ── built-in insert faces ───────────────────────────────────────────────────
// Appended as a section of its own: two sibling lanes edit this file in
// parallel worktrees, and a block at the end merges where an insertion
// mid-file conflicts.

/// One knob of a built-in effect's face, current value included.
///
/// The [`FxParam`] idea with the state key and the live value added: an
/// automation menu only needs identity and a default, but a face DRAWS the
/// knob, so it needs where the knob stands now — and the host owns that
/// number (the engine-side ledger is the durable truth), so it crosses the
/// firewall as plain data like everything else a panel displays.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltinFaceParam {
    /// The unit's own stable id — what `RecorderRequest::SetInsertParam`
    /// names, and what automation persists as `fx:<bay>:<id>`.
    pub id: u32,
    /// The state blob's key. Carried so a face can be tested against the
    /// spec without reaching across the firewall for it.
    pub symbol: String,
    pub name: String,
    /// "dB", "Hz", "%" — what the value READS in. Empty for a plain 0..=1.
    pub units: String,
    /// Where the knob rests, normalised.
    pub default: f32,
    /// What the value READS as right now, printed by the unit's own
    /// mapping on the host side — the one place the number is turned into
    /// words, so the face and the sound can never disagree. Lags a drag by
    /// one push, which is a frame.
    pub reading: String,
    /// A stepped parameter's positions in order, empty when continuous.
    pub choices: Vec<String>,
    /// 0 continuous, 2 a toggle, otherwise the number of steps.
    pub steps: i32,
    /// Where the knob stands now, normalised — the host's ledger reading,
    /// refreshed on load and mirrored optimistically on a local drag.
    pub value: f32,
}

/// Everything one built-in insert bay's face needs to draw itself, pushed by
/// the host whenever the bay loads or changes — the `push_fx_params`
/// precedent, with values.
///
/// Pushed FOR a bay, by its identity (`TangentApp::set_bay_face`): it
/// carried the host's `(seat, bay)` in two fields, which no track past the
/// frozen map's thirty-two rows has (W7-slot-gaps). An empty `params` with
/// an empty `path` clears the entry: the bay unloaded or holds a plugin.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuiltinFace {
    /// The unit's own picture, computed with the audio path's math on the
    /// host side. The EQ's is its magnitude response over the face kit's own
    /// log grid (`face::CURVE_POINTS` from `CURVE_LO_HZ` to `CURVE_HI_HZ`), in
    /// dB. The Verb's is its tail, in the shape `faces_verb::Picture` reads.
    /// The phaser, which draws its own from its dials, is sent one number
    /// here: the rate the engine runs at. Empty for units without one.
    pub curve_db: Vec<f32>,
    /// The bay's extra state lines (the denoise's learned profile, the
    /// IR's file path) - pushed so a face can SHOW what is loaded without
    /// a second road. Appended; empty for units that carry none.
    pub extra: Vec<(String, String)>,
    /// The unit's sentinel path (`"@tangent-comp"`), which is what routes a
    /// click on the chip to the right face.
    pub path: String,
    pub params: Vec<BuiltinFaceParam>,
    /// **What a face prints beside its captions**, worked out on the host
    /// with the unit's own arithmetic (`desktop::tape_notes`): keyed lines a
    /// face reads by name and nothing ever saves. A preset save copies
    /// `extra` into the file (`DialogAction::FaceSavePreset`), never these.
    /// Appended; empty for units that print none.
    pub notes: Vec<(String, String)>,
}

// ── the IR shelf and the wizard's live picture ──────────────────────────────
// Appended as a section of its own, exactly as the faces' section above is:
// sibling lanes edit this file in parallel worktrees, and a block at the end
// merges where a mid-file insertion conflicts.

/// One impulse response the host found under `IRs/`. Names and paths, never
/// samples: the UI draws a list and hands the path back, the [`PresetRow`]
/// bargain exactly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IrRow {
    /// The file's stem — an IR file has no name field of its own.
    pub name: String,
    /// The file, absolute, for a convolver picker to load by.
    pub path: String,
    /// How long the IR runs, read from the WAV header alone so a shelf of
    /// fifty files costs fifty header reads and no decoding.
    pub seconds: f32,
}

/// What one finished capture measured, pushed by the host for the wizard's
/// result stage to draw. Plain data over the firewall: the samples stay on
/// the host, which is where saving happens.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IrOutcome {
    /// The IR's level over time in dB, both channels folded to the louder,
    /// evenly spaced over `seconds` — the picture the result stage paints.
    pub envelope_db: Vec<f32>,
    /// Length of the processed IR.
    pub seconds: f32,
    /// Seconds of tail above the measured noise floor — the usable decay.
    pub usable_s: f32,
    /// The loop's own floor, read from the capture's pre-roll silence, dBFS.
    pub noise_floor_db: f32,
    /// 2nd/3rd-harmonic energy against the linear response, dB — the free
    /// THD probe an exponential sweep carries (Farina).
    pub thd2_db: f32,
    pub thd3_db: f32,
    /// Whether a loop-only reference pass divided out the interface.
    pub has_reference: bool,
    /// How hot the capture actually ran, dBFS peak at the converter.
    /// Appended at the END, this struct's law.
    pub capture_peak_db: f32,
    /// How far the capture sat above the loop's own floor, dB — the
    /// signal-to-noise ratio the pass achieved, and therefore how far under
    /// its own peak the recovered IR is still telling the truth. A short IR
    /// is nearly always a small number here, which is why it is shown.
    pub tail_range_db: f32,
    /// **What became of the loop-only reference pass.** Appended at the END,
    /// this struct's law.
    ///
    /// [`Self::has_reference`] answers "was the exact route taken", which is
    /// the right question for the route line and the wrong one for the user.
    /// Two of the three ways the answer can be no are things that happened to
    /// somebody's PATCHING — a return jack that brought nothing back, or two
    /// of them — and until this field existed the wizard said the same thing
    /// about a reference that was never asked for as about one that was
    /// captured and then silently discarded. See [`IrReferenceUse`].
    pub reference: IrReferenceUse,
    /// **Which of the two cuts decided this IR's length.** See
    /// [`IrLengthCut`]. Appended at the END, this struct's law.
    pub length_cut: IrLengthCut,
    /// **Each channel's total ENERGY in the finished IR**, dB under the
    /// louder of the two (so that one reads 0.0). This is the stereo image,
    /// and it is the number that says "the right channel is barely there".
    ///
    /// Energy and not peak, which is a correction rather than a preference.
    /// A diffuse box has no strong direct arrival, so each channel's peak is
    /// the largest sample of something noise-like and wanders several dB
    /// between captures of the same loop: one Quadraverb plate read 3.5 dB
    /// down on the right by peak and 0.25 dB UP by energy. The peak figure
    /// was reported to the owner as an imbalance in his rig, and it was not
    /// one — a track sent through the same jacks and recorded back is level,
    /// on his meters and by ear. Energy is what a meter integrates, what an
    /// ear hears, and what a channel that is genuinely missing shows up in.
    pub side_l_db: f32,
    pub side_r_db: f32,
    /// **How alike the two channels are**, −1..=1, over the IR's first
    /// half-second — the part a listener hears as the room's width.
    ///
    /// +1 is mono, 0 is a wide decorrelated stereo field, and NEGATIVE means
    /// the two sides are inverses of each other: summed to mono they cancel,
    /// which is what "the right channel is audible but mostly cancelled"
    /// sounds like and is a fault in the patching or the box rather than a
    /// picture of a room. A number, so it can be reported rather than
    /// guessed at by ear.
    pub correlation: f32,
    /// **Was the pre-roll actually silent?** Appended at the END, this
    /// struct's law.
    ///
    /// The pre-roll is where the loop's noise floor is measured and every
    /// threshold on the road is derived from it. `false` means the stretch
    /// was still falling across itself — the box was ringing from the last
    /// sound — so the floor, the usable range and the length are all
    /// downstream of a number nobody measured. The engine waits for the loop
    /// to go quiet before it records (`IrCaptureSpec::settle_frames`), but
    /// that wait is capped, so this is the honest report for a box that never
    /// settles inside the tail it was given.
    pub floor_settled: bool,
    /// **Whether the tail is the excitation coming back rather than a decay.**
    /// Appended at the END, this struct's law. See
    /// `units::sweep::tail_chirp` for the measurement and for the plate that
    /// has to survive it.
    pub foldover: IrFoldover,
}
/// **What the wizard makes of an IR's tail.**
///
/// A device whose own sample rate is below the host's folds everything the
/// sweep plays above its Nyquist back down, and a descending alias is not a
/// linear response the inverse filter can cancel. It lands in the recovered
/// IR as a narrowband tone sliding downward — for as long as the capture
/// window allows — and the IR looks plausible, saves, loads, and puts a
/// swept whistle behind everything it is ever used on.
///
/// The owner met it on a Quadraverb sampling near 31 kHz with the wizard
/// sweeping to 20.9 kHz: "odd descending chirpy artifacts". Nothing on
/// screen said a word.
///
/// APPEND-ONLY, like every enum that rides a saved or pushed structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IrFoldover {
    /// Nothing in the tail fits a slide — the ordinary answer, and the one a
    /// real decay gives however narrow it gets.
    #[default]
    None,
    /// The tail slides downward at the inverse filter's own rate, over
    /// octaves. The capture is measuring the device's aliasing as if it were
    /// reverb; the fix is to sweep no higher than the device can hear.
    Suspected,
}


/// **What the deconvolution did with the reference pass it was handed**, so
/// the result stage can say it.
///
/// `desktop::process_ir_capture` measures each reference channel with
/// `sweep::reference_range_db` and judges it against the same
/// `TRUSTWORTHY_RANGE_DB` the wizard judges the capture by. Below the line a
/// jack did not carry the loop back, and dividing by it is dividing by noise
/// — one channel deleted, or one channel a hundred dB up dragging the other
/// into inaudibility. That measurement has three outcomes and they mean
/// different things to whoever is standing at the interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IrReferenceUse {
    /// No reference pass was captured. The classic inverse-filter route ran,
    /// which is the ordinary case and needs no remark.
    #[default]
    None,
    /// Both return jacks carried the sweep, and each channel divided by its
    /// own. The exact route, as asked for.
    Both,
    /// **One jack brought nothing back, so the live one divided both
    /// channels.** Worth saying: the capture is still exact, and the engine
    /// plays the same sample into both outputs so the borrowed reference is
    /// the right one — but a jack that recorded nothing is a cable, a routing
    /// mistake or a dead input, and the next capture will have the same
    /// problem unless somebody is told.
    Borrowed,
    /// **Neither jack carried the sweep, so the reference was dropped and the
    /// classic route ran.** The pass the user deliberately took was thrown
    /// away, and the flag alone would have reported that identically to never
    /// having taken one.
    Dropped,
}

/// **Why the IR is the length it is.**
///
/// The wizard cuts a capture twice: to the recorded WINDOW, which is the tail
/// setting and is the edge of what was ever observed, and then to the level
/// where the decay meets its own noise floor. The second cut is the one that
/// produces an IR the length of the reverb; when it does not happen the first
/// one stands and the file is exactly as long as the TAIL row said.
///
/// The owner, after ten captures: "every single IR recorded is pinned to the
/// tail time, so my Holmes' Plate has been captured 10 times now and still is
/// a 10s reverb". It was, and the wizard said nothing about it — a 10.000 s
/// file out of a 10 s setting looks like a working tool right up until you
/// load it. An archival tool has to say which of its two cuts it made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IrLengthCut {
    /// The decay sank to its own floor and the IR was cut there. The ordinary
    /// answer, and the only one that produces a file shorter than the window.
    Floor,
    /// **Nothing ever reached the floor inside the recorded window**, so the
    /// IR is the whole window and its length is the TAIL row rather than a
    /// measurement of anything. Either the box outlasts the setting — take it
    /// again with a longer tail — or the capture is too noisy for a decay to
    /// be told from its own floor, which the range figure beside it answers.
    #[default]
    Window,
}

/// The wizard's live picture, pushed by the host once per frame while the
/// IR road is doing anything: return levels during the tone and the sweep,
/// capture progress, and the finished result when there is one.
///
/// **`Default` is written out below rather than derived, and that is the
/// whole of one fault.** Four of these fields are dBFS readings whose own
/// docs say −200 for silence, and a derived `Default` gave them 0.0 — which
/// on a dBFS scale is not "nothing", it is FULL SCALE. The wizard is built
/// from `Default` every time it opens and then handed this picture, so
/// before the host's first push the level page read
///
/// ```text
///   return: 0.0 dBFS peak  (-0.0 dB of headroom)   0.0 rms
///     left 0.0   right 0.0
///   CLIPPING - bring the unit's output (or the send) down.
/// ```
///
/// over a loop nobody had measured yet. It is the worst direction for a
/// readout to lie in: the page's whole job is to say how hard the box is
/// being driven, and it opened by claiming the return was already over the
/// rail. It also hid the one sentence the page exists to say — "Nothing is
/// coming back — check the loop's cables" — behind a clipping warning,
/// because that warning is chosen by the same number.
///
/// [`IrWizardState`](crate::dialogs::IrWizardState)'s own `Default` has said
/// −200 for its three held meter readings since the ballistics were added;
/// this is the other half of the same resting state finally agreeing with
/// it.
#[derive(Debug, Clone, PartialEq)]
pub struct IrLive {
    /// Return RMS of the chosen input pair, dBFS. −200 when silent/idle.
    pub rms_db: f32,
    /// Return peak of the chosen input pair, dBFS, per block.
    pub peak_db: f32,
    /// A capture is armed or running.
    pub capturing: bool,
    /// 0..=1 of the capture buffer filled.
    pub progress: f32,
    /// What the road is doing, in words: "capturing", "deconvolving", "".
    pub phase: String,
    /// A reference pass has been captured and will divide the next DUT pass.
    pub has_reference: bool,
    /// The last finished capture's measurements, until a new arm clears it.
    pub result: Option<IrOutcome>,
    /// **Which capture the picture above belongs to.** Counted up by the
    /// host once per pass that actually reaches the engine, never reset.
    /// Appended at the END, this struct's law.
    ///
    /// `result` is deliberately sticky — the host keeps the last finished
    /// capture across a close and reopen of the wizard, so nobody loses a
    /// pass by shutting the panel mid-thought. That stickiness is also how a
    /// FAILED arm used to hand the wizard somebody else's IR: press Capture
    /// with no engine running, `start_ir_capture` returns before it starts
    /// anything, and the wizard, waiting for a result, found the previous
    /// one still sitting here — showed it as the new capture, and would have
    /// SAVED it under the new name. For an archival tool that is the worst
    /// failure there is, because the wrong file is written silently.
    ///
    /// So the id moves only when a pass truly starts. The wizard remembers
    /// the id it saw when it pressed Capture and refuses to advance until
    /// this number has moved past it (`IrWizardState::settle_from_live`),
    /// which makes the mistake impossible to make rather than merely
    /// handled: a result carrying an id the wizard already knew cannot be
    /// mistaken for the one it is waiting for.
    pub capture_id: u64,
    /// **How many captures have actually been WRITTEN**, counted up by the
    /// host once per save that reached the disk, never reset. Appended at
    /// the END, this struct's law.
    ///
    /// [`Self::capture_id`]'s argument, one door along. The Save button used
    /// to set the wizard's own "there is a file to load" flag as it fired the
    /// ask, which is a record of a PRESS rather than of a save: `save_ir` has
    /// three exits that write nothing — no finished capture, an IRs folder it
    /// could not create, a WAV write that failed — and each one left the
    /// wizard believing the capture on screen was on the disk. Press Save on
    /// a full disk, take the way back, and the bay binds the PREVIOUS
    /// capture under the impression it is this one.
    ///
    /// So the fact is read off the host rather than off the click, and the
    /// host moves this number only past a successful write. The wizard
    /// remembers the value it saw when it pressed Save and believes the save
    /// happened only once this has moved past it — the same latch, for the
    /// same reason, as the one that guards the result page.
    pub saves: u64,
    /// **Each return jack's peak on its own**, dBFS, −200 for silence.
    /// Appended at the END, this struct's law.
    ///
    /// [`Self::peak_db`] is the PAIR's — the larger of the two — so a loop
    /// with one jack dead or one jack inverted meters exactly like a healthy
    /// one, and the wizard's level page says "set the send here" about a
    /// return that is half missing. That is not a hypothetical: it is what
    /// "the left channel having most of the information there and right
    /// channel audible but mostly cancelled" looks like from the level page,
    /// which is the last page where a cable can still be moved.
    pub peak_l_db: f32,
    pub peak_r_db: f32,
}

/// **A dBFS reading nobody has taken yet is SILENCE**, which is −200 here
/// and not zero. See the note on [`IrLive`] for what zero painted.
///
/// The number itself is the one every reader already agrees on:
/// `Engine::ir_return_db` answers −200 for a silent cell, the page tests
/// `peak <= -200.0` for "return: silence", and `IrWizardState`'s held
/// readings start there. This is the rest position of a picture that has
/// been pushed nothing, and it has to be the same rest position the road
/// itself publishes — otherwise "the host has not spoken yet" and "the host
/// says the loop is dead" look different on screen when they are the same
/// news to whoever is holding the cable.
pub const IR_SILENCE_DB: f32 = -200.0;

impl Default for IrLive {
    fn default() -> Self {
        Self {
            rms_db: IR_SILENCE_DB,
            peak_db: IR_SILENCE_DB,
            capturing: false,
            progress: 0.0,
            phase: String::new(),
            has_reference: false,
            result: None,
            capture_id: 0,
            saves: 0,
            peak_l_db: IR_SILENCE_DB,
            peak_r_db: IR_SILENCE_DB,
        }
    }
}

// ── the sampler's loaded file ───────────────────────────────────────────────
// Appended as a section of its own, the faces' section above's law: sibling
// lanes edit this file in parallel worktrees and a block at the END merges
// where a mid-file insertion conflicts.

/// **What the sampler's face knows about the file in its bay**, pushed by
/// the host after every load.
///
/// The face draws a waveform, a crop and an envelope over it, and every one
/// of those is a question about a FILE — how long it is, what it looks like,
/// whether it is still there. `tangent-ui` cannot answer any of them: it
/// never opens a file, which is the whole of the firewall this module's own
/// doc describes. So the host answers once per load and hands the answers
/// over as plain data, exactly as [`TrackInfo`] and [`PadStatus`] do.
///
/// **`peaks` is the picture and not a second envelope.** [`PadStatus`] and
/// [`TrackInfo`] each carry a `Vec<f32>` computed at one resolution, which
/// is a bar chart of one zoom and blocky at every other; the arrangement
/// stopped doing that when [`ClipInfo::peaks`] arrived, and the sampler is
/// born after that. A pyramid answers any window the crop leaves at draw
/// time, which is what lets a crop handle be dragged without asking the
/// host anything.
///
/// **`missing` is a state and not an error string.** A sampler whose file
/// has been moved out from under it is not broken — the preset still
/// remembers the path, the envelope is still the one that was dialled in —
/// and the face has to say so on the picture rather than in a box that
/// appears once and is gone. Empty `name` with `missing` false is the
/// EMPTY state: nothing has ever been loaded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SamplerInfo {
    /// The file's own name, or empty when nothing is loaded.
    pub name: String,
    /// How long the whole file is, before any crop.
    pub seconds: f64,
    /// The file's picture at every zoom, shared for the life of the file.
    /// `None` until the host has decoded it, and for a file it could not
    /// read.
    pub peaks: Option<std::sync::Arc<crate::peaks::Peaks>>,
    /// The bay names a file the host could not find or could not read.
    pub missing: bool,
}

impl SamplerInfo {
    /// Nothing loaded, as a borrowable constant — a face draws pushed data
    /// and the empty view has to be borrowable without building a `String`,
    /// the [`TrackInfo::NONE`] bargain.
    pub const NONE: &'static SamplerInfo = &SamplerInfo {
        name: String::new(),
        seconds: 0.0,
        peaks: None,
        missing: false,
    };

    /// Whether anything is loaded at all.
    pub fn is_empty(&self) -> bool {
        self.name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **An unknown path says NOTHING.**
    ///
    /// The default is what a Windows or Linux build returns today, and what
    /// macOS returns when the HAL will not answer. It has to read as "no
    /// information", never as "the path is clear" — a panel that quietly
    /// implies the output is direct is the exact false reassurance this
    /// whole readout exists to end.
    #[test]
    fn a_path_that_could_not_be_checked_makes_no_claim() {
        let unknown = OutputPath::default();
        assert!(!unknown.worth_saying());
        assert_eq!(unknown.extra_ms(48_000), None);
        // And a KNOWN path with nothing remarkable on it is equally silent:
        // an interface with no reported latency is the ordinary case and
        // deserves no line.
        let plain = OutputPath { known: true, transport: "USB".to_owned(), ..Default::default() };
        assert!(!plain.worth_saying());
    }

    /// The three things that ARE worth a line, and the arithmetic of the one
    /// that carries a number.
    #[test]
    fn a_virtual_device_and_a_reported_latency_both_speak() {
        let virt = OutputPath { known: true, virtualised: true, ..Default::default() };
        assert!(virt.worth_saying());

        let agg = OutputPath { known: true, aggregate: true, ..Default::default() };
        assert!(agg.worth_saying());

        let slow = OutputPath { known: true, extra_frames: 512, ..Default::default() };
        assert!(slow.worth_saying());
        // 512 frames at 48k is 10.666 ms, and the panel prints one decimal.
        let ms = slow.extra_ms(48_000).expect("512 frames is a duration");
        assert!((ms - 10.666).abs() < 0.001, "{ms}");
        // Halve the rate and the same frames are twice the time.
        let half = slow.extra_ms(24_000).expect("still a duration");
        assert!((half - 2.0 * ms).abs() < 0.001, "{half} against {ms}");
        // A rate of zero is a device that is not open. No division by it.
        assert_eq!(slow.extra_ms(0), None);
    }

    /// A recording fake, which is the other reason this is a trait: the port
    /// dialog and its two menu actions had no way to be tested at all while
    /// they went straight to a real device.
    #[derive(Default)]
    struct Fake {
        available: Vec<String>,
        open: Vec<String>,
        /// Slot index -> device name, append-only, like the real one.
        slots: Vec<String>,
        /// Whether the priority chain was asked to run, and when.
        auto_calls: usize,
    }

    impl MidiPorts for Fake {
        fn list(&self) -> Vec<String> {
            self.available.clone()
        }
        fn open_set(
            &mut self,
            names: &[String],
            _tx: mpsc::Sender<MidiEvent>,
        ) -> Vec<(String, String)> {
            let mut failed = Vec::new();
            self.open.clear();
            for n in names {
                if self.available.iter().any(|a| a == n) {
                    if !self.slots.iter().any(|s| s == n) {
                        self.slots.push(n.clone());
                    }
                    self.open.push(n.clone());
                } else {
                    failed.push((n.clone(), format!("no port named '{n}'")));
                }
            }
            failed
        }
        fn open_ports(&self) -> Vec<String> {
            self.open.clone()
        }
        fn source_slots(&self) -> Vec<String> {
            self.slots.clone()
        }
        fn auto_connect(&mut self, _tx: mpsc::Sender<MidiEvent>) {
            self.auto_calls += 1;
            self.open = self.available.first().cloned().into_iter().collect();
            for n in &self.open {
                if !self.slots.iter().any(|s| s == n) {
                    self.slots.push(n.clone());
                }
            }
        }
    }

    /// **The priority chain is a call somebody makes, not something a
    /// constructor does.**
    ///
    /// Opening a MIDI client is the first CoreMIDI call the process makes and
    /// it pays for the whole subsystem coming up — measured at 695 ms of the
    /// 790 ms before Tangent's first frame, on a machine where the window and
    /// the GPU together took 100. Because the splash is painted BY the app,
    /// nothing could be on screen until it was over: the window sat unpainted
    /// and the splash appeared only once the load had already finished.
    ///
    /// It runs on the frame after the splash is up now. This is the seam that
    /// makes that possible, and the default being a no-op is what lets a
    /// source with no chain and the fakes ignore it.
    #[test]
    fn the_priority_chain_is_a_separate_call_from_construction() {
        let (tx, _rx) = mpsc::channel();
        let mut p = Fake {
            available: vec!["USB-MIDI 1".into()],
            ..Default::default()
        };
        // Built, and nothing is open: construction opens no device.
        assert!(p.open_ports().is_empty());
        assert_eq!(p.auto_calls, 0);
        p.auto_connect(tx);
        assert_eq!(p.auto_calls, 1, "the chain was never asked to run");
        assert_eq!(p.open_ports(), vec!["USB-MIDI 1".to_owned()]);
    }

    /// A source that has no chain says nothing rather than erroring: not
    /// every source has an order of its own to pick from.
    #[test]
    fn a_source_with_no_chain_ignores_the_request() {
        struct Bare;
        impl MidiPorts for Bare {
            fn list(&self) -> Vec<String> {
                Vec::new()
            }
            fn open_set(
                &mut self,
                _n: &[String],
                _tx: mpsc::Sender<MidiEvent>,
            ) -> Vec<(String, String)> {
                Vec::new()
            }
            fn open_ports(&self) -> Vec<String> {
                Vec::new()
            }
            fn source_slots(&self) -> Vec<String> {
                Vec::new()
            }
        }
        let (tx, _rx) = mpsc::channel();
        let mut b = Bare;
        b.auto_connect(tx);
        assert!(b.open_ports().is_empty());
    }

    /// **A set is opened, not a name — and a device that stays wanted keeps
    /// its slot.**
    ///
    /// The trait's door was `connect(&str)` for every release before this
    /// one, which is the mechanical reason two tracks could not have separate
    /// keyboards: one connection, app-wide, while every track's input chip
    /// named a port of its own. So the fake exercises what the real one has
    /// to do — open several, close only what left, and never hand a slot to a
    /// second device.
    #[test]
    fn a_port_source_can_be_faked_without_a_device() {
        let (tx, _rx) = mpsc::channel();
        let mut p = Fake {
            available: vec!["Scarlett 2i2".into(), "USB-MIDI 1".into()],
            ..Default::default()
        };
        assert!(p.open_ports().is_empty());

        // TWO at once, which is the whole point.
        let both = vec!["Scarlett 2i2".to_owned(), "USB-MIDI 1".to_owned()];
        assert!(p.open_set(&both, tx.clone()).is_empty());
        assert_eq!(p.open_ports(), both);
        assert_eq!(p.source_slots(), both, "the slots were not claimed in order");

        // Narrowing closes the one that left and keeps the one that stayed —
        // with the SAME slot, so every route compiled against the table goes
        // on meaning the same keyboard.
        let one = vec!["USB-MIDI 1".to_owned()];
        assert!(p.open_set(&one, tx.clone()).is_empty());
        assert_eq!(p.open_ports(), one);
        assert_eq!(
            p.source_slots().iter().position(|n| n == "USB-MIDI 1"),
            Some(1),
            "a device that stayed open was given a different slot"
        );

        // A device that is not there is reported and does not take the others
        // down with it.
        let missing = vec!["USB-MIDI 1".to_owned(), "Nothing".to_owned()];
        let failed = p.open_set(&missing, tx);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, "Nothing");
        assert_eq!(
            p.open_ports(),
            one,
            "a device that would not open closed one that had"
        );
    }

    /// A fake camera list, for the same reason the fake MIDI port exists: the
    /// Recorder band's device rows are otherwise untestable without hardware.
    #[derive(Default)]
    struct FakeDevices {
        present: Vec<DeviceInfo>,
        open: Option<String>,
    }

    impl CaptureDevices for FakeDevices {
        fn list(&self) -> Vec<DeviceInfo> {
            self.present.clone()
        }
        fn open(&mut self, uid: &str) -> Result<(), String> {
            if uid.is_empty() {
                self.open = None;
                return Ok(());
            }
            if self.present.iter().any(|d| d.uid == uid) {
                self.open = Some(uid.to_owned());
                Ok(())
            } else {
                Err(format!("no device with uid '{uid}'"))
            }
        }
        fn current(&self) -> Option<String> {
            self.open.clone()
        }
        fn current_name(&self) -> Option<String> {
            let uid = self.open.as_ref()?;
            self.present
                .iter()
                .find(|d| &d.uid == uid)
                .map(|d| d.name.clone())
        }
    }

    /// Two cameras that call themselves the same thing is the case that decides
    /// uid-not-name, so it is the case the fake is asked about.
    #[test]
    fn two_devices_sharing_a_name_are_still_told_apart() {
        let mut d = FakeDevices {
            present: vec![
                DeviceInfo {
                    uid: "0x1400000046d0825".into(),
                    name: "HD Pro Webcam C920".into(),
                    default: true,
                },
                DeviceInfo {
                    uid: "0x1a11000046d0825".into(),
                    name: "HD Pro Webcam C920".into(),
                    default: false,
                },
            ],
            open: None,
        };
        assert!(d.open("0x1a11000046d0825").is_ok());
        assert_eq!(d.current().as_deref(), Some("0x1a11000046d0825"));
        assert_eq!(d.current_name().as_deref(), Some("HD Pro Webcam C920"));
        assert!(d.open("gone").is_err());
        assert_eq!(
            d.current().as_deref(),
            Some("0x1a11000046d0825"),
            "a failed open must not close the device that was working"
        );
    }

    /// The None row. Expressed as an empty uid rather than a second method,
    /// which is the kind of thing that is obvious for a week and then not.
    #[test]
    fn an_empty_uid_closes_the_device() {
        let mut d = FakeDevices {
            present: vec![DeviceInfo {
                uid: "a".into(),
                name: "A".into(),
                default: true,
            }],
            open: Some("a".into()),
        };
        assert!(d.open("").is_ok());
        assert_eq!(d.current(), None);
        assert_eq!(d.current_name(), None);
    }
}
