//! **Tangent Melody, in the host**: what the clips under a Melody play.
//!
//! The unit's own bay is a wire (`builtin_fx::MELODY_PATH`). What it changes
//! is the audio its track's clips are placed with, and that is made here, off
//! the audio thread, before the schedule is built. The stages of a clip are
//! `decode -> pitch -> warp -> stretch`, and one function runs them all
//! (`desktop::stretched_clip_audio`): the live desk's renders are that
//! function's output, handed to a crew, so what an export makes and what was
//! heard cannot be two things.
//!
//! - [`Sung`] is one clip's edit, ready to render: the analysis it was
//!   composed on, its plan, and the spelling every render's key takes from
//!   them. A clip whose plan changes nothing has none, and plays the decoded
//!   `Arc` itself.
//! - [`Patches`] keeps what the renderer made, a region at a time, so moving
//!   one note renders that note.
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
use tangent_melody::plan::{self, Drifts, LinearMap, PitchRegion, Plan};
use tangent_melody::render::{self, Backend, Patch};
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
#[cfg(test)]
mod tests;

/// Samples are interleaved stereo everywhere past the decoder.
const STEREO: usize = 2;

/// **The most the kept regions may hold**, in bytes of audio: about eleven
/// minutes of stereo at 48 kHz that notes were moved in, untouched stretches
/// costing nothing. Past it the region longest unused goes, and is rendered
/// again if somebody asks.
const PATCH_BYTES: usize = 256 * 1024 * 1024;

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
    patches: Arc<Patches>,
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
            stop: Arc::default(),
            failed: Arc::default(),
        })
    }

    /// The same edit under a stop of its own, for one render.
    fn job(&self) -> Self {
        Self { stop: Arc::default(), failed: Arc::default(), ..self.clone() }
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
    /// The time half needs no word here: it is IN the warp the key already
    /// spells out (see [`Self::clip`]).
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

    /// **The clip as its warp stage reads it**: the plan's own moves under the
    /// clip's quantize, as one map, or the clip itself when nothing moved in
    /// time.
    ///
    /// Always stretched, never sliced: a slice plays each piece at its own
    /// speed and leaves a hole where a note was made longer, which is right
    /// for a drum and is a dropout in a held vowel.
    pub(crate) fn clip<'a>(&self, clip: &'a ArrClip, rate: u32, frames: usize) -> Cow<'a, ArrClip> {
        match self.moved(clip, rate, frames) {
            Some(warp) if !past_the_ceiling(frames, &warp) => {
                Cow::Owned(ArrClip { warp, warp_rate: rate, warp_fit: "stretch".to_owned(), ..clip.clone() })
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

    /// `render::render`, to the bit, from the regions already kept and the
    /// ones made now, the missing ones shared out over a few threads.
    fn render(&self, decoded: &Clip) -> Option<Vec<f32>> {
        let (rate, frames) = (decoded.rate, decoded.frames());
        let heard = &self.heard.analysis;
        let analysis = if heard.fits(rate, frames as u64) {
            Cow::Borrowed(&**heard)
        } else {
            Cow::Owned(heard.at_rate(rate, frames as u64))
        };
        let plan = self.plan_at(rate);
        let backend = Backend::default();
        let mut out = decoded.samples.clone();
        let mut owed: Vec<(PatchKey, &PitchRegion)> = Vec::new();
        for region in &plan.pitch {
            let key = PatchKey {
                content: heard.content,
                heard_at: heard.rate,
                rate,
                range: self.heard.range,
                region: render::region_key(region, backend),
            };
            match self.patches.get(&key) {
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
                self.patches.put(*key, Arc::new(made));
            }
        };
        std::thread::scope(|s| {
            for _ in 1..owed.len().min(hands()) {
                s.spawn(work);
            }
            if !owed.is_empty() {
                work();
            }
        });
        let out = out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.failed.get().is_none().then_some(out)
    }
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
    content: u64,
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

// ── listening ─────────────────────────────────────────────────────────────

/// **Listen to one decode**: the analysis kept for it on disk when there is
/// one, a fresh one with the detector's own attacks otherwise, and its notes'
/// drifts either way.
fn listen(source: &Clip, range: Range, known: Option<&Arc<Listened>>, shelf: Option<&disk::Shelf>) -> Arc<Listened> {
    let content = analysis::content_hash(&source.samples, STEREO);
    let frames = source.frames() as u64;
    // The same sound decoded again (a device changed and changed back, a file
    // touched and not altered) has been listened to.
    if let Some(known) = known.filter(|k| k.range == range && k.analysis.content == content && k.analysis.fits(source.rate, frames)) {
        return Arc::clone(known);
    }
    let name = disk::Name { content, rate: source.rate, range };
    let analysis = shelf.and_then(|s| s.read(name, frames)).unwrap_or_else(|| {
        let attacks = crate::transient::analyse(source).map_or(Vec::new(), |a| crate::transient::pick(&a, ONSET_SENSITIVITY));
        let onsets: Vec<f64> = attacks.iter().map(|t| t.at as f64 / f64::from(source.rate)).collect();
        let a = analysis::analyse(&source.samples, STEREO, source.rate, &onsets, &Options { range, ..Options::default() });
        if let Some(shelf) = shelf {
            shelf.write(name, &a);
        }
        a
    });
    let mut drifts = Drifts::default();
    learn(&mut drifts, &analysis, None);
    Arc::new(Listened { analysis: Arc::new(analysis), range, drifts })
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
        /// The clips of this file that carry edits, whose notes are not all
        /// where the listening finds them: their drifts are worked out here
        /// too.
        edited: Vec<(u64, ClipEdits)>,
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
        source: Weak<Clip>,
        heard: Result<Arc<Listened>, String>,
        drifts: Vec<(u64, Drifts)>,
    },
    Rendered {
        key: StretchKey,
        /// `None` for a render nobody wanted by the time it was done.
        audio: Option<Decoded>,
        failed: Option<String>,
    },
}

/// Do one job. Never panics out: a file that cannot be listened to or a chain
/// that cannot be rendered is an answer the desk has to hear.
fn work(job: Job) -> Done {
    match job {
        Job::Listen { ear, source, known, shelf, edited } => {
            let made = catch_unwind(AssertUnwindSafe(|| {
                let heard = listen(&source, ear.1, known.as_ref(), shelf.as_ref());
                let drifts = edited
                    .into_iter()
                    .map(|(clip, edits)| {
                        let mut d = heard.drifts.clone();
                        learn(&mut d, &heard.analysis, Some(&edits));
                        (clip, d)
                    })
                    .collect();
                (heard, drifts)
            }));
            let (heard, drifts) = match made {
                Ok((heard, drifts)) => (Ok(heard), drifts),
                Err(_) => (Err("this file could not be listened to, so its notes cannot be moved".to_owned()), Vec::new()),
            };
            Done::Listened { ear, source: Arc::downgrade(&source), heard, drifts }
        }
        Job::Render { key, clip, path, source, sung } => {
            let made = catch_unwind(AssertUnwindSafe(|| {
                let audio = stretched_clip_audio(&clip, source, &path, &mut HashMap::new(), Some(&sung));
                // Asked after the chain and never before: a stop raised while
                // it ran has left notes out of it.
                (!sung.called_off()).then(|| Decoded::around(audio))
            }));
            let failed = sung.failed.get().cloned();
            match made {
                Ok(audio) => Done::Rendered { key, audio, failed },
                Err(_) => Done::Rendered {
                    key,
                    audio: None,
                    failed: Some("this clip could not be rendered, so it plays as it was recorded".to_owned()),
                },
            }
        }
    }
}

/// **The threads that listen and render**, hired by the first job and let go
/// when the desk goes. One of them never listens, so a note let go while a
/// folder of takes is being heard waits for nobody.
#[derive(Default)]
struct Crew {
    board: Arc<Board>,
    hired: usize,
}

#[derive(Default)]
struct Board {
    jobs: Mutex<Jobs>,
    bell: Condvar,
    done: Mutex<Vec<Done>>,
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
            let hired = std::thread::Builder::new().name(format!("melody-{n}")).spawn(move || {
                while let Some(job) = board.next(n > 0) {
                    let done = work(job);
                    locked(&board.done).push(done);
                    wake.request_repaint();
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
            let done = work(job);
            locked(&self.board.done).push(done);
            wake.request_repaint();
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
}

impl Drop for Crew {
    fn drop(&mut self) {
        locked(&self.board.jobs).over = true;
        self.board.bell.notify_all();
    }
}

impl Board {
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

/// One decode's listening.
#[derive(Default)]
struct Ear {
    /// The decode `heard` or `refused` is about.
    source: Weak<Clip>,
    heard: Option<Arc<Listened>>,
    refused: Option<String>,
    /// The decode the crew is listening to now.
    asked: Option<Weak<Clip>>,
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
    source: Weak<Clip>,
    stretch: u64,
    mode: String,
    warp: Vec<(u64, u64)>,
    warp_rate: u32,
    fit: String,
}

impl Basis {
    fn of(clip: &ArrClip, path: &Path, source: &Arc<Clip>) -> Self {
        Self {
            path: path.to_path_buf(),
            source: Arc::downgrade(source),
            stretch: clip.stretch.to_bits(),
            mode: clip.stretch_mode.clone(),
            warp: clip.warp.clone(),
            warp_rate: clip.warp_rate,
            fit: clip.warp_fit.clone(),
        }
    }

    fn is(&self, clip: &ArrClip, path: &Path, source: &Arc<Clip>) -> bool {
        self.path == path
            && same(&self.source, source)
            && self.stretch == clip.stretch.to_bits()
            && self.mode == clip.stretch_mode
            && self.warp == clip.warp
            && self.warp_rate == clip.warp_rate
            && self.fit == clip.warp_fit
    }
}

/// The render a clip was last heard with.
struct Last {
    key: StretchKey,
    audio: Decoded,
    basis: Basis,
}

/// One clip under a Melody.
#[derive(Default)]
struct Singer {
    /// The listening its plan is composed on.
    heard: Option<Arc<Listened>>,
    drifts: Drifts,
    asked: Option<Asked>,
    sung: Option<Arc<Sung>>,
    /// The render it wanted at the last look and since when, `None` before
    /// the first look. The inner `None` is a clip that wanted nothing.
    wanted: Option<(Option<StretchKey>, Instant)>,
    last: Option<Last>,
}

/// What the desk's Melodies are set to, compared once a frame.
#[derive(Default, PartialEq)]
struct Room {
    seats: Vec<(TrackId, bool)>,
    settings: Option<Value>,
    tempo: TempoMap,
    meter: MeterMap,
}

/// **The desk's half**: see the module header.
#[derive(Default)]
pub(crate) struct MelodyHost {
    crew: Crew,
    patches: Arc<Patches>,
    ears: HashMap<EarKey, Ear>,
    singers: HashMap<u64, Singer>,
    room: Room,
    /// Moves whenever the tempo or the meter does.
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
    /// Whether some clip plays something else than it was asked to.
    owes: bool,
    /// What the window was last told.
    told: HashMap<u64, Heard>,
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
    now: Instant,
    /// Whether a button is down: an edit that has only just changed is then a
    /// place a hand may be passing through.
    held: bool,
    project: Option<PathBuf>,
    wanted: HashSet<StretchKey>,
    heard: HashMap<u64, Heard>,
    look: bool,
    owes: bool,
}

impl Pass<'_> {
    /// A clip whose file would not decode says why.
    pub fn refuse(&mut self, clip: u64, why: &str) {
        if let Some(heard) = self.heard.get_mut(&clip) {
            heard.hearing = Hearing::Refused(why.to_owned());
        }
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
        let mut owed = false;
        for done in self.crew.landed() {
            owed |= self.land(done, renders);
        }
        if self.look.is_some_and(|at| now >= at) {
            self.look = None;
            owed = true;
        }
        let seats: Vec<(TrackId, bool)> = app
            .plugins()
            .iter()
            .filter(|(_, unit)| unit.as_str() == melody::UNIT)
            .filter_map(|(bay, _)| match bay.seat.node {
                Node::Track(id) => Some((id, app.bypass().contains(bay))),
                _ => None,
            })
            .collect();
        if seats.is_empty() && self.room.seats.is_empty() {
            return owed;
        }
        let settings = app.arrangement().extra.get(melody::KEY);
        let (tempo, meter) = (app.live_tempo_map(), app.live_meter_map());
        if self.room.tempo != tempo || self.room.meter != meter {
            self.beat += 1;
        } else if self.room.seats == seats && self.room.settings.as_ref() == settings {
            return owed;
        }
        self.room = Room { seats, settings: settings.cloned(), tempo, meter };
        true
    }

    fn land(&mut self, done: Done, renders: &mut HashMap<StretchKey, Decoded>) -> bool {
        match done {
            Done::Listened { ear, source, heard, drifts } => {
                // Swept while it was being listened to: nobody asks any more.
                let Some(e) = self.ears.get_mut(&ear) else {
                    return false;
                };
                if e.asked.as_ref().is_some_and(|a| Weak::ptr_eq(a, &source)) {
                    e.asked = None;
                }
                // An export may have listened for itself meanwhile, and what
                // it heard is what its clips are planned on.
                if Weak::ptr_eq(&e.source, &source) && e.heard.is_some() {
                    return false;
                }
                e.source = source;
                match heard {
                    Ok(heard) => {
                        for (clip, d) in drifts {
                            let singer = self.singers.entry(clip).or_default();
                            singer.heard = Some(Arc::clone(&heard));
                            singer.drifts = d;
                            singer.asked = None;
                        }
                        (e.heard, e.refused) = (Some(heard), None);
                    }
                    Err(why) => (e.heard, e.refused) = (None, Some(why)),
                }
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
        let resting = song
            .clips
            .iter()
            .filter(|c| !reached.contains_key(&c.id) && app.track_at(c.lane).is_some_and(|id| on(&id)))
            .map(|c| c.id)
            .collect();
        let heard = reached.keys().map(|clip| (*clip, Heard::default())).collect();
        Pass {
            song,
            wake: wake.clone(),
            reached,
            resting,
            now,
            held: held(wake),
            // `project_doc`, not `clip_doc`: a fresh session reads its
            // template's clips and must not write into the template.
            project: app.project_doc().and_then(|d| d.parent().map(Path::to_path_buf)),
            wanted: HashSet::new(),
            heard,
            look: false,
            owes: false,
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
            return plain;
        };
        let (rate, frames) = (source.rate, source.frames());
        let asks = !macros.is_neutral() || clip.extra.contains_key(melody::KEY);
        let current = self.listened(pass, clip, path, source, macros.range);
        pass.owes |= asks && matches!(current, Ok(None));
        let heard = pass.heard.entry(clip.id).or_default();
        let (listened, hearing) = match current {
            Err(why) => {
                heard.hearing = Hearing::Refused(why);
                return plain;
            }
            // The last listening goes on acting while a new one is made, as
            // long as it is about the sound the clip plays now.
            Ok(None) => {
                let last = self.singers.get(&clip.id).and_then(|s| s.heard.clone());
                match last.filter(|h| self.about(h, path, source)) {
                    Some(h) => (h, Hearing::Listening),
                    None => return plain,
                }
            }
            Ok(Some(h)) => (h, Hearing::Ready),
        };
        heard.analysis = Some(Arc::clone(&listened.analysis));
        heard.hearing = hearing.clone();
        let sung = self.sing(clip, &listened, &macros);
        let key = sung.as_ref().and_then(|s| s.key(clip, path, rate, frames));
        let singer = self.singers.entry(clip.id).or_default();
        let (Some(sung), Some(key)) = (sung, key) else {
            singer.wanted = Some((None, pass.now));
            singer.last = None;
            return plain;
        };
        pass.wanted.insert(key.clone());
        if sung.too_long(clip, rate, frames) {
            heard.hearing = Hearing::Refused(format!(
                "these moves would run the clip past {}, the longest one can be, so its timing is as it was",
                tangent_record::decode::ceiling_text(rate)
            ));
        }
        if let Some(why) = self.failed.get(&key) {
            heard.hearing = Hearing::Refused(why.clone());
        }
        if let Some(made) = renders.get(&key) {
            singer.wanted = Some((Some(key.clone()), pass.now));
            singer.last = Some(Last { key, audio: made.clone(), basis: Basis::of(clip, path, source) });
            return Played { audio: made.clone(), stand_in: None, settled: true };
        }
        if self.failed.contains_key(&key) {
            return plain;
        }
        if hearing == Hearing::Ready && !matches!(heard.hearing, Hearing::Refused(_)) {
            heard.hearing = Hearing::Rendering;
        }
        pass.owes = true;
        let first = singer.wanted.is_none();
        if self.pending.contains_key(&key) {
            // Already being made. One that was called off meanwhile answers
            // with nothing, and that answer is another look.
        } else if settled(&mut singer.wanted, &key, pass.held, pass.now) {
            let sung = sung.job();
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
        match singer.last.as_ref().filter(|l| l.basis.is(clip, path, source)) {
            Some(last) => Played { audio: last.audio.clone(), stand_in: None, settled: false },
            None => Played { settled: false, ..plain },
        }
    }

    /// The listening for this decode, asked for if nobody has. `Err` when it
    /// was tried and refused.
    fn listened(
        &mut self,
        pass: &Pass<'_>,
        clip: &ArrClip,
        path: &Path,
        source: &Arc<Clip>,
        range: Range,
    ) -> Result<Option<Arc<Listened>>, String> {
        let key = (path.to_path_buf(), range);
        let ear = self.ears.entry(key.clone()).or_default();
        if same(&ear.source, source) {
            if let Some(why) = &ear.refused {
                return Err(why.clone());
            }
            if let Some(heard) = &ear.heard {
                return Ok(Some(Arc::clone(heard)));
            }
        }
        if ear.asked.as_ref().is_some_and(|a| same(a, source)) {
            return Ok(None);
        }
        ear.asked = Some(Arc::downgrade(source));
        let edited = pass
            .song
            .clips
            .iter()
            .filter(|c| c.path == clip.path && pass.reached.contains_key(&c.id))
            .filter_map(|c| melody::edits(c).map(|e| (c.id, e)))
            .collect();
        let job = Job::Listen {
            ear: key,
            source: Arc::clone(source),
            known: ear.heard.clone(),
            shelf: pass.project.clone().map(|project| disk::Shelf { project, file: clip.path.clone() }),
            edited,
        };
        self.crew.hand(job, false, &pass.wake);
        Ok(None)
    }

    /// Whether a listening is about this very decode, whatever it listened
    /// for.
    fn about(&self, heard: &Arc<Listened>, path: &Path, source: &Arc<Clip>) -> bool {
        self.ears
            .get(&(path.to_path_buf(), heard.range))
            .is_some_and(|e| same(&e.source, source) && e.heard.as_ref().is_some_and(|h| Arc::ptr_eq(h, heard)))
    }

    /// **A clip's edit**, composed again only when something it is composed
    /// from has changed.
    fn sing(&mut self, clip: &ArrClip, heard: &Arc<Listened>, macros: &TrackMacros) -> Option<Arc<Sung>> {
        let singer = self.singers.entry(clip.id).or_default();
        if !singer.heard.as_ref().is_some_and(|h| Arc::ptr_eq(h, heard)) {
            singer.heard = Some(Arc::clone(heard));
            singer.drifts = heard.drifts.clone();
            singer.asked = None;
        }
        if !singer.asked.as_ref().is_some_and(|a| a.is(clip, macros, self.beat)) {
            let (tempo, meter) = (&self.room.tempo, &self.room.meter);
            let plan = melody::plan(&mut singer.drifts, clip, &heard.analysis, Some(macros), tempo, meter);
            singer.sung = Sung::new(heard, plan, &self.patches).map(Arc::new);
            singer.asked = Some(Asked::of(clip, macros, self.beat));
        }
        singer.sung.clone()
    }

    /// **What a clip was placed with**, for the road that only draws: `None`
    /// for a clip that plays what it plays without Melody.
    pub fn shown(&self, clip: &ArrClip, path: &Path, source: &Arc<Clip>) -> Option<Decoded> {
        let last = self.singers.get(&clip.id)?.last.as_ref()?;
        (self.told.contains_key(&clip.id) && last.basis.is(clip, path, source)).then(|| last.audio.clone())
    }

    /// **End a reload.** `files` are the ones a clip still names, `None` when
    /// there was nothing to resolve them against. Answers with what the window
    /// has to be told, when it is not what it was told last.
    pub fn close(
        &mut self,
        mut pass: Pass<'_>,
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
            if pass.resting.contains(id) {
                if let Some(last) = &singer.last {
                    pass.wanted.insert(last.key.clone());
                }
            }
            clips.contains(id)
        });
        if let Some(files) = files {
            self.ears.retain(|(path, _), _| files.contains(path));
        }
        for (key, stop) in &self.pending {
            if !pass.wanted.contains(key) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        self.failed.retain(|key, _| pass.wanted.contains(key));
        live.extend(pass.wanted.iter().cloned());
        self.wanted = pass.wanted;
        self.look = pass.look.then(|| pass.now + REST);
        self.owes = pass.owes;
        // A bypassed Melody still has a window, and its notes are still where
        // they are.
        for id in &pass.resting {
            if let Some(was) = self.told.get(id) {
                pass.heard.insert(*id, was.clone());
            }
        }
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

    /// **Where the plan has put these attacks**, frames of the decode either
    /// way: a quantize runs after Melody, so the hits it lines up are where
    /// Melody left them.
    pub fn where_moved(&self, clip: &ArrClip, path: &Path, source: &Arc<Clip>, mut found: Vec<Transient>) -> Vec<Transient> {
        let Some(singer) = self.singers.get(&clip.id).filter(|_| self.told.contains_key(&clip.id)) else {
            return found;
        };
        let Some(sung) = singer.sung.as_ref().filter(|s| self.about(&s.heard, path, source)) else {
            return found;
        };
        // The plan's own moves, without the clip's quantize over them.
        let bare = ArrClip { warp: Vec::new(), ..clip.clone() };
        let Some(map) = sung.moved(&bare, source.rate, source.frames()) else {
            return found;
        };
        let anchors: Vec<Anchor> = map.iter().map(|&(from, to)| Anchor { from: from as usize, to: to as usize }).collect();
        for t in &mut found {
            t.at = crate::warp::project_frame(source.frames(), &anchors, t.at);
        }
        found
    }

    /// How long until an edit that was still moving is looked at again.
    pub fn looks_again(&self) -> Option<Duration> {
        self.look.is_some().then_some(REST)
    }

    /// **The edits of every clip a render will play**, `only` those named when
    /// it is a few. A clip nobody has listened to yet is listened to here and
    /// now: an export hears what the desk would have, never less.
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
        self.room.tempo = app.live_tempo_map();
        self.room.meter = app.live_meter_map();
        self.beat += 1;
        let settings = melody::doc(app.arrangement());
        let project = app.project_doc().and_then(|d| d.parent().map(Path::to_path_buf));
        for (clip, track) in app.melody_reached() {
            if only.is_some_and(|ids| !ids.contains(&clip.id)) || app.lane_frozen(clip.lane).is_some() {
                continue;
            }
            let path = Arrangement::resolve(&doc, &clip.path);
            let macros = melody::macros(&settings, track);
            // A clip with nothing to change needs no ear.
            if macros.is_neutral() && melody::edits(clip).is_none() {
                continue;
            }
            let source = match decodes.get(&path) {
                Some(d) => Arc::clone(d.audio()),
                None => match tangent_record::decode::decode(&path, rate) {
                    Ok(c) => Arc::new(c),
                    Err(_) => continue,
                },
            };
            let ear = self.ears.entry((path, macros.range)).or_default();
            if !(same(&ear.source, &source) && ear.heard.is_some()) {
                let shelf = project.clone().map(|project| disk::Shelf { project, file: clip.path.clone() });
                let known = ear.heard.take();
                let heard = catch_unwind(AssertUnwindSafe(|| listen(&source, macros.range, known.as_ref(), shelf.as_ref())));
                let Ok(heard) = heard else {
                    continue;
                };
                (ear.source, ear.heard, ear.refused) = (Arc::downgrade(&source), Some(heard), None);
            }
            let Some(heard) = ear.heard.clone() else {
                continue;
            };
            if let Some(sung) = self.sing(clip, &heard, &macros) {
                book.0.insert(clip.id, sung);
            }
        }
        book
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
