//! **The names a MIDI assignment is saved by**: which control, which knob or
//! button on the controller, and how the one moves the other
//! (`docs/design/midi-assign.md`).
//!
//! A name is text in a file for as long as the file lives, so the forms here
//! are **append-only**: a word is never re-spelled and never given a second
//! meaning. They are as strict as [`crate::desk_id`]'s, whose nodes and bays
//! they are built from: a string is accepted only if formatting what it
//! parsed to gives the same string back. So there is one spelling of each
//! control, and two entries can be compared by their names.
//!
//! **What the grammar does not know.** It says which names CAN be written. It
//! does not say which strip has a pan today or which bay has a plugin in it:
//! that is asked of the desk at the moment of use, by the doors
//! (`control_doors.rs`), and a name with nothing behind it stands idle.
//!
//! Pure: no settings, no port, no engine.

use std::fmt;
use std::str::FromStr;

use serde_json::{Map, Value};

use crate::desk_id::{digits, Node, SeatBay, TrackId, PADS};
use crate::dialogs::{KEYS_PARAMS, KEYS_PATCHES};
/// The three knobs of a drum pad, the panel's own.
pub use crate::drumpad_panel::Param as PadKnob;
use crate::midi_port_name::same_port;
use crate::recorder_panel::Fx;

/// Declares an enum whose values are each one word of the grammar: the list,
/// the way out and the way in from one table, so that a value which can be
/// written can always be read back.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $value:ident = $word:literal,)* }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($(#[$vdoc])* $value,)* }

        impl $name {
            /// Every one, in the order of the design's list.
            pub const ALL: &'static [$name] = &[$($name::$value,)*];

            /// Its word in a file. Never re-spelled.
            pub const fn word(self) -> &'static str {
                match self { $($name::$value => $word,)* }
            }

            fn read(word: &str) -> Option<Self> {
                match word { $($word => Some($name::$value),)* _ => None }
            }
        }
    };
}

words! {
    /// **Something a press does**, as opposed to a level or a switch: the
    /// transport's and the desk's actions, `do:<word>`.
    ///
    /// The take button is not here and must not be: the owner's rule is that
    /// nothing but the button starts one.
    Action {
        Play = "play",
        Stop = "stop",
        Pause = "pause",
        /// Record on the transport, not the take button.
        Record = "record",
        Tap = "tap",
        Metronome = "metronome",
        MarkerNext = "marker-next",
        MarkerPrev = "marker-prev",
        TransposeUp = "transpose-up",
        TransposeDown = "transpose-down",
        /// The arrangement's snap.
        Snap = "snap",
    }
}

words! {
    /// **One control every strip might have**, `<node>:<word>`.
    StripControl {
        /// The fader, by its position.
        Gain = "gain",
        Pan = "pan",
        /// The send to the band's own effects. A send to a bus or a return
        /// is [`ControlName::Send`].
        Send = "send",
        Mute = "mute",
        Solo = "solo",
        Arm = "arm",
        /// The polarity switch.
        Phase = "phase",
        Mono = "mono",
        /// Whether the track's notes reach the theory view.
        Theory = "theory",
        /// Whether the folder is open.
        Folder = "folder",
    }
}

/// An effect knob's word. The match is exhaustive, so a ninth effect does not
/// compile until it has one.
const fn fx_word(fx: Fx) -> &'static str {
    match fx {
        Fx::Reverb => "reverb",
        Fx::Delay => "delay",
        Fx::Chorus => "chorus",
        Fx::Phaser => "phaser",
        Fx::Hpf => "highpass",
        Fx::Lpf => "lowpass",
        Fx::Gain => "gain",
        Fx::Limiter => "limiter",
    }
}

const PAD_KNOBS: [PadKnob; 3] = [PadKnob::Gain, PadKnob::Pan, PadKnob::Tune];

const fn pad_word(knob: PadKnob) -> &'static str {
    match knob {
        PadKnob::Gain => "gain",
        PadKnob::Pan => "pan",
        PadKnob::Tune => "tune",
    }
}

/// **One control that can be assigned**, by a name that outlives the session.
///
/// By identity and never by position: a track is its [`TrackId`], a plugin is
/// its [`SeatBay`]. A name means nothing outside the document its track is
/// from, which is why [`ControlName::home`] says where it is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ControlName {
    /// `do:<action>`
    Do(Action),
    /// `band:tempo`
    Tempo,
    /// `band:master`: the band's Master knob and the desk's master fader,
    /// which are one control shown twice.
    Master,
    /// `band:pitch`, the varispeed.
    Pitch,
    /// `band:fx:<effect>`
    Fx(Fx),
    /// `met:level`, how loud the metronome is, which is the click strip's
    /// fader.
    MetLevel,
    /// `<node>:<control>`. Two faders have a name already, the master's
    /// ([`ControlName::Master`]) and the click's ([`ControlName::MetLevel`]):
    /// build one with [`ControlName::strip`], which knows.
    Strip(Node, StripControl),
    /// `<node>:send:<node>`, from the strip to a bus or a return.
    Send { from: Node, to: Node },
    /// `<node>:route:<node>`, the level a strip goes to another at.
    Route { from: Node, to: Node },
    /// `<seatbay>:p:<id>`, a parameter by the unit's own id. The id means
    /// something for one unit only: [`Assignment::tenant`] says which.
    Param { bay: SeatBay, id: u32 },
    /// `<seatbay>:bypass`
    Bypass(SeatBay),
    /// `<seatbay>:preset-next`
    PresetNext(SeatBay),
    /// `<seatbay>:preset-prev`
    PresetPrev(SeatBay),
    /// `<track>:keys:<sound>:<knob>`. The knob belongs to the sound, so the
    /// name goes on meaning it while the track plays another one.
    Keys { track: TrackId, sound: u8, knob: u8 },
    /// `<track>:pad:<n>:<knob>`
    Pad { track: TrackId, pad: u8, knob: PadKnob },
}

/// **Which list an assignment is kept in.** The target decides and nobody is
/// asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Home {
    /// The app's settings: a thing every song has.
    App,
    /// The project: a track, a send or a plugin of this document.
    Project,
}

impl ControlName {
    /// A strip's control. The master's fader comes back as the band's Master
    /// knob and the click's as the metronome's level, because each pair is one
    /// number and one control has one name.
    pub const fn strip(node: Node, control: StripControl) -> Self {
        match (node, control) {
            (Node::Master, StripControl::Gain) => ControlName::Master,
            (Node::Click, StripControl::Gain) => ControlName::MetLevel,
            _ => ControlName::Strip(node, control),
        }
    }

    /// **Which list it is kept in.** The project's when the name holds
    /// something of this document's: a track, or a bay on any strip (what
    /// stands in the master's bays is the song's). The app's for the rest,
    /// the master's, the click's, the drums' and the return's own controls
    /// included, since every desk has those.
    pub const fn home(self) -> Home {
        const fn of(node: Node) -> Home {
            match node {
                Node::Track(_) => Home::Project,
                Node::Drums | Node::Click | Node::Fx | Node::Master => Home::App,
            }
        }
        match self {
            ControlName::Do(_)
            | ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel => Home::App,
            ControlName::Strip(node, _) => of(node),
            // A strip's sends and routes are the song's wiring, whichever
            // strips they join.
            ControlName::Send { .. }
            | ControlName::Route { .. }
            | ControlName::Param { .. }
            | ControlName::Bypass(_)
            | ControlName::PresetNext(_)
            | ControlName::PresetPrev(_)
            | ControlName::Keys { .. }
            | ControlName::Pad { .. } => Home::Project,
        }
    }

    /// **The same control, when a row's id has changed and it is the same
    /// row** (`rekey_rows`): every track it names, taken across.
    pub(crate) fn rekeyed(self, rekey: &crate::settings::Rekey) -> Self {
        let track = |t: TrackId| match rekey.node(Node::Track(t)) {
            Node::Track(t) => t,
            _ => t,
        };
        match self {
            ControlName::Strip(node, control) => ControlName::Strip(rekey.node(node), control),
            ControlName::Send { from, to } => ControlName::Send { from: rekey.node(from), to: rekey.node(to) },
            ControlName::Route { from, to } => ControlName::Route { from: rekey.node(from), to: rekey.node(to) },
            ControlName::Keys { track: t, sound, knob } => ControlName::Keys { track: track(t), sound, knob },
            ControlName::Pad { track: t, pad, knob } => ControlName::Pad { track: track(t), pad, knob },
            ControlName::Param { bay, .. }
            | ControlName::Bypass(bay)
            | ControlName::PresetNext(bay)
            | ControlName::PresetPrev(bay) => self.in_bay(rekey.bay(bay)),
            ControlName::Do(_)
            | ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel => self,
        }
    }

    /// The same control of the plugin, now that it stands in `to`. Anything
    /// that is in no bay stays itself.
    #[must_use]
    pub const fn in_bay(self, to: SeatBay) -> Self {
        match self {
            ControlName::Param { id, .. } => ControlName::Param { bay: to, id },
            ControlName::Bypass(_) => ControlName::Bypass(to),
            ControlName::PresetNext(_) => ControlName::PresetNext(to),
            ControlName::PresetPrev(_) => ControlName::PresetPrev(to),
            ControlName::Do(_)
            | ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel
            | ControlName::Strip(..)
            | ControlName::Send { .. }
            | ControlName::Route { .. }
            | ControlName::Keys { .. }
            | ControlName::Pad { .. } => self,
        }
    }

    /// The bay it is in, for the controls of a plugin: whose tenant is
    /// remembered beside the name, and which moves when the plugin does.
    pub const fn bay(self) -> Option<SeatBay> {
        match self {
            ControlName::Param { bay, .. }
            | ControlName::Bypass(bay)
            | ControlName::PresetNext(bay)
            | ControlName::PresetPrev(bay) => Some(bay),
            ControlName::Do(_)
            | ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel
            | ControlName::Strip(..)
            | ControlName::Send { .. }
            | ControlName::Route { .. }
            | ControlName::Keys { .. }
            | ControlName::Pad { .. } => None,
        }
    }

    /// Whether the grammar can say this. A value that is not still prints (a
    /// log line must say what it holds), and nothing reads that print back.
    pub fn is_valid(self) -> bool {
        match self {
            ControlName::Strip(node, control) => ControlName::strip(node, control) == self,
            ControlName::Param { bay, .. }
            | ControlName::Bypass(bay)
            | ControlName::PresetNext(bay)
            | ControlName::PresetPrev(bay) => bay.is_valid(),
            ControlName::Keys { sound, knob, .. } => {
                usize::from(sound) < KEYS_PATCHES && usize::from(knob) < KEYS_PARAMS
            }
            ControlName::Pad { pad, .. } => usize::from(pad) < PADS,
            ControlName::Do(_)
            | ControlName::Tempo
            | ControlName::Master
            | ControlName::Pitch
            | ControlName::Fx(_)
            | ControlName::MetLevel
            | ControlName::Send { .. }
            | ControlName::Route { .. } => true,
        }
    }
}

// ── The controller's side ───────────────────────────────────────────────────

/// **What a person turned or pressed on the controller.** The device and the
/// channel are beside it, in the [`Assignment`].
///
/// `cc:<n>`, `cc14:<n>`, `note:<n>`, `bend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// A controller of seven bits. Not every number: [`Source::is_valid`].
    Cc(u8),
    /// A pair: this number, 0 to 31, holds the upper seven bits and this
    /// number plus 32 the lower.
    Cc14(u8),
    /// A note, which is a button.
    Note(u8),
    /// The pitch wheel, or a fader that sends as one.
    Bend,
}

impl Source {
    /// **Whether it can be assigned at all.** Not the sustain, sostenuto and
    /// soft pedals (64, 66, 67), which are played and recorded; not 98 to
    /// 101, which say what the next message is about; and not 120 to 127,
    /// which are orders to the instrument. The file refuses them as the
    /// assign mode does, so no edited file can take the sustain pedal away.
    pub const fn is_valid(self) -> bool {
        match self {
            Source::Cc(n) => !matches!(n, 64 | 66 | 67 | 98..=101) && n < 120,
            Source::Cc14(n) => n < 32,
            Source::Note(n) => n < 128,
            Source::Bend => true,
        }
    }
}

words! {
    /// **How an endless encoder says a step**, named by how it says one step
    /// back. One step on is 1, 1 and 65.
    Encoder {
        /// 127 is one back: 1 to 63 go on, 64 to 127 go back.
        Twos = "twos",
        /// 65 is one back: the seventh bit is the direction.
        Sign = "sign",
        /// 63 is one back: 64 stands still and the rest is the distance
        /// from it.
        Offset = "offset",
    }
}

/// **How the controller moves the control.**
///
/// `pickup`, `jump`, `relative:<encoder>`, `press`, `follow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Way {
    /// An absolute knob that takes hold when it reaches or passes the
    /// control's value.
    Pickup,
    /// An absolute knob that takes hold at once.
    Jump,
    /// An endless encoder, by steps from where the control stands.
    Relative(Encoder),
    /// Each press toggles the switch or does the action.
    Press,
    /// The switch is on while the button is, for buttons that latch by
    /// themselves.
    Follow,
}

/// **One assignment**: a knob or a button of one device, and the control it
/// moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Assignment {
    /// The port's name. Never its slot, which is good for one session, and
    /// kept while the device is unplugged.
    pub device: String,
    /// The channel on the wire, 0 to 15. Shown to a person as 1 to 16.
    pub channel: u8,
    pub source: Source,
    pub target: ControlName,
    /// **The path of the unit it was made for**, when the target is in a bay,
    /// and empty otherwise. With another unit there it waits: parameter 3 of
    /// one is not parameter 3 of the next.
    pub tenant: String,
    /// What that unit called the control when it was assigned, and empty
    /// where nobody said. For the list, while the unit is not there to ask:
    /// "parameter 7" is no name a person has ever seen.
    pub called: String,
    pub way: Way,
    /// The control's value at the bottom of the knob's travel, 0 to 1. Above
    /// [`Assignment::to`], the knob is turned round.
    pub from: f32,
    /// The control's value at the top of the knob's travel, 0 to 1.
    pub to: f32,
    /// What the file held beside these and this build does not know. Written
    /// back as it was.
    pub extra: Map<String, Value>,
}

/// The keys of an assignment in a file.
mod key {
    pub const DEVICE: &str = "device";
    pub const CHANNEL: &str = "channel";
    pub const SOURCE: &str = "source";
    pub const TARGET: &str = "target";
    pub const TENANT: &str = "tenant";
    pub const CALLED: &str = "called";
    pub const WAY: &str = "way";
    pub const FROM: &str = "from";
    pub const TO: &str = "to";
}

impl Assignment {
    /// The whole travel of the knob on the whole travel of the control, for a
    /// target outside any bay. Beside a bay's control, set the tenant.
    pub fn new(device: impl Into<String>, channel: u8, source: Source, target: ControlName, way: Way) -> Self {
        Assignment {
            device: device.into(),
            channel,
            source,
            target,
            tenant: String::new(),
            called: String::new(),
            way,
            from: 0.0,
            to: 1.0,
            extra: Map::new(),
        }
    }

    /// Whether two assignments are the same knob on the same control,
    /// however it behaves: what a second go at assigning it replaces.
    ///
    /// The control of a plugin is that plugin's: the same number in the same
    /// bay for another one is another control. Without the tenant here, a
    /// knob given to parameter 3 of the unit in the bay now would throw away
    /// what waits for the one that stood there before.
    pub fn same_pair(&self, other: &Self) -> bool {
        same_port(&self.device, &other.device)
            && self.channel == other.channel
            && self.source == other.source
            && self.target == other.target
            && self.tenant == other.tenant
    }

    /// One entry of the list in a file. The keys this build does not know
    /// come last, in the order they were read.
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert(key::DEVICE.into(), self.device.as_str().into());
        map.insert(key::CHANNEL.into(), self.channel.into());
        map.insert(key::SOURCE.into(), self.source.to_string().into());
        map.insert(key::TARGET.into(), self.target.to_string().into());
        if !self.tenant.is_empty() {
            map.insert(key::TENANT.into(), self.tenant.as_str().into());
        }
        if !self.called.is_empty() {
            map.insert(key::CALLED.into(), self.called.as_str().into());
        }
        map.insert(key::WAY.into(), self.way.to_string().into());
        map.insert(key::FROM.into(), f64::from(self.from).into());
        map.insert(key::TO.into(), f64::from(self.to).into());
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map)
    }

    /// [`Assignment::to_value`]'s inverse, and as strict as the names in it.
    ///
    /// **An error is not an entry to throw away.** It is one this build
    /// cannot read, most likely from a later one: `control_map::ControlList`
    /// keeps the value whole and writes it back.
    pub fn from_value(value: &Value) -> Result<Self, BadName> {
        let whole = |why| BadName { text: value.to_string(), why };
        let mut map = value.as_object().ok_or_else(|| whole("an assignment is an object"))?.clone();
        let mut text = |key: &str, why| match map.shift_remove(key) {
            Some(Value::String(s)) => Ok(s),
            _ => Err(whole(why)),
        };
        let device = text(key::DEVICE, "no device")?;
        let source = text(key::SOURCE, "no source")?.parse()?;
        let target = text(key::TARGET, "no target")?.parse()?;
        let way = text(key::WAY, "no way")?.parse()?;
        let channel = map
            .shift_remove(key::CHANNEL)
            .and_then(|v| v.as_u64())
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n < 16)
            .ok_or_else(|| whole("a channel is 0 to 15"))?;
        let mut maybe = |key: &str, why| match map.shift_remove(key) {
            None => Ok(String::new()),
            Some(Value::String(s)) => Ok(s),
            Some(_) => Err(whole(why)),
        };
        let tenant = maybe(key::TENANT, "a tenant is a path")?;
        let called = maybe(key::CALLED, "a name is a text")?;
        let mut end = |key: &str, rest: f32| match map.shift_remove(key) {
            None => Ok(rest),
            Some(v) => v
                .as_f64()
                .filter(|v| (0.0..=1.0).contains(v))
                .map(|v| v as f32)
                .ok_or_else(|| whole("an end of the range is 0 to 1")),
        };
        let from = end(key::FROM, 0.0)?;
        let to = end(key::TO, 1.0)?;
        Ok(Assignment { device, channel, source, target, tenant, called, way, from, to, extra: map })
    }
}

// ── Text ────────────────────────────────────────────────────────────────────

/// Why a text was refused, with the text, so that a list can show which entry
/// stands idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadName {
    pub text: String,
    pub why: &'static str,
}

impl fmt::Display for BadName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not an assignment's name: {}", self.text, self.why)
    }
}

impl std::error::Error for BadName {}

fn bad(text: &str, why: &'static str) -> BadName {
    BadName { text: text.to_owned(), why }
}

/// The texts that are read and come back different: a second name, on the
/// desk, for a control that has one.
const ALIASES: [&str; 2] = ["master:gain", "click:gain"];

impl fmt::Display for ControlName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ControlName::Do(action) => write!(f, "do:{}", action.word()),
            ControlName::Tempo => f.write_str("band:tempo"),
            ControlName::Master => f.write_str("band:master"),
            ControlName::Pitch => f.write_str("band:pitch"),
            ControlName::Fx(fx) => write!(f, "band:fx:{}", fx_word(*fx)),
            ControlName::MetLevel => f.write_str("met:level"),
            ControlName::Strip(node, control) => write!(f, "{node}:{}", control.word()),
            ControlName::Send { from, to } => write!(f, "{from}:send:{to}"),
            ControlName::Route { from, to } => write!(f, "{from}:route:{to}"),
            ControlName::Param { bay, id } => write!(f, "{bay}:p:{id}"),
            ControlName::Bypass(bay) => write!(f, "{bay}:bypass"),
            ControlName::PresetNext(bay) => write!(f, "{bay}:preset-next"),
            ControlName::PresetPrev(bay) => write!(f, "{bay}:preset-prev"),
            ControlName::Keys { track, sound, knob } => write!(f, "{track}:keys:{sound}:{knob}"),
            ControlName::Pad { track, pad, knob } => write!(f, "{track}:pad:{pad}:{}", pad_word(*knob)),
        }
    }
}

impl FromStr for ControlName {
    type Err = BadName;

    fn from_str(s: &str) -> Result<Self, BadName> {
        let node = |text: &str| text.parse::<Node>().map_err(|e| bad(s, e.why));
        let bay = |text: &str| text.parse::<SeatBay>().map_err(|e| bad(s, e.why));
        let track = |text: &str| text.parse::<TrackId>().map_err(|e| bad(s, e.why));
        // No node, bay or word is spelled with a ':'.
        let parts: Vec<&str> = s.split(':').collect();
        let name = match *parts.as_slice() {
            ["do", word] => ControlName::Do(Action::read(word).ok_or_else(|| bad(s, "unknown action"))?),
            ["band", "tempo"] => ControlName::Tempo,
            ["band", "master"] => ControlName::Master,
            ["band", "pitch"] => ControlName::Pitch,
            ["band", "fx", word] => {
                let fx = Fx::ALL.into_iter().find(|fx| fx_word(*fx) == word);
                ControlName::Fx(fx.ok_or_else(|| bad(s, "unknown effect"))?)
            }
            ["met", "level"] => ControlName::MetLevel,
            [from, "send", to] => ControlName::Send { from: node(from)?, to: node(to)? },
            [from, "route", to] => ControlName::Route { from: node(from)?, to: node(to)? },
            [at, "p", id] => ControlName::Param {
                bay: bay(at)?,
                id: digits(id).ok_or_else(|| bad(s, "a parameter is a decimal u32"))?,
            },
            [at, "bypass"] => ControlName::Bypass(bay(at)?),
            [at, "preset-next"] => ControlName::PresetNext(bay(at)?),
            [at, "preset-prev"] => ControlName::PresetPrev(bay(at)?),
            [of, "keys", sound, knob] => ControlName::Keys {
                track: track(of)?,
                sound: digits(sound).ok_or_else(|| bad(s, "a sound is a decimal number"))?,
                knob: digits(knob).ok_or_else(|| bad(s, "a knob is a decimal number"))?,
            },
            [of, "pad", pad, word] => ControlName::Pad {
                track: track(of)?,
                pad: digits(pad).ok_or_else(|| bad(s, "a pad is a decimal number"))?,
                knob: PAD_KNOBS
                    .into_iter()
                    .find(|k| pad_word(*k) == word)
                    .ok_or_else(|| bad(s, "unknown knob of a pad"))?,
            },
            [of, word] => {
                ControlName::strip(node(of)?, StripControl::read(word).ok_or_else(|| bad(s, "unknown control"))?)
            }
            _ => return Err(bad(s, "no such form")),
        };
        if !name.is_valid() {
            return Err(bad(s, "past the last one there is"));
        }
        // The canonical rule, `desk_id`'s, with the two texts that are read as
        // another name of the same control ([`ControlName::strip`]).
        if name.to_string() == s || ALIASES.contains(&s) {
            Ok(name)
        } else {
            Err(bad(s, "not in canonical form"))
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Cc(n) => write!(f, "cc:{n}"),
            Source::Cc14(n) => write!(f, "cc14:{n}"),
            Source::Note(n) => write!(f, "note:{n}"),
            Source::Bend => f.write_str("bend"),
        }
    }
}

impl FromStr for Source {
    type Err = BadName;

    fn from_str(s: &str) -> Result<Self, BadName> {
        let number = |text: &str| digits::<u8>(text).ok_or_else(|| bad(s, "a source's number is decimal"));
        let source = match s.split_once(':') {
            None if s == "bend" => Source::Bend,
            Some(("cc", n)) => Source::Cc(number(n)?),
            Some(("cc14", n)) => Source::Cc14(number(n)?),
            Some(("note", n)) => Source::Note(number(n)?),
            _ => return Err(bad(s, "unknown source")),
        };
        if source.is_valid() {
            Ok(source)
        } else {
            Err(bad(s, "cannot be assigned"))
        }
    }
}

impl fmt::Display for Way {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Way::Pickup => f.write_str("pickup"),
            Way::Jump => f.write_str("jump"),
            Way::Relative(encoder) => write!(f, "relative:{}", encoder.word()),
            Way::Press => f.write_str("press"),
            Way::Follow => f.write_str("follow"),
        }
    }
}

impl FromStr for Way {
    type Err = BadName;

    fn from_str(s: &str) -> Result<Self, BadName> {
        Ok(match s {
            "pickup" => Way::Pickup,
            "jump" => Way::Jump,
            "press" => Way::Press,
            "follow" => Way::Follow,
            _ => {
                let encoder = s.strip_prefix("relative:").and_then(Encoder::read);
                Way::Relative(encoder.ok_or_else(|| bad(s, "unknown way"))?)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk_id::{Rack, AMP_PEDALS, BAYS};
    use serde_json::json;

    fn nodes() -> Vec<Node> {
        let mut nodes = Node::SPECIALS.to_vec();
        nodes.extend([0, 7, 10, u32::MAX].map(|id| Node::Track(TrackId(id))));
        nodes
    }

    fn bays() -> Vec<SeatBay> {
        let t = Node::Track(TrackId(12));
        let mut bays = Vec::new();
        for bay in 0..BAYS as u8 {
            bays.extend(nodes().into_iter().map(|n| SeatBay::new(n, Rack::Chain(1), bay)));
            bays.push(SeatBay::new(t, Rack::Pedal(AMP_PEDALS as u8 - 1), bay));
            bays.push(SeatBay::new(t, Rack::Pad(PADS as u8 - 1), bay));
        }
        bays
    }

    /// Every form the grammar has, over nodes, bays and numbers at the edges.
    fn every_name() -> Vec<ControlName> {
        use ControlName as C;
        let mut all: Vec<C> = vec![C::Tempo, C::Master, C::Pitch, C::MetLevel];
        all.extend(Action::ALL.iter().map(|a| C::Do(*a)));
        all.extend(Fx::ALL.map(C::Fx));
        for from in nodes() {
            all.extend(StripControl::ALL.iter().map(|c| C::strip(from, *c)));
            for to in nodes() {
                all.extend([C::Send { from, to }, C::Route { from, to }]);
            }
        }
        for bay in bays() {
            all.extend([C::Bypass(bay), C::PresetNext(bay), C::PresetPrev(bay)]);
            all.extend([0, 9, 10, u32::MAX].map(|id| C::Param { bay, id }));
        }
        for track in [TrackId(0), TrackId(7), TrackId(u32::MAX)] {
            for sound in 0..KEYS_PATCHES as u8 {
                all.extend((0..KEYS_PARAMS as u8).map(|knob| C::Keys { track, sound, knob }));
            }
            for pad in [0, 9, 10, 99, 100, PADS as u8 - 1] {
                all.extend(PAD_KNOBS.map(|knob| C::Pad { track, pad, knob }));
            }
        }
        all
    }

    /// One of each kind of name. The match has no catch-all arm, so a new
    /// kind does not compile until it is counted, and [`every_name`] fails
    /// the count until it makes one.
    fn kind(name: ControlName) -> usize {
        use ControlName as C;
        match name {
            C::Do(_) => 0,
            C::Tempo => 1,
            C::Master => 2,
            C::Pitch => 3,
            C::Fx(_) => 4,
            C::MetLevel => 5,
            C::Strip(..) => 6,
            C::Send { .. } => 7,
            C::Route { .. } => 8,
            C::Param { .. } => 9,
            C::Bypass(_) => 10,
            C::PresetNext(_) => 11,
            C::PresetPrev(_) => 12,
            C::Keys { .. } => 13,
            C::Pad { .. } => 14,
        }
    }

    #[test]
    fn every_name_reads_back_as_itself_and_no_two_are_spelled_alike() {
        let mut texts = std::collections::BTreeMap::new();
        let mut kinds = std::collections::BTreeSet::new();
        for name in every_name() {
            assert!(name.is_valid(), "{name}");
            let text = name.to_string();
            assert_eq!(text.parse(), Ok(name), "{text}");
            if let Some(other) = texts.insert(text.clone(), name) {
                assert_eq!(other, name, "two controls are both {text}");
            }
            kinds.insert(kind(name));
        }
        assert_eq!(kinds.len(), 15, "a kind of name is never tried");
    }

    /// The saved format, letter by letter. A line here is never edited, only
    /// added: a file somewhere holds it.
    ///
    /// Bites: with `highpass` written as `hpf` it fails on the effects' words.
    #[test]
    fn the_words_in_a_file_are_these() {
        let words: Vec<&str> = Action::ALL.iter().map(|a| a.word()).collect();
        assert_eq!(
            words,
            [
                "play", "stop", "pause", "record", "tap", "metronome", "marker-next", "marker-prev",
                "transpose-up", "transpose-down", "snap",
            ]
        );
        let words: Vec<&str> = StripControl::ALL.iter().map(|c| c.word()).collect();
        assert_eq!(words, ["gain", "pan", "send", "mute", "solo", "arm", "phase", "mono", "theory", "folder"]);
        assert_eq!(
            Fx::ALL.map(fx_word),
            ["reverb", "delay", "chorus", "phaser", "highpass", "lowpass", "gain", "limiter"]
        );
        let track = TrackId(7);
        let bay = SeatBay::new(track.into(), Rack::Chain(0), 1);
        for (name, text) in [
            (ControlName::Do(Action::MarkerNext), "do:marker-next"),
            (ControlName::Tempo, "band:tempo"),
            (ControlName::Master, "band:master"),
            (ControlName::Pitch, "band:pitch"),
            (ControlName::Fx(Fx::Hpf), "band:fx:highpass"),
            (ControlName::MetLevel, "met:level"),
            (ControlName::Strip(track.into(), StripControl::Gain), "t7:gain"),
            (ControlName::Strip(Node::Fx, StripControl::Mute), "fx:mute"),
            (ControlName::Send { from: track.into(), to: Node::Track(TrackId(9)) }, "t7:send:t9"),
            (ControlName::Route { from: track.into(), to: Node::Master }, "t7:route:master"),
            (ControlName::Param { bay, id: 84 }, "t7-c0-b1:p:84"),
            (ControlName::Bypass(bay), "t7-c0-b1:bypass"),
            (ControlName::PresetNext(bay), "t7-c0-b1:preset-next"),
            (ControlName::PresetPrev(bay), "t7-c0-b1:preset-prev"),
            (ControlName::Keys { track, sound: 9, knob: 3 }, "t7:keys:9:3"),
            (ControlName::Pad { track, pad: 36, knob: PadKnob::Tune }, "t7:pad:36:tune"),
        ] {
            assert_eq!(name.to_string(), text);
            assert_eq!(text.parse(), Ok(name));
        }
    }

    /// The desk's master fader is the band's Master knob, and the click
    /// strip's fader is the metronome's level (`metronome_gain`). One number
    /// is one control and has one name, whichever a file or a panel says.
    ///
    /// Bites: with the click's fader left a strip's own it fails on `click:gain`.
    #[test]
    fn a_fader_that_is_another_knob_too_has_that_knobs_name() {
        for (node, name, text) in [
            (Node::Master, ControlName::Master, "band:master"),
            (Node::Click, ControlName::MetLevel, "met:level"),
        ] {
            assert_eq!(format!("{node}:gain").parse(), Ok(name));
            assert_eq!(ControlName::strip(node, StripControl::Gain), name);
            assert_eq!(name.to_string(), text);
            assert!(!ControlName::Strip(node, StripControl::Gain).is_valid());
            // The rest of the strip is its own.
            assert_eq!(format!("{node}:mute").parse(), Ok(ControlName::Strip(node, StripControl::Mute)));
        }
    }

    /// Bites: without the bounds in `is_valid`, `t7:keys:10:0` parsed.
    #[test]
    fn a_near_miss_is_no_name() {
        for text in [
            // nothing, or nothing where something belongs
            "", ":", "t7", "t7:", ":gain", "t7::gain", "do", "do:", "band", "band:", "band:fx", "band:fx:",
            "t7:send:", ":send:t7", "t7-c0-b1:p", "t7-c0-b1:p:", "t7:keys", "t7:keys:1", "t7:keys::1", "t7:pad:3",
            // one part too many
            "t7:gain:", "do:play:", "band:tempo:1", "t7:mute:on", "t7:send:t9:pre", "t7-c0-b1:bypass:1",
            "t7:keys:1:2:3", "t7:pad:3:gain:1",
            // a second spelling
            "t07:gain", "t+7:gain", " t7:gain", "t7:gain ", "t7 :gain", "t7:Gain", "T7:gain", "Click:gain", "DO:play", "do:Play",
            "do:marker_next", "Band:tempo", "band:FX:reverb", "t7:send:t09", "t7-c0-b1:p:03", "t7-c0-b1:p:+3",
            "t7-c0-b1:p:0x3", "t07-c0-b1:p:3", "t7:keys:01:2", "t7:pad:036:gain", "Master:gain", "master:gain:",
            // a number too large
            "t4294967296:gain", "t7-c0-b1:p:4294967296", "t7-c0-b3:p:1", "t7-p7-b0:bypass", "t7:keys:10:0",
            "t7:keys:0:8", "t7:keys:256:0", "t7:pad:128:gain", "t7:pad:256:gain",
            // no such thing
            "do:take", "do:capture", "do:remove", "band:gain", "band:fx:hpf", "band:level", "met:tempo", "t7:volume",
            "bus:gain", "row3:gain", "t7:send:t7-c0-b0", "t7:p:3", "t7:bypass", "t7-c0-b1:gain", "t7-c0-b1",
            "master-p0-b0:bypass", "drums:pad:36:gain", "master:keys:0:0", "t7:pad:36:send", "t7-c0:bypass",
        ] {
            assert!(text.parse::<ControlName>().is_err(), "{text:?} parsed");
        }
    }

    /// Change one byte of a good name in the ways a typo might: whatever
    /// still parses must print back as exactly that text. The two exceptions
    /// are the design's.
    #[test]
    fn a_changed_name_either_fails_or_is_itself_canonical() {
        const ALPHABET: &[u8] = b"0179:-+ tTcpnbGaxm";
        for name in every_name() {
            let good = name.to_string();
            for at in 0..=good.len() {
                for with in ALPHABET {
                    let mut swapped = good.clone().into_bytes();
                    let mut longer = swapped.clone();
                    longer.insert(at, *with);
                    if let Some(b) = swapped.get_mut(at) {
                        *b = *with;
                    }
                    for bytes in [swapped, longer] {
                        let text = String::from_utf8(bytes).expect("ascii");
                        if let Ok(read) = text.parse::<ControlName>() {
                            let known = ALIASES.contains(&text.as_str());
                            assert!(read.to_string() == text || known, "{text} is a second spelling");
                        }
                    }
                }
            }
        }
    }

    /// Bites: with a bay kept where its strip is, `master-c0-b0:p:3` was the app's.
    #[test]
    fn a_names_home_is_the_song_when_it_names_something_of_the_songs() {
        for (text, home) in [
            ("do:play", Home::App),
            ("band:tempo", Home::App),
            ("band:master", Home::App),
            ("band:fx:reverb", Home::App),
            ("met:level", Home::App),
            ("master:mute", Home::App),
            ("click:gain", Home::App),
            ("t0:gain", Home::Project),
            ("t0:send:t4", Home::Project),
            ("drums:send:t4", Home::Project),
            ("t0:route:master", Home::Project),
            // The master is every song's; what stands in its bays is not.
            ("master-c0-b0:p:3", Home::Project),
            ("master-c0-b0:bypass", Home::Project),
            ("t0:keys:1:2", Home::Project),
            ("t0:pad:36:gain", Home::Project),
        ] {
            assert_eq!(text.parse::<ControlName>().unwrap().home(), home, "{text}");
        }
    }

    /// Bites: with only 120 and up refused, the pedals were sources.
    #[test]
    fn a_source_reads_back_and_a_pedal_is_not_one() {
        let refused: Vec<u8> = (0..=u8::MAX).filter(|n| !Source::Cc(*n).is_valid()).collect();
        let mut want = vec![64, 66, 67, 98, 99, 100, 101];
        want.extend(120..=u8::MAX);
        assert_eq!(refused, want);
        for n in 0..=u8::MAX {
            for source in [Source::Cc(n), Source::Cc14(n), Source::Note(n), Source::Bend] {
                let text = source.to_string();
                assert_eq!(text.parse().ok(), source.is_valid().then_some(source), "{text}");
            }
        }
        assert_eq!("cc:21".parse(), Ok(Source::Cc(21)));
        assert_eq!("cc14:7".parse(), Ok(Source::Cc14(7)));
        assert_eq!("note:36".parse(), Ok(Source::Note(36)));
        for text in ["", "cc", "cc:", "cc:021", "CC:21", "cc21", "cc:21:", "cc:256", "cc14:32", "note:128", "bend:0"] {
            assert!(text.parse::<Source>().is_err(), "{text:?} parsed");
        }
    }

    /// Bites: with `offset` written as `offset64` it fails on the words.
    #[test]
    fn a_way_reads_back() {
        let mut all = vec![Way::Pickup, Way::Jump, Way::Press, Way::Follow];
        all.extend(Encoder::ALL.iter().map(|e| Way::Relative(*e)));
        let texts: Vec<String> = all.iter().map(ToString::to_string).collect();
        assert_eq!(
            texts,
            ["pickup", "jump", "press", "follow", "relative:twos", "relative:sign", "relative:offset"]
        );
        for (way, text) in all.iter().zip(&texts) {
            assert_eq!(text.parse(), Ok(*way));
        }
        for text in ["", "Pickup", "pickup ", "relative", "relative:", "relative:Twos", "relative:twos:"] {
            assert!(text.parse::<Way>().is_err(), "{text:?} parsed");
        }
    }

    /// Bites: with the unknown keys not written back, the text came out shorter.
    #[test]
    fn an_assignment_reads_back_with_what_this_build_does_not_know() {
        let file = json!({
            "device": "USB Knobs",
            "channel": 0,
            "source": "cc:21",
            "target": "t7-c0-b1:p:2",
            "tenant": "@tangent-amp",
            "way": "relative:sign",
            "from": 0.75,
            "to": 0.25,
            "curve": { "bend": 2 },
            "colour": null,
        });
        let read = Assignment::from_value(&file).unwrap();
        assert_eq!(read.target.bay().map(|b| b.to_string()).as_deref(), Some("t7-c0-b1"));
        assert_eq!((read.from, read.to), (0.75, 0.25));
        assert_eq!(read.extra.len(), 2);
        // The same text, so nothing moved and nothing was lost.
        assert_eq!(read.to_value().to_string(), file.to_string());

        // Every value an f32 can hold comes back the same one.
        let mut a = Assignment::new("Pads", 15, Source::Note(36), ControlName::Do(Action::Play), Way::Press);
        a.from = 0.1;
        a.to = f32::from_bits(0.9f32.to_bits() + 1);
        assert_eq!(Assignment::from_value(&a.to_value()), Ok(a.clone()));
        // No tenant is written for a target outside any bay.
        assert!(a.to_value().get("tenant").is_none());
        // And no range is the whole travel.
        let mut short = a.to_value();
        short.as_object_mut().unwrap().retain(|k, _| k != "from" && k != "to");
        let short = Assignment::from_value(&short).unwrap();
        assert_eq!((short.from, short.to), (0.0, 1.0));
    }

    /// Bites: with the pedals let through, `source: "cc:64"` was read.
    #[test]
    fn an_entry_with_one_part_wrong_is_refused_whole() {
        let good = Assignment::new("Knobs", 3, Source::Cc(21), ControlName::Tempo, Way::Pickup).to_value();
        assert!(Assignment::from_value(&good).is_ok());
        for (key, value) in [
            ("device", json!(7)),
            ("device", Value::Null),
            ("channel", json!(16)),
            ("channel", json!(-1)),
            ("channel", json!(1.5)),
            ("channel", json!("3")),
            ("source", json!("cc:64")),
            ("source", json!("aftertouch")),
            ("target", json!("band:warmth")),
            ("target", Value::Null),
            ("tenant", json!(["@tangent-amp"])),
            ("way", json!("glide")),
            ("from", json!(-0.1)),
            ("to", json!(1.1)),
            ("to", json!("1")),
        ] {
            let mut entry = good.clone();
            entry[key] = value.clone();
            assert!(Assignment::from_value(&entry).is_err(), "{key}: {value} was read");
        }
        for key in ["device", "channel", "source", "target", "way"] {
            let mut entry = good.clone();
            entry.as_object_mut().unwrap().shift_remove(key);
            assert!(Assignment::from_value(&entry).is_err(), "read without its {key}");
        }
        for not_one in [Value::Null, json!([]), json!("cc:21")] {
            assert!(Assignment::from_value(&not_one).is_err());
        }
    }
}
