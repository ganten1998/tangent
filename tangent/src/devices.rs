//! Capture devices, as the shared GUI is allowed to see them.
//!
//! `tangent-ui` may not link `cpal` or anything that opens a camera — that is the
//! firewall `scripts/check-firewall.sh` asserts — so it talks to
//! [`tangent_ui::ports::CaptureDevices`] and this is what stands behind it.
//!
//! # These impls do not open anything, and that is deliberate
//!
//! `open()` records an intention; it does not touch hardware. Opening happens
//! in [`crate::desktop`], after the frame, when the reconciler notices that
//! what the user wants and what the [`crate::record::Session`] has open have
//! diverged.
//!
//! Two reasons, and the second is the load-bearing one:
//!
//! * Opening a device from inside an egui frame means doing a slow, blocking,
//!   possibly permission-prompting thing in the middle of painting.
//! * `cpal::Stream` is `!Send`, so the session that owns it cannot be reached
//!   through the `Send` trait object the app holds. Anything else here would be
//!   a lie the compiler would eventually catch, or an `Arc<Mutex<>>` around
//!   something that must never leave the UI thread.
//!
//! So what crosses the boundary is a `String` of intent, under a mutex, which
//! is `Send` because it is data.

use tangent_record::audio::ChannelPick;
use tangent_ui::ports::{CaptureDevices, DeviceInfo};
use std::sync::{Arc, Mutex};

/// What the picker chose and what the reconciler managed to do about it.
///
/// One struct for both directions because they are two halves of one
/// conversation, and splitting them into two mutexes would let the name and the
/// uid be read from different moments.
#[derive(Debug, Default)]
pub struct Selection {
    /// The uid the user picked. `None` means no device.
    ///
    /// **Read it together with [`explicit`](Self::explicit).** `None` alone is
    /// ambiguous and the ambiguity was a real bug: "the user has never opened
    /// the picker, give them the system default so the meter is live" and "the
    /// user chose *None - record MIDI only*" are opposite instructions, and
    /// mapping both to `None` meant picking None opened the built-in
    /// microphone and showed its name in the band.
    pub wanted: Option<String>,
    /// The OTHER inputs open at the same time, as channel uids.
    ///
    /// **All of the same device as `wanted`.** One interface is one clock, and
    /// the app declines a second device on purpose — anyone with that rig
    /// makes an aggregate device, which presents as one. Anything here whose
    /// device key does not match `wanted` is dropped rather than obeyed, so a
    /// settings file from a machine with different hardware costs the extra
    /// inputs and not the microphone.
    ///
    /// `wanted` is input 1 and these are inputs 2 upward, in order.
    pub extra: Vec<String>,
    /// The user has actually made a choice, as opposed to never having looked.
    pub explicit: bool,
    /// The uid actually open. Lags `wanted` by up to one frame.
    pub open: Option<String>,
    /// Display name of whatever is open, for the band.
    pub open_name: Option<String>,
    /// Why the last open failed, in words meant for the user.
    pub error: Option<String>,
    /// A reconcile has run at least once for this selection.
    ///
    /// Needed because `wanted == open == None` is both the initial state and
    /// the settled result of choosing None, and only the second one means "the
    /// camera has already been closed, do not close it again".
    pub settled: bool,
    /// EXPLICIT per-channel picks, in desk-channel order — the owner's
    /// input menu. When non-empty this REPLACES the wanted+extra pick
    /// derivation entirely: the desk says which inputs open, the picker
    /// only says which BOX.
    pub channel_picks: Vec<ChannelPick>,
    /// Inputs the picker offers as rows of their own, as channel uids.
    ///
    /// **A set, not a choice, and that is the whole design.** An interface's
    /// inputs are not alternatives: the piano is on 1/2, a room mic is on 6,
    /// and which of them a take wants changes between takes. So the chooser
    /// says which ones EXIST as far as the picker is concerned, one row each,
    /// and the picker still says which one is open — the same relationship the
    /// device list already has with the device that is running.
    ///
    /// Spans every device, not just the one selected: unplugging an interface
    /// must not forget how it was set up, and `list` only ever emits a row for
    /// a device it can actually see.
    pub exposed: Vec<String>,
}

impl Selection {
    /// Whether the reconciler has work to do.
    pub fn is_stale(&self) -> bool {
        !self.settled || self.wanted != self.open
    }
}

/// A shared selection, handed to both the trait object and the reconciler.
pub type Shared = Arc<Mutex<Selection>>;

/// Recover from a poisoned lock rather than propagating it.
///
/// The only thing under these mutexes is four `Option<String>`s. A panic while
/// holding one cannot leave them in an inconsistent state, and refusing to let
/// the user pick a microphone because an unrelated thread panicked would be a
/// worse outcome than any invariant this could be protecting.
fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Selection> {
    match shared.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Audio inputs
// ───────────────────────────────────────────────────────────────────────────

/// Every audio input `cpal` can see, plus the selection.
pub struct AudioInputs(Shared);

impl AudioInputs {
    pub fn new() -> (Self, Shared) {
        let shared: Shared = Arc::new(Mutex::new(Selection::default()));
        (Self(Arc::clone(&shared)), shared)
    }
}

/// The separator between a device's key and one of its inputs, inside a uid.
///
/// **ASCII 31, UNIT SEPARATOR, and the choice is the point.** The uid is
/// documented as opaque and is never shown, so its grammar is this module's to
/// define — but it is also stored in `settings.json` and round-tripped, so it
/// has to survive a device whose own name contains anything a device name can
/// contain. `#` was already taken and escaped by `DeviceKey`; `|`, `:` and `@`
/// all appear in real interface names. A C0 control character appears in none,
/// serialises as `\u001f`, and is invisible in the file.
const CHANNEL_SEP: char = '\u{1f}';

/// Marks a uid as naming a PipeWire node rather than a cpal device.
///
/// Node names are `alsa_input.…`, `bluez_input.…`, `v4l2_input.…` — never this
/// — and the uid is opaque and never shown, so a prefix is enough to tell the
/// two grammars apart in a settings file that has to hold both.
const PIPEWIRE_UID: &str = "pw:";

/// Split a uid into the device's key and the input picked out of it, if any.
///
/// A malformed channel — anything that is not a number — is treated as no
/// channel rather than as an error, and the DEVICE still opens. A settings file
/// somebody edited by hand should cost the channel, not the microphone.
fn split_channel(uid: &str) -> (&str, Option<ChannelPick>) {
    let Some((key, spec)) = uid.split_once(CHANNEL_SEP) else {
        return (uid, None);
    };
    (key, parse_pick(spec))
}

/// `3` is mono input 3; `1+2` is a stereo pair of inputs 1 and 2.
///
/// Zero-based, like everything below the label. `+` because it cannot appear
/// in a number and reads as "and" — and because a `-` would be ambiguous with
/// a range, which this is deliberately not: 3+0 is a legitimate pair with the
/// channels crossed, and a range cannot say that.
fn parse_pick(spec: &str) -> Option<ChannelPick> {
    match spec.split_once('+') {
        Some((a, b)) => Some(ChannelPick::Stereo(a.parse().ok()?, b.parse().ok()?)),
        None => Some(ChannelPick::Mono(spec.parse().ok()?)),
    }
}

/// **A USB interface's PipeWire node name, as a person would say it.**
///
/// PipeWire names an ALSA node `alsa_input.usb-<Maker>_<Model>_<serial>-<if>.<profile>`,
/// and that string is what the input stream reports as its device - the
/// owner's Scarlett is
/// `alsa_input.usb-Focusrite_Scarlett_Solo_USB_Y771VU50AAEF28-00.pro-input-0`.
/// The picker shows the node's description instead, but the band only ever
/// had the node name, so its AUDIO SETUP row said the whole thing (or,
/// too long to fit, nothing at all). This takes the maker and model out of it:
/// `Focusrite Scarlett Solo USB`.
///
/// USB only. A `pci-` node names a bus address and a `bluez_` node a MAC, and
/// neither has a maker and model to recover, so those - and anything whose
/// shape this does not recognise - are left exactly as they are.
fn usb_node_label(node: &str) -> Option<String> {
    let rest = node
        .strip_prefix("alsa_input.")
        .or_else(|| node.strip_prefix("alsa_output."))?;
    let rest = rest.strip_prefix("usb-")?;
    // WirePlumber's de-duplication suffix, `.2`, when two nodes would share a
    // name (two identical interfaces) - before the profile, or the profile's
    // own trailing digit would be taken for the interface number.
    let rest = match rest.rsplit_once('.') {
        Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => head,
        _ => rest,
    };
    // The profile, after the LAST dot: `.pro-input-0`, `.analog-stereo`.
    let rest = rest.rsplit_once('.').map_or(rest, |(head, _)| head);
    // The USB interface number, `-00`. REQUIRED: a node without one is not
    // the shape this reads, and is passed through rather than guessed at.
    let rest = match rest.rsplit_once('-') {
        Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => head,
        _ => return None,
    };
    let mut words: Vec<&str> = rest.split('_').filter(|w| !w.is_empty()).collect();
    // The serial: the last word, when it is long, alphanumeric and has a
    // digit in it - and never the only word, which would leave nothing.
    if words.len() > 1 {
        let last = words[words.len() - 1];
        if last.len() >= 10
            && last.chars().all(|c| c.is_ascii_alphanumeric())
            && last.chars().any(|c| c.is_ascii_digit())
        {
            words.pop();
        }
    }
    (!words.is_empty()).then(|| words.join(" "))
}

/// **A device's name as a person would say it**: a USB PipeWire node made
/// readable (`usb_node_label`), anything else exactly as the driver gave it.
/// The band's AUDIO SETUP row, the mixer strips and the Setup dialog all name
/// the input through this, so they cannot disagree.
pub fn device_display_name(name: &str) -> String {
    usb_node_label(name).unwrap_or_else(|| name.to_owned())
}

/// **The SHORT NAME, when it names the interface that is actually open.**
///
/// The owner gives the interface they chose a short name. A chosen interface
/// that is unplugged does not leave nothing open: the session falls back to
/// the default input (the laptop's microphone), and a short name applied to
/// whatever is open then called the built-in mic "solo" while it recorded.
///
/// **So the short name carries the interface it was given to**
/// (`given_to`, `Settings::input_alias_for`): the device the Setup panel
/// named, by `device_display_name`, when the name was typed. It applies to
/// that device and to nothing else - chosen or not, which is the case the
/// old rule missed: with NOTHING chosen it applied to whatever the system's
/// default input was, so unplugging the interface moved "solo" onto the
/// laptop's microphone all the same.
///
/// A short name typed before that was kept (`given_to` is `None`) keeps the
/// old rule: it applies when nothing was chosen, or when the chosen uid
/// names the open device. Typing it again ties it to its interface.
pub fn alias_for_open<'a>(
    open: Option<&str>,
    uid: Option<&str>,
    alias: &'a str,
    given_to: Option<&str>,
) -> Option<&'a str> {
    let alias = alias.trim();
    let open = open?;
    if alias.is_empty() {
        return None;
    }
    if let Some(given) = given_to {
        return (device_display_name(open) == given).then_some(alias);
    }
    let chosen = match uid {
        None => return Some(alias),
        Some(uid) => split_channel(uid).0,
    };
    let names_open = match chosen.strip_prefix(PIPEWIRE_UID) {
        Some(node) => node == open,
        None => tangent_record::audio::DeviceKey::from_setting(chosen).name == open,
    };
    names_open.then_some(alias)
}

/// **What the band calls the input it is recording.**
///
/// 1. Nothing chosen and nothing open: `None`, and the band says so.
/// 2. The SHORT NAME, when it names what is open - see `alias_for_open`.
/// 3. The open device, by `device_display_name`.
/// 4. With nothing open, the CHOSEN device, spelled as the picker spells it -
///    never the raw settings uid, whose `pw:` prefix and unit-separator
///    channel suffix are this module's private grammar.
pub fn band_device_name(
    open: Option<&str>,
    uid: Option<&str>,
    alias: &str,
    alias_for: Option<&str>,
) -> Option<String> {
    if open.is_none() && uid.is_none() {
        return None;
    }
    if let Some(alias) = alias_for_open(open, uid, alias, alias_for) {
        return Some(alias.to_owned());
    }
    if let Some(name) = open {
        return Some(device_display_name(name));
    }
    let (key, _) = split_channel(uid?);
    Some(match key.strip_prefix(PIPEWIRE_UID) {
        Some(node) => device_display_name(node),
        None => tangent_record::audio::DeviceKey::from_setting(key).to_string(),
    })
}

/// The uid for one input of a device, or a pair of them.
fn channel_uid(key: &str, pick: ChannelPick) -> String {
    match pick {
        ChannelPick::Mono(a) => format!("{key}{CHANNEL_SEP}{a}"),
        ChannelPick::Stereo(a, b) => format!("{key}{CHANNEL_SEP}{a}+{b}"),
    }
}

/// A device's name with the input it is showing, for a picker row and for the
/// band's own label.
///
/// One function so the two can never word it differently: choosing
/// "Scarlett  -  inputs 1/2" in the picker and reading something else in the
/// band is how somebody ends up unsure which input a take actually holds.
fn with_channel(name: &str, pick: ChannelPick) -> String {
    let word = if pick.channels() == 2 {
        "inputs"
    } else {
        "input"
    };
    format!("{name}  -  {word} {}", channel_label(pick))
}

/// Which input of a device a pick names, as bare numbers: "3", "4/5".
///
/// **Separable from the device's name on purpose.** A mixer strip has room for
/// one of the two, and the half worth keeping is this one — the interface is
/// the same on every channel of it, so the desk puts a short name in front and
/// this after: "x - 3", "x - 4/5".
///
/// One-based, because that is what is printed on the box.
pub fn channel_label(pick: ChannelPick) -> String {
    match pick {
        ChannelPick::Mono(a) => format!("{}", a + 1),
        ChannelPick::Stereo(a, b) => format!("{}/{}", a + 1, b + 1),
    }
}

/// Where a pick sorts among its device's rows: by first input, then by width.
fn pick_order(pick: ChannelPick) -> (u16, u16) {
    match pick {
        ChannelPick::Mono(a) => (a, a),
        ChannelPick::Stereo(a, b) => (a, b),
    }
}

/// Follow each device with the inputs of it the user asked to see.
///
/// **Rows, not a mode.** The alternative was what this replaced: one hidden
/// "which input" setting attached to the selected device, so recording the
/// room mic meant opening a panel and changing it back afterwards. An
/// interface's inputs are separate sources; they belong in the list of sources
/// beside the interface itself, and picking one is picking a microphone.
fn with_exposed(found: Vec<DeviceInfo>, exposed: &[String]) -> Vec<DeviceInfo> {
    let mut out: Vec<DeviceInfo> = Vec::with_capacity(found.len());
    for d in found {
        let mut extras: Vec<(ChannelPick, String)> = exposed
            .iter()
            .filter_map(|uid| {
                let (key, pick) = split_channel(uid);
                (key == d.uid)
                    .then_some(())
                    .and(pick)
                    .map(|p| (p, uid.clone()))
            })
            .collect();
        extras.sort_by_key(|(p, _)| pick_order(*p));
        extras.dedup_by(|a, b| a.1 == b.1);
        let name = d.name.clone();
        out.push(d);
        for (pick, uid) in extras {
            out.push(DeviceInfo {
                uid,
                name: with_channel(&name, pick),
                // The system default is the DEVICE. A row for one of its
                // inputs is this app's invention and the OS has no opinion
                // about it, so it never wears that badge.
                default: false,
            });
        }
    }
    out
}

impl CaptureDevices for AudioInputs {
    fn list(&self) -> Vec<DeviceInfo> {
        // Not cached, deliberately: an interface plugged in while the Recorder
        // band is open must appear without a restart, and cpal has no change
        // notification to hang a cache invalidation on.
        let Ok(found) = tangent_record::audio::input_devices() else {
            // An empty world on macOS is what a missing microphone entitlement
            // looks like (RECORDER-PLAN §0). The band says "no audio inputs"
            // either way, which is the honest report — it genuinely cannot see
            // any, and guessing at the reason here would be guessing.
            return Vec::new();
        };
        let mut out = Vec::new();
        // **PipeWire first, and on its own when it answers.**
        //
        // On a PipeWire machine, cpal's list is a lie of omission: PipeWire
        // holds every card exclusively, ALSA returns `EBUSY` for each one, and
        // the single PCM that opens is `pipewire` — which follows whatever the
        // desktop's default source happens to be. The owner had a Scarlett
        // plugged in, one entry in the picker called `pipewire`, and a
        // recording of the laptop's built-in microphone.
        //
        // So when PipeWire answers, its answer REPLACES the cpal list rather
        // than joining it: the cpal entries are the same hardware reached
        // through a route that cannot be aimed, and offering both would be
        // offering the broken one beside the working one with nothing to tell
        // them apart. An empty answer — no PipeWire, no `pw-dump` — falls
        // through to exactly what every earlier build did.
        // **Except through JACK, where this same substitution is the fault.**
        // A JACK host has no `pipewire` PCM to aim, so every row below would
        // fail to open — and because they REPLACE the cpal list rather than
        // joining it, they would hide the one entry that works. See
        // `audio::pipewire_pcm_route_applies`.
        let pipewire_sources = if tangent_record::audio::pipewire_pcm_route_applies() {
            tangent_record::audio::pipewire_sources()
        } else {
            // Not merely unused: `pw-dump` is a subprocess, and this runs
            // every time the picker opens.
            Vec::new()
        };
        for src in pipewire_sources {
            let uid = format!("{PIPEWIRE_UID}{}", src.node);
            out.push(DeviceInfo {
                uid: uid.clone(),
                name: src.description.clone(),
                // PipeWire has a default source, but `pw-dump` does not mark
                // it in the node's own props. Left unmarked rather than
                // guessed: a badge on the wrong row is worse than no badge.
                default: false,
            });
        }
        if !out.is_empty() {
            return with_exposed(out, &lock(&self.0).exposed);
        }
        for d in found {
            // The uid is the name-plus-occurrence key, not the bare name:
            // `DeviceKey` exists because two identical interfaces report the
            // same string and cpal offers no way to compare devices.
            let key = d.key.to_setting();
            out.push(DeviceInfo {
                uid: key.clone(),
                name: d.key.to_string(),
                default: d.is_default,
            });
        }
        with_exposed(out, &lock(&self.0).exposed)
    }

    fn open(&mut self, uid: &str) -> Result<(), String> {
        let mut sel = lock(&self.0);
        sel.wanted = (!uid.is_empty()).then(|| uid.to_owned());
        // Choosing the None row IS a choice, and the whole point of this flag.
        sel.explicit = true;
        sel.error = None;
        Ok(())
    }

    fn current(&self) -> Option<String> {
        lock(&self.0).wanted.clone()
    }

    fn current_name(&self) -> Option<String> {
        let sel = lock(&self.0);
        let name = sel.open_name.clone()?;
        // The CHANNEL too, when one was chosen, or the band would say
        // "Scarlett 18i20" whether it is recording the whole interface or the
        // one input the piano is in — which are different takes.
        //
        // Read off the selection rather than off the open stream: the stream
        // knows only that it is mono. The two can disagree in one case, a
        // device that came back from a hub with fewer inputs than the saved
        // channel number, where the stream falls back to everything and this
        // still names the input that was asked for. Re-picking settles it.
        match sel.wanted.as_deref().and_then(|u| split_channel(u).1) {
            Some(pick) => Some(with_channel(&name, pick)),
            None => Some(name),
        }
    }
}

/// A device and, when the user picked one, the input of it to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioChoice {
    pub selection: tangent_record::audio::InputSelection,
    /// Which inputs. Zero-based, and never yet known to exist on the device
    /// that opens — that is checked where the stream is built.
    pub channels: tangent_record::audio::Picks,
}

/// The selection as `tangent-record` wants it, or `None` for "open nothing".
///
/// Never-chosen becomes the host's own default, so somebody who has never
/// opened the picker still gets a live meter — that is the entire point of the
/// meter being live before arming. Explicitly-chosen-None becomes `None`, and
/// the caller closes the device.
pub fn audio_selection(shared: &Shared) -> Option<AudioChoice> {
    use tangent_record::audio::{DeviceKey, InputSelection};
    let sel = lock(shared);
    match sel.wanted.as_deref() {
        Some(uid) => {
            let (key, channel) = split_channel(uid);
            let selection = match key.strip_prefix(PIPEWIRE_UID) {
                // **A saved `pw:` uid outlives the host that could open it.**
                // Switching to JACK does not rewrite the settings file, so the
                // uid from the last ALSA session is still what arrives here —
                // and `resolve` would answer `NotFound` for a PCM the JACK
                // host has never had, leaving the app with no input and no
                // explanation. The host's own default is what that uid was
                // standing in for, so that is what it falls back to; picking
                // again in Setup writes a uid that means something here.
                Some(node) if tangent_record::audio::pipewire_pcm_route_applies() => {
                    InputSelection::PipewireNode(node.to_owned())
                }
                Some(_) => InputSelection::Default,
                None => InputSelection::Key(DeviceKey::from_setting(key)),
            };
            // **The extras, and only the ones on the same box.** A uid from
            // another device is not a second interface this app can open; it
            // is a leftover, and obeying it would open a channel number
            // against hardware that never had it.
            let mut picks: Vec<ChannelPick> = if sel.channel_picks.is_empty() {
                channel.into_iter().collect()
            } else {
                // The desk's own bindings, verbatim and in channel order —
                // duplicates INCLUDED: two channels on input 1 are two
                // strips of the same microphone, which is a real desk.
                sel.channel_picks.clone()
            };
            if sel.channel_picks.is_empty() && !picks.is_empty() {
                for uid in &sel.extra {
                    let (k, pick) = split_channel(uid);
                    if k != key {
                        continue;
                    }
                    if let Some(p) = pick {
                        if !picks.contains(&p) {
                            picks.push(p);
                        }
                    }
                }
            }
            let channels = tangent_record::audio::Picks::from_slice(&picks);
            Some(AudioChoice {
                selection,
                channels,
            })
        }
        // **Nothing chosen means nothing opened.** There used to be a fallback
        // to `InputSelection::Default` here, for the case where the user had
        // never opened the picker — the idea being that a live meter is a
        // better first impression than a dead one.
        //
        // It is not worth what it costs. "The system default input" is whatever
        // the OS happens to be pointing at, which on a machine with Loopback or
        // a virtual device installed is a mic that records the wrong thing or
        // nothing at all — and the user's complaint was exactly that: the app
        // kept coming up on a Virtual Mic they had never chosen. It also meant
        // raising the microphone permission prompt at launch, for a device
        // nobody asked for.
        //
        // An app should not open your microphone until you say which one. The
        // band already says "no audio input selected", which is a prompt rather
        // than a fault, and a plugin-only take needs no input at all.
        None => {
            // **Nothing chosen opens the SYSTEM OUTPUT's own box** — the
            // owner's rule: input and output matched by default. The input
            // side of whatever device the OS is playing through (a Scarlett
            // both ways on their desk); no matching input, nothing opens —
            // the bare system microphone is still never taken uninvited,
            // and an explicit "None - record MIDI only" still stands.
            if sel.explicit {
                return None;
            }
            drop(sel);
            use cpal::traits::{DeviceTrait, HostTrait};
            let out_name = tangent_record::audio::with_host(|host| {
                host.default_output_device().and_then(|d| d.name().ok())
            })?;
            // By the hardware inside the endpoint name: see `same_box`.
            let matched = tangent_record::audio::input_devices()
                .ok()?
                .into_iter()
                .find(|d| same_box(&d.key.name, &out_name))?;
            // **The match BECOMES the wanted device.** Leaving `wanted` at
            // None while the session opens the match kept the selection
            // stale for ever — `wanted != open` — so every frame paid a
            // full device enumeration AND re-opened the input: the
            // "ludicrous" lag the owner measured with their own hands.
            // Promoted, the reconciler settles like any chosen device, the
            // host mirrors it into settings, and the pick survives.
            let uid = matched.key.to_setting();
            let mut sel = lock(shared);
            sel.wanted = Some(uid);
            Some(AudioChoice {
                selection: InputSelection::Key(matched.key),
                channels: tangent_record::audio::Picks::from_slice(&[]),
            })
        }
    }
}

/// **Whether two endpoint names are the two sides of one box**: the HARDWARE
/// inside the name.
///
/// CoreAudio names a duplex interface identically on both sides; WASAPI
/// wraps it, "Speakers (Scarlett 2i2 USB)" and "Microphone (Scarlett 2i2
/// USB)", so exact equality NEVER matched on Windows and no input ever
/// opened: the tester's takes recorded silence. The core is what sits inside
/// the parentheses when there are any.
pub(crate) fn same_box(a: &str, b: &str) -> bool {
    fn core(name: &str) -> &str {
        match (name.find('('), name.rfind(')')) {
            (Some(a), Some(b)) if b > a + 1 => &name[a + 1..b],
            _ => name,
        }
    }
    a == b || core(a) == core(b)
}

/// What stands in for a saved input that would not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StandIn {
    /// The input side of the interface the output is playing through.
    OwnBox(tangent_record::audio::DeviceKey),
    /// The system's default input.
    Default,
    /// Nothing: the default input is a virtual device, named here.
    Virtual(String),
    /// Nothing, and nothing to say beyond the open's own error.
    Nothing,
}

/// **What stands in for a saved input that would not open**, decided from
/// what is on the machine. The opens themselves are `record::Session`'s.
///
/// A saved input that is not there (the interface unplugged, or a name from
/// another host's list) used to fall straight to the system's default input,
/// "whatever the OS says the machine's microphone is". Two things were wrong
/// with that on the owner's own machine, where the log holds thirty opens of
/// it:
///
/// - **The default input was not a microphone.** It was a virtual device
///   that another program fills with applications' audio, Tangent's own
///   output among them: monitored, that is Tangent played back into itself,
///   and in a take it is a recording of the wrong thing under a banner
///   nobody reads. And the open imposed the engine's sample rate on it,
///   which is another program's device. A virtual device is somebody's
///   routing. It is opened when it is chosen and never as a stand-in.
/// - **The interface on the desk was passed over.** The rule for a session
///   that never chose an input is the owner's: the input side of the box
///   the output plays through, or nothing (`audio_selection`). A saved name
///   that resolves nowhere under this host deserves the same first answer,
///   before any other device is considered.
///
/// So, in order: the output's own box when it has an input side and is not
/// the device that just failed; then the default input, unless it is
/// virtual; then nothing. A default input nobody could name is still tried,
/// as it always was: where nothing can say what a device is (every platform
/// but macOS today), nothing here refuses one.
pub(crate) fn stand_in(
    saved: &tangent_record::audio::InputSelection,
    output: Option<&str>,
    inputs: &[tangent_record::audio::DeviceKey],
    default_input: Option<&str>,
    is_virtual: impl Fn(&str) -> bool,
) -> StandIn {
    use tangent_record::audio::InputSelection;
    let saved_key = match saved {
        // The default would not open: there is nothing behind it to try.
        InputSelection::Default => return StandIn::Nothing,
        InputSelection::Key(k) => Some(k),
        InputSelection::PipewireNode(_) => None,
    };
    let own = output.and_then(|out| {
        inputs
            .iter()
            .find(|k| same_box(&k.name, out) && Some(*k) != saved_key && !is_virtual(&k.name))
    });
    if let Some(key) = own {
        return StandIn::OwnBox(key.clone());
    }
    match default_input {
        Some(name) if is_virtual(name) => StandIn::Virtual(name.to_owned()),
        _ => StandIn::Default,
    }
}

/// Write back what actually happened, so the band can show it.
///
/// Always called after an attempt, success or failure. A failed open that left
/// `open != wanted` would be retried every frame forever.
pub fn settle(
    shared: &Shared,
    opened: Option<String>,
    name: Option<String>,
    error: Option<String>,
) {
    let mut sel = lock(shared);
    sel.open = opened;
    sel.settled = true;
    sel.open_name = name;
    sel.error = error;
}

/// What the audio system itself can be asked, for the Setup panel.
///
/// A unit struct: both questions are answered by `tangent_record::audio` from
/// process-global state, so there is nothing to hold. It is a trait object all
/// the same because `tangent-ui` may not name cpal — that is what the firewall
/// is — and because a build with no audio hands over `None` instead.
pub struct Setup(Shared);

impl Setup {
    pub fn new(shared: &Shared) -> Self {
        Self(Arc::clone(shared))
    }
}

impl tangent_ui::ports::AudioSetup for Setup {
    fn systems(&self) -> Vec<String> {
        tangent_record::audio::systems()
    }

    /// Read off the cached host the streams open through, on the UI thread
    /// the panel opens on. No driver load: a cold or stale cache builds the
    /// host for the current choice first (`build_host`), which under ASIO
    /// constructs an empty `sys::Asio` and touches no driver.
    fn active_system(&self) -> Option<String> {
        Some(tangent_record::audio::active_system())
    }

    /// Empty on failure, which the panel renders as "the system's own" and
    /// "none reported" beside it - the same answer `rates` gives, and the
    /// honest one: a host that cannot be enumerated has no names to offer.
    /// And `None`, which is not empty, until the process-wide system is the one asked for, ASIO
    /// excepted: see `output_device_names_for`.
    fn outputs(&self, system: Option<&str>) -> Option<Vec<String>> {
        tangent_record::audio::output_device_names_for(system).map(Result::unwrap_or_default)
    }

    /// **The device send's list, never the engine's.** `outputs` follows the
    /// chosen system, and under ASIO that is the registry's drivers, with no
    /// virtual cable among them; the send opens on WASAPI by id whatever the
    /// engine runs on (`tangent_record::devsend::send_host`), so its list
    /// comes from there and touches no ASIO state.
    ///
    /// **macOS from the HAL's properties**, as `desktop::listed_outputs`
    /// does and for its measured reason: cpal builds an AUHAL per device to
    /// list outputs, about 21 ms each. The names are cpal's own, so the open
    /// finds what was listed.
    fn send_outputs(&self) -> Vec<String> {
        #[cfg(target_os = "macos")]
        {
            crate::outpath::output_names()
        }
        #[cfg(not(target_os = "macos"))]
        {
            tangent_record::devsend::output_names()
        }
    }

    /// The graph's floor, where there is a graph to ask.
    ///
    /// Read every time rather than cached: a user who edits their PipeWire
    /// config to fix exactly the problem this reports should see the panel
    /// agree with them without restarting the app.
    fn graph_floor_frames(&self) -> Option<u32> {
        tangent_record::audio::graph_clock().map(|g| g.floor())
    }

    fn input_channels(&self) -> u16 {
        let want = lock(&self.0).wanted.clone();
        let Some(uid) = want else {
            return 0;
        };
        let (key, _) = split_channel(&uid);
        // PipeWire knows its own node's width; ALSA's answer comes from the
        // device's default config. Either way this is what the chooser lays
        // its buttons out from, so a wrong number is a chooser that offers
        // inputs the device does not have.
        // A `pw:` uid left over from an ALSA session is not a device this
        // host can see, and its old width would lay the chooser out for one
        // that is not open. Zero is what "cannot be seen" means here already.
        if let Some(node) = key.strip_prefix(PIPEWIRE_UID) {
            if !tangent_record::audio::pipewire_pcm_route_applies() {
                return 0;
            }
            return tangent_record::audio::pipewire_sources()
                .into_iter()
                .find(|s| s.node == node)
                .and_then(|s| s.channels)
                .unwrap_or(0);
        }
        let key = tangent_record::audio::DeviceKey::from_setting(key);
        tangent_record::audio::input_devices()
            .ok()
            .into_iter()
            .flatten()
            .find(|d| d.key == key)
            .and_then(|d| d.channels)
            .unwrap_or(0)
    }

    fn exposed(&self) -> Vec<(u16, Option<u16>)> {
        let sel = lock(&self.0);
        let Some(uid) = sel.wanted.as_deref() else {
            return Vec::new();
        };
        // The device the picker is pointed at, whether or not the row it is
        // pointed at is one of its channels.
        let (key, _) = split_channel(uid);
        let mut picks: Vec<ChannelPick> = sel
            .exposed
            .iter()
            .filter_map(|u| {
                let (k, p) = split_channel(u);
                (k == key).then_some(()).and(p)
            })
            .collect();
        picks.sort_by_key(|p| pick_order(*p));
        picks.dedup();
        picks
            .into_iter()
            .map(|p| match p {
                ChannelPick::Mono(a) => (a, None),
                ChannelPick::Stereo(a, b) => (a, Some(b)),
            })
            .collect()
    }

    fn set_exposed(&mut self, picks: Vec<(u16, Option<u16>)>) -> Vec<String> {
        let mut sel = lock(&self.0);
        let Some(uid) = sel.wanted.clone() else {
            return sel.exposed.clone();
        };
        let (key, open_pick) = split_channel(&uid);
        let key = key.to_owned();
        // Everything belonging to some OTHER device is left exactly as it is.
        // The chooser only ever shows one interface, and a panel that silently
        // forgot the others would lose a setup every time somebody swapped a
        // box over.
        let mut all: Vec<String> = sel
            .exposed
            .iter()
            .filter(|u| split_channel(u).0 != key)
            .cloned()
            .collect();
        let mut mine: Vec<String> = picks
            .into_iter()
            .map(|(a, b)| {
                channel_uid(
                    &key,
                    match b {
                        Some(b) => ChannelPick::Stereo(a, b),
                        None => ChannelPick::Mono(a),
                    },
                )
            })
            .collect();
        mine.sort();
        mine.dedup();
        all.extend(mine.iter().cloned());
        sel.exposed = all.clone();
        // **A row that has just stopped existing must not stay selected.**
        // Unticking the input you are recording leaves the picker pointing at
        // a row that is no longer in the list; falling back to the whole device
        // keeps a microphone open, which is the difference between a tidy-up
        // and a silent take.
        if open_pick.is_some() && !mine.contains(&uid) {
            sel.wanted = Some(key);
            // The stream reopens, exactly as a device change does.
            sel.explicit = true;
            sel.error = None;
        }
        all
    }

    fn rates(&self) -> Vec<u32> {
        // The rates of the device the user has SELECTED, and the host's
        // default only when they have selected nothing. Not the device that is
        // OPEN: a panel opened while an interface is unplugged should offer
        // that interface's rates rather than silently offering the built-in
        // microphone's under its name.
        //
        // The channel is dropped on the way past. Every input of a device runs
        // at the device's rate — that is what a device rate is — so a panel
        // that offered a different list for input 3 would be inventing one.
        match audio_selection(&self.0) {
            Some(choice) => tangent_record::audio::input_rates(&choice.selection),
            None => tangent_record::audio::input_rates(&tangent_record::audio::InputSelection::Default),
        }
    }

    /// Straight through to [`crate::outpath::probe`].
    ///
    /// Nothing to translate: the probe already answers in the port's own
    /// vocabulary, because the alternative was a second identical struct on
    /// this side of the firewall for no reader's benefit. The uid grammar
    /// that `set_exposed` keeps over here is a grammar `tangent-ui` must not
    /// learn; a transport and a frame count are not.
    fn output_path(&self, device: Option<&str>) -> tangent_ui::ports::OutputPath {
        crate::outpath::probe(device)
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Cameras
// ───────────────────────────────────────────────────────────────────────────

/// Every camera the system can see, plus the selection.
///
/// The same shape as [`AudioInputs`] and for the same reasons, with one real
/// difference: `tangent_record::camera::cameras()` distinguishes "no cameras" from
/// "not allowed to look", and this is where that distinction stops being
/// available. It is preserved by [`Cameras::denied`], which the band reads, so
/// the user is sent to System Settings rather than to a shop.
pub struct Cameras {
    shared: Shared,
    /// Sticky. Enumeration happens whenever a picker opens, but the band draws
    /// every frame and must not enumerate at 60 Hz to find out whether to show
    /// the permission note.
    denied: Arc<Mutex<Option<String>>>,
}

impl Cameras {
    pub fn new() -> (Self, Shared, Arc<Mutex<Option<String>>>) {
        let shared: Shared = Arc::new(Mutex::new(Selection::default()));
        let denied = Arc::new(Mutex::new(None));
        (
            Self {
                shared: Arc::clone(&shared),
                denied: Arc::clone(&denied),
            },
            shared,
            denied,
        )
    }
}

impl CaptureDevices for Cameras {
    fn list(&self) -> Vec<DeviceInfo> {
        match tangent_record::camera::cameras() {
            Ok(found) => {
                if let Ok(mut d) = self.denied.lock() {
                    *d = None;
                }
                found
                    .into_iter()
                    .map(|c| DeviceInfo {
                        // A real UID, unlike the audio side: two identical
                        // webcams have different ones and a UID survives an OS
                        // language change, which `localizedName` does not.
                        uid: c.uid,
                        name: c.name,
                        default: c.is_default,
                    })
                    .collect()
            }
            Err(e) => {
                // Recorded rather than discarded. "No cameras found" and "you
                // said no to the permission prompt and it will never appear
                // again" send the user to completely different places.
                if let Ok(mut d) = self.denied.lock() {
                    *d = Some(e.to_string());
                }
                Vec::new()
            }
        }
    }

    fn open(&mut self, uid: &str) -> Result<(), String> {
        let mut sel = lock(&self.shared);
        sel.wanted = (!uid.is_empty()).then(|| uid.to_owned());
        sel.explicit = true;
        sel.error = None;
        Ok(())
    }

    fn current(&self) -> Option<String> {
        lock(&self.shared).wanted.clone()
    }

    fn current_name(&self) -> Option<String> {
        lock(&self.shared).open_name.clone()
    }
}

/// What each open input is called and how wide it is, in strip order.
///
/// **The primary first**, because `wanted` is input 1 and the extras are
/// inputs 2 upward — the same order `audio_selection` builds the picks in, and
/// the same order the capture lays their channels out in. Three orders that
/// have to agree, and they agree by all coming from here.
///
/// Empty while nothing is open. An extra whose device key does not match the
/// primary's is dropped, exactly as `audio_selection` drops it.
pub fn open_inputs(shared: &Shared) -> Vec<(String, String, bool)> {
    let sel = lock(shared);
    let (Some(name), Some(uid)) = (sel.open_name.clone(), sel.wanted.clone()) else {
        return Vec::new();
    };
    let (key, pick) = split_channel(&uid);
    let described = |p: Option<ChannelPick>| match p {
        Some(p) => (name.clone(), channel_label(p), p.channels() == 2),
        // The whole device: as wide as it is, and a stereo interface is the
        // ordinary case.
        None => (name.clone(), String::new(), true),
    };
    let mut out = vec![described(pick)];
    // Only when the primary is one channel of the device. With the whole
    // device open there is nothing left to add beside it.
    if pick.is_some() {
        for extra in &sel.extra {
            let (k, p) = split_channel(extra);
            if k == key {
                if let Some(p) = p {
                    out.push(described(Some(p)));
                }
            }
        }
    }
    // **Every one of them, uncut.** This was truncated to the capture's pick
    // count, a fixed number that a desk outgrew: an input past it was opened
    // and recorded and drew no strip. The picks are as many as the desk binds
    // now (`tangent_record::audio::Picks`), so the names are too.
    out
}

/// Choose the inputs open beside the primary, as channel uids.
pub fn set_extra_inputs(shared: &Shared, uids: Vec<String>) {
    let mut sel = lock(shared);
    if sel.extra != uids {
        sel.extra = uids;
        // The stream has to be rebuilt: how many channels it carries and which
        // ones is decided when it opens.
        sel.settled = false;
    }
}

/// A snapshot of the selection, for the reconciler to read.
///
/// Cloned out rather than handing back a guard: the reconciler goes on to open
/// a device, which takes tens of milliseconds, and holding this lock across
/// that would block the next frame's picker.
pub fn selection(shared: &Shared) -> Selection {
    let sel = lock(shared);
    Selection {
        channel_picks: Vec::new(),
        wanted: sel.wanted.clone(),
        extra: sel.extra.clone(),
        explicit: sel.explicit,
        open: sel.open.clone(),
        open_name: sel.open_name.clone(),
        error: sel.error.clone(),
        settled: sel.settled,
        // Not the reconciler's business: it opens what `wanted` names, and
        // which OTHER rows the picker offers changes nothing about that.
        exposed: Vec::new(),
    }
}

/// Seed the selection from what the settings file remembers.
///
/// Called once at startup. Without it a remembered device is never opened,
/// because the reconciler only ever acts on a difference and `wanted` would
/// start empty — so the app would silently fall back to the system default and
/// look like it had forgotten the choice.
/// The desk's explicit per-channel picks. A CHANGE marks the selection
/// stale, so the stream reopens with the new channel set — the same edge
/// a device change rides.
pub fn set_channel_picks(shared: &Shared, picks: Vec<ChannelPick>) {
    let mut sel = lock(shared);
    if sel.channel_picks != picks {
        sel.channel_picks = picks;
        sel.settled = false;
    }
}

pub fn restore(
    shared: &Shared,
    uid: Option<&str>,
    explicitly_off: bool,
    exposed: &[String],
    extra: &[String],
) {
    let mut sel = lock(shared);
    // `explicitly_off` is what makes "None - record MIDI only" survive a
    // restart. Deriving `explicit` from `uid.is_some()` alone would turn an
    // explicit no into a never-asked on every launch, and open the system
    // microphone for somebody who said not to.
    sel.explicit = uid.is_some() || explicitly_off;
    sel.wanted = uid.map(str::to_owned);
    // Kept even for devices that are not plugged in right now: `list` shows a
    // row only for hardware it can see, and an interface that comes back
    // should come back set up the way it was left.
    sel.exposed = exposed.to_vec();
    // The inputs open beside the first. Kept whole here and filtered where the
    // picks are built, so an interface that comes back comes back with all of
    // them rather than with whichever ones happened to be visible at launch.
    sel.extra = extra.to_vec();
}

/// The rows a fresh multichannel interface should arrive wearing: every
/// mono input, and the natural stereo pairs — 1/2, 3/4, onward. The
/// overlapping pairs (2/3 and friends) stay a chooser affair: they are
/// real patch bays, not defaults.
fn seed_rows(key: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for c in 0..width.min(usize::from(u16::MAX)) as u16 {
        rows.push(channel_uid(key, ChannelPick::Mono(c)));
    }
    // EVERY adjacent pair, overlapping ones included — 2/3 is as real as
    // 1/2, the owner's ruling, and the input menu lists exactly this set.
    for c in 0..width.saturating_sub(1) as u16 {
        rows.push(channel_uid(key, ChannelPick::Stereo(c, c + 1)));
    }
    rows
}

/// How many inputs the device behind `key` has right now. Zero when it
/// cannot be seen — a seed from a guess would be a seed to undo.
fn device_width(key: &str) -> usize {
    if let Some(node) = key.strip_prefix(PIPEWIRE_UID) {
        // Same as `Setup::input_channels`: through a host with no `pipewire`
        // PCM this uid names nothing, and a seed from a stale width is a seed
        // to undo.
        if !tangent_record::audio::pipewire_pcm_route_applies() {
            return 0;
        }
        return tangent_record::audio::pipewire_sources()
            .into_iter()
            .find(|s| s.node == node)
            .and_then(|s| s.channels)
            .unwrap_or(0) as usize;
    }
    let dk = tangent_record::audio::DeviceKey::from_setting(key);
    tangent_record::audio::input_devices()
        .ok()
        .into_iter()
        .flatten()
        .find(|d| d.key == dk)
        .and_then(|d| d.channels)
        .unwrap_or(0) as usize
}

/// Replace `key`'s rows in `exposed` with `rows`, keeping every other
/// device's exactly as it was. The merge `set_exposed` already does, as a
/// function the seed and the tests can share.
fn merge_exposed(exposed: &[String], key: &str, rows: Vec<String>) -> Vec<String> {
    let mut all: Vec<String> = exposed
        .iter()
        .filter(|u| split_channel(u).0 != key)
        .cloned()
        .collect();
    all.extend(rows);
    all
}

/// The DEVICE the selection wants, measured once: how many inputs its
/// hardware carries. One enumeration — callers cache it on the reconcile
/// edge; asking per frame is the lag the owner measured.
pub fn wanted_device_width(shared: &Shared) -> u16 {
    let key = {
        let sel = lock(shared);
        let Some(uid) = sel.wanted.clone() else {
            return 0;
        };
        let (key, _) = split_channel(&uid);
        key.to_owned()
    };
    device_width(&key).min(usize::from(u16::MAX)) as u16
}

/// **How many inputs the input menu offers**: the chosen device's own count,
/// and where nothing here goes by its name, the count of the stream that is
/// open.
///
/// A chosen device can be one this machine cannot see: unplugged, or named by
/// an audio system that is not the one running. Its width read 0, and at 0
/// the menu lists the interfaces themselves in place of IN 1 and IN 2, while
/// another one was open and playing. With nothing open either it stays 0, and
/// the interfaces are what there is to choose.
pub fn menu_width(chosen: u16, open: Option<usize>) -> u16 {
    match chosen {
        0 => open.map_or(0, |n| u16::try_from(n).unwrap_or(u16::MAX)),
        n => n,
    }
}

/// **The input chosen under another audio system is let go of**: `wanted` as
/// if nobody had chosen, so the next open takes the input side of the box
/// the new system plays through (`audio_selection`). What Setup exposes of
/// each device stays, for the day its system is back.
///
/// An explicit "None - record MIDI only" names no device, so it stands.
pub fn forget_input(shared: &Shared) {
    let mut sel = lock(shared);
    if sel.wanted.take().is_some() {
        sel.explicit = false;
        sel.settled = false;
    }
}

/// **The input last open under each audio system**, by the system's own name,
/// for as long as the session runs.
///
/// A change of system lets go of the old one's input ([`forget_input`]), and
/// the way back found nothing chosen: an interface picked by hand under
/// WASAPI came back as the microphone of whatever Windows plays through, a
/// laptop's own, with a live track listening to it. The name that means
/// nothing to the other system is the right one again on the return.
#[derive(Debug, Default)]
pub struct InputsBySystem(std::collections::HashMap<String, String>);

impl InputsBySystem {
    /// Keep the input that is open under `system`, if it is the one wanted.
    /// What stands in for one that is not there is nobody's choice, and nor
    /// is a name from before that the driver now playing has nothing to do
    /// with.
    pub fn keep(&mut self, system: &str, shared: &Shared) {
        let sel = lock(shared);
        let (Some(uid), Some(open)) = (sel.wanted.as_deref(), sel.open_name.as_deref()) else {
            return;
        };
        let key = split_channel(uid).0;
        let named = match key.strip_prefix(PIPEWIRE_UID) {
            Some(node) => node == open,
            None => tangent_record::audio::DeviceKey::from_setting(key).name == open,
        };
        if named {
            self.0.insert(system.to_owned(), uid.to_owned());
        }
    }

    /// Want the input that was open under `system` when it last ran, after
    /// [`forget_input`]. Nothing is wanted in place of "None - record MIDI
    /// only", and nothing where there is none to go back to: the open then
    /// picks as if nobody had chosen.
    pub fn ask_again(&self, system: &str, shared: &Shared) {
        let mut sel = lock(shared);
        if sel.wanted.is_none() && !sel.explicit {
            if let Some(uid) = self.0.get(system) {
                sel.wanted = Some(uid.clone());
                sel.explicit = true;
                sel.settled = false;
            }
        }
    }
}

/// **A multichannel interface arrives fully exposed.** The first time a
/// device with more than two inputs is selected, every mono input and the
/// natural stereo pairs are ticked for it, so the picker offers the whole
/// box without a trip through the chooser. Answers `(device key, the full
/// exposed list to persist)` when it seeded; `None` when there was nothing
/// to do. `seeded` is the keys already seeded once — a device somebody has
/// since pruned by hand must stay pruned, so the seed never runs twice.
pub fn auto_expose(shared: &Shared, seeded: &[String]) -> Option<(String, Vec<String>)> {
    let key = {
        let sel = lock(shared);
        let uid = sel.wanted.clone()?;
        let (key, _) = split_channel(&uid);
        key.to_owned()
    };
    // The marker is VERSIONED: "2|" is the every-adjacent-pair rule. A
    // device seeded under the old natural-pairs rule wears the bare key,
    // which no longer matches — so it is seeded once more with the full
    // set, which is what the owner asked for twice.
    let marker = format!("2|{key}");
    if seeded.iter().any(|k| k == &marker) {
        return None;
    }
    // Enumeration outside the lock: it can block on a slow backend.
    let width = device_width(&key);
    if width < 2 {
        return None;
    }
    let rows = seed_rows(&key, width);
    let mut sel = lock(shared);
    sel.exposed = merge_exposed(&sel.exposed, &key, rows);
    Some((format!("2|{key}"), sel.exposed.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The input menu counts the stream that is open where the chosen
    /// device cannot be counted.** Fails with the chosen device's width
    /// handed over alone, as it was: 0, and the menu lists device names.
    #[test]
    fn the_input_menu_counts_the_open_stream_when_the_chosen_input_is_not_there() {
        // A name left by the last system, and a two-input driver open.
        assert_eq!(menu_width(0, Some(2)), 2);
        // The chosen device's own count is the better answer: a stand-in
        // may be open in its place for the moment.
        assert_eq!(menu_width(18, Some(2)), 18);
        // Nothing known and nothing open is the interfaces' own list.
        assert_eq!(menu_width(0, None), 0);
        assert_eq!(menu_width(0, Some(100_000)), u16::MAX);
    }

    /// **A system switch lets go of the old system's input**, and of nothing
    /// else: what Setup exposes stays, and a chosen "no input" is no name of
    /// any system's. Fails with `forget_input` emptied: the endpoint's name
    /// is still what the next open is asked for.
    #[test]
    fn a_system_switch_does_not_leave_the_old_systems_input_wanted() {
        let shared: Shared = Shared::default();
        let old = "Microphone (Komplete Audio 6 MK2)";
        let shown = vec![channel_uid(old, ChannelPick::Mono(1))];
        restore(&shared, Some(old), false, &shown, &[]);
        settle(&shared, Some(old.to_owned()), Some(old.to_owned()), None);
        forget_input(&shared);
        let sel = selection(&shared);
        assert_eq!(sel.wanted, None, "the old system's name is still what will be opened");
        assert!(!sel.explicit, "letting go of a name reads as having chosen no input, and nothing opens");
        assert!(sel.is_stale(), "nothing asks for the new system's input");
        assert_eq!(lock(&shared).exposed, shown, "the old interface's setup went with its name");

        restore(&shared, None, true, &[], &[]);
        forget_input(&shared);
        assert!(selection(&shared).explicit, "\"None - record MIDI only\" did not survive a system switch");
    }

    /// **There and back is where it was.** An interface chosen by hand under
    /// one system is wanted again on the return to it, by the name that
    /// system has for it. Fails with `ask_again` emptied: nothing is wanted,
    /// and the open takes the input side of whatever the machine plays
    /// through.
    #[test]
    fn a_system_gone_back_to_wants_the_input_it_had() {
        let shared: Shared = Shared::default();
        let mut kept = InputsBySystem::default();
        let wanted = |shared: &Shared| selection(shared).wanted;
        let open = |shared: &Shared, uid: &str, name: &str| {
            lock(shared).wanted = Some(uid.to_owned());
            settle(shared, Some(uid.to_owned()), Some(name.to_owned()), None);
        };
        // An endpoint, one input of it picked, its name escaped as saved.
        let endpoint = "Microphone #2 (Interface 6)";
        let uid = channel_uid(&endpoint.replace('#', "##"), ChannelPick::Mono(1));
        open(&shared, &uid, endpoint);
        kept.keep("WASAPI", &shared);

        forget_input(&shared);
        kept.ask_again("ASIO", &shared);
        assert_eq!(wanted(&shared), None, "a system asked for the first time is asked for another one's input");
        open(&shared, "Interface 6 ASIO Driver", "Interface 6 ASIO Driver");
        kept.keep("ASIO", &shared);

        forget_input(&shared);
        kept.ask_again("WASAPI", &shared);
        assert_eq!(wanted(&shared).as_deref(), Some(uid.as_str()), "the interface chosen by hand is lost on the way back");
        assert!(selection(&shared).is_stale(), "nothing opens it");

        // Another box standing in for it is not what was chosen, and nor is
        // a name another system left behind while a driver plays.
        settle(&shared, Some(uid.clone()), Some("Microphone (Laptop Audio)".to_owned()), None);
        kept.keep("WASAPI", &shared);
        open(&shared, &uid, "Interface 6 ASIO Driver");
        kept.keep("ASIO", &shared);
        forget_input(&shared);
        kept.ask_again("ASIO", &shared);
        assert_eq!(wanted(&shared).as_deref(), Some("Interface 6 ASIO Driver"));
        forget_input(&shared);
        kept.ask_again("WASAPI", &shared);
        assert_eq!(wanted(&shared).as_deref(), Some(uid.as_str()));

        // And "no input" is a choice on every system.
        restore(&shared, None, true, &[], &[]);
        kept.ask_again("WASAPI", &shared);
        assert_eq!(wanted(&shared), None, "a system switch opened an input for somebody who said none");
    }

    /// **The band names the interface, not its PipeWire node.** The owner's
    /// AUDIO SETUP row showed nothing (the node name was too long to draw) and
    /// would have said `alsa_input.usb-Focusrite_...pro-input-0` if it had.
    #[test]
    fn the_band_names_the_interface_not_its_pipewire_node() {
        let node = "alsa_input.usb-Focusrite_Scarlett_Solo_USB_Y771VU50AAEF28-00.pro-input-0";
        assert_eq!(
            band_device_name(Some(node), None, "", None).as_deref(),
            Some("Focusrite Scarlett Solo USB")
        );
        // The owner's own short name wins, trimmed, as it does on the strips
        // (one typed before short names were tied to their interface: see
        // `a_short_name_names_only_the_interface_it_was_given_to`).
        assert_eq!(band_device_name(Some(node), None, "  solo ", None).as_deref(), Some("solo"));
        // Not open: the chosen device, never the uid's private grammar.
        let uid = channel_uid(&format!("{PIPEWIRE_UID}{node}"), ChannelPick::Stereo(0, 1));
        let missing = band_device_name(None, Some(&uid), "", None).expect("a chosen device has a name");
        assert_eq!(missing, "Focusrite Scarlett Solo USB");
        assert!(!missing.contains(CHANNEL_SEP) && !missing.starts_with(PIPEWIRE_UID));
        // macOS / Windows names pass through; a cpal key is spelled as the
        // picker spells it.
        assert_eq!(band_device_name(Some("Scarlett 2i2 USB"), None, "", None).as_deref(), Some("Scarlett 2i2 USB"));
        assert_eq!(
            band_device_name(None, Some("Scarlett 2i2 USB#1"), "", None).as_deref(),
            Some("Scarlett 2i2 USB (2)")
        );
        // A PCI node is a bus address, and is left alone.
        let pci = "alsa_input.pci-0000_00_1f.3.analog-stereo";
        assert_eq!(band_device_name(Some(pci), None, "", None).as_deref(), Some(pci));
        // A card with no serial keeps every word of its model.
        assert_eq!(
            band_device_name(Some("alsa_input.usb-BEHRINGER_UMC204HD_192k-00.analog-stereo"), None, "", None)
                .as_deref(),
            Some("BEHRINGER UMC204HD 192k")
        );
        // Nothing chosen is nothing, whatever the alias says.
        assert_eq!(band_device_name(None, None, "x", None), None);
        // The chosen interface unplugged: the session fell back to the laptop
        // mic, and the short name must not be pinned on it.
        assert_eq!(
            band_device_name(Some("MacBook Pro Microphone"), Some("Scarlett Solo USB"), "solo", None).as_deref(),
            Some("MacBook Pro Microphone")
        );
        assert_eq!(
            band_device_name(Some("Scarlett Solo USB"), Some("Scarlett Solo USB"), "solo", None).as_deref(),
            Some("solo"),
            "the short name names the interface it was given to"
        );
        assert_eq!(band_device_name(Some(node), Some(&uid), "solo", None).as_deref(), Some("solo"));
        // Chosen and not open at all: the chosen device, not its short name.
        assert_eq!(band_device_name(None, Some(&uid), "solo", None).as_deref(), Some("Focusrite Scarlett Solo USB"));
        // WirePlumber's duplicate suffix does not eat the profile's digit.
        assert_eq!(
            device_display_name(&format!("{node}.2")),
            "Focusrite Scarlett Solo USB"
        );
        // A USB node without an interface number is passed through whole.
        let odd = "alsa_input.usb-Some_Thing.analog-stereo";
        assert_eq!(device_display_name(odd), odd);
    }

    /// **A short name names the interface it was given to, and nothing
    /// else.** With nothing chosen the session records from the system's
    /// default input, and the short name applied to whatever that was - so
    /// unplugging the interface moved "solo" onto the laptop's microphone,
    /// the very failure the rule for a chosen interface exists to prevent.
    /// The name now carries the device it was typed for.
    #[test]
    fn a_short_name_names_only_the_interface_it_was_given_to() {
        let node = "alsa_input.usb-Focusrite_Scarlett_Solo_USB_Y771VU50AAEF28-00.pro-input-0";
        let given = Some("Focusrite Scarlett Solo USB");
        // Nothing chosen, the interface open: its short name.
        assert_eq!(band_device_name(Some(node), None, "solo", given).as_deref(), Some("solo"));
        // Nothing chosen, the interface unplugged: the default input now open
        // is the laptop's microphone, and it keeps its own name.
        assert_eq!(
            band_device_name(Some("MacBook Pro Microphone"), None, "solo", given).as_deref(),
            Some("MacBook Pro Microphone"),
            "the short name followed the default input onto another device"
        );
        // Another interface CHOSEN is not the one the name was given to.
        assert_eq!(
            band_device_name(Some("Scarlett 2i2 USB"), Some("Scarlett 2i2 USB"), "solo", given).as_deref(),
            Some("Scarlett 2i2 USB"),
            "the short name went with the choice to another interface"
        );
        // The strips ask the same rule.
        assert_eq!(alias_for_open(Some("MacBook Pro Microphone"), None, "solo", given), None);
        assert_eq!(alias_for_open(Some(node), None, " solo ", given), Some("solo"));
    }

    fn a_device(uid: &str, name: &str) -> DeviceInfo {
        DeviceInfo {
            uid: uid.to_owned(),
            name: name.to_owned(),
            default: false,
        }
    }

    /// **A fresh multichannel box arrives fully ticked**: every mono, and
    /// the natural pairs — never the overlapping ones — and seeding one
    /// device leaves every other device's rows alone.
    #[test]
    fn a_multichannel_seed_ticks_every_mono_and_natural_pair() {
        let key = "Scarlett 18i20#0";
        let rows = seed_rows(key, 4);
        let labels: Vec<String> = rows
            .iter()
            .map(|u| {
                let (_, p) = split_channel(u);
                channel_label(p.expect("a seeded row names an input"))
            })
            .collect();
        // EVERY mono and EVERY adjacent pair, overlapping ones included —
        // the input menu lists exactly this set.
        assert_eq!(labels, vec!["1", "2", "3", "4", "1/2", "2/3", "3/4"]);
        // A plain stereo box seeds too: two monos and the pair.
        let rows2 = seed_rows(key, 2);
        assert_eq!(rows2.len(), 3);

        // The merge keeps the other interface exactly as it was.
        let other = channel_uid("UMC404HD#0", ChannelPick::Mono(2));
        let merged = merge_exposed(&[other.clone()], key, rows);
        assert!(merged.contains(&other), "the seed ate another device's row");
        assert_eq!(merged.len(), 8);
    }

    /// **Every ticked input is a row of its own, and they coexist.**
    ///
    /// The owner's requirement in their words: mono 6 and 1/2 and 4/5 must all
    /// show up in the input selector at the SAME time, each named for the
    /// interface and the inputs it holds. The chooser this replaced could hold
    /// exactly one of the three.
    #[test]
    fn every_exposed_input_is_its_own_row() {
        let key = "Scarlett 18i20#0";
        let exposed: Vec<String> = vec![
            channel_uid(key, ChannelPick::Mono(5)),
            channel_uid(key, ChannelPick::Stereo(0, 1)),
            channel_uid(key, ChannelPick::Stereo(3, 4)),
        ];
        let rows = with_exposed(
            vec![
                a_device(key, "Scarlett 18i20"),
                a_device("MacBook Pro Microphone#0", "MacBook Pro Microphone"),
            ],
            &exposed,
        );
        let names: Vec<&str> = rows.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Scarlett 18i20",
                "Scarlett 18i20  -  inputs 1/2",
                "Scarlett 18i20  -  inputs 4/5",
                "Scarlett 18i20  -  input 6",
                "MacBook Pro Microphone",
            ],
            "the picker did not offer all three at once, under the interface"
        );
        // Every row still opens something distinct: the uids are what the
        // reconciler acts on, and two rows sharing one would be two names for
        // the same microphone.
        let mut uids: Vec<&str> = rows.iter().map(|d| d.uid.as_str()).collect();
        let n = uids.len();
        uids.sort_unstable();
        uids.dedup();
        assert_eq!(uids.len(), n, "two rows named the same input");
    }

    /// A remembered input for hardware that is not plugged in shows nothing,
    /// and is not forgotten either.
    ///
    /// Both halves matter: a row for an absent interface is a microphone that
    /// cannot be opened, and dropping the setting because the box was unplugged
    /// would mean setting it up again every time it comes back.
    #[test]
    fn an_absent_interface_contributes_no_rows_and_loses_nothing() {
        let gone = channel_uid("Scarlett 18i20#0", ChannelPick::Stereo(0, 1));
        let rows = with_exposed(
            vec![a_device(
                "MacBook Pro Microphone#0",
                "MacBook Pro Microphone",
            )],
            std::slice::from_ref(&gone),
        );
        assert_eq!(
            rows.len(),
            1,
            "a row appeared for hardware that is not here"
        );

        let (_a, shared) = AudioInputs::new();
        restore(&shared, None, false, std::slice::from_ref(&gone), &[]);
        assert_eq!(
            lock(&shared).exposed,
            vec![gone],
            "the setup was thrown away with the cable"
        );
    }

    /// **Unticking the input you are recording leaves a microphone open.**
    ///
    /// The row vanishes from the list the moment the box is cleared, so a
    /// selection left pointing at it is pointing at nothing. Falling back to
    /// the interface itself is the difference between a tidy-up and a silent
    /// take nobody noticed until playback.
    #[test]
    fn unticking_the_open_input_falls_back_to_the_whole_device() {
        use tangent_ui::ports::AudioSetup as _;
        let key = "Scarlett 18i20#0";
        let (_a, shared) = AudioInputs::new();
        let pair = channel_uid(key, ChannelPick::Stereo(0, 1));
        restore(&shared, Some(&pair), false, &[pair.clone()], &[]);

        let mut setup = Setup::new(&shared);
        assert_eq!(setup.exposed(), vec![(0, Some(1))]);

        // Tick a different one and clear the one that is open.
        let left = setup.set_exposed(vec![(5, None)]);
        assert_eq!(left, vec![channel_uid(key, ChannelPick::Mono(5))]);
        assert_eq!(
            lock(&shared).wanted.as_deref(),
            Some(key),
            "the picker was left pointing at a row that no longer exists"
        );
        assert!(lock(&shared).explicit, "the stream will not be reopened");
    }

    /// One interface's boxes are not the other's.
    #[test]
    fn setting_up_one_interface_leaves_the_others_alone() {
        use tangent_ui::ports::AudioSetup as _;
        let other = channel_uid("Behringer UMC1820#0", ChannelPick::Mono(7));
        let (_a, shared) = AudioInputs::new();
        restore(
            &shared,
            Some("Scarlett 18i20#0"),
            false,
            &[other.clone()],
            &[],
        );

        let mut setup = Setup::new(&shared);
        assert!(
            setup.exposed().is_empty(),
            "the Scarlett inherited the Behringer's inputs"
        );
        let all = setup.set_exposed(vec![(0, Some(1))]);
        assert!(
            all.contains(&other),
            "the Behringer's input was forgotten while the Scarlett was set up"
        );
    }

    #[test]
    fn choosing_a_device_does_not_open_it() {
        let (mut a, shared) = AudioInputs::new();
        a.open("Scarlett 2i2#0")
            .expect("recording intent cannot fail");
        assert_eq!(a.current().as_deref(), Some("Scarlett 2i2#0"));
        assert!(
            selection(&shared).is_stale(),
            "the reconciler has to be told there is work"
        );
        assert_eq!(
            a.current_name(),
            None,
            "no name until something has actually been opened"
        );
    }

    #[test]
    fn settling_clears_the_staleness_and_names_the_device() {
        let (a, shared) = AudioInputs::new();
        lock(&shared).wanted = Some("Scarlett 2i2#0".into());
        settle(
            &shared,
            Some("Scarlett 2i2#0".into()),
            Some("Scarlett 2i2".into()),
            None,
        );
        assert!(!selection(&shared).is_stale());
        assert_eq!(a.current_name().as_deref(), Some("Scarlett 2i2"));
    }

    /// A failed open must not look like a successful one, and must not make the
    /// reconciler retry every frame forever — which is what would happen if the
    /// failure left `open` unequal to `wanted`.
    #[test]
    fn a_failed_open_settles_too_and_carries_its_reason() {
        let (_a, shared) = AudioInputs::new();
        lock(&shared).wanted = Some("gone#0".into());
        settle(
            &shared,
            Some("gone#0".into()),
            None,
            Some("the device is not connected".into()),
        );
        let sel = selection(&shared);
        assert!(
            !sel.is_stale(),
            "a failure is a settled state, not a retry loop"
        );
        assert_eq!(sel.open_name, None);
        assert!(sel.error.is_some());
    }

    /// The None row in the picker.
    /// **A saved input that is gone is stood in for by the output's own box,
    /// then by a real default input, and never by a virtual device.**
    ///
    /// The owner's machine, 2026-11-07, as the log has it: the Scarlett
    /// unplugged, the output on the laptop's speakers, and the default input
    /// a virtual device another program fills with applications' audio,
    /// Tangent's own among them. The session opened it, thirty times in that
    /// log, at the engine's rate. Revert-check, performed: answer
    /// `StandIn::Default` whatever the default is and the first assertion
    /// fails with the virtual device named.
    #[test]
    fn a_missing_input_is_never_stood_in_for_by_a_virtual_device() {
        use tangent_record::audio::{DeviceKey, InputSelection};
        let saved = InputSelection::Key(DeviceKey::named("Scarlett 18i20 USB"));
        let key = |n: &str| DeviceKey::named(n);
        let virt = |n: &str| n == "Virtual Mic" || n == "GAMES";
        // The laptop away from the desk: speakers out, a virtual default in.
        let inputs = [key("MacBook Pro Microphone"), key("Virtual Mic")];
        assert_eq!(
            stand_in(&saved, Some("MacBook Pro Speakers"), &inputs, Some("Virtual Mic"), virt),
            StandIn::Virtual("Virtual Mic".to_owned()),
            "a virtual device stood in for the interface"
        );
        // The same desk with a real microphone as the default: as it was.
        assert_eq!(
            stand_in(&saved, Some("MacBook Pro Speakers"), &inputs, Some("MacBook Pro Microphone"), virt),
            StandIn::Default
        );
        // A saved name from another host's list, the interface itself on the
        // desk and playing: its own input side, before any default.
        let saved_elsewhere = InputSelection::Key(key("Focusrite USB ASIO"));
        let wasapi = [key("Microphone (Scarlett 2i2 USB)"), key("Microphone Array (Realtek)")];
        assert_eq!(
            stand_in(&saved_elsewhere, Some("Speakers (Scarlett 2i2 USB)"), &wasapi, Some("Microphone Array (Realtek)"), |_| false),
            StandIn::OwnBox(key("Microphone (Scarlett 2i2 USB)")),
            "the interface the output is on was passed over for the default"
        );
        // The box that just failed is not its own stand-in, and neither is a
        // virtual device that happens to be the output.
        let failed = InputSelection::Key(key("Scarlett 18i20 USB"));
        assert_eq!(
            stand_in(&failed, Some("Scarlett 18i20 USB"), &[key("Scarlett 18i20 USB")], None, virt),
            StandIn::Default,
            "the device that would not open was offered again as its own stand-in"
        );
        assert_eq!(
            stand_in(&saved, Some("GAMES"), &[key("GAMES"), key("Virtual Mic")], Some("Virtual Mic"), virt),
            StandIn::Virtual("Virtual Mic".to_owned()),
            "a virtual output's input side stood in for the interface"
        );
        // A default nobody can name is still tried, and the default itself
        // failing has nothing behind it.
        assert_eq!(stand_in(&saved, None, &[], None, |_| false), StandIn::Default);
        assert_eq!(stand_in(&InputSelection::Default, Some("Scarlett 18i20 USB"), &[key("Scarlett 18i20 USB")], Some("Virtual Mic"), virt), StandIn::Nothing);
        // And two sides of one box are one box, by the hardware in the name.
        assert!(same_box("Speakers (Scarlett 2i2 USB)", "Microphone (Scarlett 2i2 USB)"));
        assert!(same_box("Scarlett 18i20 USB", "Scarlett 18i20 USB"));
        assert!(!same_box("MacBook Pro Speakers", "MacBook Pro Microphone"));
    }

    #[test]
    fn an_empty_uid_selects_nothing_rather_than_a_device_named_empty() {
        let (mut a, _shared) = AudioInputs::new();
        a.open("something").expect("ok");
        a.open("").expect("ok");
        assert_eq!(a.current(), None);
    }

    /// **No chosen input means no input opened — ever.**
    ///
    /// This test used to assert the opposite for the "never opened the picker"
    /// case: it handed back `InputSelection::Default` so the meter would be
    /// live before anybody armed anything. That is a nice idea and it was the
    /// wrong one. "The system default input" is whatever the OS is pointing at,
    /// and on a machine with Loopback or any virtual device installed that is a
    /// mic recording the wrong thing — which is exactly what the owner hit, an
    /// app that kept coming up on a Virtual Mic they had never chosen. It also
    /// raised the microphone prompt at launch for a device nobody asked for.
    ///
    /// So all three cases below agree now, and that is the point: absent is
    /// absent, however it got that way.
    #[test]
    fn no_chosen_input_means_only_the_outputs_own_box_may_open() {
        use tangent_record::audio::InputSelection;
        let (mut a, shared) = AudioInputs::new();

        // **Never-asked opens ONLY the system output's own device** — the
        // owner's rule: input and output matched by default. Anything else
        // — the bare system microphone above all — stays closed.
        let out_name = {
            use cpal::traits::{DeviceTrait, HostTrait};
            tangent_record::audio::with_host(|host| {
                host.default_output_device().and_then(|d| d.name().ok())
            })
        };
        let allowed = |choice: &Option<AudioChoice>| match choice {
            None => true,
            Some(AudioChoice {
                selection: InputSelection::Key(k),
                ..
            }) => Some(&k.name) == out_name.as_ref(),
            Some(_) => false,
        };
        let first = audio_selection(&shared);
        assert!(
            allowed(&first),
            "never asked opened something that is not the output's box: {first:?}"
        );

        a.open("").expect("ok");
        assert!(allowed(&audio_selection(&shared)));

        // An explicit "None - record MIDI only" still opens NOTHING.
        let (_b, restarted) = AudioInputs::new();
        restore(&restarted, None, true, &[], &[]);
        assert_eq!(audio_selection(&restarted), None);

        // A file from somebody who never chose follows the matching rule.
        let (_c, fresh) = AudioInputs::new();
        restore(&fresh, None, false, &[], &[]);
        assert!(allowed(&audio_selection(&fresh)));

        // A chosen device is still opened, which is the half that must not
        // regress while fixing the other one.
        let (_d, picked) = AudioInputs::new();
        restore(&picked, Some("Scarlett 2i2#0"), false, &[], &[]);
        assert!(matches!(
            audio_selection(&picked),
            Some(AudioChoice {
                selection: InputSelection::Key(_),
                channels
            }) if channels.is_empty()
        ));
    }

    /// **The uid grammar survives a device name that would break it.**
    ///
    /// The separator has to be a character no interface puts in its own name,
    /// and the obvious candidates all fail: `#` is already taken and escaped by
    /// `DeviceKey`, and `|`, `:` and `@` are all in real product names. A C0
    /// control is in none, which is the argument — and this is the test that
    /// makes it an argument rather than a hope.
    ///
    /// The failure it prevents is quiet: a uid that splits wrong resolves to a
    /// device that does not exist, so the saved microphone silently reverts to
    /// nothing on the next launch and the user re-picks it every session.
    #[test]
    fn a_channel_uid_round_trips_through_a_hostile_device_name() {
        use tangent_record::audio::DeviceKey;
        for name in [
            "Scarlett 18i20 USB",
            "Mic #2",
            "Focusrite | 8",
            "A:B@C",
            "1-2",
            "Built-in Microphone",
        ] {
            let key = DeviceKey::named(name).to_setting();
            // The device's own row carries no channel and must not grow one.
            assert_eq!(split_channel(&key), (key.as_str(), None), "{name}");
            for ch in [0_u16, 3, 17] {
                let uid = channel_uid(&key, ChannelPick::Mono(ch));
                let (back, got) = split_channel(&uid);
                assert_eq!(back, key, "{name} at channel {ch}");
                assert_eq!(got, Some(ChannelPick::Mono(ch)), "{name} at channel {ch}");
                assert_eq!(
                    DeviceKey::from_setting(back),
                    DeviceKey::named(name),
                    "{name} did not survive the round trip via {uid:?}"
                );
            }
        }
    }

    /// **A PipeWire uid resolves to a node, not to a cpal device name.**
    ///
    /// The two grammars share one settings key, so the prefix is what keeps a
    /// saved `alsa_input.usb-Focusrite…` from being looked up as an ALSA device
    /// of that name — which does not exist, so the microphone would silently
    /// revert to nothing on the next launch.
    #[test]
    fn a_pipewire_uid_names_a_node() {
        use tangent_record::audio::InputSelection;
        let node = "alsa_input.usb-Focusrite_Scarlett_Solo_USB_Y771VU50AAEF28-00.pro-input-0";
        let (_a, shared) = AudioInputs::new();
        restore(
            &shared,
            Some(&format!("{PIPEWIRE_UID}{node}")),
            false,
            &[],
            &[],
        );
        let choice = audio_selection(&shared).expect("a device was chosen");
        assert_eq!(
            choice.selection,
            InputSelection::PipewireNode(node.to_owned())
        );
        assert!(choice.channels.is_empty());

        // And with one of its inputs picked out. The channel suffix and the
        // node prefix have to survive each other.
        let (_b, with_ch) = AudioInputs::new();
        restore(
            &with_ch,
            Some(&channel_uid(
                &format!("{PIPEWIRE_UID}{node}"),
                ChannelPick::Stereo(1, 2),
            )),
            false,
            &[],
            &[],
        );
        let choice = audio_selection(&with_ch).expect("a device was chosen");
        assert_eq!(
            choice.selection,
            InputSelection::PipewireNode(node.to_owned()),
            "the channel suffix ate the node name"
        );
        assert_eq!(
            choice.channels.iter().collect::<Vec<_>>(),
            vec![ChannelPick::Stereo(1, 2)]
        );
    }

    /// **Several inputs of one interface, in the order they were chosen.**
    ///
    /// The owner's case: a microphone on input 6 and a synth across 4/5, live
    /// at the same time. `wanted` is input 1 and the extras are inputs 2
    /// upward — and that ORDER is load-bearing three times over: it is the
    /// order the picks are built in, the order the capture lays the channels
    /// out in, and the order the desk draws the strips in. All three come from
    /// here so they cannot drift.
    #[test]
    fn several_inputs_of_one_interface_open_together() {
        let key = "Scarlett 18i20#0";
        let mono6 = channel_uid(key, ChannelPick::Mono(5));
        let pair45 = channel_uid(key, ChannelPick::Stereo(3, 4));
        let (_b, shared) = AudioInputs::new();
        restore(
            &shared,
            Some(&mono6),
            false,
            &[],
            std::slice::from_ref(&pair45),
        );
        let choice = audio_selection(&shared).expect("a device was chosen");
        assert_eq!(
            choice.channels.iter().collect::<Vec<_>>(),
            vec![ChannelPick::Mono(5), ChannelPick::Stereo(3, 4)],
            "the chosen order is not the order the stream will be laid out in"
        );
        assert_eq!(choice.channels.channels(), 3, "one channel plus two");

        // **A uid from another interface is dropped, not obeyed.** One box is
        // one clock; a leftover from a machine with different hardware would
        // open a channel number against an interface that never had it.
        let (_b2, mixed) = AudioInputs::new();
        let elsewhere = channel_uid("Behringer UMC1820#0", ChannelPick::Mono(7));
        restore(
            &mixed,
            Some(&mono6),
            false,
            &[],
            &[elsewhere, pair45.clone()],
        );
        let choice = audio_selection(&mixed).expect("a device was chosen");
        assert_eq!(
            choice.channels.iter().collect::<Vec<_>>(),
            vec![ChannelPick::Mono(5), ChannelPick::Stereo(3, 4)],
            "an input from another interface was opened"
        );

        // And the names line up with the picks, one strip each, primary first.
        // `open_name` is what the reconciler writes when the device actually
        // opens, and a strip named after a device that did not open would be a
        // lie — so the test says it opened.
        lock(&shared).open_name = Some("Scarlett 18i20".to_owned());
        let named = open_inputs(&shared);
        assert_eq!(named.len(), 2);
        // The interface and the channel come back APART, so the desk can put
        // a short name in front of a label that would never fit whole.
        assert_eq!(named[0].0, "Scarlett 18i20");
        assert_eq!(named[0].1, "6");
        assert_eq!(named[1].0, "Scarlett 18i20", "both are the same box");
        assert_eq!(named[1].1, "4/5");
        assert!(!named[0].2, "a mono input is not stereo");
        assert!(named[1].2, "a pair is stereo");
    }

    /// The same uid twice is one input, not two strips of the same microphone.
    #[test]
    fn one_input_cannot_be_opened_twice() {
        let key = "Scarlett 18i20#0";
        let mono6 = channel_uid(key, ChannelPick::Mono(5));
        let (_b, shared) = AudioInputs::new();
        restore(
            &shared,
            Some(&mono6),
            false,
            &[],
            std::slice::from_ref(&mono6),
        );
        let choice = audio_selection(&shared).expect("a device was chosen");
        assert_eq!(choice.channels.len(), 1, "the same input opened twice");
    }

    /// A chosen channel reaches the stream open, with its device intact.
    #[test]
    fn a_chosen_channel_reaches_the_stream_open() {
        use tangent_record::audio::{DeviceKey, InputSelection};
        let (_a, shared) = AudioInputs::new();
        let uid = channel_uid(
            &DeviceKey::named("Scarlett 18i20 USB").to_setting(),
            ChannelPick::Mono(2),
        );
        restore(&shared, Some(&uid), false, &[], &[]);
        let choice = audio_selection(&shared).expect("a device was chosen");
        assert_eq!(
            choice.selection,
            InputSelection::Key(DeviceKey::named("Scarlett 18i20 USB"))
        );
        // Zero-based here; the chooser's label said "input 3".
        assert_eq!(
            choice.channels.iter().collect::<Vec<_>>(),
            vec![ChannelPick::Mono(2)]
        );
    }

    /// A hand-edited channel that is not a number costs the channel, not the
    /// microphone.
    #[test]
    fn a_malformed_channel_still_opens_the_device() {
        use tangent_record::audio::{DeviceKey, InputSelection};
        let (_a, shared) = AudioInputs::new();
        restore(
            &shared,
            Some(&format!("Scarlett{CHANNEL_SEP}left")),
            false,
            &[],
            &[],
        );
        let choice = audio_selection(&shared).expect("the device still opens");
        assert_eq!(
            choice.selection,
            InputSelection::Key(DeviceKey::named("Scarlett"))
        );
        assert!(choice.channels.is_empty());
    }

    /// A remembered device has to be re-opened at launch, or the app looks like
    /// it forgot the choice and silently uses the default instead.
    #[test]
    fn a_remembered_device_is_stale_at_startup_so_it_gets_opened() {
        use tangent_record::audio::InputSelection;
        let (_a, shared) = AudioInputs::new();
        restore(&shared, Some("Scarlett 2i2#0"), false, &[], &[]);
        assert!(selection(&shared).is_stale());
        assert!(matches!(
            audio_selection(&shared),
            Some(AudioChoice {
                selection: InputSelection::Key(_),
                channels
            }) if channels.is_empty()
        ));
    }

    /// The initial state and the settled result of choosing None look identical
    /// (`wanted == open == None`), so without the `settled` flag the reconciler
    /// either never runs or runs forever. It must run exactly once.
    #[test]
    fn a_never_reconciled_selection_is_stale_and_a_settled_one_is_not() {
        let (_a, shared) = AudioInputs::new();
        assert!(
            selection(&shared).is_stale(),
            "nothing has been opened yet, so there is work to do"
        );
        settle(&shared, None, None, None);
        assert!(!selection(&shared).is_stale(), "and now there is not");
    }

    /// The camera has the same shape, and the same None-means-close rule — with
    /// the light on the front of the machine as the consequence of getting it
    /// wrong.
    #[test]
    fn a_camera_selection_behaves_like_an_audio_one() {
        let (mut c, shared, denied) = Cameras::new();
        assert_eq!(c.current(), None);
        c.open("0x1400000046d0825").expect("ok");
        assert!(selection(&shared).is_stale());
        c.open("").expect("ok");
        assert_eq!(c.current(), None, "None must reach the reconciler as None");
        assert!(denied.lock().expect("lock").is_none());
    }
}
