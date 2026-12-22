//! **Melody in the document, and where a clip's notes are heard.**
//!
//! The arithmetic of Melody is `tangent-melody`'s and knows nothing of clips,
//! tracks or tempo. This module is the one place the two meet, and everything
//! that needs them together asks here: the window for what it draws, the host
//! for what it renders. They call the same [`plan`] with the same document, so
//! what is drawn is what is heard.
//!
//! Three things live here:
//!
//! - **the two entries**, `ArrClip.extra["melody"]` and
//!   `Arrangement.extra["melody"]`, read and written ([`edits`],
//!   [`set_edits`], [`doc`], [`set_doc`]). An entry with nothing in it is not
//!   written, so a clip nobody edited says nothing;
//! - **the clip's place in time** ([`ClipMap`]): a frame of the file, through
//!   the clip's own quantize, its stretch and its trim, to a second of the
//!   song, and back;
//! - **a plan's time edit laid under that quantize** ([`warp_with`]), which is
//!   the map the host's one warp stage renders.
//!
//! No sample is read here and no file is named.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;

use tangent_melody::analysis::Analysis;
use tangent_melody::model::{ClipEdits, GridSnap, MelodyDoc, NoteRow, TrackMacros, EDITS_V};
use tangent_melody::plan::{self, Drifts, Plan, TimeMap};

use crate::arrangement::{ArrClip, Arrangement, ClipKind, STRETCH_RATIO};
use crate::desk_id::{Node, SeatBay, TrackId};
use crate::quantize::Grid;
use crate::tempo::{MeterMap, TempoMap};

/// The effect's name in a bay, spelled as every other built-in's is.
pub const UNIT: &str = "@tangent-melody";

/// The key of both entries, the clip's and the document's.
pub const KEY: &str = "melody";

/// **What the user did to this clip's notes**, `None` while they have done
/// nothing, and for an entry a newer build wrote: that clip plays unedited
/// and keeps its entry.
#[must_use]
pub fn edits(clip: &ArrClip) -> Option<ClipEdits> {
    clip.extra.get(KEY).and_then(ClipEdits::from_value)
}

/// **Write them back.** `None` takes the entry away, so a clip returned to
/// what was sung is the clip nobody touched; [`kept`] says when that is.
pub fn set_edits(clip: &mut ArrClip, edits: Option<&ClipEdits>) {
    match edits {
        Some(e) => {
            clip.extra.insert(KEY.to_owned(), e.to_value());
        }
        None => {
            clip.extra.shift_remove(KEY);
        }
    }
}

/// **A note somebody is holding down to hear it.**
///
/// What is being held and never that something happened: the window says it
/// again every frame it stands, the host agrees with it, and there is no
/// message whose loss would leave a note sounding.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// Which press it is. Every press has a number of its own, so the same
    /// note pressed again is a note that starts again.
    pub press: u64,
    /// The track it is heard through.
    pub track: TrackId,
    pub clip: u64,
    /// Where the note is in the file: `[start, vowel, end]`, source frames at
    /// `rate`.
    pub note: [u64; 3],
    pub rate: u32,
    /// The clip's edits with the hand's among them, `None` for the document's
    /// own.
    pub edits: Option<Arc<ClipEdits>>,
}

/// **What came of a hold**, as the host found it: what the window says about
/// itself, rather than what was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Sounding {
    #[default]
    Silent,
    /// This press is heard.
    Press(u64),
    /// This press is not heard, and why, in a sentence.
    Refused(u64, String),
}

/// **What is worth writing of a clip's edits**, over the analysis they were
/// made on: nothing at all once every note is as it was heard. A slice or a
/// join changes no sound and is kept all the same, because it is where the
/// next gesture will take hold.
#[must_use]
pub fn kept<'a>(edits: &'a ClipEdits, analysis: &Analysis) -> Option<&'a ClipEdits> {
    let cut = || {
        let heard = ClipEdits::snapshot_from(analysis).at_rate(edits.rate);
        let same = |(a, b): (&NoteRow, &NoteRow)| (a.start, a.end) == (b.start, b.end);
        heard.notes.len() != edits.notes.len() || !heard.notes.iter().zip(&edits.notes).all(same)
    };
    (!edits.is_untouched() || cut()).then_some(edits)
}

/// **The rows a clip is shown and edited by**: its own, and what was heard for
/// a clip with none. A weld whose sound holds an edit already is written with
/// the word that it does (`baked`) and no rows, since nobody has listened to
/// the new file when it is made: it is shown as heard too, and stays baked, or
/// its window opened on a clip with nothing in it.
#[must_use]
pub fn shown(read: Option<ClipEdits>, analysis: &Analysis) -> ClipEdits {
    match read {
        Some(e) if !(e.baked && e.notes.is_empty()) => e,
        read => ClipEdits { baked: read.is_some_and(|e| e.baked), ..ClipEdits::snapshot_from(analysis) },
    }
}

/// **Whether any note of a clip has a TIME of its own**, read off its entry
/// where it lies. The window asks it of every clip of a track on every frame,
/// and reading them all into rows would cost it a hundred times as much.
/// A test holds it to [`edits`], which answers the same for the price.
#[must_use]
pub fn has_timed_notes(clip: &ArrClip) -> bool {
    let Some(entry) = clip.extra.get(KEY) else { return false };
    // An entry a newer build wrote moves nothing here.
    let ours = entry.get("v").and_then(Value::as_u64).is_some_and(|v| v <= u64::from(EDITS_V));
    let timed = |row: &Value| row.get(8).and_then(|own| own.get("quantize")).and_then(Value::as_f64).is_some_and(|q| q > 0.0);
    ours && entry.get("notes").and_then(Value::as_array).is_some_and(|rows| rows.iter().any(timed))
}

/// **The tracks' macros.** Empty for a song without any, and for an entry a
/// newer build wrote.
#[must_use]
pub fn doc(song: &Arrangement) -> MelodyDoc {
    song.extra.get(KEY).and_then(MelodyDoc::from_value).unwrap_or_default()
}

/// **Write them back**, and nothing at all when every track is as it came.
pub fn set_doc(song: &mut Arrangement, doc: &MelodyDoc) {
    if doc.is_empty() {
        song.extra.shift_remove(KEY);
    } else {
        song.extra.insert(KEY.to_owned(), doc.to_value());
    }
}

/// One track's macros, the defaults for a track with none written.
#[must_use]
pub fn macros(doc: &MelodyDoc, track: TrackId) -> TrackMacros {
    doc.tracks.get(&track.to_string()).cloned().unwrap_or_default()
}

/// **Whether an entry was written by a newer build**: there is one, and this
/// build cannot read it. The window says so, and never writes over it.
#[must_use]
pub fn is_newer(entry: Option<&Value>, read: bool) -> bool {
    entry.is_some() && !read
}

/// **How a clip stands with the host**, for the window to say.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Hearing {
    /// The file is still being decoded or listened to: no notes yet.
    #[default]
    Listening,
    /// What plays is what the plan says.
    Ready,
    /// The plan has moved on and its render is on its way. The clip plays
    /// the last one meanwhile.
    Rendering,
    /// There will be no notes, and why, in words for a person: a file that
    /// cannot be read, or one too long to render.
    Refused(String),
}

/// **What the host heard in one clip**, pushed whenever it changes
/// (`TangentApp::set_melody_heard`).
#[derive(Debug, Clone, Default)]
pub struct Heard {
    /// The file's notes and curves, shared with the host's cache. Kept
    /// through a re-listen, so a change of range does not blank the window.
    pub analysis: Option<Arc<Analysis>>,
    pub hearing: Hearing,
}

/// **The tracks a live Melody is on**: one seated and not bypassed. On a bus,
/// a folder or the master there is no clip to reach.
#[must_use]
pub fn live(plugins: &BTreeMap<SeatBay, String>, bypass: &BTreeSet<SeatBay>) -> BTreeSet<TrackId> {
    plugins
        .iter()
        .filter(|(bay, unit)| unit.as_str() == UNIT && !bypass.contains(*bay))
        .filter_map(|(bay, _)| match bay.seat.node {
            Node::Track(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// **Every clip a live Melody reaches**, with the track whose macros it
/// follows: the audio clips of each track that has one ([`live`]).
///
/// The host renders these and no others; the window shows these and no
/// others. `row` answers which track a lane is.
pub fn reached<'a>(
    song: &'a Arrangement,
    plugins: &BTreeMap<SeatBay, String>,
    bypass: &BTreeSet<SeatBay>,
    row: impl Fn(usize) -> Option<TrackId>,
) -> Vec<(&'a ArrClip, TrackId)> {
    let live = live(plugins, bypass);
    if live.is_empty() {
        return Vec::new();
    }
    song.clips
        .iter()
        .filter(|c| c.kind == ClipKind::Audio)
        .filter_map(|c| row(c.lane).filter(|id| live.contains(id)).map(|id| (c, id)))
        .collect()
}

/// **A map of frames to frames as a warp reads it**: straight between its
/// points, squeezed or drawn out from the file's first frame to the first of
/// them, and carried at its own speed after the last.
///
/// The binary's `warp::project_frame` in fractions of a frame, with a way
/// back; a test there holds the two together.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Points(Vec<(f64, f64)>);

impl Points {
    /// The points a warp would use: ascending in both, inside the file.
    fn new(pairs: impl IntoIterator<Item = (f64, f64)>, frames: f64) -> Self {
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for (from, to) in pairs {
            let past = pts.last().is_none_or(|l| from > l.0 && to > l.1);
            if from < frames && past {
                pts.push((from, to));
            }
        }
        Self(pts)
    }

    pub(crate) fn at(&self, x: f64) -> f64 {
        Self::walk(&self.0, x, |p| p)
    }

    pub(crate) fn back(&self, y: f64) -> f64 {
        Self::walk(&self.0, y, |(a, b)| (b, a))
    }

    /// One walk for both directions; `turn` says which of a pair is read.
    fn walk(pts: &[(f64, f64)], x: f64, turn: impl Fn((f64, f64)) -> (f64, f64)) -> f64 {
        let (Some(first), Some(last)) = (pts.first(), pts.last()) else {
            return x;
        };
        let (first, last) = (turn(*first), turn(*last));
        if x >= last.0 {
            return last.1 + (x - last.0);
        }
        if x <= first.0 {
            // A first point on frame zero leaves no room in front of it.
            return if first.0 > 0.0 { x * first.1 / first.0 } else { first.1 + (x - first.0) };
        }
        let i = pts.partition_point(|p| turn(*p).0 <= x);
        let (a, b) = (turn(pts[i - 1]), turn(pts[i]));
        a.1 + (x - a.0) * (b.1 - a.1) / (b.0 - a.0)
    }
}

/// **Where a plan puts each frame of the file**, still in the file's own time:
/// what goes under the clip's quantize ([`warp_with`]), and what the window
/// draws a moved note by.
pub(crate) fn moved(plan: &Plan, frames: u64) -> Points {
    Points::new(plan.anchors.iter().map(|a| (a.src as f64, a.dst as f64)), frames as f64)
}

/// A clip's own quantize at `rate`, or no points for a clip without one.
/// Fewer than two is not a map: the host's `warp_sig` says the same.
fn quantized(clip: &ArrClip, rate: u32, frames: u64) -> Points {
    if clip.warp.len() < 2 {
        return Points::default();
    }
    let scale = if clip.warp_rate == 0 || rate == 0 { 1.0 } else { f64::from(rate) / f64::from(clip.warp_rate) };
    let at = |f: u64| (f as f64 * scale).round();
    Points::new(clip.warp.iter().map(|&(from, to)| (at(from), at(to))), frames as f64)
}

/// **Where a clip's frames are heard.** Frames count at the analysis's rate.
///
/// A looped clip is mapped at its first pass: every pass plays the same span.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipMap {
    start_s: f64,
    offset_s: f64,
    /// Heard seconds for one frame of the warp's render.
    frame_s: f64,
    points: Points,
}

impl ClipMap {
    /// The map of `clip` over a decode of `frames` frames at `rate`.
    #[must_use]
    pub fn new(clip: &ArrClip, rate: u32, frames: u64) -> Self {
        let stretch = if clip.stretch.is_finite() { clip.stretch.clamp(STRETCH_RATIO.0, STRETCH_RATIO.1) } else { 1.0 };
        Self {
            start_s: clip.start_s,
            offset_s: clip.offset_s,
            frame_s: stretch / f64::from(rate.max(1)),
            points: quantized(clip, rate, frames),
        }
    }
}

impl TimeMap for ClipMap {
    fn heard_s(&self, src_frame: f64) -> f64 {
        self.start_s - self.offset_s + self.points.at(src_frame) * self.frame_s
    }

    fn src_frame(&self, heard_s: f64) -> f64 {
        self.points.back((heard_s - self.start_s + self.offset_s) / self.frame_s)
    }
}

/// **The lines a track's rhythm macro aims at**, on the song's own maps.
/// `None` where the rung has no lines worth the name, as the arrangement's
/// grid answers; the macro then moves nothing.
#[must_use]
pub fn grid(snap: &GridSnap, tempo: &TempoMap, meter: &MeterMap) -> Option<Grid> {
    let swing = (0.505..=0.95).contains(&snap.swing_pct).then_some(snap.swing_pct);
    Grid::new(tempo.clone(), meter.clone(), snap.exp.clamp(-7, 3), snap.triplet, swing)
}

/// **What one clip is to sound like**: its notes, its track's macros, its
/// place in the song.
///
/// `track` is `None` for a clip whose track carries no live Melody (none
/// seated, or bypassed), and the answer then is the plan that changes
/// nothing: the entries wait in the document. Frames are the analysis's; a
/// decode at another rate takes [`Plan::at_rate`].
///
/// `drifts` is the caller's, one per clip, kept from call to call: with it a
/// plan is a fraction of a millisecond, and without it one with correction on
/// measures every note of the clip again, a millisecond or more for each. The
/// first call after a listen pays for them all, so the host makes that one on
/// its crew.
#[must_use]
pub fn plan(
    drifts: &mut Drifts,
    clip: &ArrClip,
    analysis: &Analysis,
    track: Option<&TrackMacros>,
    tempo: &TempoMap,
    meter: &MeterMap,
) -> Plan {
    let Some(track) = track.filter(|_| clip.kind == ClipKind::Audio) else {
        return Plan::default();
    };
    let edits = edits(clip);
    if edits.is_none() && is_newer(clip.extra.get(KEY), false) {
        return Plan::default();
    }
    plan_of(drifts, clip, edits.as_ref(), analysis, track, tempo, meter)
}

/// **[`plan`] for edits already in the hand**: a drag's, which are not in the
/// document until it is let go, or the document's own, read once and kept. The
/// window draws by this and the host renders by [`plan`], which is this.
#[must_use]
pub fn plan_of(
    drifts: &mut Drifts,
    clip: &ArrClip,
    edits: Option<&ClipEdits>,
    analysis: &Analysis,
    track: &TrackMacros,
    tempo: &TempoMap,
    meter: &MeterMap,
) -> Plan {
    if edits.is_none() && track.is_neutral() {
        return Plan::default();
    }
    let map = ClipMap::new(clip, analysis.rate, analysis.frames);
    let lines = grid(&track.grid, tempo, meter);
    plan::compose_with(drifts, analysis, edits, Some(track), &map, &|t| lines.as_ref().map_or(t, |g| g.nearest(t)))
}

/// **The clip's quantize with a plan's time edit under it**, as the pairs
/// `ArrClip::warp` holds, counted at `rate`; `None` when the plan moves
/// nothing in time, and the clip's own map stands as it is.
///
/// A note is moved first, in the file, and the quantize then carries the
/// result: the order [`ClipMap`] assumes when it says where a moved note will
/// be heard. The answer bends wherever either of them does, so it is their
/// composition exactly, to the rounding of a frame. `plan` must already be at
/// `rate` ([`Plan::at_rate`]), over a decode of `frames` frames.
#[must_use]
pub fn warp_with(clip: &ArrClip, plan: &Plan, rate: u32, frames: u64) -> Option<Vec<(u64, u64)>> {
    if plan.anchors.iter().all(|a| a.src == a.dst) {
        return None;
    }
    let moved = moved(plan, frames);
    let quantized = quantized(clip, rate, frames);
    let mut at: Vec<f64> = moved.0.iter().map(|p| p.0).collect();
    at.extend(quantized.0.iter().map(|p| moved.back(p.0).round()));
    at.retain(|x| (0.0..frames as f64).contains(x));
    at.sort_by(f64::total_cmp);
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(at.len());
    for from in at {
        let to = quantized.at(moved.at(from)).round().max(0.0);
        let pair = (from as u64, to as u64);
        if out.last().is_none_or(|l| pair.0 > l.0 && pair.1 > l.1) {
            out.push(pair);
        }
    }
    Some(out)
}

/// **Where each frame of the file is played**: a plan's own moves, then the
/// clip's quantize, then its stretch. [`warp_with`] and [`ClipMap`] for a host
/// that renders a piece of a take and not the whole of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    moved: Points,
    quantized: Points,
    stretch: f64,
}

impl Way {
    /// The way of `clip` over a decode of `frames` frames at `rate`, which
    /// `plan` is counted at too.
    #[must_use]
    pub fn new(clip: &ArrClip, plan: &Plan, rate: u32, frames: u64) -> Self {
        let stretch = if clip.stretch.is_finite() { clip.stretch.clamp(STRETCH_RATIO.0, STRETCH_RATIO.1) } else { 1.0 };
        Self { moved: moved(plan, frames), quantized: quantized(clip, rate, frames), stretch }
    }

    /// The clip's stretch, which is the same everywhere and comes last.
    #[must_use]
    pub fn stretch(&self) -> f64 {
        self.stretch
    }

    /// Where a frame of the file stands in the warp's render.
    #[must_use]
    pub fn at(&self, frame: f64) -> f64 {
        self.quantized.at(self.moved.at(frame))
    }

    /// **The same way for the frames `[from, to)` as a file of their own**:
    /// the plan's moves and the quantize, each as pairs counted from the
    /// piece's start, and empty where it moves nothing in the piece.
    #[must_use]
    pub fn between(&self, from: u64, to: u64) -> (Vec<(u64, u64)>, Vec<(u64, u64)>) {
        // The last frame and not one past it: a point there is past the file.
        let piece = |points: &Points, a: f64, b: f64| -> Vec<(u64, u64)> {
            let zero = points.at(a);
            let inside = points.0.iter().map(|p| p.0).filter(|x| *x > a && *x < b);
            let at = std::iter::once(a).chain(inside).chain((b > a).then_some(b));
            let pairs: Vec<_> = at.map(|x| ((x - a).round() as u64, (points.at(x) - zero).round().max(0.0) as u64)).collect();
            if pairs.iter().all(|p| p.0 == p.1) { Vec::new() } else { pairs }
        };
        let (a, b) = (from as f64, to.saturating_sub(1).max(from) as f64);
        (piece(&self.moved, a, b), piece(&self.quantized, self.moved.at(a), self.moved.at(b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tangent_melody::plan::TimeAnchor;

    const RATE: u32 = 48_000;
    const FRAMES: u64 = 480_000;

    fn clip() -> ArrClip {
        ArrClip { start_s: 3.0, offset_s: 0.5, len_s: 4.0, ..ArrClip::default() }
    }

    fn quantized_clip() -> ArrClip {
        ArrClip {
            warp: vec![(24_000, 26_000), (96_000, 90_000), (200_000, 210_000)],
            warp_rate: RATE,
            stretch: 1.25,
            ..clip()
        }
    }

    fn time_edit(pairs: &[(u64, u64)]) -> Plan {
        Plan { pitch: Vec::new(), anchors: pairs.iter().map(|&(src, dst)| TimeAnchor { src, dst }).collect() }
    }

    /// A plain clip plays its trim at its start, at the file's own speed.
    #[test]
    fn a_plain_clip_is_its_start_and_its_trim() {
        let m = ClipMap::new(&clip(), RATE, FRAMES);
        assert_eq!(m.heard_s(24_000.0), 3.0);
        assert_eq!(m.heard_s(72_000.0), 4.0);
        assert_eq!(m.src_frame(4.0), 72_000.0);
    }

    /// The trim is measured on what the clip plays, so the stretch is inside
    /// it: half a second into the stretched audio.
    #[test]
    fn a_stretched_clip_is_trimmed_in_heard_seconds() {
        let m = ClipMap::new(&ArrClip { stretch: 2.0, ..clip() }, RATE, FRAMES);
        assert_eq!(m.heard_s(12_000.0), 3.0);
        assert_eq!(m.heard_s(36_000.0), 4.0);
    }

    /// There and back is the same frame, before, between and after a warp's
    /// points, at the rate it was made and at another.
    #[test]
    fn the_way_back_is_the_way_there() {
        for rate in [RATE, 44_100, 96_000] {
            let frames = FRAMES * u64::from(rate) / u64::from(RATE);
            let m = ClipMap::new(&quantized_clip(), rate, frames);
            let mut last = f64::NEG_INFINITY;
            for i in 0..=1_000 {
                let f = frames as f64 * f64::from(i) / 1_000.0;
                let t = m.heard_s(f);
                assert!(t > last, "time ran back at frame {f} of {rate}");
                last = t;
                assert!((m.src_frame(t) - f).abs() < 1.0e-3, "frame {f} at {rate} came back as {}", m.src_frame(t));
            }
        }
    }

    /// The same clip is heard at the same second whatever rate it is decoded
    /// at: what an export at another rate rests on.
    #[test]
    fn a_warp_means_the_same_second_at_any_rate() {
        let a = ClipMap::new(&quantized_clip(), RATE, FRAMES);
        let b = ClipMap::new(&quantized_clip(), 96_000, FRAMES * 2);
        for f in [0.0, 24_000.0, 60_000.0, 96_000.0, 150_000.0, 300_000.0] {
            assert!((a.heard_s(f) - b.heard_s(f * 2.0)).abs() < 2.0 / 48_000.0, "frame {f}");
        }
    }

    /// A plan with no time edit leaves the clip's own map alone, so the render
    /// made of it before is still the one it asks for.
    #[test]
    fn no_time_edit_leaves_the_quantize_alone() {
        assert_eq!(warp_with(&quantized_clip(), &Plan::default(), RATE, FRAMES), None);
        assert_eq!(warp_with(&quantized_clip(), &time_edit(&[(10, 10), (900, 900)]), RATE, FRAMES), None);
    }

    /// The composed map is the note's move and then the quantize, everywhere,
    /// to the rounding of a frame at each end of a segment.
    #[test]
    fn a_time_edit_goes_under_the_quantize() {
        let moves = [(40_000, 40_000), (60_000, 66_000), (80_000, 86_000), (110_000, 110_000)];
        for clip in [clip(), quantized_clip()] {
            let plan = time_edit(&moves);
            let pairs = warp_with(&clip, &plan, RATE, FRAMES).expect("a time edit");
            assert!(pairs.windows(2).all(|w| w[1].0 > w[0].0 && w[1].1 > w[0].1), "{pairs:?}");
            let both = Points::new(pairs.iter().map(|&(a, b)| (a as f64, b as f64)), FRAMES as f64);
            let moved = Points::new(moves.iter().map(|&(a, b)| (a as f64, b as f64)), FRAMES as f64);
            let quant = quantized(&clip, RATE, FRAMES);
            for i in 0..=2_000 {
                let f = FRAMES as f64 * f64::from(i) / 2_000.0;
                let (is, want) = (both.at(f), quant.at(moved.at(f)));
                assert!((is - want).abs() <= 2.0, "frame {f}: {is}, not {want}");
            }
        }
    }

    /// Entries come back as they went in, and one with nothing in it is not
    /// written.
    #[test]
    fn an_empty_entry_is_no_entry() {
        let mut song = Arrangement::default();
        let mut d = MelodyDoc::default();
        d.tracks.insert(TrackId(4).to_string(), TrackMacros::default());
        set_doc(&mut song, &d);
        assert!(!song.extra.contains_key(KEY));
        d.tracks.insert(TrackId(4).to_string(), TrackMacros { correct: 0.5, ..TrackMacros::default() });
        set_doc(&mut song, &d);
        assert_eq!(macros(&doc(&song), TrackId(4)).correct, 0.5);
        assert_eq!(macros(&doc(&song), TrackId(5)), TrackMacros::default());
        set_doc(&mut song, &MelodyDoc::default());
        assert!(!song.extra.contains_key(KEY));

        let mut c = clip();
        set_edits(&mut c, None);
        assert!(c.extra.is_empty());
    }

    /// **A cut is kept, though it changes no sound**: the two halves are there
    /// after a save, and joined again there is nothing left to write.
    ///
    /// Revert check, performed: with untouched rows dropped on the way into
    /// the document, as they were, the clip had no entry after the cut.
    #[test]
    fn a_cut_note_is_still_cut_in_the_document() {
        use tangent_melody::synth::{sing, VoiceSpec};
        let a = sing(&VoiceSpec::new(RATE).notes(&[(6000.0, 0.6), (6200.0, 0.6)], 0.1)).1.to_analysis(RATE);
        for rate in [RATE, 44_100] {
            let mut e = ClipEdits::snapshot_from(&a).at_rate(rate);
            assert_eq!(kept(&e, &a), None, "notes as they were heard are an edit at {rate}");
            let mid = (e.notes[0].start + e.notes[0].end) / 2;
            assert!(e.slice(&a, 0, mid));
            let mut c = clip();
            set_edits(&mut c, kept(&e, &a));
            assert_eq!(edits(&c).map(|e| e.notes.len()), Some(3), "at {rate}");
            assert!(e.join(&a, 0));
            set_edits(&mut c, kept(&e, &a));
            assert!(c.extra.is_empty(), "joined again, it is still an edit at {rate}");
        }
    }

    /// **The look at an entry where it lies agrees with reading it**: with no
    /// entry, one without a TIME, one at zero, one with, and a newer build's.
    #[test]
    fn the_quick_look_for_a_timed_note_agrees_with_the_reading() {
        use tangent_melody::model::Macro;
        use tangent_melody::synth::{sing, VoiceSpec};
        let a = sing(&VoiceSpec::new(RATE).notes(&[(6000.0, 0.6), (6200.0, 0.6)], 0.1)).1.to_analysis(RATE);
        let read = |c: &ArrClip| {
            edits(c).is_some_and(|e| e.notes.iter().any(|r| r.ovr.and_then(|o| o.quantize).is_some_and(|q| q > 0.0)))
        };
        let mut c = clip();
        assert!(!has_timed_notes(&c) && !read(&c));
        for (which, p, want) in [(Macro::Center, 1.0, false), (Macro::Quantize, 0.0, false), (Macro::Quantize, 0.4, true)] {
            let mut e = ClipEdits::snapshot_from(&a);
            e.set_override(&[1], which, Some(p));
            set_edits(&mut c, Some(&e));
            assert_eq!((has_timed_notes(&c), read(&c)), (want, want), "{which:?} at {p}");
        }
        c.extra.get_mut(KEY).expect("an entry")["v"] = serde_json::json!(99);
        assert!(!has_timed_notes(&c) && !read(&c), "a newer build's entry counts");
    }

    /// Seated and in circuit, on an audio track: nothing else is reached.
    #[test]
    fn only_a_live_melody_on_a_track_reaches_its_clips() {
        use crate::desk_id::Rack;
        let on = |lane: usize, kind: ClipKind| ArrClip { lane, kind, ..ArrClip::default() };
        let song = Arrangement {
            clips: vec![on(0, ClipKind::Audio), on(1, ClipKind::Audio), on(1, ClipKind::Midi), on(2, ClipKind::Audio)],
            ..Arrangement::default()
        };
        let row = |lane: usize| Some(TrackId(lane as u32 + 10));
        let bay = |node| SeatBay::new(node, Rack::Chain(0), 0);
        let seated = |node| BTreeMap::from([(bay(node), UNIT.to_owned())]);
        let lanes = |plugins: &BTreeMap<SeatBay, String>, bypass: &BTreeSet<SeatBay>| -> Vec<usize> {
            reached(&song, plugins, bypass, row).iter().map(|(c, _)| c.lane).collect()
        };
        let one = Node::Track(TrackId(11));
        assert_eq!(lanes(&seated(one), &BTreeSet::new()), [1]);
        assert!(lanes(&seated(one), &BTreeSet::from([bay(one)])).is_empty(), "a bypassed one still reached");
        assert!(lanes(&seated(Node::Master), &BTreeSet::new()).is_empty(), "the master has no clips");
        assert!(lanes(&BTreeMap::new(), &BTreeSet::new()).is_empty());
    }

    /// A newer build's entry is played as nothing and left where it is.
    #[test]
    fn a_newer_builds_entry_is_left_alone() {
        let mut c = clip();
        c.extra.insert(KEY.to_owned(), serde_json::json!({"v": 99}));
        assert!(is_newer(c.extra.get(KEY), edits(&c).is_some()));
        let track = TrackMacros { correct: 1.0, ..TrackMacros::default() };
        let analysis = Analysis::empty(RATE, FRAMES, 0);
        let p = plan(&mut Drifts::default(), &c, &analysis, Some(&track), &TempoMap::default(), &MeterMap::default());
        assert!(p.is_identity());
    }

    /// **A piece of a take goes the way it goes in the take**: its own moves
    /// and its own quantize, one after the other, put every frame of it as far
    /// from its first as the whole clip's do, and [`warp_with`] says the same.
    ///
    /// Revert check, performed: with the quantize's points counted from the
    /// piece's place in the file, not from where the moves put it, a frame
    /// lands 31 frames off.
    #[test]
    fn a_piece_of_a_take_goes_the_way_it_goes_in_the_take() {
        let take = ArrClip {
            warp: vec![(0, 0), (24_000, 26_400), (60_000, 58_000), (96_000, 96_000)],
            warp_rate: RATE,
            stretch: 1.25,
            ..clip()
        };
        let anchor = |src, dst| TimeAnchor { src, dst };
        let plan = Plan { pitch: Vec::new(), anchors: vec![anchor(20_000, 20_000), anchor(30_000, 31_200), anchor(50_000, 51_200), anchor(70_000, 70_000)] };
        let way = Way::new(&take, &plan, RATE, 96_000);
        assert_eq!(way.stretch(), 1.25);
        let whole = Points::new(warp_with(&take, &plan, RATE, 96_000).expect("it moves").into_iter().map(|p| (p.0 as f64, p.1 as f64)), 96_000.0);
        let (from, to) = (27_000_u64, 66_000_u64);
        let (moves, warp) = way.between(from, to);
        assert!(!moves.is_empty() && !warp.is_empty());
        let points = |pairs: &[(u64, u64)]| Points(pairs.iter().map(|p| (p.0 as f64, p.1 as f64)).collect());
        let (moves, warp) = (points(&moves), points(&warp));
        for f in (from..to).step_by(777) {
            let here = warp.at(moves.at((f - from) as f64));
            let there = way.at(f as f64) - way.at(from as f64);
            assert!((here - there).abs() < 3.0, "frame {f}: {here} in the piece, {there} in the take");
            assert!((way.at(f as f64) - whole.at(f as f64)).abs() < 3.0, "frame {f} is not where the warp puts it");
        }
        let still = Way::new(&clip(), &Plan::default(), RATE, 96_000);
        assert_eq!(still.between(from, to), (Vec::new(), Vec::new()), "nothing moves, so there is nothing to render");
    }
}
