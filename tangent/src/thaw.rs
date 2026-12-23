//! **Which frozen tracks a pass plays live** (the owner's rule: an exported
//! part of a song uses the live track where a frozen one would lose its tail).
//!
//! A frozen track plays its file, with the ring of its own racks already in
//! it. Past the END of a range with music after it nothing can tell that ring
//! from the next bar, so the file has to stop there, and the track's own
//! reverb and echo with it. Played live the track rings out as every other
//! does. So a pass of such a range plays those tracks as if they had been
//! unfrozen by hand before Export was pressed, and the song itself is not
//! touched: the desk's rows stay frozen, and only the pass's own [`Bridge`]
//! knows.
//!
//! **This file is the one place that decides it** ([`Thaw::read`]), and the one
//! that decides which of them cannot be live and play their file after all
//! ([`Thaw::keep_on_file`]). Whoever asks what a frozen lane does in a pass, its clips,
//! its racks, the gap it can leave, its outboard gear, the receipt, asks the
//! `Thaw` the pass's bridge holds.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::builtin_fx::AMP_PATH;
use crate::desktop::{leaf_of, unread_file, DesktopApp};
use crate::engine_bridge::{desk_bays, hw_inserts_in_circuit, row_holds, stem_files, track_holds, Bridge, Synced};
use crate::instrument::Engine;
use tangent_ui::app::TangentApp;
use tangent_ui::arrangement::{Arrangement, ClipKind, FrozenLane};
use tangent_ui::desk_id::{Node, Rack, SeatBay, TrackId};
use tangent_ui::dialogs::{BUILTIN_PATH, DRUMPAD_PATH};
use tangent_ui::ports::ProjectExportSpec;
use tangent_ui::routing::Target;

/// The frozen tracks one pass plays live, by identity, and the ones it would
/// have and could not, each with why. Empty for everything that is not a pass
/// of a range with music after it: playback, a whole song, a freeze, the probe.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thaw {
    live: BTreeSet<TrackId>,
    held: Vec<(TrackId, String)>,
}

impl Thaw {
    /// **The rule.** `span` as the TIME row has it: a frozen track is played
    /// live by a pass whose END has music of the song after it, when its file
    /// goes on past that END and something in its racks may be why. A track
    /// with nothing in any rack has nothing that rings.
    pub fn read(app: &TangentApp, span: Option<(f64, f64)>) -> Self {
        let (_, to_s) = crate::desktop::export_bounds(span, app.arr_span_s());
        if !crate::tail_desk::cuts_the_song(app, to_s) {
            return Self::default();
        }
        let bays = desk_bays(app);
        let racked: BTreeSet<TrackId> =
            bays.keys().filter(|sb| !kept_for_later(app, **sb)).filter_map(|sb| sb.seat.node.track()).collect();
        let live = app
            .frozen_lanes()
            .iter()
            .filter(|z| z.len_s > to_s)
            .filter_map(|z| app.track_at(z.lane))
            .filter(|id| racked.contains(id))
            .collect();
        Self { live, held: Vec::new() }
    }

    /// [`Thaw::read`] for a pass at full speed, which has no outboard gear to
    /// play a Tangent Insert through.
    pub fn at_full_speed(app: &TangentApp, span: Option<(f64, f64)>) -> Self {
        let mut thaw = Self::read(app, span);
        for id in thaw.live.clone() {
            if app.row_of(id).is_some_and(|row| !hw_inserts_in_circuit(app, Some(row)).is_empty()) {
                thaw.keep_on_file(id, "its Tangent Insert plays through outboard gear, which only an export in real time can use");
            }
        }
        thaw
    }

    /// Whether the pass plays any frozen track live.
    pub fn any(&self) -> bool {
        !self.live.is_empty()
    }

    pub fn is_live(&self, id: TrackId) -> bool {
        self.live.contains(&id)
    }

    /// The tracks it plays live.
    pub fn live(&self) -> &BTreeSet<TrackId> {
        &self.live
    }

    /// **`id` plays its file after all, whole**, because of `why`, which
    /// finishes the receipt's sentence ([`Thaw::word`]). The first reason
    /// stands. Answers whether it was live until now.
    pub fn keep_on_file(&mut self, id: TrackId, why: impl Into<String>) -> bool {
        let was = self.live.remove(&id);
        if was {
            self.held.push((id, why.into()));
        }
        was
    }

    /// **The frozen lanes that play their file**: every one of the desk's but
    /// those this pass plays live.
    pub fn frozen_lanes(&self, app: &TangentApp) -> Vec<FrozenLane> {
        let mut lanes = app.frozen_lanes();
        lanes.retain(|z| !app.track_at(z.lane).is_some_and(|id| self.is_live(id)));
        lanes
    }

    /// **Whether a bay's track plays its file**, so that nothing in the bay is
    /// heard, or missed.
    pub fn rests(&self, app: &TangentApp, sb: SeatBay) -> bool {
        sb.seat.node.track().is_some_and(|id| !self.is_live(id) && app.row_of(id).is_some_and(|row| app.lane_frozen(row).is_some()))
    }

    /// The clips a render plays, for `MelodyHost::songbook`: `None`, every clip
    /// but the frozen tracks', until one of those is played live.
    pub fn songbook(&self, app: &TangentApp) -> Option<Vec<u64>> {
        self.any().then(|| {
            let files: BTreeSet<usize> = self.frozen_lanes(app).iter().map(|z| z.lane).collect();
            app.arrangement().clips.iter().filter(|c| !files.contains(&c.lane)).map(|c| c.id).collect()
        })
    }

    /// The clips on the tracks it plays live.
    pub fn clips(&self, app: &TangentApp) -> Vec<u64> {
        let live = |c: &&tangent_ui::arrangement::ArrClip| app.track_at(c.lane).is_some_and(|id| self.is_live(id));
        app.arrangement().clips.iter().filter(live).map(|c| c.id).collect()
    }

    /// **What the desk itself could not play of them now**, before a realtime
    /// pass begins: a plugin that is not in its bay or did not come back whole,
    /// a loop that is down, a file in `refused`. Such a track plays its file.
    pub fn hold_what_the_desk_lacks(
        &mut self,
        app: &TangentApp,
        e: &Engine,
        bridge: &Bridge,
        refused: &HashMap<PathBuf, String>,
    ) {
        for id in self.live.clone() {
            let Some(row) = app.row_of(id) else { continue };
            let lacks = missing_bay(app, e, bridge, id)
                .or_else(|| loop_down(app, e, bridge, row))
                .or_else(|| {
                    files_of(app, Some((e, bridge)), row)
                        .into_iter()
                        .find_map(|(what, path)| refused.get(&path).map(|why| unread_file(what, &path, why)))
                })
                .or_else(|| cartridge_word(app, row));
            if let Some(why) = lacks {
                self.keep_on_file(id, why);
            }
        }
    }

    /// **What the receipt says of the frozen tracks that could not be played
    /// live**, or `None`: which, and why, the ones with one reason together.
    /// Their own ring stops with the range, and nothing is cut without a word.
    /// Of a track that is in none of the pass's files there is nothing to say.
    pub fn word(&self, app: &TangentApp, spec: &ProjectExportSpec) -> Option<String> {
        let mut said: Vec<(&str, Vec<String>)> = Vec::new();
        for (id, why) in self.held.iter().filter(|(id, _)| !in_no_file(app, spec, *id)) {
            let name = name_of(app, *id);
            match said.iter_mut().find(|(w, _)| w == why) {
                Some((_, names)) => names.push(name),
                None => said.push((why, vec![name])),
            }
        }
        let said: Vec<String> = said
            .into_iter()
            .map(|(why, names)| {
                let (is, its) = match names.len() {
                    1 => ("is", "its own reverb and echo stop"),
                    _ => ("are", "their own reverb and echo stop"),
                };
                format!("{} {is} frozen and could not be played live, because {why}, so {its} at the end of the range.", listed(&names))
            })
            .collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// **What a realtime pass that lost audio says besides**: what it played
    /// live that is a file on the desk, and the way round it, on a desk that
    /// has one (outboard gear only plays in real time).
    pub fn too_much(&self, app: &TangentApp) -> Option<String> {
        let names: Vec<String> = self.live.iter().map(|id| name_of(app, *id)).collect();
        let rows = self.live.iter().filter_map(|id| app.row_of(*id));
        let outboard = !hw_inserts_in_circuit(app, None).is_empty()
            || rows.into_iter().any(|row| !hw_inserts_in_circuit(app, Some(row)).is_empty());
        let (is, was) = if names.len() == 1 { ("is", "was") } else { ("are", "were") };
        let way = if outboard { "" } else { "; a full-speed export has no such limit" };
        (!names.is_empty()).then(|| format!("{} {is} frozen and {was} played live for this range{way}", listed(&names)))
    }
}

/// **Whether an export of selected tracks has nothing of `id` in any file.** A
/// mix leaves the others out whole (`engine_bridge::export_left_out`). Stems
/// alone are cut from the whole desk, where a bus still carries what every track
/// sends it, and a track what another plays into it.
fn in_no_file(app: &TangentApp, spec: &ProjectExportSpec, id: TrackId) -> bool {
    if spec.tracks.as_ref().is_none_or(|only| only.contains(&id)) {
        return false;
    }
    let carries = |row: usize| {
        let into = app.track_at(row).map(|id| Target::Node(Node::Track(id)));
        app.is_bus(row) || app.routes().0.iter().any(|r| Some(r.target) == into)
    };
    spec.master || !stem_files(app, spec).iter().any(|(row, _)| carries(*row))
}

fn name_of(app: &TangentApp, id: TrackId) -> String {
    app.row_of(id).map_or_else(|| "A track".to_owned(), |row| app.channel_display_name(row).to_owned())
}

/// "A", "A and B", "A, B and C".
fn listed(names: &[String]) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// **Whether a bay is one its track only keeps**: a pad's on a track whose kit
/// has gone, a pedal's on one with no amp. What is in it comes back with the kit
/// or the amp, and until then nothing is heard through it, or missed.
pub fn kept_for_later(app: &TangentApp, sb: SeatBay) -> bool {
    let gone = |path: &str| sb.seat.node.track().is_some_and(|id| track_holds(app, id, path).is_none());
    match sb.seat.rack {
        Rack::Pad(_) => gone(DRUMPAD_PATH),
        Rack::Pedal(_) => gone(AMP_PATH),
        Rack::Chain(_) => false,
    }
}

/// A bay the track is heard through that is empty, or whose tenant is not what
/// was saved.
fn missing_bay(app: &TangentApp, e: &Engine, bridge: &Bridge, id: TrackId) -> Option<String> {
    let out = app.out_of_circuit();
    desk_bays(app)
        .iter()
        .filter(|(sb, path)| sb.seat.node.track() == Some(id) && !crate::desktop::is_instrument_sentinel(path))
        .filter(|(sb, _)| !out.contains(sb) && !kept_for_later(app, **sb))
        .find_map(|(sb, path)| match bridge.engine_bay(*sb) {
            Some(at) if e.insert_at(at.0, at.1).is_some() => e.bay_word(at).map(str::to_owned),
            _ => Some(format!("a plugin on it is not loaded ({})", leaf_of(path))),
        })
}

/// A Tangent Insert of the track's in circuit whose loop cannot carry it.
fn loop_down(app: &TangentApp, e: &Engine, bridge: &Bridge, row: usize) -> Option<String> {
    hw_inserts_in_circuit(app, Some(row)).into_iter().find_map(|sb| {
        let live = bridge.engine_bay(sb).and_then(|at| crate::desktop::hw_live(app, e, at.0, at.1));
        match live {
            Some(l) if l.connected && !l.pinging => None,
            Some(l) if l.connected => Some("its Tangent Insert was pinging its loop".to_owned()),
            Some(l) => {
                // The first sentence, which is what is wrong. The next may be
                // that the sound goes past dry, and this track plays its file.
                let wrong = l.status.split('.').next().unwrap_or_default();
                Some(format!("its Tangent Insert's loop is down ({wrong})"))
            }
            None => Some("its Tangent Insert's loop is down".to_owned()),
        }
    })
}

/// **A DX7 whose bank cannot be read plays the default one in its place**,
/// which is another sound than the one in the track's file.
pub fn cartridge_word(app: &TangentApp, row: usize) -> Option<String> {
    let (cart, _) = app.dx7_choice_of(row);
    if cart.is_empty() || !row_holds(app, row, BUILTIN_PATH) {
        return None;
    }
    let why = crate::dx7::Cartridge::load(Path::new(cart)).err()?;
    Some(unread_file("its cartridge", Path::new(cart), &why))
}

/// **Every file row `row` plays from when it is live**, and what each is for:
/// its clips', its pads', and its sampler's, which only an engine's bay names.
fn files_of(app: &TangentApp, live: Option<(&Engine, &Bridge)>, row: usize) -> Vec<(&'static str, PathBuf)> {
    let mut files = Vec::new();
    if let Some(doc) = app.clip_doc() {
        let clips = app.arrangement().clips.iter().filter(|c| c.lane == row && c.kind != ClipKind::Midi);
        files.extend(clips.map(|c| ("a clip's file", Arrangement::resolve(&doc, &c.path))));
    }
    if row_holds(app, row, DRUMPAD_PATH) {
        files.extend(app.drumpad_paths_of(row).into_iter().flatten().map(|p| ("a pad's sample", p)));
    }
    if let Some((e, bridge)) = live {
        let slot = bridge.lane(row).map(|l| l.slot.0 as usize);
        let bays = DesktopApp::sampler_bays_of(e, app.kit_doc().as_deref());
        files.extend(bays.into_iter().filter(|(lane, ..)| Some(*lane) == slot).filter_map(|(_, p, _)| p).map(|p| ("a sampler's sample", p)));
    }
    files
}

/// **The files only tracks that play their frozen file would have wanted**:
/// one of these that could not be read is missing from nothing.
pub fn idle_files(app: &TangentApp, e: &Engine, bridge: &Bridge) -> HashSet<PathBuf> {
    let resting: BTreeSet<usize> = bridge.frozen_lanes(app).iter().map(|z| z.lane).collect();
    let mut idle = HashSet::new();
    let mut played = HashSet::new();
    for row in 0..app.track_ids().len() {
        let into = if resting.contains(&row) { &mut idle } else { &mut played };
        into.extend(files_of(app, Some((e, bridge)), row).into_iter().map(|(_, p)| p));
    }
    idle.retain(|p| !played.contains(p));
    idle
}

/// **The live desk, made ready for a pass that plays frozen tracks live**: the
/// song stops where it is, so nobody hears the change, and the lanes are woken
/// in one plan, their racks empty of whatever they held since they were frozen
/// (`Bridge::sync`). Their clips are the host's to place next
/// (`Bridge::owes_clips`), and the DX7s it has just been given want their
/// voices ([`Synced::made_dx7`]).
///
/// An engine with no room for the plan leaves every one of them on its file.
pub fn wake(app: &TangentApp, bridge: &mut Bridge, e: &mut Engine, thaw: Thaw) -> Synced {
    e.park_tape_motor();
    e.set_rolling(false);
    bridge.set_thaw(thaw);
    let synced = bridge.sync(app, e);
    if !bridge.has_woken() {
        let mut thaw = bridge.thaw().clone();
        for id in thaw.live.clone() {
            thaw.keep_on_file(id, "the audio engine was busy");
        }
        bridge.set_thaw(thaw);
    }
    synced
}

/// **What the live desk plays live now, asked every frame**: `pass`, the thaw
/// of the realtime pass while it runs, for as long as the engine it began on
/// is there with its tap. By every other way out (it finished, it was stopped,
/// it failed, the device went, another engine stands in its place) the tracks
/// are on their files again the next frame.
pub fn standing(pass: Option<&Thaw>, engine: Option<&Engine>) -> Thaw {
    pass.filter(|_| engine.is_some_and(|e| e.stem_frame_width() != 0)).cloned().unwrap_or_default()
}
