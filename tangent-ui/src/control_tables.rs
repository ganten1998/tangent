//! **Which control a place on the screen is**, by the name an assignment is
//! saved under (`docs/design/midi-assign.md`): one table for each panel, and
//! [`TangentApp::controls_on_screen`], which lists what a surface shows.
//!
//! The panels go on speaking of rows, columns and slots, which is what they
//! draw. A row becomes a track HERE, at the moment of asking, and the answer
//! holds the track's identity. Nothing below keeps a row.
//!
//! **Every table is written out, with no catch-all arm.** A control added to
//! a panel does not compile until somebody has said which name it has, or
//! that it has none and why. The whys are few, and the arms are sorted by
//! them:
//!
//! * *a door*: it opens a menu, a list, a window or a folder;
//! * *a field*: it takes typing, or shows the number a control beside it has;
//! * *takes away*: Remove, Clear, Delete. Nothing is lost by a knob;
//! * *a place*: a spot on the timeline, or a thing lying on it;
//! * *a view*: what is shown, not what is heard or played;
//! * *not named*: it could be a control and the grammar has no name for it.
//!
//! One control may be in several places (a track's volume is on its header
//! and on its strip), and has one name in all of them.

use egui::Rect;

use super::{pedal_bay, pedal_board_of, TangentApp};
use crate::automation::{AutoLane, AutoParam};
use crate::control_name::{Action, ControlName, StripControl};
use crate::control_report::{self, Drawn, Window};
use crate::desk_id::{auto_key, Node, SeatBay, TrackId};
use crate::dialogs::Dialog;
use crate::recorder::{Column, StripRef};
use crate::{arrangement_panel as timeline, drumpad_panel as pads, mixer_panel as desk, recorder_panel as band};

/// **One surface that shows controls.**
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shown {
    /// The band across the top: the transport, the tempo, the knobs.
    Band,
    Desk,
    /// The arrangement: its toolbar, its headers and its automation rows.
    Arrangement,
    /// The metronome's panel, over the desk or the arrangement.
    Metronome,
    /// The drum pads, on the canvas or in their own window.
    Pads,
    /// The window of the in-house unit in this bay, a pedal's included.
    Face(SeatBay),
    /// The Keys instrument's window.
    Keys,
}

// ── the tables ──────────────────────────────────────────────────────────────

/// The band.
fn on_band(hit: band::Hit) -> Option<ControlName> {
    use band::Hit as H;
    match hit {
        H::Play => Some(ControlName::Do(Action::Play)),
        H::Stop => Some(ControlName::Do(Action::Stop)),
        H::Pause => Some(ControlName::Do(Action::Pause)),
        H::Record => Some(ControlName::Do(Action::Record)),
        H::TapTempo => Some(ControlName::Do(Action::Tap)),
        H::SetTempo(_) => Some(ControlName::Tempo),
        H::SetMaster(_) => Some(ControlName::Master),
        H::SetVarispeed(_) => Some(ControlName::Pitch),
        H::SetFx(fx, _) => Some(ControlName::Fx(fx)),

        // The take button. The owner's rule: nothing but the button starts a
        // take.
        H::Capture => None,

        // Doors.
        H::ProjectMenu
        | H::OpenSetup
        | H::CloseSetup
        | H::ShowAudioStatus
        | H::PluginFolders
        | H::RescanPlugins
        | H::StreamToObs
        | H::SendToDevice
        | H::ChooseFolder
        | H::ChooseProjectFolder
        | H::ChooseExportFolder
        | H::ChoosePresetFolder
        | H::ChooseIrFolder
        | H::RevealFolder
        | H::RevealProjectFolder
        | H::RevealExportFolder
        | H::RevealPresetFolder
        | H::RevealIrFolder
        | H::PickCamera
        | H::PickAudio
        | H::Export => None,

        // Fields.
        H::Type(_) | H::NameField | H::EditTimeSignature => None,

        // Takes away.
        H::ClearTrack | H::DismissClip | H::ResetLufs => None,

        // A place.
        H::SeekTimeline(_) => None,

        // Views.
        H::CycleLufs | H::ToggleHideElapsed => None,

        // Not named: what a take is made with, set before it and left alone.
        H::CycleCountIn
        | H::ToggleCountInInTake
        | H::ToggleMetronomeInTake
        | H::ToggleOpenWhenDone
        | H::ToggleInputMonitor => None,
    }
}

/// The metronome's panel.
fn on_metronome(hit: band::MetHit) -> Option<ControlName> {
    use band::MetHit as H;
    match hit {
        // The band's tempo, shown a second time.
        H::Tempo(_) => Some(ControlName::Tempo),
        // Doors.
        H::Close | H::SoundPick => None,
        // A field.
        H::Type(_) => None,
        // Takes away: the click a person chose.
        H::SoundReset => None,
        // Not named: the signature, the click's division and the count-in.
        H::Beats(_) | H::Unit(_) | H::Div(_) | H::CountIn(_) | H::CountInInTake => None,
    }
}

/// The drum pads. `pad` is the chosen one, whose three knobs they are, and
/// `track` the one whose kit it is in.
fn on_pads(track: TrackId, pad: u8, hit: pads::Hit) -> Option<ControlName> {
    use pads::Hit as H;
    match hit {
        H::Knob(knob) => Some(ControlName::Pad { track, pad, knob }),
        // Played, and by the notes a controller already sends.
        H::Pad(_) => None,
        // Doors.
        H::Close | H::PadInsert(_) | H::MediaUp | H::MediaRow(_) | H::SaveKit | H::LoadKit | H::Window => None,
        // Takes away.
        H::Clear => None,
        // A place: what the panel is carried by.
        H::Strip => None,
        // Views: which sixteen pads are shown, and where the browser opens.
        H::Bank(_) | H::Def => None,
        // Not named: the choke group, whether the pads hear live notes, and
        // the kits, whose step goes through what this panel shows.
        H::Choke | H::Midi | H::StepKit(_) => None,
    }
}

/// What a widget of the window of the unit in `bay` is.
fn on_face(bay: SeatBay, what: Drawn) -> Option<ControlName> {
    match what {
        Drawn::Param(id) => Some(ControlName::Param { bay, id }),
        Drawn::Bypass => Some(ControlName::Bypass(bay)),
        // The pedal stands in a bay of its own, on the board of the strip the
        // amp is on.
        Drawn::PedalBypass(pedal) => pedal_bay(pedal_board_of(bay)?, pedal).map(ControlName::Bypass),
        Drawn::Step(by) => Some(preset_name(bay, by)),
        // A knob of the Keys instrument, which is in no bay.
        Drawn::Knob { .. } => None,
    }
}

/// An arrow of a preset menu, by the bay whose presets it steps.
fn preset_name(bay: SeatBay, by: i32) -> ControlName {
    if by < 0 {
        ControlName::PresetPrev(bay)
    } else {
        ControlName::PresetNext(bay)
    }
}

/// What a widget of the Keys instrument's window is, while it shows `track`,
/// where the Keys stands in `bay`.
fn on_keys(track: TrackId, bay: Option<SeatBay>, what: Drawn) -> Option<ControlName> {
    match what {
        Drawn::Knob { sound, knob } => {
            Some(ControlName::Keys { track, sound: u8::try_from(sound).ok()?, knob: u8::try_from(knob).ok()? })
        }
        Drawn::Step(by) => Some(preset_name(bay?, by)),
        // Of a unit in a bay, which this is not.
        Drawn::Param(_) | Drawn::Bypass | Drawn::PedalBypass(_) => None,
    }
}

impl TangentApp {
    /// **The strip that is there**, by its identity: nothing for a row past
    /// the desk, where the trailing plus stands.
    fn strip_there(&self, s: StripRef) -> Option<Node> {
        match s {
            StripRef::Row(row) => self.track_at(row).map(Node::Track),
            StripRef::Drums | StripRef::Click | StripRef::Fx | StripRef::Master => Some(self.strip_node(s)),
        }
    }

    /// The desk.
    fn on_desk(&self, hit: desk::Hit) -> Option<ControlName> {
        use desk::Hit as H;
        let strip = |col: Column, control| Some(ControlName::strip(self.strip_there(col.strip_ref())?, control));
        match hit {
            H::Fader(c) => strip(c, StripControl::Gain),
            H::Pan(c) => strip(c, StripControl::Pan),
            H::Send(c) => strip(c, StripControl::Send),
            H::Mute(c) => strip(c, StripControl::Mute),
            H::Solo(c) => strip(c, StripControl::Solo),
            H::Arm(c) => strip(c, StripControl::Arm),
            H::Phase(c) => strip(c, StripControl::Phase),
            H::Mono(c) => strip(c, StripControl::Mono),
            H::ToTheory(c) => strip(c, StripControl::Theory),
            H::Folder(c) => strip(c, StripControl::Folder),
            H::SendLevel(c, k) => self.send_name(c, k),
            H::RouteGain(c, k) => self.route_name(c, k),
            H::Insert(c, slot) => self.hosted_bypass(c.strip_ref(), slot),
            // Doors.
            H::Add(_)
            | H::Routing(_)
            | H::SendAdd(_)
            | H::SendMore(_)
            | H::InputChip(_)
            | H::MetFile
            | H::FxMenu(..) => None,
            // Fields.
            H::Db(_) | H::Name(_) => None,
            // Takes away.
            H::Remove(_) => None,
        }
    }

    /// **What a bay is, as a control**: the bypass of a plugin from another
    /// maker, whose window is not ours to light and has none. One of our own
    /// shows its bypass in its window, and there the bay is a door and no
    /// more, as an empty one is.
    fn hosted_bypass(&self, strip: StripRef, slot: usize) -> Option<ControlName> {
        let bay = self.strip_slot_bay(self.strip_there(strip).map(|_| strip)?, slot)?;
        self.is_hosted_bay(bay).then_some(ControlName::Bypass(bay))
    }

    /// The `k`-th send row of a strip. A strip may send to one bus twice, once
    /// before its fader and once after, and the two have one name. It is the
    /// one after the fader, the one a curve moves too
    /// ([`AutoParam::SendTo`]), so beside it the other is not named.
    fn send_name(&self, c: Column, k: usize) -> Option<ControlName> {
        let (strip, send) = self.strip_bus_send_at(c, k)?;
        let shadowed = send.pre && self.strip_send_to(strip, send.to, false).is_some();
        (!shadowed).then_some(ControlName::Send { from: self.strip_there(strip)?, to: send.to })
    }

    /// The `k`-th route row of a strip. One that leaves by the interface's
    /// outputs is not named: a name joins two strips. The desk lays no such
    /// row out today (the levels are in the routing window), so nothing shows
    /// this name.
    fn route_name(&self, c: Column, k: usize) -> Option<ControlName> {
        let from = self.strip_there(c.strip_ref())?;
        let (_, route) = self.settings.routes.from(from).get(k).copied()?;
        match route.target {
            crate::routing::Target::Node(to) => Some(ControlName::Route { from, to }),
            crate::routing::Target::Hardware { .. } => None,
        }
    }

    /// The arrangement. A header's control is the desk's, by the desk's name.
    fn on_timeline(&self, hit: timeline::Hit) -> Option<ControlName> {
        use timeline::Hit as H;
        let strip = |row: usize, control| Some(ControlName::strip(self.strip_there(StripRef::Row(row))?, control));
        match hit {
            H::Gain(r) => strip(r, StripControl::Gain),
            H::Pan(r) => strip(r, StripControl::Pan),
            H::Send(r) => strip(r, StripControl::Send),
            H::Mute(r) => strip(r, StripControl::Mute),
            H::Solo(r) => strip(r, StripControl::Solo),
            H::Arm(r) => strip(r, StripControl::Arm),
            H::Phase(r) => strip(r, StripControl::Phase),
            H::ToTheory(r) => strip(r, StripControl::Theory),
            H::HdrCollapse(r) => strip(r, StripControl::Folder),
            H::BusGain(c) => self.on_desk(desk::Hit::Fader(c)),
            H::AutoDial(lane, row) => self.curve_name(lane.auto_lane(), row),
            H::ToolMetronome => Some(ControlName::Do(Action::Metronome)),
            H::ToolSnap => Some(ControlName::Do(Action::Snap)),

            H::HdrBay(r, slot) => self.hosted_bypass(StripRef::Row(r), slot),
            H::BusBay(c, slot) => self.hosted_bypass(c.strip_ref(), slot),

            // Doors.
            H::HdrRouting(_)
            | H::HdrInput(_)
            | H::HdrAdd(_)
            | H::AutoMenu(_)
            | H::AutoParamPick(..)
            | H::MeterChip(_) => None,

            // A field.
            H::HdrName(_) => None,

            // Places, and the things lying on them.
            H::HdrNumber(_)
            | H::HeaderGrip
            | H::Lane(..)
            | H::MasterLane(_)
            | H::Ruler(_)
            | H::Flag(_)
            | H::ClipBody(_)
            | H::ClipLeft(_)
            | H::ClipRight(_)
            | H::FadeIn(_)
            | H::FadeOut(_)
            | H::AutoLane(..)
            | H::AutoPoint(..)
            | H::TempoLane(..)
            | H::TempoPoint(_) => None,

            // Takes away: the whole tempo curve, back to one tempo.
            H::TempoHeader => None,

            // Views.
            H::ToolTempoLane | H::ToolNav | H::AutoClose(..) => None,

            // Not named: the grid's step, and whether a curve is written or
            // left out.
            H::ToolGrid | H::AutoArm(..) | H::AutoBypass(..) => None,
        }
    }

    /// What the `row`-th automation row of a lane automates, which is what
    /// its dial shows: the control itself, by its own name.
    fn curve_name(&self, lane: AutoLane, row: usize) -> Option<ControlName> {
        self.curve_of(lane, *self.arr_auto_rows(lane).get(row)?)
    }

    /// The control that a curve of a lane moves.
    pub(super) fn curve_of(&self, lane: AutoLane, param: AutoParam) -> Option<ControlName> {
        let node = self.auto_owner(lane)?;
        match param {
            AutoParam::Gain => Some(ControlName::strip(node, StripControl::Gain)),
            AutoParam::Pan => Some(ControlName::strip(node, StripControl::Pan)),
            AutoParam::Send => Some(ControlName::strip(node, StripControl::Send)),
            AutoParam::Mute => Some(ControlName::strip(node, StripControl::Mute)),
            // By the stored bay number and not by the slot it is drawn in:
            // the master shows its two racks the other way round.
            AutoParam::Plugin { bay, id } => {
                Some(ControlName::Param { bay: auto_key(node, usize::from(bay))?, id })
            }
            AutoParam::SendTo { to } => Some(ControlName::Send { from: node, to: Node::Track(to) }),
        }
    }

    // ── what a surface shows ────────────────────────────────────────────────

    /// **Every control `on` shows that can be assigned**, where it is and what
    /// it is called: what lights up while a person assigns, and what a press
    /// there picks.
    ///
    /// Built when it is called and never kept, from the panel's own list of
    /// targets, so it cannot disagree with where a press lands. The rects are
    /// in the points of the window the surface is in. Where two overlap, the
    /// later one lies on top. A control can be here twice, a sampler's crop by
    /// its grip and by its number.
    ///
    /// Empty when the surface is not up, and for the desk and the arrangement
    /// while the metronome's panel or the MIDI editor lies over them and takes
    /// their presses.
    ///
    /// **A plugin's window is known by what it drew last**, and says it only
    /// after [`TangentApp::watch_controls`]: the first answer comes a frame
    /// later.
    pub fn controls_on_screen(&self, ctx: &egui::Context, on: Shown) -> Vec<(Rect, ControlName)> {
        let shown = match on {
            Shown::Band => Some(self.last_band).filter(|r| r.is_positive()).map(|r| self.band_controls(r)),
            Shown::Desk => self.mixer_rect.filter(|_| self.met_menu.is_none()).map(|r| self.desk_controls(r)),
            Shown::Arrangement => self
                .arrangement_rect
                .filter(|_| self.met_menu.is_none() && !self.midi_edit_on_canvas())
                .map(|r| self.timeline_controls(r)),
            Shown::Metronome => self.met_stage().filter(|_| self.met_menu.is_some()).map(|r| self.met_controls(r)),
            Shown::Pads => self.drumpad_rect.or(self.drumpad_window_rect).map(|r| self.pad_controls(r)),
            Shown::Face(bay) => self.open_face_bays().contains(&bay).then(|| {
                named(control_report::drawn(ctx, Window::Face(bay)), |what| on_face(bay, what))
            }),
            Shown::Keys => self.keys_track().map(|track| {
                named(control_report::drawn(ctx, Window::Keys), |what| on_keys(track, self.keys_bay(), what))
            }),
        };
        shown.unwrap_or_default()
    }

    /// **Have the plugin windows say where their controls are**, or let them
    /// stop. On for as long as somebody is going to ask
    /// [`TangentApp::controls_on_screen`], and off again after: the windows
    /// keep a list only while this is on.
    pub fn watch_controls(&self, ctx: &egui::Context, on: bool) {
        control_report::ask(ctx, on);
    }

    fn band_controls(&self, rect: Rect) -> Vec<(Rect, ControlName)> {
        named(band::control_targets(rect, &self.recorder_layout_view()), on_band)
    }

    fn met_controls(&self, stage: Rect) -> Vec<(Rect, ControlName)> {
        named(band::met_targets(stage, self.met_anchor(stage)), on_metronome)
    }

    fn desk_controls(&self, rect: Rect) -> Vec<(Rect, ControlName)> {
        let view = self.mixer_view_in(rect);
        named(desk::Layout::new(rect, &view).targets(), |hit| self.on_desk(hit))
    }

    fn timeline_controls(&self, rect: Rect) -> Vec<(Rect, ControlName)> {
        // No clip has a name, so none is laid out.
        named(timeline::targets(rect, &self.arrange_view(&[])), |hit| self.on_timeline(hit))
    }

    fn pad_controls(&self, rect: Rect) -> Vec<(Rect, ControlName)> {
        // The panel of a track this desk does not hold shows an empty kit and
        // edits nothing.
        let (Some(_), Ok(pad)) = (self.drumpad_row(), u8::try_from(self.drumpad_sel)) else {
            return Vec::new();
        };
        let track = self.drumpad_track();
        named(pads::targets(rect, &self.drumpad_view()), |hit| on_pads(track, pad, hit))
    }

    /// The track the Keys window is open on.
    pub(super) fn keys_track(&self) -> Option<TrackId> {
        match self.dialog {
            Some(Dialog::KeysPatch { slot, .. }) => self.track_at(slot),
            _ => None,
        }
    }

    /// The bay of the Keys that window shows, whose presets its arrows step.
    pub(super) fn keys_bay(&self) -> Option<SeatBay> {
        self.keys_bay_of(self.row_of(self.keys_track()?)?)
    }
}

/// **What a plugin's window has just shown**, for whoever draws that window
/// and does not know the app ([`crate::control_lights`]). The Keys window's
/// track and bay are the ones the app said it shows.
pub(crate) fn window_spots(ctx: &egui::Context, window: Window) -> Vec<(Rect, ControlName)> {
    let (keys, keys_bay) = crate::control_lights::keys_shown(ctx);
    let mut spots = named(control_report::drawn(ctx, window), |what| match window {
        Window::Face(bay) => on_face(bay, what),
        Window::Keys => on_keys(keys?, keys_bay, what),
    });
    // The words of a row run to its very ends, where a line round it would
    // touch them.
    for (r, _) in spots.iter_mut().filter(|(r, _)| r.width() > r.height() * 6.0) {
        *r = r.expand2(egui::Vec2::new(4.0, 0.0));
    }
    spots
}

/// The targets that have a name, by it.
fn named<H>(targets: Vec<(Rect, H)>, name: impl Fn(H) -> Option<ControlName>) -> Vec<(Rect, ControlName)> {
    targets.into_iter().filter_map(|(r, hit)| Some((r, name(hit)?))).collect()
}

#[cfg(test)]
#[path = "control_tables_tests.rs"]
mod tests;
