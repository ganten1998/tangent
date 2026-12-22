//! **From what was sung and what was asked, to what to render.**
//!
//! [`compose`] is a pure function of the detection, a clip's edits, its
//! track's macros, the clip's placement and the captured grid. The editor
//! calls it for its preview and the host for its render, so what is drawn
//! is what is heard by construction. Its [`Plan`] has two halves, rendered
//! by two different stages:
//!
//! - **pitch**: per-hop deltas in cents over regions of source frames, for
//!   [`crate::render::render`] (pitch only, frame-preserving);
//! - **time**: anchors in source frames, for the host's existing warp, which
//!   composes them with the clip's own quantize warp (D9) and renders time.
//!
//! The macro math (DESIGN-INPUTS 3.2), per note `n` and voiced hop `t`:
//! `Delta_n(t) = m_n + p (T_n - (c_n + m_n)) - q g_n(t) D_n(t)`, zero on
//! unvoiced hops, with `g_n` zero over the attack and release and a raised
//! cosine to one over 30 ms, raised-cosine blends between note cores across
//! voiced transitions, and the rhythm macro moving each anchor point `o_n`
//! to `o_n + r (G(o_n) - o_n)` in HEARD time. Centering acts on the mean and
//! correction on the deviation from it, so the two commute (R8).
//!
//! Ownership: the model lane.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range as Span;
use std::sync::Arc;

use crate::analysis::{rescale, Analysis};
use crate::model::{give, pct, settle, signed, Anchor, ClipEdits, Edge, NoteRow, TrackMacros, VibratoMode, MAX_SHIFT_C, NOT_A_NOTE, TARGET_LOCKED};
use crate::scale::{self, KeyScale};
use crate::{detmath, shape};

/// **Source frames to heard seconds, and back.**
///
/// The host's implementation goes through the clip's placement (`start_s`,
/// `offset_s`, loop passes folded to the first), its stretch, and its warp
/// at `warp_rate`, and must agree with `warp::project_frame` (a cross-crate
/// pin in the binary). The two directions must be inverse to within a
/// frame wherever the map is monotonic.
pub trait TimeMap {
    /// Where source frame `src_frame` (at the analysis rate) is heard, in
    /// timeline seconds.
    fn heard_s(&self, src_frame: f64) -> f64;
    /// Which source frame is heard at `heard_s`.
    fn src_frame(&self, heard_s: f64) -> f64;
}

/// **A clip with no warp**: placed at `start_s`, trimmed by `offset_frames`,
/// played at `speed`. A warped clip's map is the host's to write.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearMap {
    /// Where the clip starts on the timeline, seconds.
    pub start_s: f64,
    /// The trim: the source frame heard at `start_s`.
    pub offset_frames: f64,
    /// The analysis rate the frames count at.
    pub rate: u32,
    /// Source seconds per heard second: 1.0 unstretched, 0.5 for a clip
    /// stretched to twice its length.
    pub speed: f64,
}

impl TimeMap for LinearMap {
    fn heard_s(&self, src_frame: f64) -> f64 {
        self.start_s + (src_frame - self.offset_frames) / (f64::from(self.rate.max(1)) * self.speed)
    }

    fn src_frame(&self, heard_s: f64) -> f64 {
        self.offset_frames + (heard_s - self.start_s) * f64::from(self.rate.max(1)) * self.speed
    }
}

/// **A pitch change over a span of source frames.**
///
/// `delta_c[i]` is the change in cents at hop `hop0 + i` (centred on source
/// frame `(hop0 + i) * hop_s * rate`); between hops the renderer
/// interpolates linearly. The region is `[start, end)`; outside every region
/// the renderer returns the source bits exactly (R2). [`compose`] keeps
/// regions sorted, non-overlapping, and covered by their hops, with the
/// first and last delta 0.0 so a region never begins or ends on a step.
#[derive(Debug, Clone, PartialEq)]
pub struct PitchRegion {
    pub start: u64,
    pub end: u64,
    pub hop0: u64,
    pub delta_c: Arc<[f32]>,
}

/// **One time anchor**: source frame `src` is heard where source frame
/// `dst` is heard now. The convention of `warp::Anchor { from, to }`:
/// sorted by `src`, strictly increasing, `dst` non-decreasing (monotonic),
/// linear between anchors, the identity outside them (an empty list is no
/// time edit). Both at the analysis rate.
///
/// [`compose`] promises more, so that a list means the same thing to a reader
/// that carries the last anchor's move over the tail (`warp::warp` does) as to
/// one that takes the identity there: `dst` is STRICTLY increasing too, every
/// stretch between two anchors runs at half to twice its speed, and the list
/// opens and closes on an anchor that has not moved. The one exception is a
/// file whose first or last note asks for more than its lead-in or tail can
/// give: then the file's own first frame, or its last hop, moves with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimeAnchor {
    pub src: u64,
    pub dst: u64,
}

/// **What to render for one clip.**
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub pitch: Vec<PitchRegion>,
    pub anchors: Vec<TimeAnchor>,
}

/// One step of the FNV-1a-style fold the signatures use.
fn fold(h: u64, w: u64) -> u64 {
    (h ^ w).wrapping_mul(0x0000_0100_0000_01b3)
}

const SIG_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

impl Plan {
    /// **Whether the pitch half changes nothing**: no region carries a
    /// nonzero delta. Then [`crate::render::render`] answers `None`.
    #[must_use]
    pub fn pitch_is_identity(&self) -> bool {
        self.pitch.iter().all(|r| r.delta_c.iter().all(|d| *d == 0.0))
    }

    /// **Whether the plan changes nothing at all**: no pitch, and every
    /// anchor on itself. The host then plays the decoded `Arc` with no
    /// Melody stage (R1).
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.pitch_is_identity() && self.anchors.iter().all(|a| a.src == a.dst)
    }

    /// **The pitch half's signature**: the melody render's cache key (with
    /// [`crate::ALGO`], the analysis content and the rate, which the host
    /// adds). Bit-exact: equal plans give equal keys.
    #[must_use]
    pub fn pitch_sig(&self) -> u64 {
        let mut h = fold(SIG_BASIS, self.pitch.len() as u64);
        for r in &self.pitch {
            h = fold(h, r.start);
            h = fold(h, r.end);
            h = fold(h, r.hop0);
            h = fold(h, r.delta_c.len() as u64);
            for d in r.delta_c.iter() {
                h = fold(h, u64::from(d.to_bits()));
            }
        }
        h
    }

    /// **The whole plan's signature**: pitch and time. The warp and stretch
    /// keys downstream take this one, so a time edit re-keys them while the
    /// pitch render (keyed by [`Self::pitch_sig`]) is reused.
    #[must_use]
    pub fn sig(&self) -> u64 {
        let mut h = fold(self.pitch_sig(), self.anchors.len() as u64);
        for a in &self.anchors {
            h = fold(h, a.src);
            h = fold(h, a.dst);
        }
        h
    }
}

impl Plan {
    /// **The same plan for a decode of the same audio at another rate**: what
    /// an export at `to` renders, when the plan was composed at `from` (R10,
    /// heard is exported). The deltas are per hop, and hops are seconds, so
    /// they are the same `Arc`s; only the frames move.
    ///
    /// A region is rounded inward, so its hops still cover it. Anchors stay
    /// strictly increasing on both sides even where two of them round onto one
    /// frame, so no note is lost to `warp`'s clean-up at the other rate.
    #[must_use]
    pub fn at_rate(&self, from: u32, to: u32) -> Plan {
        if from == to || from == 0 || to == 0 {
            return self.clone();
        }
        let (f, t) = (u128::from(from), u128::from(to));
        let pitch = self
            .pitch
            .iter()
            .map(|r| {
                let start = (u128::from(r.start) * t).div_ceil(f) as u64;
                let end = (u128::from(r.end) * t / f) as u64;
                PitchRegion { start, end: end.max(start), hop0: r.hop0, delta_c: Arc::clone(&r.delta_c) }
            })
            .collect();
        let mut anchors: Vec<TimeAnchor> = Vec::with_capacity(self.anchors.len());
        for a in &self.anchors {
            let (mut src, mut dst) = (rescale(a.src, from, to), rescale(a.dst, from, to));
            if let Some(last) = anchors.last() {
                (src, dst) = (src.max(last.src + 1), dst.max(last.dst + 1));
            }
            anchors.push(TimeAnchor { src, dst });
        }
        Plan { pitch, anchors }
    }
}

/// How long correction takes to come in after a note's attack, and to leave
/// before its release, seconds.
const GATE_S: f64 = 0.030;
/// How far past a note its shift reaches while the voice sounds on with no
/// note there (the scoop before it, the fall after it), seconds: the length
/// under which the analysis would not have called it a note of its own.
const HOLD_S: f64 = 0.100;
/// A hop this far from its note's centre, cents, is the tracker's slip and not
/// the singer's drift: it is nearer the octave than the note.
const SLIP_C: f64 = 600.0;
/// A stretch of a voiced run this long with nothing to change ends a region,
/// seconds, so an untouched note between two shifted ones keeps its own bits.
/// Shorter, and the renderer would only cross-fade out and straight back in.
const SPLIT_S: f64 = 0.050;

/// **The plan for one clip.**
///
/// `edits` is the clip's `extra["melody"]` (`None` while unedited: the
/// detection's own notes stand in, untouched); `macros` its track's entry
/// (`None` or neutral: no macro). `map` places the clip on the timeline;
/// `grid(t)` is the captured grid's nearest line to heard second `t`, asked
/// only while some quantize percentage is above zero. A baked clip
/// ([`ClipEdits::baked`]) takes its note edits but no macro (D14), the notes'
/// own percentages included. No edits and neutral macros give
/// [`Plan::is_identity`].
///
/// The plan's frames count at the analysis's rate whatever rate the edits were
/// written at. A pure function: the same inputs give the same bits.
///
/// **What it costs.** Everything but the drift is a pass over the hops, a tenth
/// of a millisecond for a long take. The drift is [`shape::decompose`], a
/// millisecond or more for each note that a correction with the vibrato kept
/// acts on: a caller that asks every frame keeps a [`Drifts`] and calls
/// [`compose_with`].
#[must_use]
pub fn compose(
    analysis: &Analysis,
    edits: Option<&ClipEdits>,
    macros: Option<&TrackMacros>,
    map: &dyn TimeMap,
    grid: &dyn Fn(f64) -> f64,
) -> Plan {
    compose_with(&mut Drifts::default(), analysis, edits, macros, map, grid)
}

/// **The notes' drifts, kept from one [`compose_with`] to the next**: the one
/// thing in a plan that is slow to work out, and nothing a hand on a macro or
/// a note's bar changes. One per clip.
///
/// A drift is a function of the analysis's curves, where the note's vowel and
/// end are, and its centre, and that is what it is kept under. The curves are
/// compared as the same `Arc`s: another analysis, whatever it is of, starts
/// over.
#[derive(Debug, Clone, Default)]
pub struct Drifts {
    curves: Option<(Arc<[f32]>, Arc<[u8]>, Arc<[i8]>)>,
    /// `(vowel, end, centre_mc)` to how far the slow curve is from the centre
    /// at each hop of the note, cents; empty for a note with no pitch.
    notes: BTreeMap<(u64, u64, i32), Vec<f64>>,
}

impl Drifts {
    fn key(r: &NoteRow) -> (u64, u64, i32) {
        (r.vowel, r.end, r.centre_mc)
    }

    /// Work out what is missing of `rows`, and forget what is from another
    /// analysis (or from far more slices ago than the clip has notes).
    fn learn<'a>(&mut self, a: &Analysis, rows: impl Iterator<Item = &'a NoteRow> + Clone) {
        let same = self.curves.as_ref().is_some_and(|(f, v, e)| Arc::ptr_eq(f, &a.f0_cents) && Arc::ptr_eq(v, &a.voiced) && Arc::ptr_eq(e, &a.energy_db));
        if !same || self.notes.len() > 4 * rows.clone().count() + 64 {
            self.notes.clear();
            self.curves = Some((Arc::clone(&a.f0_cents), Arc::clone(&a.voiced), Arc::clone(&a.energy_db)));
        }
        let new: Vec<&NoteRow> = rows.filter(|r| !self.notes.contains_key(&Self::key(r))).collect();
        if new.is_empty() {
            return;
        }
        // Two things are taken out of the curve before anything is measured on
        // it. The tracker's slips: one octave error of 50 ms would otherwise
        // bend the whole note toward it, and flattening it would sing it. And
        // each note's attack and release: a drift is so slow a curve that the
        // glide in from the note before smears a tenth of a second into it, and
        // correcting that smear bent the note away from the pitch it had
        // already reached.
        let edges = [shape::ATTACK_S, shape::RELEASE_S].map(|s| (s / a.hop_s).round() as usize);
        let mut kept = a.f0_cents.to_vec();
        for r in &new {
            let hops = a.hops_in(r.vowel, r.end);
            let core = hops.start + edges[0]..hops.end.saturating_sub(edges[1]);
            for h in hops {
                if !core.contains(&h) || slipped(kept[h], r) {
                    kept[h] = f32::NAN;
                }
            }
        }
        let heard = Analysis { f0_cents: Arc::from(kept), ..a.clone() };
        for r in new {
            let s = shape::decompose(&heard, r.vowel, r.end);
            let off = f64::from(s.centre_c) - f64::from(r.centre_mc) / 1000.0;
            let drift = if off.is_finite() { s.drift.iter().map(|d| f64::from(*d) + off).collect() } else { Vec::new() };
            self.notes.insert(Self::key(r), drift);
        }
    }
}

/// Whether the curve at a hop is the tracker's slip and not the note's pitch.
fn slipped(cents: f32, r: &NoteRow) -> bool {
    (f64::from(cents) - f64::from(r.centre_mc) / 1000.0).abs() > SLIP_C
}

/// [`compose`], to the bit, with the drifts it needs kept in `drifts`: what the
/// editor's preview calls every frame.
#[must_use]
pub fn compose_with(
    drifts: &mut Drifts,
    analysis: &Analysis,
    edits: Option<&ClipEdits>,
    macros: Option<&TrackMacros>,
    map: &dyn TimeMap,
    grid: &dyn Fn(f64) -> f64,
) -> Plan {
    if analysis.rate == 0 {
        return Plan::default();
    }
    let edits = match edits {
        Some(e) if e.rate == analysis.rate => Cow::Borrowed(e),
        Some(e) => Cow::Owned(e.at_rate(analysis.rate)),
        // The same rows an edit would begin from, so a clip's first edit
        // re-renders nothing but what it changed.
        None => Cow::Owned(ClipEdits::snapshot_from(analysis)),
    };
    let macros = macros.cloned().unwrap_or_default();
    let asked: Vec<Asked> = edits.notes.iter().map(|r| Asked::of(r, &macros, edits.baked)).collect();
    Plan {
        pitch: pitch_regions(drifts, analysis, &edits.notes, &asked, &macros),
        anchors: time_anchors(analysis, &edits.notes, &asked, &macros, map, grid),
    }
}

/// **The percentages one note is under**: its own where it has them, else its
/// track's.
#[derive(Debug, Clone, Copy, Default)]
struct Asked {
    center: f64,
    correct: f64,
    quantize: f64,
}

impl Asked {
    fn of(row: &NoteRow, track: &TrackMacros, baked: bool) -> Self {
        if baked || row.flags & NOT_A_NOTE != 0 {
            return Self::default();
        }
        let own = row.ovr.unwrap_or_default();
        let of = |own: Option<f32>, track: f32| f64::from(pct(own.unwrap_or(track)));
        Self { center: of(own.center, track.center), correct: of(own.correct, track.correct), quantize: of(own.quantize, track.quantize) }
    }
}

/// `0` below 0, `1` above 1, a raised cosine between.
fn raised_cosine(x: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else if x >= 1.0 {
        1.0
    } else {
        0.5 - 0.5 * detmath::cos(std::f64::consts::PI * x)
    }
}

// ── pitch ──────────────────────────────────────────────────────────────────

/// **What centering and the hand ask of a whole note**: `m + p (T - (c + m))`,
/// cents.
fn note_shift(row: &NoteRow, center: f64, key: Option<&KeyScale>) -> f64 {
    if row.flags & NOT_A_NOTE != 0 {
        return 0.0;
    }
    let shift = f64::from(row.shift_c.clamp(-MAX_SHIFT_C, MAX_SHIFT_C));
    if center == 0.0 || row.flags & TARGET_LOCKED != 0 {
        // A locked target is where the note already is, so centering has
        // nowhere to take it.
        return shift;
    }
    let sung = f64::from(row.centre_mc) / 1000.0 + shift;
    shift + center * (f64::from(scale::target_c(sung as f32, key)) - sung)
}

/// **Where the centre of a note is put**, cents of MIDI: by the hand and by
/// the centering it is under, its own or its track's. A clip that is `baked`
/// is under none ([`compose`]).
#[must_use]
pub fn tuned_c(row: &NoteRow, macros: &TrackMacros, baked: bool) -> f64 {
    f64::from(row.centre_mc) / 1000.0 + note_shift(row, Asked::of(row, macros, baked).center, macros.key.as_ref())
}

/// A stretch of a voiced run that holds one shift; between two of them the
/// shift is blended.
struct Plateau {
    hops: Span<usize>,
    cents: f64,
}

/// **The pitch half**: a delta per hop, cut into regions.
fn pitch_regions(drifts: &mut Drifts, a: &Analysis, rows: &[NoteRow], asked: &[Asked], macros: &TrackMacros) -> Vec<PitchRegion> {
    let shifts: Vec<f64> = rows.iter().zip(asked).map(|(r, q)| note_shift(r, q.center, macros.key.as_ref())).collect();
    if shifts.iter().all(|s| *s == 0.0) && asked.iter().all(|q| q.correct == 0.0) {
        return Vec::new();
    }
    let n = a.hops();
    let mut delta = vec![0.0f32; n];
    let mut runs: Vec<Span<usize>> = Vec::new();
    let mut k = 0;
    let mut h = 0;
    while h < n {
        if !a.f0_cents[h].is_finite() {
            h += 1;
            continue;
        }
        let start = h;
        while h < n && a.f0_cents[h].is_finite() {
            h += 1;
        }
        // The notes this run of voiced hops passes through.
        let spans = |j: usize| rows.get(j).map(|r| a.hops_in(r.start, r.end));
        while spans(k).is_some_and(|s| s.end <= start) {
            k += 1;
        }
        let mut last = k;
        while spans(last).is_some_and(|s| s.start < h) {
            last += 1;
        }
        if last > k {
            hold_shifts(a, &rows[k..last], &shifts[k..last], start..h, &mut delta);
            runs.push(start..h);
        }
    }
    correct_drift(drifts, a, rows, asked, macros.vibrato, &mut delta);
    // The first and the last hop have nothing beyond them to come from or to
    // go to, so they are where a region can begin and end.
    for h in [0, n.saturating_sub(1)] {
        if let Some(d) = delta.get_mut(h) {
            *d = 0.0;
        }
    }
    runs.into_iter().flat_map(|run| cut_regions(a, &delta, run)).collect()
}

/// **The notes' whole shifts over one voiced run.** Each note holds its own
/// over its core (attack and release left out, as its centre is), and two
/// notes sung without a gap meet in one raised cosine from core to core, so
/// the voice glides between them as it was sung gliding. A stretch of the run
/// that belongs to no note takes the shift of the note it leads to or falls
/// from; one longer than [`HOLD_S`] takes it fading, down to nothing that far
/// from the note, and what is further off is left alone. So is all of a row
/// marked as not a note: its neighbour's shift is gone before it begins.
fn hold_shifts(a: &Analysis, rows: &[NoteRow], shifts: &[f64], run: Span<usize>, delta: &mut [f32]) {
    if shifts.iter().all(|s| *s == 0.0) {
        return;
    }
    let hops = |s: f64| (s / a.hop_s).round() as usize;
    let (attack, release, hold) = (hops(shape::ATTACK_S), hops(shape::RELEASE_S), hops(HOLD_S));
    let mut flats: Vec<Plateau> = Vec::with_capacity(2 * rows.len() + 1);
    // Where the last note ended, `None` before the first.
    let mut from: Option<usize> = None;
    // The part of the stretch between two notes that is too far from either,
    // if there is any: the note before it then holds its shift to its edge.
    let nobody = |flats: &mut Vec<Plateau>, from: Option<usize>, to: Option<usize>| -> bool {
        let start = from.map_or(run.start, |f| f + hold);
        let end = to.map_or(run.end, |t| t.saturating_sub(hold));
        if start >= end {
            return false;
        }
        if let (Some(note), Some(edge)) = (flats.last_mut(), from) {
            note.hops.end = edge;
        }
        flats.push(Plateau { hops: start..end, cents: 0.0 });
        true
    };
    for (r, &cents) in rows.iter().zip(shifts) {
        let whole = a.hops_in(r.start, r.end);
        let here = whole.start.max(run.start)..whole.end.min(run.end);
        if here.is_empty() {
            continue;
        }
        let alone = nobody(&mut flats, from, Some(here.start));
        let core = if r.flags & NOT_A_NOTE != 0 {
            here.clone()
        } else {
            // A note too short to have a core holds its shift at its middle.
            let mid = whole.start + whole.len() / 2;
            let first = if alone { here.start } else { (whole.start + attack).min(mid).clamp(here.start, here.end - 1) };
            let past = whole.end.saturating_sub(release).max(mid + 1).clamp(first + 1, here.end);
            first..past
        };
        flats.push(Plateau { hops: core, cents });
        from = Some(here.end);
    }
    nobody(&mut flats, from, None);
    let mut at = run.start;
    let mut prev = flats.first().map_or(0.0, |f| f.cents);
    for f in &flats {
        let blend = f.hops.start.saturating_sub(at);
        for i in 0..blend {
            let w = if f.cents == prev { 1.0 } else { raised_cosine((i + 1) as f64 / (blend + 1) as f64) };
            delta[at + i] = (prev + (f.cents - prev) * w) as f32;
        }
        for d in &mut delta[f.hops.clone()] {
            *d = f.cents as f32;
        }
        (at, prev) = (f.hops.end, f.cents);
    }
    for d in &mut delta[at..run.end] {
        *d = prev as f32;
    }
}

/// **Correction**: `- q g(t) D(t)` on every voiced hop of every note it acts
/// on, `D` how far the note's slow curve is from its centre, or, when the
/// track flattens vibrato too, how far the curve itself is. The gate `g` is
/// zero over the attack and the release, so a scoop, a fall and the glide
/// between two notes stay as they were sung.
fn correct_drift(drifts: &mut Drifts, a: &Analysis, rows: &[NoteRow], asked: &[Asked], vibrato: VibratoMode, delta: &mut [f32]) {
    let acted = rows.iter().zip(asked).filter(|(_, q)| q.correct > 0.0);
    if vibrato == VibratoMode::Keep && acted.clone().next().is_some() {
        drifts.learn(a, acted.clone().map(|(r, _)| r));
    }
    for (r, q) in acted {
        let hops = a.hops_in(r.vowel, r.end);
        let c = f64::from(r.centre_mc) / 1000.0;
        let off: Cow<'_, [f64]> = match vibrato {
            VibratoMode::Keep => Cow::Borrowed(drifts.notes.get(&Drifts::key(r)).map_or(&[], |d| &d[..])),
            VibratoMode::Flatten => {
                // A hop with no pitch of its own goes on as the last one did.
                let mut last = 0.0;
                hops.clone()
                    .map(|h| {
                        let f = a.f0_cents[h];
                        if f.is_finite() && !slipped(f, r) {
                            last = f64::from(f) - c;
                        }
                        last
                    })
                    .collect()
            }
        };
        if off.is_empty() {
            continue;
        }
        let len = hops.len();
        for (i, h) in hops.enumerate().filter(|(_, h)| a.f0_cents[*h].is_finite()) {
            let since = i as f64 * a.hop_s - shape::ATTACK_S;
            let until = (len - 1 - i) as f64 * a.hop_s - shape::RELEASE_S;
            let gate = raised_cosine(since.min(until) / GATE_S);
            delta[h] = (f64::from(delta[h]) - q.correct * gate * off[i]) as f32;
        }
    }
}

/// **One voiced run's deltas as regions**, each opening and closing on a hop
/// that changes nothing: the unvoiced hop either side of the run, or a hop of
/// it that nothing asked to move.
fn cut_regions(a: &Analysis, delta: &[f32], run: Span<usize>) -> Vec<PitchRegion> {
    let split = (SPLIT_S / a.hop_s).round() as usize;
    let mut out = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    let mut close = |open: Option<(usize, usize)>| {
        if let Some((first, last)) = open {
            // Neither end of the curve carries a delta, so both have a
            // neighbour.
            let (first, last) = (first - 1, last + 1);
            out.push(PitchRegion {
                start: (first as f64 * a.hop_frames()).ceil() as u64,
                end: (last as f64 * a.hop_frames()).floor() as u64,
                hop0: first as u64,
                delta_c: Arc::from(&delta[first..=last]),
            });
        }
    };
    for h in run {
        if delta[h] == 0.0 {
            continue;
        }
        open = match open {
            Some((first, last)) if h - last <= split => Some((first, h)),
            before => {
                close(before);
                Some((h, h))
            }
        };
    }
    close(open);
    out
}

// ── time ───────────────────────────────────────────────────────────────────

/// Who chooses first where two edges want what only one can have: what was not
/// asked to move (every onset that stays, and both ends of a row marked as not
/// a note), then the onsets that move, then the ends, then the file's own two
/// ends. So a note nobody touched begins where it was sung whatever happens
/// around it, and its end gives way only to a neighbour's onset that cannot
/// reach its place on the rest between them alone, just as it does to the hand
/// ([`ClipEdits::set_start`]).
const STAYS: u8 = 0;
const ONSET: u8 = 1;
const END: u8 = 2;
const FILE: u8 = 3;

/// **The time half**: each note's start, the end of its head and its end, as
/// anchors ([`settle`]), or nothing when nothing moves.
fn time_anchors(a: &Analysis, rows: &[NoteRow], asked: &[Asked], macros: &TrackMacros, map: &dyn TimeMap, grid: &dyn Fn(f64) -> f64) -> Vec<TimeAnchor> {
    if rows.iter().zip(asked).all(|(r, q)| q.quantize == 0.0 && (r.keeps_time() || r.flags & NOT_A_NOTE != 0)) {
        return Vec::new();
    }
    // The last place an anchor stands: a hop before the end, so that the
    // decode at another rate, a frame shorter than this one may be, still has
    // a frame under it.
    let last = signed(a.frames) - 1 - a.hop_frames().ceil() as i64;
    let mut srcs: Vec<i64> = vec![0];
    let mut edges: Vec<Edge> = vec![Edge { want: 0, tier: FILE, room: (0, 0) }];
    for (r, q) in rows.iter().zip(asked) {
        let (start, end) = (signed(r.start), signed(r.end).min(last));
        let head = signed(r.head_end(a.rate));
        let before = srcs[srcs.len() - 1];
        if start < before || end <= start {
            continue;
        }
        let ghost = r.flags & NOT_A_NOTE != 0;
        let (mut t_start, mut t_end) = if ghost { (start, end) } else { (signed(r.t_start), signed(r.t_end) - (signed(r.end) - end)) };
        if q.quantize > 0.0 {
            let onset = match macros.anchor {
                Anchor::Vowel => signed(r.vowel) - start,
                Anchor::Consonant => 0,
            };
            let (by_start, by_end) = quantize(q.quantize, t_start + onset, t_end, map, grid);
            t_start += by_start;
            if macros.keep_dur {
                t_end += by_end;
            }
        }
        let onset = Edge { want: t_start, tier: if t_start == start { STAYS } else { ONSET }, room: give(start - before) };
        if start == before {
            // One edge shared with the note before (or with the file's first
            // frame): the onset is the one a listener hears, so it speaks,
            // unless what ends here was not to be touched.
            let shared = edges.len() - 1;
            if edges[shared].tier != STAYS {
                edges[shared] = Edge { room: edges[shared].room, ..onset };
            }
        } else {
            srcs.push(start);
            edges.push(onset);
        }
        let headed = head > start && head < end;
        if headed {
            srcs.push(head);
            edges.push(Edge { want: t_start + head - start, tier: onset.tier, room: (head - start, head - start) });
        }
        let room = if headed { r.rest_room(end as u64, a.rate) } else { give(end - start) };
        srcs.push(end);
        edges.push(Edge { want: t_end, tier: if ghost { STAYS } else { END }, room });
    }
    let before = srcs[srcs.len() - 1];
    if before < last {
        srcs.push(last);
        edges.push(Edge { want: last, tier: FILE, room: give(last - before) });
    }
    let to = settle(&edges);
    let moved = |i: usize| srcs.get(i).zip(to.get(i)).is_some_and(|(s, t)| s != t);
    // Only what moved, and the pin either side of it.
    (0..srcs.len())
        .filter(|&i| moved(i) || moved(i + 1) || (i > 0 && moved(i - 1)))
        .map(|i| TimeAnchor { src: srcs[i] as u64, dst: to[i] as u64 })
        .collect()
}

/// **How far the rhythm macro takes a note**, frames, for its start and for
/// its end: the anchor point at frame `onset` goes `r` of the way to the grid
/// in heard time, and the end is heard as much later as the onset is (two
/// numbers, because a clip already warped does not turn heard time into frames
/// at one speed).
fn quantize(r: f64, onset: i64, end: i64, map: &dyn TimeMap, grid: &dyn Fn(f64) -> f64) -> (i64, i64) {
    let heard = map.heard_s(onset as f64);
    let by = r * (grid(heard) - heard);
    let moved = |frame: i64| {
        let to = map.src_frame(map.heard_s(frame as f64) + by) - frame as f64;
        // A map or a grid with no answer moves nothing.
        if to.is_finite() { to.round() as i64 } else { 0 }
    };
    let far = signed(u64::MAX);
    (moved(onset).clamp(-far, far), moved(end).clamp(-far, far))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(delta: &[f32]) -> PitchRegion {
        PitchRegion { start: 0, end: 2400, hop0: 0, delta_c: Arc::from(delta.to_vec()) }
    }

    #[test]
    fn a_linear_map_goes_there_and_back() {
        let m = LinearMap { start_s: 10.0, offset_frames: 4800.0, rate: 48_000, speed: 0.5 };
        assert!((m.heard_s(4800.0) - 10.0).abs() < 1e-12);
        assert!((m.heard_s(4800.0 + 48_000.0) - 12.0).abs() < 1e-12, "half speed: one source second is two heard");
        for f in [0.0, 1234.5, 96_000.0] {
            assert!((m.src_frame(m.heard_s(f)) - f).abs() < 1e-6);
        }
    }

    #[test]
    fn identity_means_nothing_audible_and_the_signatures_see_everything() {
        let empty = Plan::default();
        assert!(empty.is_identity() && empty.pitch_is_identity());
        let zeros = Plan { pitch: vec![region(&[0.0, 0.0, 0.0])], anchors: vec![TimeAnchor { src: 5, dst: 5 }] };
        assert!(zeros.is_identity(), "zero deltas and anchors on themselves change nothing");
        let pitch = Plan { pitch: vec![region(&[0.0, 30.0, 0.0])], anchors: vec![] };
        assert!(!pitch.is_identity() && !pitch.pitch_is_identity());
        let time = Plan { pitch: vec![], anchors: vec![TimeAnchor { src: 5, dst: 9 }] };
        assert!(!time.is_identity() && time.pitch_is_identity());

        assert_ne!(pitch.pitch_sig(), zeros.pitch_sig());
        let mut nudged = pitch.clone();
        nudged.pitch[0].delta_c = Arc::from(vec![0.0, 30.000_002, 0.0]);
        assert_ne!(nudged.pitch_sig(), pitch.pitch_sig(), "one ulp moves the key");
        let mut timed = pitch.clone();
        timed.anchors.push(TimeAnchor { src: 1, dst: 2 });
        assert_eq!(timed.pitch_sig(), pitch.pitch_sig(), "a time edit leaves the pitch render's key alone");
        assert_ne!(timed.sig(), pitch.sig(), "and moves the whole plan's");
        assert_eq!(pitch.clone().sig(), pitch.sig());
    }
}
