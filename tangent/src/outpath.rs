//! **Who ELSE is in the output path.**
//!
//! The panel can already say how many milliseconds the two buffers hold. It
//! could not say the thing that actually costs the time: that the "device" it
//! is playing into is not hardware at all, and that another application is
//! standing between the mix and the speakers.
//!
//! That gap cost a week. A per-app audio tool held a rule matching this app,
//! routed its output through a virtual device, and added enough delay to be
//! plainly audible — at unity gain, so there was nothing to HEAR except the
//! lag. Every measurement the app can take of itself came back clean, because
//! with the device to itself there was nothing to find. The missing sentence
//! was never a number. It was *something else is downstream of you*.
//!
//! So this asks the OS, which knows:
//!
//! * **`kAudioDevicePropertyTransportType`.** `virt` means the device is
//!   published by software. Documented, vendor-neutral, and true of every
//!   interposer rather than of one product — SoundSource, Loopback, Audio
//!   Hijack, BlackHole, a conferencing tool's noise suppressor. Naming a
//!   vendor would date; naming the transport does not.
//! * **`kAudioObjectPropertyManufacturer`**, so the line can say WHOSE, which
//!   is the difference between a warning and an instruction.
//! * **`kAudioDevicePropertyLatency` and `kAudioDevicePropertySafetyOffset`.**
//!   cpal reads NEITHER on any platform — `tangent-record/src/audio.rs` says
//!   so where the round trip is computed — so these frames are real delay the
//!   estimate has never included, whatever kind of device is open.
//!
//! **What this does NOT prove, measured on the owner's machine 2026-08-29.**
//!
//! Enumerating from a test binary, every output device was real hardware:
//!
//! ```text
//! Scarlett 18i20 USB     USB          Focusrite    28 frames
//! LG ULTRAGEAR+          HDMI         GSM         214 frames
//! MacBook Pro Speakers   built-in     Apple       108 frames
//! ```
//!
//! No virtual device was the default output *while a per-app capture rule for
//! this app was armed*. So the transport check does NOT, on that evidence,
//! catch a per-app interposer — Rogue Amoeba's ARK substitutes the device
//! list INSIDE the process it is capturing, and a test binary is not the
//! captured process. Whether the running app sees a virtual device is
//! unverified and needs eyes on the panel.
//!
//! Which is fine, because the transport check is not the only thing here and
//! is not the part that pays for itself. **The frame counts above are, and
//! they are already wrong on the panel today**: 214 frames is 4.5 ms of HDMI
//! output that the round-trip estimate has never included and cpal has never
//! read. That number is right whoever else is or is not in the path.
//!
//! **This changes nothing and repairs nothing.** It is a readout. The app does
//! not reach into another vendor's settings to switch itself out of the path:
//! that config is undocumented, versioned, cached in the other app's memory
//! and rewritten when it quits, and a DAW editing it behind the user's back
//! would be a worse bug than the one it fixed. Telling the truth on the panel
//! is the whole remedy.
//!
//! # Safety
//!
//! `AudioObjectGetPropertyData` is a blocking HAL call, and nothing here ever
//! makes one from an audio callback, where a HAL call is a deadlock
//! (`coreaudio-rs`'s input proc doing exactly that is a wedge this project has
//! already paid for). Where each reader does run:
//!
//! * `probe`: the UI thread, once, when the setup panel opens.
//! * `nominal_rate`: the rate poll's own thread, once a second
//!   (`desktop::RatePoll`).
//! * `output_names` and `default_output_plays`: the reprobe's thread, every
//!   two seconds while it waits (`desktop::Reprobe`).
//! * `device_id` and `OverloadWatch::watch`: the UI thread, when the live
//!   engine opens. The overload listener itself is called on the HAL's own
//!   notification thread, and only bumps a counter.
//!
//! Every query is fallible and every failure path leaves the field at its
//! unknown default, so a machine whose HAL is wedged gets a panel with one
//! line missing rather than a hang.

use tangent_ui::ports::OutputPath;

/// Ask the OS what the monitor is really playing into.
///
/// `device` is the name the output was opened by, exactly as
/// [`crate::instrument::Engine::start`] took it — `None` for the system
/// default, which is what the app uses unless somebody has chosen otherwise.
#[cfg(not(target_os = "macos"))]
pub fn probe(_device: Option<&str>) -> OutputPath {
    // Windows and Linux have the same class of problem — Voicemeeter, a
    // PipeWire graph, WASAPI shared mode — and neither is wired up yet. An
    // `OutputPath` that says it knows nothing prints nothing, which is the
    // correct behaviour for a build that cannot check rather than a claim
    // that the path is clear.
    OutputPath::default()
}

/// **The default output's nominal rate, without building an AudioUnit.**
///
/// Off macOS there is no HAL to ask and the caller keeps its own road; see the
/// macOS twin for why that road was worth leaving. Which is also why nothing
/// calls this one: the rate follower asks the HAL only where there is a HAL,
/// and the stub is here so the module has one shape on every platform.
#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn nominal_rate(_device: Option<&str>) -> Option<u32> {
    None
}

/// The stand-in on every platform without a CoreAudio HAL: it watches
/// nothing and says so, so `count()` stays `None` and the merge that reads it
/// is byte-for-byte the arithmetic it was before this type existed.
#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct OverloadWatch;

#[cfg(not(target_os = "macos"))]
impl OverloadWatch {
    pub fn watch(_device: Option<&str>) -> Self {
        Self
    }
    pub fn count(&self) -> Option<u64> {
        None
    }
    #[cfg_attr(not(feature = "recorder"), allow(dead_code))]
    pub fn take_complaints(&self) -> Option<(u64, u64)> {
        None
    }
}

// Minimal links no audio backend, so nothing in that build asks the output
// path anything: the re-export is read only where the recorder is compiled.
#[cfg_attr(not(feature = "recorder"), allow(unused_imports))]
#[cfg(target_os = "macos")]
pub use mac::{nominal_rate, OverloadWatch};

#[cfg_attr(not(feature = "recorder"), allow(unused_imports))]
#[cfg(target_os = "macos")]
pub use mac::probe;

/// See `mac::device_id`. Off macOS there is no HAL to ask, so nothing can
/// be resolved and `rtwork` finds no workgroup, which is the same answer.
/// Only the engine reads it, and Minimal has no engine, so there the
/// re-export goes unused.
#[cfg_attr(not(feature = "recorder"), allow(unused_imports))]
#[cfg(target_os = "macos")]
pub(crate) use mac::device_id;

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub(crate) fn device_id(_device: Option<&str>) -> Option<u32> {
    None
}

/// See `mac::is_virtual` and `mac::io_clients`. Off macOS nothing here can
/// tell a virtual device from a real one or name another program's audio,
/// so nothing is called virtual and nobody is named.
#[cfg(all(target_os = "macos", feature = "recorder"))]
pub use mac::{io_clients, is_virtual};

#[cfg(all(not(target_os = "macos"), feature = "recorder"))]
pub fn is_virtual(_name: &str) -> bool {
    false
}

#[cfg(all(not(target_os = "macos"), feature = "recorder"))]
pub fn io_clients() -> Vec<String> {
    Vec::new()
}

/// See `mac::output_names`. Read only by the reprobe, which only the recorder
/// has; off macOS the reprobe names outputs through cpal.
#[cfg(all(target_os = "macos", feature = "recorder"))]
pub(crate) use mac::output_names;

/// See `mac::default_output_plays`. Read only by the reprobe, like
/// `output_names`; off macOS it asks cpal (`desktop::default_output_alive`).
#[cfg(all(target_os = "macos", feature = "recorder"))]
pub(crate) use mac::default_output_plays;

#[cfg(target_os = "macos")]
mod mac {
    use super::OutputPath;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU64, Ordering};

    type OSStatus = i32;
    type AudioObjectID = u32;

    /// A four-character code, as every CoreAudio selector is written in the
    /// headers. `b"tran"` here is `'tran'` there.
    const fn fourcc(s: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*s)
    }

    const SYSTEM_OBJECT: AudioObjectID = 1;

    const DEVICES: u32 = fourcc(b"dev#");
    /// `kAudioHardwarePropertyProcessObjectList` and the three properties of
    /// a process object read below (macOS 14.2 and later; before it the list
    /// is not there and reads as empty).
    #[cfg(feature = "recorder")]
    const PROCESSES: u32 = fourcc(b"prs#");
    #[cfg(feature = "recorder")]
    const PROCESS_PID: u32 = fourcc(b"ppid");
    #[cfg(feature = "recorder")]
    const PROCESS_BUNDLE: u32 = fourcc(b"pbid");
    #[cfg(feature = "recorder")]
    const PROCESS_RUNNING: u32 = fourcc(b"pir?");
    const DEFAULT_OUTPUT: u32 = fourcc(b"dOut");
    const SCOPE_GLOBAL: u32 = fourcc(b"glob");
    const SCOPE_OUTPUT: u32 = fourcc(b"outp");
    const ELEMENT_MAIN: u32 = 0;

    const NAME: u32 = fourcc(b"lnam");
    const MANUFACTURER: u32 = fourcc(b"lmak");
    const TRANSPORT: u32 = fourcc(b"tran");
    const LATENCY: u32 = fourcc(b"ltnc");
    const SAFETY_OFFSET: u32 = fourcc(b"saft");
    const STREAMS: u32 = fourcc(b"stm#");

    /// `kAudioDevicePropertyNominalSampleRate`. A plain `Float64` read on the
    /// device object — the same number cpal returns from
    /// `default_output_config`, at none of the price. See [`nominal_rate`].
    const NOMINAL_RATE: u32 = fourcc(b"nsrt");
    /// `kAudioDeviceProcessorOverload`. Not a value: the HAL POSTS this when
    /// an IO cycle on the device missed its deadline. See [`OverloadWatch`].
    const PROCESSOR_OVERLOAD: u32 = fourcc(b"over");

    /// `kAudioDevicePropertyStreamFormat`, the `AudioStreamBasicDescription`
    /// cpal's `default_output_config` takes its channels and sample format
    /// from. See [`default_output_plays`].
    #[cfg(feature = "recorder")]
    const STREAM_FORMAT: u32 = fourcc(b"sfmt");
    /// `kAudioDevicePropertyDeviceIsAlive`: zero once the device has gone.
    #[cfg(feature = "recorder")]
    const IS_ALIVE: u32 = fourcc(b"livn");
    /// `kAudioFormatLinearPCM`.
    #[cfg(feature = "recorder")]
    const LINEAR_PCM: u32 = fourcc(b"lpcm");

    const T_VIRTUAL: u32 = fourcc(b"virt");
    const T_AGGREGATE: u32 = fourcc(b"grup");

    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;

    #[repr(C)]
    struct PropertyAddress {
        selector: u32,
        scope: u32,
        element: u32,
    }

    impl PropertyAddress {
        const fn global(selector: u32) -> Self {
            Self { selector, scope: SCOPE_GLOBAL, element: ELEMENT_MAIN }
        }
        const fn output(selector: u32) -> Self {
            Self { selector, scope: SCOPE_OUTPUT, element: ELEMENT_MAIN }
        }
    }

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            id: AudioObjectID,
            address: *const PropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            out_size: *mut u32,
        ) -> OSStatus;
        fn AudioObjectGetPropertyData(
            id: AudioObjectID,
            address: *const PropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            io_size: *mut u32,
            out_data: *mut c_void,
        ) -> OSStatus;
        fn AudioObjectAddPropertyListener(
            id: AudioObjectID,
            address: *const PropertyAddress,
            listener: ListenerProc,
            client_data: *mut c_void,
        ) -> OSStatus;
        fn AudioObjectRemovePropertyListener(
            id: AudioObjectID,
            address: *const PropertyAddress,
            listener: ListenerProc,
            client_data: *mut c_void,
        ) -> OSStatus;
    }

    /// `AudioObjectPropertyListenerProc`, exactly as the header declares it.
    type ListenerProc = unsafe extern "C" fn(
        AudioObjectID,
        u32,
        *const PropertyAddress,
        *mut c_void,
    ) -> OSStatus;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(
            s: *const c_void,
            buffer: *mut u8,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    /// One fixed-size property, or `None` if the HAL will not answer.
    ///
    /// Every read goes through here so that "the call failed" and "the device
    /// does not have this property" land in the same place: at an unknown
    /// field, which prints nothing.
    fn get<T: Copy + Default>(id: AudioObjectID, address: &PropertyAddress) -> Option<T> {
        let mut value = T::default();
        let mut size = size_of::<T>() as u32;
        // SAFETY: `size` describes `value` exactly, the address is a live
        // borrow for the length of the call, and the HAL writes at most
        // `size` bytes. A non-zero status leaves `value` untouched and we
        // discard it.
        let status = unsafe {
            AudioObjectGetPropertyData(
                id,
                address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut value as *mut T).cast(),
            )
        };
        (status == 0 && size as usize == size_of::<T>()).then_some(value)
    }

    /// A `CFStringRef` property, copied out as a `String`.
    fn get_string(id: AudioObjectID, address: &PropertyAddress) -> Option<String> {
        let cf: *const c_void = get(id, address)?;
        if cf.is_null() {
            return None;
        }
        // A device name or a manufacturer is a short label. 512 bytes is far
        // past anything real, and a name that somehow did not fit is dropped
        // rather than truncated into a half-word.
        let mut buf = [0u8; 512];
        // SAFETY: `cf` is a CFStringRef the HAL just handed us and which we
        // own (a `Get`-rule property returns +1 here). The buffer's length is
        // passed honestly and `CFStringGetCString` NUL-terminates within it.
        let ok = unsafe { CFStringGetCString(cf, buf.as_mut_ptr(), buf.len() as isize, UTF8) };
        // SAFETY: released exactly once, and `cf` is not used again.
        unsafe { CFRelease(cf) };
        if ok == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        std::str::from_utf8(&buf[..end]).ok().map(str::to_owned)
    }

    /// Every audio object the system currently publishes.
    fn all_devices() -> Vec<AudioObjectID> {
        object_list(DEVICES)
    }

    /// One of the system object's lists of audio objects, by its selector:
    /// the devices, or the processes doing audio. Empty where the HAL will
    /// not answer, which is also what a system without the list says.
    fn object_list(selector: u32) -> Vec<AudioObjectID> {
        let address = PropertyAddress::global(selector);
        let mut bytes: u32 = 0;
        // SAFETY: an out-parameter of exactly the width the API documents.
        let status = unsafe {
            AudioObjectGetPropertyDataSize(
                SYSTEM_OBJECT,
                &address,
                0,
                std::ptr::null(),
                &mut bytes,
            )
        };
        if status != 0 || bytes == 0 {
            return Vec::new();
        }
        let count = bytes as usize / size_of::<AudioObjectID>();
        let mut ids = vec![0 as AudioObjectID; count];
        let mut io = bytes;
        // SAFETY: `ids` holds exactly `io` bytes and the HAL writes at most
        // that many. On failure the vector is dropped unread.
        let status = unsafe {
            AudioObjectGetPropertyData(
                SYSTEM_OBJECT,
                &address,
                0,
                std::ptr::null(),
                &mut io,
                ids.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        ids.truncate(io as usize / size_of::<AudioObjectID>());
        ids
    }

    /// **Whether a device of this name is a VIRTUAL one**: one a program
    /// publishes and fills with other programs' audio, rather than a box
    /// with a converter in it. By `kAudioDevicePropertyTransportType`, the
    /// property `probe` reads for the output. Any device of the name
    /// counts, input or output side; a name the HAL does not know is not
    /// virtual, because nothing can be said about it.
    ///
    /// Asked on the UI thread when a saved input will not open
    /// (`devices::stand_in`), which is an open that has already failed and
    /// not a path anything times.
    #[cfg(feature = "recorder")]
    pub fn is_virtual(name: &str) -> bool {
        all_devices().into_iter().any(|id| {
            get_string(id, &PropertyAddress::global(NAME)).as_deref() == Some(name)
                && get::<u32>(id, &PropertyAddress::global(TRANSPORT)) == Some(T_VIRTUAL)
        })
    }

    /// **Which other programs are running audio right now**, by bundle
    /// identifier (or `pid N` for one that has none), this process left out.
    ///
    /// CoreAudio does not say WHO changed a device's sample rate: the
    /// property changes and that is all a listener is told. What it will say
    /// is who has audio running at that moment, and a device that moved
    /// under the engine was moved by one of them (or by a hand in the
    /// system's own settings, which is none of them). So this is read when
    /// the rate follower acts, and the names go into the log line it already
    /// writes: after "something keeps moving my interface between 44.1 and
    /// 48" the log has suspects in it where it had only the fact.
    ///
    /// Three property reads a process, on the UI thread, at the one moment
    /// the audio path is about to be reopened anyway.
    #[cfg(feature = "recorder")]
    pub fn io_clients() -> Vec<String> {
        let me = std::process::id();
        let mut names: Vec<String> = object_list(PROCESSES)
            .into_iter()
            .filter(|&id| get::<u32>(id, &PropertyAddress::global(PROCESS_RUNNING)).unwrap_or(0) != 0)
            .filter_map(|id| {
                let pid: i32 = get(id, &PropertyAddress::global(PROCESS_PID))?;
                if pid as u32 == me {
                    return None;
                }
                Some(
                    get_string(id, &PropertyAddress::global(PROCESS_BUNDLE))
                        .filter(|b| !b.is_empty())
                        .unwrap_or_else(|| format!("pid {pid}")),
                )
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Whether the device has anything to play OUT of.
    ///
    /// The device list is one list: microphones and interfaces are on it
    /// together, and an input-only box can carry the same name as the output
    /// somebody meant. Asking for the size of its output streams is the
    /// cheapest way to tell them apart, and it is how the name match avoids
    /// answering about the wrong half of a duplex interface.
    fn has_output(id: AudioObjectID) -> bool {
        let address = PropertyAddress::output(STREAMS);
        let mut bytes: u32 = 0;
        // SAFETY: as `all_devices`.
        let status = unsafe {
            AudioObjectGetPropertyDataSize(id, &address, 0, std::ptr::null(), &mut bytes)
        };
        status == 0 && bytes > 0
    }

    /// The device the monitor is playing into, by the name it was opened with.
    /// The HAL's id for the device the engine opened, by the name it
    /// reported. Crate-visible so `rtwork` can ask the same device for its
    /// IO workgroup: one resolver, so the overload watch and the worker
    /// pool can never end up watching and joining two different boxes.
    pub(crate) fn device_id(device: Option<&str>) -> Option<AudioObjectID> {
        resolve(device)
    }

    fn resolve(device: Option<&str>) -> Option<AudioObjectID> {
        let Some(wanted) = device else {
            // No name means the system DEFAULT output device. A session may
            // run a CHOSEN device instead (`Settings::audio_output_device`),
            // so anything that watches the RUNNING output must pass the name
            // the engine opened - `OutputInfo::device`, cpal's own name for
            // it, which is the `kAudioObjectPropertyName` matched below - and
            // never `None`. The overload watch, `rtwork` and `RatePoll` all
            // do.
            let id: AudioObjectID = get(SYSTEM_OBJECT, &PropertyAddress::global(DEFAULT_OUTPUT))?;
            return (id != 0).then_some(id);
        };
        // cpal names a macOS device by `kAudioObjectPropertyName`, so the
        // string the app opened by is the string to match — no translation
        // table, and nothing to keep in step when cpal changes.
        all_devices().into_iter().find(|&id| {
            has_output(id)
                && get_string(id, &PropertyAddress::global(NAME)).as_deref() == Some(wanted)
        })
    }

    /// **Every device with something to play OUT of, by name, from property
    /// reads alone.**
    ///
    /// cpal lists outputs by asking each device for its configs, and on
    /// macOS that builds an AUHAL per device to read a buffer range it then
    /// throws away: about 21 ms a device, measured, the cost `nominal_rate`
    /// exists to keep off a timer. The reprobe asks for this list every two
    /// seconds for as long as the system's own stands in for a chosen output
    /// (`desktop::OutputReturn`), so it asks the HAL instead: the device
    /// list, whether each has output streams, and its
    /// `kAudioObjectPropertyName`, which is cpal's name for it and so the
    /// name the open matches. The reads `resolve` makes for the rate poll
    /// once a second.
    #[cfg(feature = "recorder")]
    pub(crate) fn output_names() -> Vec<String> {
        all_devices()
            .into_iter()
            .filter(|&id| has_output(id))
            .filter_map(|id| get_string(id, &PropertyAddress::global(NAME)))
            .collect()
    }

    /// `AudioStreamBasicDescription`, laid out as the header lays it out.
    #[cfg(feature = "recorder")]
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct StreamFormat {
        _sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        _bytes_per_packet: u32,
        _frames_per_packet: u32,
        _bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        _reserved: u32,
    }

    /// **Whether cpal opens a stream in this format**: linear PCM, as a
    /// packed 32-bit float or a packed 16-bit signed integer, the only two
    /// sample formats cpal's macOS `default_output_config` accepts (through
    /// `coreaudio-rs`'s `SampleFormat::from_flags_and_bits_per_sample`).
    /// Anything else is `StreamTypeNotSupported` there, a device the engine
    /// will not seat (`instrument::output_is_live`), so it does not read as
    /// back here either.
    #[cfg(feature = "recorder")]
    fn cpal_opens(f: &StreamFormat) -> bool {
        const FLOAT: u32 = 1 << 0; // kAudioFormatFlagIsFloat
        const SIGNED: u32 = 1 << 2; // kAudioFormatFlagIsSignedInteger
        const PACKED: u32 = 1 << 3; // kAudioFormatFlagIsPacked
        if f.format_id != LINEAR_PCM || f.format_flags & PACKED == 0 {
            return false;
        }
        if f.format_flags & FLOAT != 0 {
            f.bits_per_channel == 32
        } else {
            f.format_flags & SIGNED != 0 && f.bits_per_channel == 16
        }
    }

    /// **Whether the default output can play, from property reads alone.**
    ///
    /// The reprobe asks this every two seconds while the engine is down
    /// (`desktop::default_output_alive`). cpal answers it with
    /// `default_output_config`, which reads the device's stream format and
    /// then builds an AUHAL to read a buffer range it throws away: about
    /// 21 ms a time, measured, the cost `nominal_rate` exists to keep off a
    /// timer. This reads what cpal reads before building the unit: the
    /// default output device, its stream format, a format cpal opens
    /// ([`cpal_opens`]), and at least one channel; and
    /// `kAudioDevicePropertyDeviceIsAlive`, the HAL's own word for a device
    /// that has gone, which is what the unit would mostly have found out. A
    /// device that passes all of that and still cannot host the unit reads
    /// as back here and not there: the probe then tries the open, which
    /// fails as it would have, and the next probe tries it again.
    #[cfg(feature = "recorder")]
    pub(crate) fn default_output_plays() -> bool {
        let Some(id) = resolve(None) else {
            return false;
        };
        if get::<u32>(id, &PropertyAddress::global(IS_ALIVE)) == Some(0) {
            return false;
        }
        get::<StreamFormat>(id, &PropertyAddress::output(STREAM_FORMAT))
            .is_some_and(|f| f.channels_per_frame > 0 && cpal_opens(&f))
    }

    /// The transport in a word the panel can print.
    ///
    /// Only the ones worth SAYING. A built-in speaker and a USB interface are
    /// both simply hardware as far as this panel is concerned, and the line
    /// exists to flag what is not.
    fn transport_word(code: u32) -> &'static str {
        match &code.to_be_bytes() {
            b"virt" => "virtual",
            b"grup" => "aggregate",
            b"bltn" => "built-in",
            b"usb " => "USB",
            b"thun" => "Thunderbolt",
            b"1394" => "FireWire",
            b"blue" | b"blea" => "Bluetooth",
            b"hdmi" => "HDMI",
            b"dprt" => "DisplayPort",
            b"airp" => "AirPlay",
            b"eavb" => "AVB",
            b"pci " => "PCI",
            _ => "",
        }
    }

    pub fn probe(device: Option<&str>) -> OutputPath {
        let Some(id) = resolve(device) else {
            return OutputPath::default();
        };
        let transport: u32 = get(id, &PropertyAddress::global(TRANSPORT)).unwrap_or(0);
        // Latency and the safety offset are both in FRAMES and both belong to
        // the output side, so both are read in the output scope and added.
        // Either may be absent; a missing one is zero rather than a refusal,
        // because the other is still worth reporting.
        let latency: u32 = get(id, &PropertyAddress::output(LATENCY)).unwrap_or(0);
        let safety: u32 = get(id, &PropertyAddress::output(SAFETY_OFFSET)).unwrap_or(0);
        OutputPath {
            known: true,
            virtualised: transport == T_VIRTUAL,
            aggregate: transport == T_AGGREGATE,
            transport: transport_word(transport).to_owned(),
            maker: get_string(id, &PropertyAddress::global(MANUFACTURER)).unwrap_or_default(),
            extra_frames: latency.saturating_add(safety),
        }
    }

    /// **The device's nominal sample rate, for the price of a property read.**
    ///
    /// The rate follower asked this question through cpal, and cpal's macOS
    /// `default_output_config` answers it by BUILDING AN AUHAL — 
    /// `audio_unit_from_device` instantiates an `AudioUnit`, sets its current
    /// device and reads the buffer-frame range back, only for the caller to
    /// throw all of that away and keep one `Float64`. Measured on this Mac,
    /// 40 samples: 21 ms at the median, 32 ms at p95, and the follower calls
    /// it TWICE a second for the life of the process — once through
    /// `output_is_live` and once for the rate itself.
    ///
    /// This is the same number by the road the HAL means for it: resolve the
    /// device, read `kAudioDevicePropertyNominalSampleRate`, done. No
    /// component instantiated, nothing registered with the audio server,
    /// nothing for a running IO proc to contend with.
    ///
    /// `None` where the HAL will not answer, which the follower already reads
    /// as "not evidence of a move" (`RateWatch::note`) — so a machine whose
    /// HAL is unhappy gets a follower that does nothing rather than a
    /// follower that reopens the audio path on a guess.
    pub fn nominal_rate(device: Option<&str>) -> Option<u32> {
        let id = resolve(device)?;
        let hz: f64 = get(id, &PropertyAddress::global(NOMINAL_RATE))?;
        // The same sanity window `Engine::default_output_rate` applies, so the
        // two roads cannot disagree about what counts as a rate at all.
        (hz.is_finite() && (8_000.0..=768_000.0).contains(&hz)).then_some(hz as u32)
    }

    /// **CoreAudio's own answer to "did a block arrive late".**
    ///
    /// Tangent could not report a dropout on macOS at all. `Engine::xruns`
    /// counts a `BackendSpecific` error whose description starts with
    /// `"xrun"`, and that string exists only in cpal's ALSA and JACK hosts —
    /// CoreAudio never emits it. `GraphDropouts` is a PipeWire reader and is
    /// `#[cfg(target_os = "linux")]`. So `merge_dropouts` was handed `None`
    /// and `0` on every Mac, answered `None`, and the warn line that exists
    /// to be grepped after "it crackled" could never fire — while the Audio
    /// Status panel told the user, confidently, zero.
    ///
    /// `kAudioDeviceProcessorOverload` is the signal that was there the whole
    /// time: the HAL posts it on the DEVICE when an IO cycle overruns. It
    /// costs nothing when nothing overruns — there is no polling here, only a
    /// listener the HAL calls — and it sees overloads caused by anyone on the
    /// device, which is the right scope for a fault the user hears in other
    /// applications too.
    ///
    /// A watch that could not resolve its device answers `None`, not `0`:
    /// "nobody could see" and "nobody was late" are the distinction the whole
    /// merge is built on, and collapsing them here would re-tell the same lie
    /// in a new place.
    pub struct OverloadWatch {
        /// `None` when the device could not be resolved — nothing was
        /// installed and there is nothing to remove.
        device: Option<AudioObjectID>,
        overloads: &'static Overloads,
    }

    /// **What the listener writes down**: how many times the system
    /// complained, and when. The time is the complaint's own: the window
    /// thread reads the count a frame later, or seconds later when it was
    /// what was busy, and a late block can only be matched to the complaint
    /// by the clock both were stamped with (`mach_absolute_time`).
    #[derive(Default)]
    struct Overloads {
        count: AtomicU64,
        /// The first complaint since the last report, zero for none, and the
        /// latest.
        first: AtomicU64,
        last: AtomicU64,
    }

    impl Overloads {
        fn note(&self) {
            // SAFETY: takes nothing and answers a counter.
            let now = unsafe { mach_absolute_time() };
            self.last.store(now, Ordering::Relaxed);
            let _ = self.first.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
            // Last, and released: whoever sees the count sees its time.
            self.count.fetch_add(1, Ordering::Release);
        }

        fn take(&self) -> Option<(u64, u64)> {
            let first = self.first.swap(0, Ordering::Relaxed);
            (first != 0).then(|| (first, self.last.load(Ordering::Relaxed).max(first)))
        }
    }

    extern "C" {
        fn mach_absolute_time() -> u64;
    }

    /// The listener the HAL calls, on its own notification thread.
    ///
    /// # Safety
    ///
    /// `client_data` is the pointer handed to `AudioObjectAddPropertyListener`
    /// below, which is always a `&'static Overloads`.
    unsafe extern "C" fn on_overload(
        _id: AudioObjectID,
        _count: u32,
        _addresses: *const PropertyAddress,
        client_data: *mut c_void,
    ) -> OSStatus {
        if !client_data.is_null() {
            // SAFETY: the only pointer ever installed with this listener is a
            // leaked `Box<Overloads>`, which outlives every watch.
            unsafe { &*client_data.cast::<Overloads>() }.note();
        }
        0
    }

    impl OverloadWatch {
        /// Start watching the device the engine actually opened, by the name
        /// it reported — the same name-is-the-identity rule [`resolve`] uses
        /// for the panel, and the same one cpal itself has on this platform.
        pub fn watch(device: Option<&str>) -> Self {
            // **Leaked on purpose, and it is twenty-four bytes.**
            //
            // `AudioObjectRemovePropertyListener` does not promise that a
            // listener already running on the HAL's thread has returned by
            // the time it does, so freeing this on `Drop` would be a
            // use-after-free with a window nobody can close from here. A
            // watch is made once per engine open; a session that reopened the
            // path a thousand times would leak twenty-four kilobytes.
            let overloads: &'static Overloads = Box::leak(Box::default());
            let Some(id) = resolve(device) else {
                return Self { device: None, overloads };
            };
            let address = PropertyAddress::global(PROCESSOR_OVERLOAD);
            // SAFETY: `address` is a live borrow for the length of the call,
            // and `overloads` is `'static`, so the pointer stays valid for as
            // long as the HAL can call back through it.
            let status = unsafe {
                AudioObjectAddPropertyListener(
                    id,
                    &address,
                    on_overload,
                    std::ptr::from_ref(overloads).cast_mut().cast(),
                )
            };
            if status != 0 {
                log::debug!(
                    "the overload listener would not install on this device \
                     (status {status}); dropouts will read as unknown"
                );
                return Self { device: None, overloads };
            }
            Self { device: Some(id), overloads }
        }

        /// Overloads since this watch started, or `None` where nothing could
        /// be watched.
        pub fn count(&self) -> Option<u64> {
            self.device
                .map(|_| self.overloads.count.load(Ordering::Acquire))
        }

        /// **When the system first and last complained since this was last
        /// asked**, in `mach_absolute_time`'s ticks, or `None` when it has
        /// not. The dropout report's alone: asking starts it over.
        #[cfg_attr(not(feature = "recorder"), allow(dead_code))]
        pub fn take_complaints(&self) -> Option<(u64, u64)> {
            self.overloads.take()
        }
    }

    impl Default for OverloadWatch {
        /// A watch over nothing, for the moment before an engine exists.
        fn default() -> Self {
            Self {
                device: None,
                overloads: Box::leak(Box::default()),
            }
        }
    }

    impl Drop for OverloadWatch {
        fn drop(&mut self) {
            let Some(id) = self.device else { return };
            let address = PropertyAddress::global(PROCESSOR_OVERLOAD);
            // SAFETY: the same three arguments this watch installed with.
            // What it points at is `'static` and deliberately not freed here.
            unsafe {
                AudioObjectRemovePropertyListener(
                    id,
                    &address,
                    on_overload,
                    std::ptr::from_ref(self.overloads).cast_mut().cast(),
                );
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The selectors are FOUR-CHARACTER CODES and a typo in one is a
        /// property that silently does not exist — the read fails, the field
        /// stays unknown, and the panel just never mentions it. Nothing else
        /// in the file would notice, so the codes are checked against their
        /// literal values from the CoreAudio headers.
        #[test]
        fn every_selector_spells_what_the_headers_spell() {
            for (got, want) in [
                (DEVICES, 0x6465_7623),         // 'dev#'
                (DEFAULT_OUTPUT, 0x644f_7574),  // 'dOut'
                (SCOPE_GLOBAL, 0x676c_6f62),    // 'glob'
                (SCOPE_OUTPUT, 0x6f75_7470),    // 'outp'
                (NAME, 0x6c6e_616d),            // 'lnam'
                (MANUFACTURER, 0x6c6d_616b),    // 'lmak'
                (TRANSPORT, 0x7472_616e),       // 'tran'
                (LATENCY, 0x6c74_6e63),         // 'ltnc'
                (SAFETY_OFFSET, 0x7361_6674),   // 'saft'
                (STREAMS, 0x7374_6d23),         // 'stm#'
                (T_VIRTUAL, 0x7669_7274),       // 'virt'
                (T_AGGREGATE, 0x6772_7570),     // 'grup'
                (NOMINAL_RATE, 0x6e73_7274),    // 'nsrt'
                (PROCESSOR_OVERLOAD, 0x6f76_6572), // 'over'
            ] {
                assert_eq!(got, want, "a selector does not match the header");
            }
            // The reprobe's, which only the recorder has.
            #[cfg(feature = "recorder")]
            for (got, want) in [
                (STREAM_FORMAT, 0x7366_6d74), // 'sfmt'
                (IS_ALIVE, 0x6c69_766e),      // 'livn'
                (LINEAR_PCM, 0x6c70_636d),    // 'lpcm'
            ] {
                assert_eq!(got, want, "a selector does not match the header");
            }
        }

        /// **The probe answers on this machine and does not hang.**
        ///
        /// It cannot assert WHAT the answer is — a build machine has whatever
        /// audio hardware it has — but "the HAL was asked and came back" is
        /// most of what can go wrong here, and a wedged HAL would show up as
        /// this test never returning.
        #[test]
        fn the_default_output_answers_or_says_it_cannot() {
            let path = probe(None);
            if path.known {
                // A real device has SOME transport. Zero would mean the read
                // succeeded and returned nothing, which is the shape of a
                // scope mistake.
                assert!(
                    !path.transport.is_empty() || path.extra_frames > 0,
                    "the device answered with neither a transport nor a latency"
                );
            }
            // A name nothing is called resolves to nothing, and must not
            // resolve to the default by accident.
            assert!(!probe(Some("\u{1}no such device\u{1}")).known);
        }

        /// **The cheap road and the expensive road must return the same
        /// number**, or the rate follower would start reopening the audio
        /// path on a disagreement between two ways of asking one question.
        ///
        /// This is the whole no-regression case for [`nominal_rate`]: it is
        /// allowed to be faster, it is not allowed to be different. Skips
        /// where either side cannot answer — a build machine with no audio
        /// device is not a machine with a bug — and that is honest, because
        /// the follower treats `None` from either road identically.
        ///
        /// **`recorder` only, because the expensive road IS cpal.** Minimal
        /// does not link an audio backend at all (see the feature note in
        /// `Cargo.toml`), so without this gate the whole test binary refuses
        /// to compile there - `cargo test -p tangent --no-default-features`
        /// died on `use cpal::traits`, which is a build the gate never runs
        /// and so never reported.
        #[cfg(feature = "recorder")]
        #[test]
        fn the_hal_rate_agrees_with_the_audio_unit_it_replaces() {
            use cpal::traits::{DeviceTrait, HostTrait};
            let Some(device) = cpal::default_host().default_output_device() else {
                eprintln!("skipping: no default output on this machine");
                return;
            };
            let Some(via_unit) = device
                .default_output_config()
                .ok()
                .map(|c| c.sample_rate().0)
                .filter(|r| (8_000..=768_000).contains(r))
            else {
                eprintln!("skipping: the default output would not report a config");
                return;
            };
            let Some(via_hal) = nominal_rate(None) else {
                eprintln!("skipping: the HAL would not report a nominal rate");
                return;
            };
            assert_eq!(
                via_hal, via_unit,
                "the HAL read and cpal's AudioUnit disagree about the default \
                 output's rate - the rate follower would reopen the path forever"
            );
        }

        /// **The probe's cheap road and cpal's expensive one agree that the
        /// default output plays**, or the engine-down probe would reopen on
        /// a device the engine will not seat, or wait for ever on one it
        /// would. The same no-regression case as the rate's, for
        /// [`default_output_plays`]; cpal's road builds one AUHAL here.
        /// Skips only where there is no default output to ask about.
        #[cfg(feature = "recorder")]
        #[test]
        fn the_hal_liveness_agrees_with_the_audio_unit_it_replaces() {
            use cpal::traits::{DeviceTrait, HostTrait};
            let Some(device) = cpal::default_host().default_output_device() else {
                eprintln!("skipping: no default output on this machine");
                return;
            };
            let via_unit = device
                .default_output_config()
                .is_ok_and(|c| c.channels() > 0);
            assert_eq!(
                default_output_plays(),
                via_unit,
                "the HAL read and cpal's AudioUnit disagree about whether the \
                 default output plays"
            );
        }

        /// **The formats the probe reads as playable are the two cpal
        /// opens**: packed 32-bit float and packed 16-bit signed linear PCM,
        /// as `coreaudio-rs` maps flags and bits to a sample format and cpal
        /// keeps only `F32` and `I16`. Anything else is a device the engine
        /// skips, and a probe that called it back would reopen the audio
        /// path every two seconds onto an open that fails.
        #[cfg(feature = "recorder")]
        #[test]
        fn the_probe_reads_as_playable_only_the_formats_cpal_opens() {
            const FLOAT: u32 = 1 << 0;
            const SIGNED: u32 = 1 << 2;
            const PACKED: u32 = 1 << 3;
            let format = |format_id: u32, format_flags: u32, bits_per_channel: u32| StreamFormat {
                format_id,
                format_flags,
                bits_per_channel,
                channels_per_frame: 2,
                ..StreamFormat::default()
            };
            for (id, flags, bits, opens) in [
                (LINEAR_PCM, FLOAT | PACKED, 32, true),
                (LINEAR_PCM, SIGNED | PACKED, 16, true),
                (LINEAR_PCM, FLOAT, 32, false),
                (LINEAR_PCM, FLOAT | PACKED, 64, false),
                (LINEAR_PCM, SIGNED | PACKED, 24, false),
                (LINEAR_PCM, SIGNED | PACKED, 32, false),
                (LINEAR_PCM, SIGNED | PACKED, 8, false),
                (LINEAR_PCM, SIGNED, 16, false),
                (LINEAR_PCM, PACKED, 16, false),
                (fourcc(b"aac "), FLOAT | PACKED, 32, false),
            ] {
                assert_eq!(
                    cpal_opens(&format(id, flags, bits)),
                    opens,
                    "format {id:#x}, flags {flags:#b}, {bits} bits"
                );
            }
        }

        /// **The two readers the device lifecycle asks answer without a
        /// device to name**: a name the HAL does not know is not virtual, and
        /// the programs running audio never include this one, which is the
        /// one the log line is written by.
        #[test]
        fn an_unknown_name_is_not_virtual_and_this_process_is_not_named() {
            assert!(!is_virtual("no device on any machine has this name"));
            let me = format!("pid {}", std::process::id());
            assert!(!io_clients().contains(&me), "the reader named its own process");
        }

        /// **A complaint is counted with its own time**, the first since the
        /// last report kept beside the latest, and taking them leaves the
        /// count alone. Revert check: with the listener counting and storing
        /// no time, the first `take_complaints` is `None`.
        #[test]
        fn an_overload_is_counted_and_timed() {
            let watch = OverloadWatch::default();
            assert_eq!(watch.take_complaints(), None);
            let complain = || {
                // SAFETY: the listener's own pointer, as `watch` installs it.
                unsafe { on_overload(0, 0, std::ptr::null(), std::ptr::from_ref(watch.overloads).cast_mut().cast()) }
            };
            // SAFETY: takes nothing and answers a counter.
            let before = unsafe { mach_absolute_time() };
            assert_eq!(complain(), 0);
            std::thread::sleep(std::time::Duration::from_millis(1));
            assert_eq!(complain(), 0);
            let (first, last) = watch.take_complaints().expect("two complaints");
            assert!(before <= first && first < last, "{before} {first} {last}");
            assert_eq!(watch.take_complaints(), None, "a complaint was reported twice");
            assert_eq!(watch.overloads.count.load(Ordering::Relaxed), 2);
        }

        /// A watch installs, answers a number, and comes back down without
        /// taking the process with it. It cannot assert an overload HAPPENED
        /// — that needs a machine in trouble — but "installed, readable,
        /// removable" is what would break silently.
        #[test]
        fn an_overload_watch_installs_and_removes() {
            let watch = OverloadWatch::watch(None);
            match watch.count() {
                // A machine with a working default output: the listener took,
                // and a fresh watch has seen nothing yet.
                Some(n) => assert_eq!(n, 0, "a new watch starts at zero"),
                // No default output, or the HAL refused: `None` is the honest
                // answer and the merge treats it as "nobody could see".
                None => eprintln!("skipping: nothing to watch on this machine"),
            }
            drop(watch);
            // A watch over nothing must also be safe to make and drop.
            assert!(OverloadWatch::watch(Some("\u{1}no such device\u{1}")).count().is_none());
            assert!(OverloadWatch::default().count().is_none());
        }
    }
}
