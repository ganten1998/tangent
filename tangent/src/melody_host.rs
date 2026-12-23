//! **Tangent Melody, in the host**: what the clips under a Melody play.
//!
//! The unit's own bay is a wire (`builtin_fx::MELODY_PATH`). What it changes
//! is the audio its track's clips are placed with, and that is made here, off
//! the audio thread, before the schedule is built. The stages of a clip are
//! `decode -> pitch -> time -> stretch`, and one function runs them all
//! (`desktop::stretched_clip_audio`): the live desk's renders are that
//! function's output, handed to a crew, so what an export makes and what was
//! heard cannot be two things.
//!
//! - [`Sung`] is one clip's edit, ready to render: the analysis it was
//!   composed on, its plan, and the spelling every render's key takes from
//!   them. A clip whose plan changes nothing has none, and plays the decoded
//!   `Arc` itself.
//! - [`Patches`] keeps what the renderer made, a region at a time, so moving
//!   one note renders that note; and in [`Paths`] how each stretch that became
//!   longer or shorter plays the take.
//! - [`Crew`] is the threads that listen and render. Its own, not the
//!   decoders': a decode in flight raises the cover and stands in line, and a
//!   note let go must do neither.
//! - [`MelodyHost`] is the desk's half: which decode has been listened to,
//!   what each clip was last asked for, what it plays meanwhile. The reload
//!   asks it per clip and it answers with the audio to place.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use serde_json::Value;
use tangent_melody::analysis::{self, Analysis, Options, Range};
use tangent_melody::model::{ClipEdits, TrackMacros, VibratoMode, EDITS_V};
use tangent_melody::plan::{self, Drifts, LinearMap, PitchRegion, Plan, TimeAnchor};
use tangent_melody::render::{self, time, Backend, Patch};
use tangent_record::background::{self, Class};
use tangent_record::decode::Clip;
use tangent_ui::arrangement::{ArrClip, Arrangement};
use tangent_ui::desk_id::{Node, TrackId};
use tangent_ui::melody::{self, Heard, Hearing};
use tangent_ui::tempo::{MeterMap, TempoMap};
use tangent_ui::app::TangentApp;

use crate::desktop::{stretch_key, stretched_clip_audio, warp_plan, Decoded, StretchKey};
use crate::transient::Transient;
use crate::warp::Anchor;

mod disk;
mod hold;
#[cfg(test)]
mod tests;

pub(crate) use hold::{HoldDesk, Seam};

/// Samples are interleaved stereo everywhere past the decoder.
const STEREO: usize = 2;

/// **The most the kept regions may hold**, in bytes of audio: about eleven
/// minutes of stereo at 48 kHz that notes were moved in, untouched stretches
/// costing nothing. Past it the region longest unused goes, and is rendered
/// again if somebody asks.
const PATCH_BYTES: usize = 256 * 1024 * 1024;

/// The most time paths kept ([`Paths`]): a kilobyte or two each, dozens of
/// turns of the dial on three minutes of notes.
const MOST_PATHS: usize = 20_000;

/// The word a voice's own time stage goes by among the warp's fits, in the
/// clip a render is made from and so in its key: this, and behind it what was
/// heard ([`Sung::voice_fit`]). No document holds it.
const VOICE_FIT: &str = "voice";

/// How long an edit has to stand still under a held button before it is
/// rendered: longer than two frames, so a hand in motion never is, and short
/// beside the render it starts.
const REST: Duration = Duration::from_millis(40);

/// How strong a rise counts as an attack a note may be split at: the middle
/// of the dial, never the quantize's own setting, because the analysis is
/// kept between sessions and may not depend on where a dial stood.
const ONSET_SENSITIVITY: f32 = 0.5;

// ── one clip's edit ───────────────────────────────────────────────────────

/// **What one decode was heard to hold**, for one range.
pub(crate) struct Listened {
    analysis: Arc<Analysis>,
    range: Range,
    /// Its notes' drifts, worked out where the listening was done: half a
    /// second for a long take, which a clip's first plan would otherwise pay
    /// on the frame.
    drifts: Drifts,
}

/// **One clip's edit, ready to render**: the only thing any road is handed.
///
/// Every road takes the same one, so a render it makes at the live rate is
/// the live render, and one at another rate ([`Plan::at_rate`]) moves the
/// notes that were heard instead of hearing its own.
#[derive(Clone)]
pub(crate) struct Sung {
    heard: Arc<Listened>,
    /// Counted at the analysis's own rate.
    plan: Plan,
    /// [`Plan::pitch_sig`], or `None` when the pitch half changes nothing.
    pitch: Option<u64>,
    /// The desk's own regions, of the decode the notes were heard in.
    patches: Arc<Patches>,
    /// Where the regions of any other decode are kept, if anywhere: see
    /// [`Songbook`].
    elsewhere: Option<Arc<Patches>>,
    /// The decode known to be the sound the notes were heard in. Any other is
    /// asked what it holds before a kept region is laid over it.
    of: Weak<Clip>,
    /// What the last decode that is not `of` was read to hold.
    read: Arc<Mutex<(Weak<Clip>, u64)>>,
    /// Raised when nobody wants this render any more.
    stop: Arc<AtomicBool>,
    /// Why the voice could not be moved, once a render has found out.
    failed: Arc<OnceLock<String>>,
}

impl Sung {
    /// `None` for a plan that changes nothing: the clip plays its decode.
    fn new(heard: &Arc<Listened>, plan: Plan, patches: &Arc<Patches>) -> Option<Self> {
        if plan.is_identity() {
            return None;
        }
        let pitch = (!plan.pitch_is_identity()).then(|| plan.pitch_sig());
        Some(Self {
            heard: Arc::clone(heard),
            plan,
            pitch,
            patches: Arc::clone(patches),
            elsewhere: None,
            of: Weak::new(),
            read: Arc::default(),
            stop: Arc::default(),
            failed: Arc::default(),
        })
    }

    /// The same edit under a stop of its own, for one render of `source`,
    /// which is the decode its notes were heard in.
    fn job(&self, source: &Arc<Clip>) -> Self {
        Self { of: Arc::downgrade(source), stop: Arc::default(), failed: Arc::default(), ..self.clone() }
    }

    /// The same edit for a render that reads the file for itself, whose
    /// regions are kept in `elsewhere` when they are not the desk's.
    fn page(&self, source: &Arc<Clip>, elsewhere: &Arc<Patches>) -> Self {
        Self { elsewhere: Some(Arc::clone(elsewhere)), ..self.job(source) }
    }

    /// Whether nobody wants this render any more: what it answers is then a
    /// voice with notes missing, and is thrown away.
    pub(crate) fn called_off(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn plan_at(&self, rate: u32) -> Cow<'_, Plan> {
        let from = self.heard.analysis.rate;
        if from == rate {
            Cow::Borrowed(&self.plan)
        } else {
            Cow::Owned(self.plan.at_rate(from, rate))
        }
    }

    /// **What the pitch half adds to a render's key**: everything that decides
    /// its bits. Empty when the pitch is as sung, so a clip whose notes only
    /// moved in time keeps the spelling every warp has.
    ///
    /// The time half needs no word here: the warp the key already spells out
    /// holds its map, and its fit names what was heard ([`Self::voice_fit`]).
    pub(crate) fn tag(&self, rate: u32) -> String {
        let Some(pitch) = self.pitch else {
            return String::new();
        };
        let a = &self.heard.analysis;
        format!(
            "melody:{}:{:?}:{:016x}:{:?}:{}:{pitch:016x}@{rate}",
            tangent_melody::ALGO,
            Backend::default(),
            a.content,
            self.heard.range,
            a.rate
        )
    }

    /// **What the time half adds to a render's key** besides its map: the
    /// listening. Where a voice is crossed over, and how far, is read off the
    /// melody, the levels and the notes that were heard, so the same moves on
    /// another range, or by another listener, are another render.
    fn voice_fit(&self) -> String {
        let a = &self.heard.analysis;
        format!("{VOICE_FIT}:{}:{:016x}:{:?}:{}", tangent_melody::ALGO, a.content, self.heard.range, a.rate)
    }

    /// **The clip as its warp stage reads it**: the plan's own moves under the
    /// clip's quantize, as one map, or the clip itself when nothing moved in
    /// time.
    ///
    /// The map is a warp's and the render is not: see [`Self::timed`]. A warp
    /// cuts the take at every anchor and butts the pieces together, which is
    /// right for a hit and is a click in a held vowel.
    pub(crate) fn clip<'a>(&self, clip: &'a ArrClip, rate: u32, frames: usize) -> Cow<'a, ArrClip> {
        match self.moved(clip, rate, frames) {
            Some(warp) if !past_the_ceiling(frames, &warp) => {
                Cow::Owned(ArrClip { warp, warp_rate: rate, warp_fit: self.voice_fit(), ..clip.clone() })
            }
            _ => Cow::Borrowed(clip),
        }
    }

    fn moved(&self, clip: &ArrClip, rate: u32, frames: usize) -> Option<Vec<(u64, u64)>> {
        if self.plan.anchors.is_empty() {
            return None;
        }
        melody::warp_with(clip, &self.plan_at(rate), rate, frames as u64)
    }

    /// Whether the time half is left out because it would make a clip longer
    /// than any clip can be.
    fn too_long(&self, clip: &ArrClip, rate: u32, frames: usize) -> bool {
        self.moved(clip, rate, frames).is_some_and(|warp| past_the_ceiling(frames, &warp))
    }

    /// The last render of this clip's chain, as the cache spells it. `None`
    /// when there is nothing to render after all.
    fn key(&self, clip: &ArrClip, path: &Path, rate: u32, frames: usize) -> Option<StretchKey> {
        let clip = self.clip(clip, rate, frames);
        let tag = self.tag(rate);
        stretch_key(&clip, path)
            .map(|(key, _)| key)
            .or_else(|| warp_plan(&clip, path, rate).map(|(key, ..)| key))
            .map(|key| tagged(key, &tag))
            .or_else(|| (!tag.is_empty()).then(|| pitch_key(path, tag)))
    }

    /// **The pitch stage**: the decode with its notes where they were put, or
    /// the decode itself when they are where they were sung (R1), or when the
    /// renderer failed: a clip is heard as it was recorded sooner than not
    /// at all.
    pub(crate) fn pitched(&self, decoded: Arc<Clip>, path: &Path, renders: &mut HashMap<StretchKey, Arc<Clip>>) -> Arc<Clip> {
        if self.pitch.is_none() {
            return decoded;
        }
        let key = pitch_key(path, self.tag(decoded.rate));
        if let Some(made) = renders.get(&key) {
            return Arc::clone(made);
        }
        let Some(samples) = self.render(&decoded) else {
            return decoded;
        };
        let made = Arc::new(Clip { samples, rate: decoded.rate, source: decoded.source.clone() });
        renders.insert(key, Arc::clone(&made));
        made
    }

    fn analysis_at(&self, decoded: &Clip) -> Cow<'_, Analysis> {
        let (heard, frames) = (&self.heard.analysis, decoded.frames() as u64);
        if heard.fits(decoded.rate, frames) {
            Cow::Borrowed(&**heard)
        } else {
            Cow::Owned(heard.at_rate(decoded.rate, frames))
        }
    }

    /// What a decode holds, and where the regions made of it are kept.
    fn store(&self, decoded: &Arc<Clip>) -> (u64, Option<&Arc<Patches>>) {
        let heard = &self.heard.analysis;
        let content = if same(&self.of, decoded) {
            heard.content
        } else {
            let mut read = locked(&self.read);
            if !same(&read.0, decoded) {
                *read = (Arc::downgrade(decoded), analysis::content_hash(&decoded.samples, STEREO));
            }
            read.1
        };
        let desks = decoded.rate == heard.rate && content == heard.content;
        (content, if desks { Some(&self.patches) } else { self.elsewhere.as_ref() })
    }

    /// **The time stage**: `voice`, which is `decoded` as the pitch stage left
    /// it, with its notes moved to where `clip`'s map says. `clip` is
    /// [`Self::clip`]'s, and `None` answers for one that is not: a clip whose
    /// notes stay where they were sung keeps its own quantize and its own warp.
    ///
    /// `render::time`, to the bit, from the paths already kept and the ones
    /// worked out now, shared out over a few threads. A path is a few numbers,
    /// so all of a take's are kept, and one moved note costs its own two or
    /// three and the copying of the rest.
    pub(crate) fn timed(
        &self,
        clip: &ArrClip,
        decoded: &Arc<Clip>,
        voice: &Arc<Clip>,
        path: &Path,
        renders: &mut HashMap<StretchKey, Arc<Clip>>,
    ) -> Option<Arc<Clip>> {
        if !clip.warp_fit.starts_with(VOICE_FIT) {
            return None;
        }
        let rate = voice.rate;
        let (key, anchors, ..) = warp_plan(clip, path, rate)?;
        let key = tagged(key, &self.tag(rate));
        if let Some(made) = renders.get(&key) {
            return Some(Arc::clone(made));
        }
        let anchors: Vec<TimeAnchor> =
            anchors.iter().map(|a| TimeAnchor { src: a.from as u64, dst: a.to as u64 }).collect();
        let (analysis, plan) = (self.analysis_at(decoded), self.plan_at(rate));
        // A voice the pitch stage gave up on is at the pitch it was sung at.
        let pitch: &[PitchRegion] = if Arc::ptr_eq(decoded, voice) { &[] } else { &plan.pitch };
        let (content, patches) = self.store(decoded);
        let layout = time::Layout::new(&anchors, voice.frames(), &analysis);
        let mut samples = vec![0.0f32; layout.frames * STEREO];
        // Every copy and every move has a part of the render to itself.
        let mut parts: Vec<(Part<'_>, &mut [f32])> = Vec::with_capacity(layout.blocks.len() + layout.moves.len());
        let mut spans: Vec<(std::ops::Range<usize>, Part<'_>)> = layout.blocks.iter().map(|b| (b.dst..b.dst + b.len, Part::Block(b))).collect();
        spans.extend(layout.moves.iter().map(|m| (m.dst(), Part::Move(m))));
        spans.sort_by_key(|(at, _)| at.start);
        let (mut rest, mut at) = (&mut samples[..], 0);
        for (span, part) in spans {
            let (_, from) = std::mem::take(&mut rest).split_at_mut((span.start - at) * STEREO);
            let (here, after) = from.split_at_mut(span.len() * STEREO);
            parts.push((part, here));
            (rest, at) = (after, span.end);
        }
        let hands = parts.len().min(hands());
        let parts = Mutex::new(parts.into_iter());
        let work = || loop {
            let next = locked(&parts).next();
            let Some((part, out)) = next.filter(|_| !self.called_off()) else {
                return;
            };
            let m = match part {
                Part::Block(b) => {
                    b.lay(&voice.samples, STEREO, out);
                    continue;
                }
                Part::Move(m) => m,
            };
            let key = PatchKey {
                content,
                heard: self.heard.analysis.content,
                heard_at: self.heard.analysis.rate,
                rate,
                range: self.heard.range,
                region: m.key(rate, pitch, Backend::default()),
            };
            let walked = patches.and_then(|p| p.paths.get(&key)).unwrap_or_else(|| {
                let made = Arc::new(m.path(&voice.samples, STEREO, &analysis, pitch));
                if let Some(p) = patches {
                    p.paths.put(key, Arc::clone(&made));
                }
                made
            });
            walked.lay(&voice.samples, STEREO, out);
        };
        std::thread::scope(|s| {
            for _ in 1..hands {
                background::beside(s, work);
            }
            work();
        });
        let made = Arc::new(Clip { samples, rate, source: voice.source.clone() });
        renders.insert(key, Arc::clone(&made));
        Some(made)
    }

    /// `render::render`, to the bit, from the regions already kept and the
    /// ones made now, the missing ones shared out over a few threads.
    ///
    /// **A region is kept under the samples it was made of.** An export reads
    /// the file again, and the file may have been written over since the desk
    /// did: a region looked up under what was LISTENED to laid the old
    /// recording's notes over the new file, and one rendered from the new
    /// file was then played by the desk. Only the desk's own decode, or one
    /// that holds the same samples, meets the desk's regions.
    fn render(&self, decoded: &Arc<Clip>) -> Option<Vec<f32>> {
        let rate = decoded.rate;
        let heard = &self.heard.analysis;
        let analysis = self.analysis_at(decoded);
        let plan = self.plan_at(rate);
        let backend = Backend::default();
        let (content, patches) = self.store(decoded);
        let mut out = decoded.samples.clone();
        let mut owed: Vec<(PatchKey, &PitchRegion)> = Vec::new();
        for region in &plan.pitch {
            let key = PatchKey {
                content,
                heard: heard.content,
                heard_at: heard.rate,
                rate,
                range: self.heard.range,
                region: render::region_key(region, backend),
            };
            match patches.and_then(|p| p.get(&key)) {
                Some(made) => made.iter().for_each(|p| p.lay(&mut out, STEREO)),
                None => owed.push((key, region)),
            }
        }
        let (next, out) = (AtomicUsize::new(0), Mutex::new(out));
        let work = || {
            let mut renderer = render::Renderer::new(rate);
            while let Some((key, region)) = owed.get(next.fetch_add(1, Ordering::Relaxed)) {
                if self.called_off() || self.failed.get().is_some() {
                    return;
                }
                let made = catch_unwind(AssertUnwindSafe(|| {
                    renderer.region(&decoded.samples, STEREO, &analysis, region, backend)
                }));
                let Ok(made) = made else {
                    let _ = self.failed.set("this voice could not be moved, so it plays as it was recorded".to_owned());
                    return;
                };
                {
                    let mut out = locked(&out);
                    made.iter().for_each(|p| p.lay(&mut out, STEREO));
                }
                if let Some(patches) = patches {
                    patches.put(*key, Arc::new(made));
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 1..owed.len().min(hands()) {
                background::beside(s, work);
            }
            if !owed.is_empty() {
                work();
            }
        });
        let out = out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.failed.get().is_none().then_some(out)
    }
}

/// One part of a time render: a copy, or a move.
enum Part<'a> {
    Block(&'a time::Block),
    Move(&'a time::Move),
}

/// How many threads one render may spread over: half the machine and four at
/// most, so a chorus tuned at once does not take the desk's other work with it.
fn hands() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
}

/// A lock whose holder panicked still holds what it guards: everything kept
/// behind one here is replaced whole.
fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn past_the_ceiling(frames: usize, warp: &[(u64, u64)]) -> bool {
    let end = warp.last().map_or(0, |&(from, to)| to.saturating_add((frames as u64).saturating_sub(from)));
    end > tangent_record::decode::MAX_FRAMES as u64 && end > frames as u64
}

/// The key of the pitch stage's own render. The count no warp and no stretch
/// has: a warp's is its anchors and a stretch's its ratio in millionths.
fn pitch_key(path: &Path, tag: String) -> StretchKey {
    (path.to_path_buf(), -1, tag)
}

/// **A render's key, with what Melody did to its input in it.** An empty tag
/// is no Melody, and gives the key back byte for byte.
pub(crate) fn tagged(mut key: StretchKey, tag: &str) -> StretchKey {
    if !tag.is_empty() {
        key.2.push('|');
        key.2.push_str(tag);
    }
    key
}

/// The render that finishes `clip`'s chain, if `renders` holds it already.
pub(crate) fn finished(
    sung: Option<&Sung>,
    clip: &ArrClip,
    decoded: &Clip,
    path: &Path,
    renders: &HashMap<StretchKey, Arc<Clip>>,
) -> Option<Arc<Clip>> {
    let key = sung?.key(clip, path, decoded.rate, decoded.frames())?;
    renders.get(&key).cloned()
}

/// **What an export, a glue or a measure plays the clips with**: the edit of
/// every clip that has one. A clip that is not in it plays as recorded.
///
/// The regions of a decode that is not the desk's (another rate, or a file
/// written over since) are kept with the book and go with it: in the desk's
/// store they pushed out the regions the next edit needs, for audio the desk
/// never plays.
#[derive(Clone, Default)]
pub struct Songbook(HashMap<u64, Arc<Sung>>);

impl Songbook {
    pub(crate) fn of(&self, clip: u64) -> Option<&Sung> {
        self.0.get(&clip).map(|s| &**s)
    }
}

/// **The entry of a clip welded from these**: baked when any of them was
/// rendered with an edit, or had been baked already, and none when the file is
/// the voice as it was recorded.
pub(crate) fn baked(from: &[&ArrClip], book: &Songbook, rate: u32) -> Option<ClipEdits> {
    from.iter().any(|c| book.of(c.id).is_some() || melody::edits(c).is_some_and(|e| e.baked)).then(|| ClipEdits {
        v: EDITS_V,
        rate,
        algo: tangent_melody::ALGO,
        notes: Vec::new(),
        baked: true,
    })
}

// ── the regions ───────────────────────────────────────────────────────────

/// Everything a region's audio depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PatchKey {
    /// The samples it was rendered from.
    content: u64,
    /// The samples its analysis was made of: the same ones, except where a
    /// file was decoded again for an export.
    heard: u64,
    /// The rate the analysis was made at: at another one its marks are
    /// rescaled, and the same region is other bits.
    heard_at: u32,
    rate: u32,
    range: Range,
    region: u64,
}

/// **The rendered regions, kept in a fixed number of bytes** ([`PATCH_BYTES`]).
struct Patches {
    most: usize,
    kept: Mutex<Kept>,
    paths: Paths,
    /// How many regions have been rendered, not found.
    #[cfg(test)]
    made: AtomicUsize,
}

#[derive(Default)]
struct Kept {
    bytes: usize,
    clock: u64,
    regions: HashMap<PatchKey, (u64, Arc<Vec<Patch>>)>,
}

impl Default for Patches {
    fn default() -> Self {
        Self::with_room(PATCH_BYTES)
    }
}

impl Patches {
    fn with_room(most: usize) -> Self {
        Self {
            most,
            kept: Mutex::default(),
            paths: Paths::default(),
            #[cfg(test)]
            made: AtomicUsize::new(0),
        }
    }

    /// What one entry costs. An empty one (a region the renderer had nothing
    /// to say about) still costs its row.
    fn size(made: &[Patch]) -> usize {
        size_of::<(PatchKey, u64, Arc<Vec<Patch>>)>()
            + made.iter().map(|p| size_of::<Patch>() + size_of_val(&p.samples[..])).sum::<usize>()
    }

    fn get(&self, key: &PatchKey) -> Option<Arc<Vec<Patch>>> {
        let mut kept = locked(&self.kept);
        kept.clock += 1;
        let now = kept.clock;
        let (used, made) = kept.regions.get_mut(key)?;
        *used = now;
        Some(Arc::clone(made))
    }

    fn put(&self, key: PatchKey, made: Arc<Vec<Patch>>) {
        #[cfg(test)]
        self.made.fetch_add(1, Ordering::Relaxed);
        let size = Self::size(&made);
        if size > self.most {
            return;
        }
        let mut kept = locked(&self.kept);
        kept.clock += 1;
        let now = kept.clock;
        if let Some((_, was)) = kept.regions.insert(key, (now, made)) {
            kept.bytes -= Self::size(&was);
        }
        kept.bytes += size;
        while kept.bytes > self.most {
            let Some(oldest) = kept.regions.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| *k) else {
                break;
            };
            if let Some((_, was)) = kept.regions.remove(&oldest) {
                kept.bytes -= Self::size(&was);
            }
        }
    }
}

/// **How the moves of a time stage play the take**, kept beside the regions of
/// the same sound and under the same key, `region` being [`time::Move::key`].
/// At most [`MOST_PATHS`]: past it the half longest unused goes.
#[derive(Default)]
struct Paths {
    kept: Mutex<(u64, HashMap<PatchKey, (u64, Arc<time::Path>)>)>,
    /// How many have been worked out, not found.
    #[cfg(test)]
    made: AtomicUsize,
}

impl Paths {
    fn get(&self, key: &PatchKey) -> Option<Arc<time::Path>> {
        let (clock, paths) = &mut *locked(&self.kept);
        *clock += 1;
        let (used, path) = paths.get_mut(key)?;
        *used = *clock;
        Some(Arc::clone(path))
    }

    fn put(&self, key: PatchKey, path: Arc<time::Path>) {
        #[cfg(test)]
        self.made.fetch_add(1, Ordering::Relaxed);
        let (clock, paths) = &mut *locked(&self.kept);
        *clock += 1;
        paths.insert(key, (*clock, path));
        if paths.len() > MOST_PATHS {
            let mut used: Vec<u64> = paths.values().map(|(used, _)| *used).collect();
            let half = used.len() / 2;
            let (_, middle, _) = used.select_nth_unstable(half);
            let middle = *middle;
            paths.retain(|_, (used, _)| *used >= middle);
        }
    }
}

// ── listening ─────────────────────────────────────────────────────────────

/// **Listen to one decode**: the analysis kept for it on disk when there is
/// one, a fresh one with the detector's own attacks otherwise, and its notes'
/// drifts either way. `None` once nobody has it `wanted`, which is asked
/// between the steps and for every second of audio, so a listening called off
/// does not hold its decode, or the ones behind it, for the rest of a take.
fn listen(
    source: &Clip,
    range: Range,
    known: Option<&Arc<Listened>>,
    shelf: Option<&disk::Shelf>,
    wanted: &dyn Fn() -> bool,
) -> Option<Arc<Listened>> {
    let go_on = || wanted().then_some(());
    go_on()?;
    let content = analysis::content_hash(&source.samples, STEREO);
    let frames = source.frames() as u64;
    // The same sound decoded again (a device changed and changed back, a file
    // touched and not altered) has been listened to.
    if let Some(known) = known.filter(|k| k.range == range && k.analysis.content == content && k.analysis.fits(source.rate, frames)) {
        return Some(Arc::clone(known));
    }
    go_on()?;
    // Found before the shelf is asked, because they are part of the name: the
    // notes are split at them, and the detector that finds them is not the
    // crate whose version the name carries.
    let attacks = crate::transient::analyse(source).map_or(Vec::new(), |a| crate::transient::pick(&a, ONSET_SENSITIVITY));
    let name = disk::Name { content, rate: source.rate, range, onsets: fold(attacks.iter().map(|t| t.at as u64)) };
    let analysis = match shelf.and_then(|s| s.read(name, frames)) {
        Some(kept) => kept,
        None => {
            let options = Options { range, ..Options::default() };
            let mut heard = analysis::Streaming::new(STEREO, source.rate, options);
            for second in source.samples.chunks(source.rate.max(1) as usize * STEREO) {
                go_on()?;
                heard.push(second);
            }
            let onsets: Vec<f64> = attacks.iter().map(|t| t.at as f64 / f64::from(source.rate)).collect();
            let made = heard.finish(&onsets);
            if let Some(shelf) = shelf {
                shelf.write(name, &made);
            }
            made
        }
    };
    go_on()?;
    let mut drifts = Drifts::default();
    learn(&mut drifts, &analysis, None);
    Some(Arc::new(Listened { analysis: Arc::new(analysis), range, drifts }))
}

/// FNV-1a over whole words: what tells one list of numbers from another.
fn fold(words: impl Iterator<Item = u64>) -> u64 {
    words.fold(0xcbf2_9ce4_8422_2325, |h, w| (h ^ w).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Work out the drifts a correction of `edits` needs, or of the notes as they
/// were detected.
fn learn(drifts: &mut Drifts, analysis: &Analysis, edits: Option<&ClipEdits>) {
    let all = TrackMacros { correct: 1.0, vibrato: VibratoMode::Keep, ..TrackMacros::default() };
    let still = LinearMap { start_s: 0.0, offset_frames: 0.0, rate: analysis.rate, speed: 1.0 };
    let _ = plan::compose_with(drifts, analysis, edits, Some(&all), &still, &|t| t);
}

// ── the crew ──────────────────────────────────────────────────────────────

/// A decode and what it is listened to for.
type EarKey = (PathBuf, Range);

enum Job {
    Listen {
        ear: EarKey,
        source: Arc<Clip>,
        known: Option<Arc<Listened>>,
        shelf: Option<disk::Shelf>,
        /// The clips that ask for this very listening and carry edits, whose
        /// notes are not all where it finds them: their drifts are worked out
        /// here too.
        edited: Vec<(u64, ClipEdits)>,
        /// Raised when nobody waits for it any more: see [`Asking`].
        stop: Arc<AtomicBool>,
    },
    Render {
        key: StretchKey,
        clip: ArrClip,
        path: PathBuf,
        source: Arc<Clip>,
        sung: Sung,
    },
}

enum Done {
    Listened {
        ear: EarKey,
        sound: Sound,
        heard: Result<Arc<Listened>, String>,
        learned: HashMap<u64, Drifts>,
    },
    Rendered {
        key: StretchKey,
        /// `None` for a render nobody wanted by the time it was done.
        audio: Option<Decoded>,
        failed: Option<String>,
    },
}

impl Job {
    /// Whether nobody waits for its answer any more.
    fn called_off(&self) -> bool {
        match self {
            Job::Listen { stop, .. } => stop.load(Ordering::Relaxed),
            Job::Render { sung, .. } => sung.called_off(),
        }
    }
}

/// Do one job. Never panics out: a file that cannot be listened to or a chain
/// that cannot be rendered is an answer the desk has to hear. A listening
/// called off has none: nobody is counting on it. A render always answers,
/// because the desk will not ask for it again before it has.
fn work(job: Job) -> Option<Done> {
    match job {
        Job::Listen { ear, source, known, shelf, edited, stop } => {
            let made = catch_unwind(AssertUnwindSafe(|| {
                let heard = listen(&source, ear.1, known.as_ref(), shelf.as_ref(), &|| !stop.load(Ordering::Relaxed))?;
                let learned = edited
                    .into_iter()
                    .map(|(clip, edits)| {
                        let mut d = heard.drifts.clone();
                        learn(&mut d, &heard.analysis, Some(&edits));
                        (clip, d)
                    })
                    .collect();
                Some((heard, learned))
            }));
            let (heard, learned) = match made {
                Ok(Some((heard, learned))) => (Ok(heard), learned),
                Ok(None) => return None,
                Err(_) => (Err("this file could not be listened to, so its notes cannot be moved".to_owned()), HashMap::new()),
            };
            Some(Done::Listened { ear, sound: Sound::of(&source), heard, learned })
        }
        Job::Render { key, clip, path, source, sung } => {
            let made = catch_unwind(AssertUnwindSafe(|| {
                let audio = stretched_clip_audio(&clip, source, &path, &mut HashMap::new(), Some(&sung));
                // Asked after the chain and never before: a stop raised while
                // it ran has left notes out of it.
                (!sung.called_off()).then(|| Decoded::around(audio))
            }));
            let failed = sung.failed.get().cloned();
            Some(match made {
                Ok(audio) => Done::Rendered { key, audio, failed },
                Err(_) => Done::Rendered {
                    key,
                    audio: None,
                    failed: Some("this clip could not be rendered, so it plays as it was recorded".to_owned()),
                },
            })
        }
    }
}

/// **The threads that listen and render**, hired by the first job and let go
/// when the desk goes. One of them never listens, so a note let go while a
/// folder of takes is being heard waits for nobody.
///
/// All of it is work somebody waits for, a project's first listening as much
/// as the note just let go: until it is done the notes are not on the screen
/// and the clip plays as it was recorded.
struct Crew {
    board: Arc<Board>,
    hired: usize,
}

impl Default for Crew {
    /// Nobody is hired yet. The window's own thread is a helper like these, in
    /// a crate that may not know how a thread says so, and it is told here:
    /// a desk has its crew before it has a window, and a listening can reach
    /// that window without the crew (`MelodyHost::hear_now`).
    fn default() -> Self {
        let _ = tangent_ui::melody_panel::QUIETLY.set(|| {
            background::set_class(Class::Utility);
        });
        Self { board: Arc::default(), hired: 0 }
    }
}

#[derive(Default)]
struct Board {
    jobs: Mutex<Jobs>,
    bell: Condvar,
    done: Mutex<Vec<Done>>,
    /// Rung for every answer: see [`Crew::answer`].
    posted: Condvar,
    /// What each worker was, by its own account, when it took a job up, and
    /// whether that was a listening.
    #[cfg(test)]
    was: Mutex<Vec<(bool, Option<Class>)>>,
}

#[derive(Default)]
struct Jobs {
    /// Renders somebody is waiting to hear come before every listening, and
    /// before the renders a project opening asked for.
    renders: VecDeque<Job>,
    listens: VecDeque<Job>,
    over: bool,
}

impl Crew {
    fn workers() -> usize {
        std::thread::available_parallelism().map_or(2, |n| (n.get() / 3).clamp(2, 3))
    }

    fn hire(&mut self, wake: &egui::Context) {
        for n in self.hired..Self::workers() {
            let (board, wake) = (Arc::clone(&self.board), wake.clone());
            let hired = background::spawn(format!("melody-{n}"), Class::UserInitiated, move || {
                while let Some(job) = board.next(n > 0) {
                    #[cfg(test)]
                    locked(&board.was).push((matches!(job, Job::Listen { .. }), background::own_class()));
                    if let Some(done) = work(job) {
                        board.post(done);
                        wake.request_repaint();
                    }
                }
            });
            if hired.is_err() {
                break;
            }
            self.hired = n + 1;
        }
    }

    /// Hand a job over; `now` puts a render at the head of the line. With no
    /// thread to be had it is done here: late, and still done.
    fn hand(&mut self, job: Job, now: bool, wake: &egui::Context) {
        self.hire(wake);
        let listening = matches!(job, Job::Listen { .. });
        // One thread is the one that never listens.
        if self.hired == 0 || (listening && self.hired < 2) {
            if let Some(done) = work(job) {
                self.board.post(done);
                wake.request_repaint();
            }
            return;
        }
        let mut jobs = locked(&self.board.jobs);
        match (listening, now) {
            (true, _) => jobs.listens.push_back(job),
            (false, true) => jobs.renders.push_front(job),
            (false, false) => jobs.renders.push_back(job),
        }
        drop(jobs);
        self.board.bell.notify_all();
    }

    fn landed(&self) -> Vec<Done> {
        std::mem::take(&mut *locked(&self.board.done))
    }

    /// **Take what was called off out of the line**, with the decodes it
    /// holds, and say which renders will now never answer.
    fn withdraw(&self) -> Vec<StretchKey> {
        let mut jobs = locked(&self.board.jobs);
        jobs.listens.retain(|job| !job.called_off());
        let mut gone = Vec::new();
        jobs.renders.retain(|job| {
            let off = job.called_off();
            if let (true, Job::Render { key, .. }) = (off, job) {
                gone.push(key.clone());
            }
            !off
        });
        gone
    }

    /// A listening of `source` that is still in line, taken out of it to be
    /// done by whoever is asking.
    fn take_back(&self, ear: &EarKey, source: &Arc<Clip>) -> Option<Job> {
        let mut jobs = locked(&self.board.jobs);
        let at = jobs.listens.iter().position(|job| {
            matches!(job, Job::Listen { ear: e, source: s, .. } if e == ear && Arc::ptr_eq(s, source)) && !job.called_off()
        })?;
        jobs.listens.remove(at)
    }

    /// **Wait for a listening somebody has begun**, and take its answer off
    /// the board. Only for one that is asked for and not called off: those
    /// always answer, a file that cannot be listened to included.
    fn answer(&self, ear: &EarKey, source: &Arc<Clip>) -> Done {
        let mut done = locked(&self.board.done);
        loop {
            let here = |d: &Done| matches!(d, Done::Listened { ear: e, sound, .. } if e == ear && same(&sound.decode, source));
            if let Some(at) = done.iter().position(here) {
                return done.remove(at);
            }
            done = self.board.posted.wait(done).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        locked(&self.board.jobs).over = true;
        self.board.bell.notify_all();
    }
}

impl Board {
    fn post(&self, done: Done) {
        locked(&self.done).push(done);
        self.posted.notify_all();
    }

    fn next(&self, listens: bool) -> Option<Job> {
        let mut jobs = locked(&self.jobs);
        loop {
            if jobs.over {
                return None;
            }
            let job = match jobs.renders.pop_front() {
                Some(job) => Some(job),
                None if listens => jobs.listens.pop_front(),
                None => None,
            };
            if job.is_some() {
                return job;
            }
            jobs = self.bell.wait(jobs).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

// ── the desk's half ───────────────────────────────────────────────────────

/// **A decode, and enough of it to know it again.** A device that reopens
/// decodes every file anew: another `Arc` with the same samples in it, which
/// may stand in for the old one while the crew reads all of it to be sure.
#[derive(Clone, Default)]
struct Sound {
    decode: Weak<Clip>,
    print: Print,
}

/// A decode's rate, its length and a few hundred of its samples, spread over
/// the whole of it and over both channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Print {
    rate: u32,
    frames: usize,
    probe: u64,
}

impl Print {
    fn of(clip: &Clip) -> Self {
        // An odd step reads the left channel and the right in turn.
        let step = (clip.samples.len() / 512) | 1;
        let probe = fold(clip.samples.iter().step_by(step).map(|v| u64::from(v.to_bits())));
        Self { rate: clip.rate, frames: clip.frames(), probe }
    }
}

/// The prints one pass has taken, by decode: asked of every clip cut from a
/// file, and only while the file has just been decoded again.
#[derive(Default)]
struct Prints(HashMap<*const Clip, Print>);

impl Sound {
    fn of(clip: &Arc<Clip>) -> Self {
        Self { decode: Arc::downgrade(clip), print: Print::of(clip) }
    }

    /// Whether this is that decode, or by every sign the same sound decoded
    /// again. Good enough to play for the moment it takes to be sure, and
    /// never to render from.
    fn like(&self, clip: &Arc<Clip>, taken: &mut Prints) -> bool {
        same(&self.decode, clip) || self.print == *taken.0.entry(Arc::as_ptr(clip)).or_insert_with(|| Print::of(clip))
    }
}

/// **A listening somebody waits for.** Dropped, and so replaced by one of
/// another decode, it calls the work off: there is no road that forgets a
/// listening and leaves the crew doing it.
struct Asking {
    source: Weak<Clip>,
    stop: Arc<AtomicBool>,
}

impl Asking {
    fn of(source: &Arc<Clip>) -> Self {
        Self { source: Arc::downgrade(source), stop: Arc::default() }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// One decode's listening.
#[derive(Default)]
struct Ear {
    /// The decode `heard` or `refused` is about.
    sound: Sound,
    heard: Option<Arc<Listened>>,
    refused: Option<String>,
    /// The drifts of the clips whose edits were read with it, until each one
    /// is planned on it: see [`MelodyHost::sing`].
    learned: HashMap<u64, Drifts>,
    /// The decode the crew is listening to now.
    asked: Option<Asking>,
}

/// Whether two handles are one decode. A dead one is nobody's.
fn same(a: &Weak<Clip>, b: &Arc<Clip>) -> bool {
    a.upgrade().is_some_and(|a| Arc::ptr_eq(&a, b))
}

/// Everything a clip's plan is composed from, to know when it has to be
/// composed again.
struct Asked {
    entry: Option<Value>,
    macros: TrackMacros,
    place: [u64; 3],
    warp: Vec<(u64, u64)>,
    warp_rate: u32,
    /// Which tempo and meter: see [`MelodyHost::beat`].
    beat: u64,
}

impl Asked {
    fn place(clip: &ArrClip) -> [u64; 3] {
        [clip.start_s.to_bits(), clip.offset_s.to_bits(), clip.stretch.to_bits()]
    }

    fn of(clip: &ArrClip, macros: &TrackMacros, beat: u64) -> Self {
        Self {
            entry: clip.extra.get(melody::KEY).cloned(),
            macros: macros.clone(),
            place: Self::place(clip),
            warp: clip.warp.clone(),
            warp_rate: clip.warp_rate,
            beat,
        }
    }

    /// Compared in place: a reload asks this of every clip, and a take's
    /// entry is a few hundred rows.
    fn is(&self, clip: &ArrClip, macros: &TrackMacros, beat: u64) -> bool {
        self.beat == beat
            && self.place == Self::place(clip)
            && self.warp_rate == clip.warp_rate
            && self.macros == *macros
            && self.warp == clip.warp
            && self.entry.as_ref() == clip.extra.get(melody::KEY)
    }
}

/// What a clip's audio is, before Melody: another file, another stretch or
/// another quantize puts its seconds somewhere else, and a render made under
/// the old ones may not stand in for the new.
#[derive(Clone)]
struct Basis {
    path: PathBuf,
    sound: Sound,
    stretch: u64,
    mode: String,
    warp: Vec<(u64, u64)>,
    warp_rate: u32,
    fit: String,
}

impl Basis {
    fn of(clip: &ArrClip, path: &Path, sound: Sound) -> Self {
        Self {
            path: path.to_path_buf(),
            sound,
            stretch: clip.stretch.to_bits(),
            mode: clip.stretch_mode.clone(),
            warp: clip.warp.clone(),
            warp_rate: clip.warp_rate,
            fit: clip.warp_fit.clone(),
        }
    }

    fn is(&self, clip: &ArrClip, path: &Path, source: &Arc<Clip>, taken: &mut Prints) -> bool {
        self.path == path
            && self.stretch == clip.stretch.to_bits()
            && self.mode == clip.stretch_mode
            && self.warp == clip.warp
            && self.warp_rate == clip.warp_rate
            && self.fit == clip.warp_fit
            && self.sound.like(source, taken)
    }
}

/// The render a clip was last heard with.
struct Last {
    key: StretchKey,
    /// The samples it was made from, which not every key spells out.
    content: u64,
    audio: Decoded,
    basis: Basis,
}

/// One clip under a Melody.
#[derive(Default)]
struct Singer {
    /// The listening its plan is composed on.
    heard: Option<Arc<Listened>>,
    /// The file it was heard in, as the document spells it.
    file: String,
    drifts: Drifts,
    asked: Option<Asked>,
    sung: Option<Arc<Sung>>,
    /// The render it wanted at the last look and since when, `None` before
    /// the first look. The inner `None` is a clip that wanted nothing.
    wanted: Option<(Option<StretchKey>, Instant)>,
    last: Option<Last>,
}

/// What the desk's Melodies are set to, compared once a frame.
#[derive(Default)]
struct Room {
    seats: Vec<(TrackId, bool)>,
    settings: Option<Value>,
    /// Which tempo and meter: see [`MelodyHost::beat`].
    beat: u64,
}

/// **The desk's half**: see the module header.
#[derive(Default)]
pub(crate) struct MelodyHost {
    crew: Crew,
    patches: Arc<Patches>,
    ears: HashMap<EarKey, Ear>,
    singers: HashMap<u64, Singer>,
    room: Room,
    /// The song's tempo and meter, as the plans were last made on them.
    maps: (TempoMap, MeterMap),
    /// Moves whenever `maps` does. The tick compares it with the one its room
    /// was furnished at, so a change seen first by an export is still news to
    /// the desk.
    beat: u64,
    /// Renders handed out and not back, and the stop each one runs under.
    pending: HashMap<StretchKey, Arc<AtomicBool>>,
    /// The renders that failed, under the audio that plays instead.
    failed: HashMap<StretchKey, String>,
    /// What the last reload wanted: a render landing for anything else is
    /// already history.
    wanted: HashSet<StretchKey>,
    /// When to look again at an edit that was still moving.
    look: Option<Instant>,
    /// Whether an answer was taken in by somebody else than the tick, which
    /// has yet to ask for the clips it is about.
    news: bool,
    /// Whether some clip plays something else than it was asked to.
    owes: bool,
    /// The clips that do, those on a frozen lane included.
    owing: HashSet<u64>,
    /// The clips a Melody acted on at the last reload: seated, not bypassed.
    acting: HashSet<u64>,
    /// The clips the last reload placed with a render of Melody's.
    placed: HashSet<u64>,
    /// What the window was last told.
    told: HashMap<u64, Heard>,
    /// The folder the song's files were last read beside: see
    /// [`MelodyHost::settle_home`].
    home: PathBuf,
}

/// **One reload's worth of questions**: what is reached, and what the answers
/// add up to.
pub(crate) struct Pass<'a> {
    song: &'a Arrangement,
    /// For the frame a landing has to be drawn in.
    wake: egui::Context,
    reached: HashMap<u64, TrackMacros>,
    /// Clips whose Melody is seated and bypassed: they play as recorded, and
    /// what they played with it is kept for when it acts again.
    resting: HashSet<u64>,
    /// The lanes that play a file of their own instead of their clips.
    frozen: HashSet<usize>,
    now: Instant,
    /// Whether a button is down: an edit that has only just changed is then a
    /// place a hand may be passing through.
    held: bool,
    project: Option<PathBuf>,
    wanted: HashSet<StretchKey>,
    /// The listenings some clip is still waiting for.
    listening: HashSet<EarKey>,
    heard: HashMap<u64, Heard>,
    taken: Prints,
    look: bool,
    owes: bool,
    /// The clips that do not play what the document asks for: every one a
    /// Melody reaches, until it has been looked at. One whose file is still
    /// being decoded is not looked at.
    owing: HashSet<u64>,
    placed: HashSet<u64>,
}

impl Pass<'_> {
    /// A clip whose file would not decode, or not be listened to, says why.
    pub fn refuse(&mut self, clip: u64, why: &str) {
        self.owing.remove(&clip);
        if let Some(heard) = self.heard.get_mut(&clip) {
            *heard = Heard { analysis: None, hearing: Hearing::Refused(why.to_owned()) };
        }
    }

    /// This clip does not play what the document asks for yet. On a frozen
    /// lane nobody hears that: the lane plays its file, and a realtime export
    /// that waited for the clip would wait for nothing.
    fn owe(&mut self, clip: &ArrClip) {
        self.owing.insert(clip.id);
        self.owes |= !self.frozen.contains(&clip.lane);
    }
}

/// What a clip is placed and drawn with.
pub(crate) struct Played {
    pub audio: Decoded,
    /// As `desktop::ClipAudio::stand_in`: a pending stretch under it.
    pub stand_in: Option<f64>,
    /// Whether this is what the document asks for, so that its length may be
    /// written down.
    pub settled: bool,
}

/// Whether the window would draw anything differently.
fn told_so(a: &HashMap<u64, Heard>, b: &HashMap<u64, Heard>) -> bool {
    a.len() == b.len()
        && a.iter().all(|(clip, h)| {
            b.get(clip).is_some_and(|w| {
                h.hearing == w.hearing
                    && match (&h.analysis, &w.analysis) {
                        (None, None) => true,
                        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                        _ => false,
                    }
            })
        })
}

impl MelodyHost {
    /// **Once a frame, before the reload**: take in what the crew finished,
    /// and answer whether the clips have to be placed again. A desk with no
    /// Melody on it and nothing owed answers from two empty lists.
    pub fn tick(&mut self, app: &TangentApp, renders: &mut HashMap<StretchKey, Decoded>, now: Instant) -> bool {
        self.settle_home(app);
        let mut owed = std::mem::take(&mut self.news);
        for done in self.crew.landed() {
            owed |= self.land(done, renders);
        }
        if self.look.is_some_and(|at| now >= at) {
            self.look = None;
            owed = true;
        }
        let out = app.out_of_circuit();
        let seats: Vec<(TrackId, bool)> = app
            .plugins()
            .iter()
            .filter(|(_, unit)| unit.as_str() == melody::UNIT)
            .filter_map(|(bay, _)| match bay.seat.node {
                Node::Track(id) => Some((id, out.contains(bay))),
                _ => None,
            })
            .collect();
        if seats.is_empty() && self.room.seats.is_empty() {
            return owed;
        }
        let settings = app.arrangement().extra.get(melody::KEY);
        self.keep_time(app);
        if self.room.beat == self.beat && self.room.seats == seats && self.room.settings.as_ref() == settings {
            return owed;
        }
        self.room = Room { seats, settings: settings.cloned(), beat: self.beat };
        true
    }

    /// **The song has moved house**: its first save, which takes the folder
    /// along, or a Save As, which goes on in the copy. Every file has another
    /// path and the same sound, so what was kept under the old one is kept
    /// under the new: without it every tuned clip played as it was recorded
    /// until it had been heard and rendered a second time. The decodes are new
    /// ones, and the crew still reads each to be sure before anything is
    /// rendered from it, as after a device that reopened.
    ///
    /// Another project is not this one moved, and [`MelodyHost::forget`] has
    /// left nothing here to take along.
    fn settle_home(&mut self, app: &TangentApp) {
        let home = app.clip_doc().and_then(|d| d.parent().map(Path::to_path_buf)).unwrap_or_default();
        if self.home == home {
            return;
        }
        let old = std::mem::replace(&mut self.home, home);
        if old.as_os_str().is_empty() || (self.ears.is_empty() && self.singers.is_empty()) {
            return;
        }
        self.stop_listening();
        let new = &self.home;
        let moved = |path: &Path| path.strip_prefix(&old).map_or_else(|_| path.to_path_buf(), |rest| new.join(rest));
        self.ears = std::mem::take(&mut self.ears).into_iter().map(|((path, range), ear)| ((moved(&path), range), ear)).collect();
        for last in self.singers.values_mut().filter_map(|s| s.last.as_mut()) {
            last.key.0 = moved(&last.key.0);
            last.basis.path = moved(&last.basis.path);
        }
    }

    /// Read the song's tempo and meter, and count a new beat when they moved.
    fn keep_time(&mut self, app: &TangentApp) {
        let maps = (app.live_tempo_map(), app.live_meter_map());
        if self.maps != maps {
            self.maps = maps;
            self.beat += 1;
        }
    }

    /// **Another session is on the desk**, or another document of this one.
    /// Clip ids start at 1 in every document, so nothing kept by id may cross
    /// over: a clip of the new song would stand in for the old song's, notes
    /// and all. Nothing kept for a file is wanted either, and it is a great
    /// deal of memory. Answers with what the window has to be told, now and
    /// not at the next reload: that one waits for the new song's decodes.
    #[must_use]
    pub fn forget(&mut self) -> HashMap<u64, Heard> {
        self.stop_listening();
        for stop in self.pending.values() {
            stop.store(true, Ordering::Relaxed);
        }
        self.sweep();
        // The renders still running answer for themselves and are let go when
        // they do; everything else begins again.
        *self = Self {
            crew: std::mem::take(&mut self.crew),
            pending: std::mem::take(&mut self.pending),
            beat: self.beat,
            maps: std::mem::take(&mut self.maps),
            ..Self::default()
        };
        self.told.clone()
    }

    /// **The decodes are about to go**, with the device they were made for:
    /// every listening asked for is of one of them. Without this the crew
    /// worked its way through the old ones first, each held in memory until
    /// its turn, while the new ones waited behind them.
    pub fn stop_listening(&mut self) {
        self.ears.values_mut().for_each(|ear| ear.asked = None);
        self.sweep();
    }

    /// Take the work nobody waits for out of the crew's line.
    fn sweep(&mut self) {
        for key in self.crew.withdraw() {
            self.pending.remove(&key);
        }
    }

    fn land(&mut self, done: Done, renders: &mut HashMap<StretchKey, Decoded>) -> bool {
        match done {
            Done::Listened { ear, sound, heard, learned } => {
                // **Only the listening that is asked for.** One of a decode
                // that has been replaced can land after its successor's, and
                // taken in it threw the tuned clip back to the recording.
                let Some(e) = self
                    .ears
                    .get_mut(&ear)
                    .filter(|e| e.asked.as_ref().is_some_and(|a| Weak::ptr_eq(&a.source, &sound.decode)))
                else {
                    return false;
                };
                (e.asked, e.sound, e.learned) = (None, sound, learned);
                (e.heard, e.refused) = match heard {
                    Ok(heard) => (Some(heard), None),
                    Err(why) => (None, Some(why)),
                };
                true
            }
            Done::Rendered { key, audio, failed } => {
                self.pending.remove(&key);
                if !self.wanted.contains(&key) {
                    return false;
                }
                if let Some(why) = failed {
                    self.failed.insert(key.clone(), why);
                }
                if let Some(audio) = audio {
                    renders.insert(key, audio);
                }
                true
            }
        }
    }

    /// Begin a reload.
    pub fn open<'a>(&self, app: &'a TangentApp, wake: &egui::Context, now: Instant) -> Pass<'a> {
        let song = app.arrangement();
        let settings = melody::doc(song);
        let reached: HashMap<u64, TrackMacros> =
            app.melody_reached().into_iter().map(|(clip, track)| (clip.id, melody::macros(&settings, track))).collect();
        let bypassed: HashSet<TrackId> = self.room.seats.iter().filter(|(_, off)| *off).map(|(id, _)| *id).collect();
        let on = |id: &TrackId| !bypassed.is_empty() && bypassed.contains(id);
        let resting: HashSet<u64> = song
            .clips
            .iter()
            .filter(|c| !reached.contains_key(&c.id) && app.track_at(c.lane).is_some_and(|id| on(&id)))
            .map(|c| c.id)
            .collect();
        // What was heard in a clip stays on its page until `play` has looked at
        // the clip's file again, and that can be a while: a device that
        // reopened is decoding every file of the session anew.
        let kept = |c: &ArrClip| {
            let singer = self.singers.get(&c.id).filter(|s| s.file == c.path)?;
            singer.heard.as_ref().map(|h| Arc::clone(&h.analysis))
        };
        let heard = song
            .clips
            .iter()
            .filter_map(|c| match (reached.contains_key(&c.id), kept(c)) {
                (true, analysis) => Some((c.id, Heard { analysis, hearing: Hearing::Listening })),
                (false, Some(analysis)) if resting.contains(&c.id) => {
                    Some((c.id, Heard { analysis: Some(analysis), hearing: Hearing::Ready }))
                }
                _ => None,
            })
            .collect();
        let owing = reached.keys().copied().collect();
        Pass {
            song,
            wake: wake.clone(),
            reached,
            resting,
            frozen: app.frozen_lanes().iter().map(|z| z.lane).collect(),
            now,
            held: held(wake),
            // `project_doc`, not `clip_doc`: a fresh session reads its
            // template's clips and must not write into the template.
            project: app.project_doc().and_then(|d| d.parent().map(Path::to_path_buf)),
            wanted: HashSet::new(),
            listening: HashSet::new(),
            heard,
            taken: Prints::default(),
            look: false,
            owes: false,
            owing,
            placed: HashSet::new(),
        }
    }

    /// **What one clip plays**, given what it plays without Melody (`plain`):
    /// its own render when there is one, and while one is owed the render it
    /// was last heard with, or itself as recorded the first time. Never
    /// silence for Melody's sake, and never another file's or another
    /// stretch's audio.
    pub fn play(
        &mut self,
        pass: &mut Pass<'_>,
        clip: &ArrClip,
        path: &Path,
        source: &Arc<Clip>,
        plain: Played,
        renders: &HashMap<StretchKey, Decoded>,
    ) -> Played {
        let Some(macros) = pass.reached.get(&clip.id).cloned() else {
            self.rest(pass, clip, path, source);
            return plain;
        };
        let (rate, frames) = (source.rate, source.frames());
        let asks = !macros.is_neutral() || clip.extra.contains_key(melody::KEY);
        pass.heard.insert(clip.id, Heard::default());
        pass.owing.remove(&clip.id);
        let (listened, hearing) = match self.listened(pass, clip, path, source, macros.range) {
            Err(why) => {
                pass.refuse(clip.id, &why);
                return plain;
            }
            Ok(Some(h)) => (h, Hearing::Ready),
            // The last listening goes on acting while a new one is made, as
            // long as it is about the sound the clip plays now.
            Ok(None) => {
                if asks {
                    pass.owe(clip);
                }
                let last = self.singers.get(&clip.id).and_then(|s| s.heard.clone());
                match last.filter(|h| self.about(h, path, source, &mut pass.taken)) {
                    Some(h) => (h, Hearing::Listening),
                    None => return Played { settled: plain.settled && !asks, ..plain },
                }
            }
        };
        let sound = self.ears.get(&(path.to_path_buf(), listened.range)).map(|e| e.sound.clone()).unwrap_or_default();
        // A decode that only looks like the one that was listened to may be
        // stood in for, and nothing is rendered from it until the crew has
        // read all of it.
        let sure = same(&sound.decode, source);
        let sung = self.sing(clip, path, &listened, &macros);
        let heard = pass.heard.entry(clip.id).or_default();
        *heard = Heard { analysis: Some(Arc::clone(&listened.analysis)), hearing: hearing.clone() };
        // Said before anything else is asked: a clip whose only edit is the
        // time that had to be left out has nothing to render at all.
        if sung.as_ref().is_some_and(|s| s.too_long(clip, rate, frames)) {
            heard.hearing = Hearing::Refused(format!(
                "these moves would run the clip past {}, the longest one can be, so its timing is as it was",
                tangent_record::decode::ceiling_text(rate)
            ));
        }
        let key = sung.as_ref().and_then(|s| s.key(clip, path, rate, frames));
        let singer = self.singers.entry(clip.id).or_default();
        let (Some(sung), Some(key)) = (sung, key) else {
            singer.wanted = Some((None, pass.now));
            singer.last = None;
            return plain;
        };
        pass.wanted.insert(key.clone());
        let content = listened.analysis.content;
        // The very render it was last heard with is still the one it asks for
        // when only the caches were emptied: a device that reopened at the
        // same rate owes this clip nothing.
        let again = singer.last.as_ref().filter(|l| sure && l.key == key && l.content == content);
        if let Some(made) = renders.get(&key).or(again.map(|l| &l.audio)).cloned() {
            singer.wanted = Some((Some(key.clone()), pass.now));
            let sound = Sound { decode: Arc::downgrade(source), print: sound.print };
            singer.last = Some(Last { key, content, audio: made.clone(), basis: Basis::of(clip, path, sound) });
            pass.placed.insert(clip.id);
            return Played { audio: made, stand_in: None, settled: true };
        }
        if let Some(why) = self.failed.get(&key) {
            heard.hearing = Hearing::Refused(why.clone());
            singer.last = None;
            return plain;
        }
        if heard.hearing == Hearing::Ready {
            heard.hearing = Hearing::Rendering;
        }
        pass.owe(clip);
        let first = singer.wanted.is_none();
        if !sure || self.pending.contains_key(&key) {
            // Its listening is on its way, or it is already being made. One
            // that was called off meanwhile answers with nothing, and that
            // answer is another look.
        } else if settled(&mut singer.wanted, &key, pass.held, pass.now) {
            let sung = sung.job(source);
            self.pending.insert(key.clone(), Arc::clone(&sung.stop));
            let job = Job::Render {
                key,
                clip: clip.clone(),
                path: path.to_path_buf(),
                source: Arc::clone(source),
                sung,
            };
            self.crew.hand(job, !first, &pass.wake);
        } else {
            pass.look = true;
        }
        match singer.last.as_ref().filter(|l| l.basis.is(clip, path, source, &mut pass.taken)) {
            Some(last) => {
                pass.placed.insert(clip.id);
                Played { audio: last.audio.clone(), stand_in: None, settled: false }
            }
            None => Played { settled: false, ..plain },
        }
    }

    /// **A clip whose Melody is bypassed** plays as recorded, and keeps what
    /// it had for when the Melody acts again: its render in the cache, and its
    /// notes on the page of a window that is still open. Only what is about
    /// the file it plays now.
    fn rest(&self, pass: &mut Pass<'_>, clip: &ArrClip, path: &Path, source: &Arc<Clip>) {
        if !pass.resting.contains(&clip.id) {
            return;
        }
        let singer = self.singers.get(&clip.id);
        if !singer.and_then(|s| s.heard.as_ref()).is_some_and(|h| self.about(h, path, source, &mut pass.taken)) {
            pass.heard.remove(&clip.id);
        }
        if let Some(last) = singer.and_then(|s| s.last.as_ref()).filter(|l| l.basis.path == path) {
            pass.wanted.insert(last.key.clone());
        }
    }

    /// The listening for this decode, asked for if nobody has. `Err` when it
    /// was tried and refused.
    fn listened(
        &mut self,
        pass: &mut Pass<'_>,
        clip: &ArrClip,
        path: &Path,
        source: &Arc<Clip>,
        range: Range,
    ) -> Result<Option<Arc<Listened>>, String> {
        let key = (path.to_path_buf(), range);
        let ear = self.ears.entry(key.clone()).or_default();
        if same(&ear.sound.decode, source) {
            if let Some(why) = &ear.refused {
                return Err(why.clone());
            }
            if let Some(heard) = &ear.heard {
                return Ok(Some(Arc::clone(heard)));
            }
        }
        pass.listening.insert(key.clone());
        if ear.asked.as_ref().is_some_and(|a| same(&a.source, source)) {
            return Ok(None);
        }
        let asking = Asking::of(source);
        let edited = pass
            .song
            .clips
            .iter()
            .filter(|c| c.path == clip.path && pass.reached.get(&c.id).is_some_and(|m| m.range == range))
            .filter_map(|c| melody::edits(c).map(|e| (c.id, e)))
            .collect();
        let job = Job::Listen {
            ear: key,
            source: Arc::clone(source),
            known: ear.heard.clone(),
            shelf: pass.project.clone().map(|project| disk::Shelf { project, file: clip.path.clone() }),
            edited,
            stop: Arc::clone(&asking.stop),
        };
        ear.asked = Some(asking);
        self.crew.hand(job, false, &pass.wake);
        Ok(None)
    }

    /// Whether a listening is about this decode, whatever it listened for, or
    /// about one that by every sign holds the same sound.
    fn about(&self, heard: &Arc<Listened>, path: &Path, source: &Arc<Clip>, taken: &mut Prints) -> bool {
        self.ears
            .get(&(path.to_path_buf(), heard.range))
            .is_some_and(|e| e.heard.as_ref().is_some_and(|h| Arc::ptr_eq(h, heard)) && e.sound.like(source, taken))
    }

    /// **A clip's edit**, composed again only when something it is composed
    /// from has changed.
    fn sing(&mut self, clip: &ArrClip, path: &Path, heard: &Arc<Listened>, macros: &TrackMacros) -> Option<Arc<Sung>> {
        let singer = self.singers.entry(clip.id).or_default();
        if !singer.heard.as_ref().is_some_and(|h| Arc::ptr_eq(h, heard)) {
            // The drifts its own edits need, when the listening read them. The
            // clip takes them here, where it is known to be planned on this
            // listening, and never because one of its file has landed: that
            // can be another track's, for another range.
            let ear = self.ears.get_mut(&(path.to_path_buf(), heard.range));
            let learned = ear.and_then(|e| e.learned.remove(&clip.id));
            singer.drifts = learned.unwrap_or_else(|| heard.drifts.clone());
            singer.heard = Some(Arc::clone(heard));
            singer.asked = None;
        }
        if singer.file != clip.path {
            singer.file.clone_from(&clip.path);
        }
        if !singer.asked.as_ref().is_some_and(|a| a.is(clip, macros, self.beat)) {
            let (tempo, meter) = &self.maps;
            let plan = melody::plan(&mut singer.drifts, clip, &heard.analysis, Some(macros), tempo, meter);
            singer.sung = Sung::new(heard, plan, &self.patches).map(Arc::new);
            singer.asked = Some(Asked::of(clip, macros, self.beat));
        }
        singer.sung.clone()
    }

    /// **What a clip was placed with**, for the road that only draws: `None`
    /// for a clip that plays what it plays without Melody.
    pub fn shown(&self, clip: &ArrClip, path: &Path, source: &Arc<Clip>) -> Option<Decoded> {
        let last = self.singers.get(&clip.id).filter(|_| self.placed.contains(&clip.id))?.last.as_ref()?;
        last.basis.is(clip, path, source, &mut Prints::default()).then(|| last.audio.clone())
    }

    /// **End a reload.** `files` are the ones a clip still names, `None` when
    /// there was nothing to resolve them against. Answers with what the window
    /// has to be told, when it is not what it was told last.
    pub fn close(
        &mut self,
        pass: Pass<'_>,
        files: Option<&HashSet<PathBuf>>,
        live: &mut HashSet<StretchKey>,
    ) -> Option<HashMap<u64, Heard>> {
        // Dropped with its clip, and with its Melody: a unit taken out and
        // put back finds its listening (the ears are the file's) and makes
        // its render again from the regions.
        let clips: HashSet<u64> = pass.song.clips.iter().map(|c| c.id).collect();
        self.singers.retain(|id, singer| {
            if !pass.reached.contains_key(id) && !pass.resting.contains(id) {
                singer.last = None;
            }
            clips.contains(id)
        });
        if let Some(files) = files {
            self.ears.retain(|(path, _), _| files.contains(path));
        }
        for (key, ear) in &mut self.ears {
            if !pass.listening.contains(key) {
                ear.asked = None;
            }
        }
        for (key, stop) in &self.pending {
            if !pass.wanted.contains(key) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        self.sweep();
        self.failed.retain(|key, _| pass.wanted.contains(key));
        live.extend(pass.wanted.iter().cloned());
        self.wanted = pass.wanted;
        self.look = pass.look.then(|| pass.now + REST);
        (self.owes, self.owing, self.placed) = (pass.owes, pass.owing, pass.placed);
        self.acting = pass.reached.into_keys().collect();
        if told_so(&self.told, &pass.heard) {
            return None;
        }
        self.told = pass.heard.clone();
        Some(pass.heard)
    }

    /// Whether a clip is still waiting to be heard as it was edited.
    pub fn owes(&self) -> bool {
        self.owes
    }

    /// Whether one of these clips is, on a frozen lane as on any other: a
    /// realtime export that plays the lane live waits for it like the rest.
    pub fn owes_any(&self, clips: &[u64]) -> bool {
        clips.iter().any(|id| self.owing.contains(id))
    }

    /// **Whether measuring these clips is as good as done**: each one a Melody
    /// acts on has been placed with what the document asks for. Otherwise the
    /// measure listens and renders first, which is seconds of a long take and
    /// belongs behind a cover.
    pub fn ready(&self, app: &TangentApp, clips: &[u64]) -> bool {
        let reached = app.melody_reached();
        let mut asked = reached.iter().map(|(clip, _)| clip.id).filter(|id| clips.contains(id));
        asked.all(|id| self.acting.contains(&id) && !self.owing.contains(&id))
    }

    /// **Where the plan has put these attacks**, frames of the decode either
    /// way: a quantize runs after Melody, so the hits it lines up are where
    /// Melody left them.
    pub fn where_moved(&self, clip: &ArrClip, path: &Path, source: &Arc<Clip>, mut found: Vec<Transient>) -> Vec<Transient> {
        let Some(singer) = self.singers.get(&clip.id).filter(|_| self.acting.contains(&clip.id)) else {
            return found;
        };
        let ours = |s: &&Arc<Sung>| self.about(&s.heard, path, source, &mut Prints::default());
        let Some(sung) = singer.sung.as_ref().filter(ours) else {
            return found;
        };
        // The plan's own moves, without the clip's quantize over them.
        let bare = ArrClip { warp: Vec::new(), ..clip.clone() };
        let Cow::Owned(moved) = sung.clip(&bare, source.rate, source.frames()) else {
            return found;
        };
        let anchors: Vec<Anchor> =
            moved.warp.iter().map(|&(from, to)| Anchor { from: from as usize, to: to as usize }).collect();
        for t in &mut found {
            t.at = crate::warp::project_frame(source.frames(), &anchors, t.at);
        }
        found
    }

    /// How long until an edit that was still moving is looked at again.
    pub fn looks_again(&self) -> Option<Duration> {
        self.look.is_some().then_some(REST)
    }

    /// **The edits of every clip a render will play**, or of the clips in
    /// `only`. A clip nobody has listened to yet is listened to here and now:
    /// an export hears what the desk would have, never less.
    ///
    /// `rate` is the desk's, whatever rate the render runs at: the notes are
    /// found once, at the rate they are heard and edited at.
    pub fn songbook(
        &mut self,
        app: &TangentApp,
        only: Option<&[u64]>,
        decodes: &HashMap<PathBuf, Decoded>,
        rate: u32,
    ) -> Songbook {
        let mut book = Songbook::default();
        let Some(doc) = app.clip_doc() else {
            return book;
        };
        self.keep_time(app);
        let settings = melody::doc(app.arrangement());
        let project = app.project_doc().and_then(|d| d.parent().map(Path::to_path_buf));
        let elsewhere = Arc::<Patches>::default();
        // What no cache holds is read once here, however many clips are cut
        // from it.
        let mut read: HashMap<PathBuf, Arc<Clip>> = HashMap::new();
        for (clip, track) in app.melody_reached() {
            let asked = match only {
                Some(ids) => ids.contains(&clip.id),
                // A render of the whole song plays a frozen lane's file and
                // none of its clips. Somebody who names a clip asks about the
                // clip itself, which will play like this when it is thawed.
                None => app.lane_frozen(clip.lane).is_none(),
            };
            let macros = melody::macros(&settings, track);
            // A clip with nothing to change needs no ear.
            if !asked || (macros.is_neutral() && melody::edits(clip).is_none()) {
                continue;
            }
            let path = Arrangement::resolve(&doc, &clip.path);
            let source = match decodes.get(&path).map(Decoded::audio).or_else(|| read.get(&path)) {
                Some(c) => Arc::clone(c),
                None => match tangent_record::decode::decode(&path, rate) {
                    Ok(c) => Arc::clone(read.entry(path.clone()).or_insert(Arc::new(c))),
                    Err(_) => continue,
                },
            };
            let shelf = project.clone().map(|project| disk::Shelf { project, file: clip.path.clone() });
            let ear = (path, macros.range);
            let Some(heard) = self.hear_now(&ear, &source, shelf) else {
                continue;
            };
            if let Some(sung) = self.sing(clip, &ear.0, &heard, &macros) {
                book.0.insert(clip.id, Arc::new(sung.page(&source, &elsewhere)));
            }
        }
        book
    }

    /// **The listening of one decode, waited for.** One the crew has begun is
    /// the crew's to finish, and one still in line is taken out of it, so the
    /// same decode is never listened to on two threads at once.
    fn hear_now(&mut self, key: &EarKey, source: &Arc<Clip>, shelf: Option<disk::Shelf>) -> Option<Arc<Listened>> {
        let ear = self.ears.entry(key.clone()).or_default();
        if !same(&ear.sound.decode, source) || (ear.heard.is_none() && ear.refused.is_none()) {
            let done = if ear.asked.as_ref().is_some_and(|a| same(&a.source, source)) {
                match self.crew.take_back(key, source) {
                    Some(job) => work(job),
                    None => Some(self.crew.answer(key, source)),
                }
            } else {
                let asking = Asking::of(source);
                let stop = Arc::clone(&asking.stop);
                let known = ear.heard.clone();
                ear.asked = Some(asking);
                let (ear, source, edited) = (key.clone(), Arc::clone(source), Vec::new());
                work(Job::Listen { ear, source, known, shelf, edited, stop })
            };
            // An answer to a listening touches no render. The desk was waiting
            // for it too, and the tick will not see it.
            self.news |= self.land(done?, &mut HashMap::new());
        }
        self.ears.get(key)?.heard.clone()
    }
}

/// **Whether a button is down in any of the app's windows.** The Melody
/// window is one of its own, with input of its own, and a drag in it is not a
/// button down in the main one.
fn held(ctx: &egui::Context) -> bool {
    let windows: Vec<egui::ViewportId> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
    windows.into_iter().any(|id| ctx.input_for(id, |i| i.pointer.any_down()))
}

/// **Whether an edit has stopped moving**, and so may be rendered: the
/// stretch's own rule (`desktop::stretch_step`), with a clock.
///
/// Rendered at once: a clip looked at for the first time (a project opening,
/// a paste) and anything that changed with no button down (a key, an undo, a
/// hand that has let go). While a button is down it has to be the same render
/// that was wanted [`REST`] ago; what a hand is passing through is written
/// down and waited on, and never rendered.
fn settled(wanted: &mut Option<(Option<StretchKey>, Instant)>, key: &StretchKey, held: bool, now: Instant) -> bool {
    match wanted {
        Some((Some(last), since)) if last == key => !held || now.saturating_duration_since(*since) >= REST,
        Some(moved) => {
            *moved = (Some(key.clone()), now);
            !held
        }
        None => {
            *wanted = Some((Some(key.clone()), now));
            true
        }
    }
}
