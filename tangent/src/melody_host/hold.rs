//! **A note held down in the Melody window, made and handed to its track.**
//!
//! The window says which note is held, once a frame
//! (`TangentApp::melody_hold`), and [`HoldDesk::tick`] agrees with it: it
//! names the press to the engine, has the note made on a thread of its own,
//! hands it over when it is there, and lets go when the window does. There is
//! no message to lose anywhere on the way, and nothing here is in the
//! document.
//!
//! **What is heard is the note as the song plays it.** [`make`] composes the
//! clip's own plan, with the hand's edits where a drag is under way, takes the
//! note's regions from the ones the desk keeps ([`Patches`]) or renders them
//! there, and puts a short piece of the take round the note through the one
//! chain every clip goes through (`desktop::stretched_clip_audio`): the same
//! pitch, the same moves in time, the same quantize and stretch, for a second
//! of audio and not for the whole take. The piece is a take of its own, with
//! its own analysis, plan and warp ([`Piece`]), so a stage that is added to
//! that chain is in here without another word. What a stage decides by the
//! whole of what it is handed, a second of it would decide otherwise, so that
//! is decided here on the whole take ([`Verdict`]).
//!
//! Then the round is made (`tangent_melody::sustain`), so that the note goes
//! on when its own sound ends, and the engine plays the whole
//! (`crate::held_note`).

use tangent_melody::analysis::Detected;
use tangent_melody::plan::TimeAnchor;
use tangent_melody::{hz_of_cents, sustain};
use tangent_ui::melody::{Held, Sounding};

use super::*;
use crate::engine_bridge::LaneAt;
use crate::held_note::HeldNote;
use crate::instrument::Engine;
use crate::stretch::Mode;
use crate::warp::Fit;

/// How much of the take is rendered on either side of a note, seconds: more
/// than any stage reads past the piece it is on.
const ROUND_S: f64 = 0.3;
/// **How far past that a piece goes to have the song's moves in time whole**,
/// seconds: a move may run from one note through the rest after it, and half
/// of one is played another way than the whole. Moves can hang together over
/// the length of a take, and further than this nobody hears the difference.
const REACH_S: f64 = 3.0;
/// What the time stage hears of the take on either side of a move, seconds:
/// it asks how loud the 200 ms beside one are, and a hop.
const BESIDE_S: f64 = 0.22;
/// A press waits this long for the note as the song plays it before the take
/// as it was recorded stands in for it.
const PATIENCE: Duration = Duration::from_millis(60);
/// How soon a note that has been handed over is looked for again: the window
/// marks it when it sounds and not when it was asked for.
const SOON: Duration = Duration::from_millis(20);
/// How often a hold is said again while nothing moves: often enough that the
/// engine never takes the window for gone (`held_note::LAPSE_S`).
const AGAIN: Duration = Duration::from_millis(500);
/// Less of a note than this inside its clip's trim is not worth listening to:
/// the note is heard whole then.
const LEAST_S: f64 = 0.03;
/// Further than this from where a voice mostly is, cents, a note's centre is
/// not where that voice is held.
const ASTRAY_C: f64 = 300.0;

/// **Everything one held note is made from**, for the thread that makes it.
struct Order {
    id: u32,
    at: LaneAt,
    clip: ArrClip,
    path: PathBuf,
    source: Arc<Clip>,
    heard: Arc<Listened>,
    /// The hand's edits, `None` for the clip's own.
    edits: Option<Arc<ClipEdits>>,
    macros: TrackMacros,
    maps: (TempoMap, MeterMap),
    /// `[start, vowel, end]` at `note_rate`.
    note: [u64; 3],
    note_rate: u32,
    patches: Arc<Patches>,
    /// The first of its press: nothing sounds yet, so the take may have to
    /// stand in.
    first: bool,
}

/// One render that came back.
struct Made {
    note: Arc<HeldNote>,
    /// The take as recorded, for a press that has nothing else yet.
    stand_in: bool,
}

/// The maker's desk: the newest order, and what came of the ones before it.
#[derive(Default)]
struct Bench {
    /// One place: an order nobody has begun on is of a pitch the hand has
    /// left.
    order: Mutex<(Option<Box<Order>>, bool)>,
    bell: Condvar,
    made: Mutex<Vec<Made>>,
    /// The class its thread answered to while it made something.
    #[cfg(test)]
    was: Mutex<Vec<Option<Class>>>,
}

/// A press as the host sees it.
struct Now {
    /// The window's number for it, and the engine's. The engine's own, because
    /// the window counts from the top each time it is opened.
    press: u64,
    id: u32,
    file: String,
    at: Option<LaneAt>,
    /// What the last order was made from.
    asked: Option<(ArrClip, Option<Arc<ClipEdits>>, TrackMacros, u64)>,
    since: Instant,
    /// A note the engine had no room for yet.
    owed: Option<Arc<HeldNote>>,
    stand_in: Option<Arc<HeldNote>>,
    /// Something has been handed over.
    sent: bool,
}

/// What a hold needs of the desk this frame.
pub(crate) struct Seam<'a> {
    pub engine: Option<&'a mut Engine>,
    /// Where a track's lane is in that engine.
    pub lane: &'a dyn Fn(usize) -> Option<LaneAt>,
    /// The decode a clip plays from, and its file.
    pub source: &'a dyn Fn(&ArrClip) -> Option<(PathBuf, Arc<Clip>)>,
    /// Why nothing may sound now, in a sentence.
    pub busy: Option<&'static str>,
}

/// **The host's half of a held note**: see the module header.
#[derive(Default)]
pub(crate) struct HoldDesk {
    bench: Arc<Bench>,
    hired: bool,
    ids: u32,
    now: Option<Now>,
}

impl HoldDesk {
    /// **Agree with the window**, once a frame and after it has drawn.
    pub fn tick(&mut self, app: &mut TangentApp, melody: &MelodyHost, seam: Seam<'_>, wake: &egui::Context, now: Instant) {
        let sounding = self.agree(app.melody_hold(), app, melody, seam, wake, now);
        if app.set_melody_sounding(sounding) {
            wake.request_repaint();
        }
    }

    fn agree(&mut self, held: Option<&Held>, app: &TangentApp, melody: &MelodyHost, seam: Seam<'_>, wake: &egui::Context, now: Instant) -> Sounding {
        let Seam { mut engine, lane, source, busy } = seam;
        if let Some(e) = engine.as_deref_mut().filter(|_| self.ids > 0) {
            e.sweep_held();
        }
        let Some(held) = held else {
            if self.now.take().is_some() {
                if let Some(e) = engine {
                    e.hold(0);
                }
                // What is still on the bench is for nobody.
                locked(&self.bench.order).0 = None;
            }
            return Sounding::Silent;
        };
        let clip = app.arrangement().clips.iter().find(|c| c.id == held.clip);
        let Some(engine) = engine else {
            self.end(None);
            return Sounding::Refused(held.press, "No sound device is open.".to_owned());
        };
        if self.now.as_ref().is_none_or(|n| n.press != held.press) {
            self.ids = self.ids.checked_add(1).unwrap_or(1);
            self.now = Some(Now {
                press: held.press,
                id: self.ids,
                file: clip.map(|c| c.path.clone()).unwrap_or_default(),
                at: clip.and_then(|c| lane(c.lane)),
                asked: None,
                since: now,
                owed: None,
                stand_in: None,
                sent: false,
            });
            engine.hold(self.ids);
        }
        let Some(n) = self.now.as_mut() else { return Sounding::Silent };
        // **Another engine than the one it was held on**, another song's clip
        // under the same number, a track that has gone or is another lane now:
        // the press is over, and the next one starts afresh. One that has been
        // ended is held by no engine, so this is what keeps it ended too.
        let stands = engine.held() == n.id
            && clip.is_some_and(|c| c.path == n.file && n.at.is_some() && lane(c.lane) == n.at);
        if !stands || busy.is_some() {
            self.end(Some(engine));
            return busy.map_or(Sounding::Silent, |why| Sounding::Refused(held.press, why.to_owned()));
        }
        engine.hold(n.id);
        if let (Some(clip), Some(at)) = (clip, n.at) {
            let macros = melody::macros(&melody::doc(app.arrangement()), held.track);
            let new = n.asked.as_ref().is_none_or(|(c, e, m, beat)| {
                (e.as_deref(), m, *beat) != (held.edits.as_deref(), &macros, melody.beat) || c != clip
            });
            if let Some(order) = new.then(|| melody.order(n.id, at, clip, held, &macros, source, n.asked.is_none())).flatten() {
                n.asked = Some((clip.clone(), held.edits.clone(), macros, melody.beat));
                self.hand(order, wake);
            }
        }
        let Some(n) = self.now.as_mut() else { return Sounding::Silent };
        for made in std::mem::take(&mut *locked(&self.bench.made)) {
            if made.note.hold != n.id {
                continue;
            }
            if made.stand_in {
                n.stand_in = Some(made.note);
            } else {
                (n.owed, n.stand_in, n.sent) = (Some(made.note), None, true);
            }
        }
        if !n.sent && now.saturating_duration_since(n.since) >= PATIENCE {
            if let Some(take) = n.stand_in.take() {
                (n.owed, n.sent) = (Some(take), true);
            }
        }
        if let Some(note) = n.owed.take() {
            n.owed = engine.hold_note(note).err();
        }
        let sounds = engine.held_sounds() == n.id;
        // A press on a desk whose device has stopped calling back is looked
        // at a while and then no more often than any other.
        let looks = !sounds && now.saturating_duration_since(n.since) < Duration::from_secs(1);
        wake.request_repaint_after(if n.owed.is_some() || looks { SOON } else { AGAIN });
        if sounds {
            Sounding::Press(held.press)
        } else {
            Sounding::Silent
        }
    }

    /// **End what is held, now**: the song is about to roll, or something is
    /// about to be written. The hand has to press again.
    pub fn let_go(&mut self, engine: Option<&mut Engine>) {
        if self.now.is_some() {
            self.end(engine);
        }
    }

    /// The press is over, whatever the hand still does: the engine holds
    /// nothing, and only a new press names it anything.
    fn end(&mut self, engine: Option<&mut Engine>) {
        if let Some(e) = engine {
            e.hold(0);
        }
        if let Some(n) = self.now.as_mut() {
            (n.owed, n.stand_in) = (None, None);
        }
    }

    /// Lay an order on the bench, over one nobody has begun on. With no
    /// thread to be had the note is made here: late, and still heard.
    fn hand(&mut self, order: Order, wake: &egui::Context) {
        if !self.hired {
            let (bench, wake) = (Arc::clone(&self.bench), wake.clone());
            // Somebody is holding a button down and listening for it.
            let hired = background::spawn("melody-hold", Class::UserInitiated, move || {
                let mut maker = Maker::default();
                while let Some(order) = bench.next() {
                    #[cfg(test)]
                    locked(&bench.was).push(background::own_class());
                    maker.serve(&order, &mut |made| {
                        locked(&bench.made).push(made);
                        wake.request_repaint();
                    });
                }
            });
            self.hired = hired.is_ok();
        }
        if !self.hired {
            Maker::default().serve(&order, &mut |made| locked(&self.bench.made).push(made));
            wake.request_repaint();
            return;
        }
        let mut slot = locked(&self.bench.order);
        // One that was to be the first of its press still is, with what the
        // hand has done since.
        let first = order.first || slot.0.as_ref().is_some_and(|o| o.first && o.id == order.id);
        slot.0 = Some(Box::new(Order { first, ..order }));
        drop(slot);
        self.bench.bell.notify_all();
    }
}

impl Drop for HoldDesk {
    fn drop(&mut self) {
        locked(&self.bench.order).1 = true;
        self.bench.bell.notify_all();
    }
}

impl Bench {
    fn next(&self) -> Option<Box<Order>> {
        let mut slot = locked(&self.order);
        loop {
            if slot.1 {
                return None;
            }
            if let Some(order) = slot.0.take() {
                return Some(order);
            }
            slot = self.bell.wait(slot).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

impl MelodyHost {
    /// **What a held note is made from**, or `None` while something of it is
    /// not there yet: the file still being read, or listened to again.
    #[allow(clippy::too_many_arguments)]
    fn order(
        &self,
        id: u32,
        at: LaneAt,
        clip: &ArrClip,
        held: &Held,
        macros: &TrackMacros,
        source: &dyn Fn(&ArrClip) -> Option<(PathBuf, Arc<Clip>)>,
        first: bool,
    ) -> Option<Order> {
        let (path, source) = source(clip)?;
        let heard = self.singers.get(&clip.id)?.heard.as_ref()?;
        self.about(heard, &path, &source, &mut Prints::default()).then(|| Order {
            id,
            at,
            clip: clip.clone(),
            path,
            source,
            heard: Arc::clone(heard),
            edits: held.edits.clone(),
            macros: macros.clone(),
            maps: self.maps.clone(),
            note: held.note,
            note_rate: held.rate,
            patches: Arc::clone(&self.patches),
            first,
        })
    }
}

/// What the thread keeps between one order and the next of a drag.
#[derive(Default)]
struct Maker {
    /// The drifts of the clip last asked about, which every plan of it needs.
    drifts: Option<(u64, Arc<Listened>, Drifts)>,
    renderer: Option<(u32, render::Renderer)>,
    /// What was decided on the take last asked about, for a clip that asks
    /// for its stretch and its quantize in these words.
    verdict: Option<(Weak<Clip>, (String, String, u64), Verdict)>,
}

impl Maker {
    /// One order: the take to stand in, where the note itself will take a
    /// moment, and then the note. A note that cannot be made is a silent one
    /// and not a dead thread.
    fn serve(&mut self, order: &Order, say: &mut dyn FnMut(Made)) {
        let served = catch_unwind(AssertUnwindSafe(|| {
            if let Some(note) = self.make(order, say) {
                say(Made { note: Arc::new(note), stand_in: false });
            }
        }));
        if served.is_err() {
            *self = Self::default();
        }
    }

    fn plan(&mut self, o: &Order) -> Plan {
        let kept = self.drifts.take().filter(|(id, heard, _)| *id == o.clip.id && Arc::ptr_eq(heard, &o.heard));
        let (_, _, drifts) = self.drifts.insert(kept.unwrap_or_else(|| (o.clip.id, Arc::clone(&o.heard), o.heard.drifts.clone())));
        let (a, (tempo, meter)) = (&o.heard.analysis, &o.maps);
        match o.edits.as_deref() {
            Some(rows) => melody::plan_of(drifts, &o.clip, Some(rows), a, &o.macros, tempo, meter),
            None => melody::plan(drifts, &o.clip, a, Some(&o.macros), tempo, meter),
        }
    }

    /// [`Verdict::of`], which reads up to a minute of the take, once for all
    /// the steps of a drag.
    fn verdict(&mut self, o: &Order) -> Verdict {
        let c = &o.clip;
        let words = (c.warp_fit.clone(), c.stretch_mode.clone(), c.stretch.to_bits());
        let kept = self.verdict.take().filter(|(of, asked, _)| same(of, &o.source) && *asked == words);
        self.verdict.insert(kept.unwrap_or_else(|| (Arc::downgrade(&o.source), words, Verdict::of(c, &o.source)))).2
    }

    fn make(&mut self, o: &Order, say: &mut dyn FnMut(Made)) -> Option<HeldNote> {
        let (rate, frames) = (o.source.rate, o.source.frames());
        let heard = &o.heard.analysis;
        let analysis = if heard.fits(rate, frames as u64) { Arc::clone(heard) } else { Arc::new(heard.at_rate(rate, frames as u64)) };
        let there = |f: u64| (f as f64 * f64::from(rate) / f64::from(o.note_rate.max(1))).round() as usize;
        let [start, vowel, end] = o.note.map(|f| there(f).min(frames));
        if end <= start || rate == 0 {
            return None;
        }
        let plan = self.plan(o).at_rate(heard.rate, rate);
        let piece = Piece::round(o, &analysis, &plan, start, end);
        let verdict = if piece.stands { Verdict::default() } else { self.verdict(o) };
        let mut sings = Sings::of(&analysis, &plan, vowel.clamp(start, end), end, o.centre(&plan));
        if let Some(voice) = sings.planned.as_mut().filter(|_| verdict.stretched == Mode::Tape) {
            // A tape takes the pitch along.
            voice.period *= piece.stretch;
        }
        let key = |region: &PitchRegion| PatchKey {
            content: heard.content,
            heard: heard.content,
            heard_at: heard.rate,
            rate,
            range: o.heard.range,
            region: render::region_key(region, Backend::default()),
        };
        // The regions the note is in, and of its neighbours' only what is
        // heard in it.
        let near = (0.03 * f64::from(rate)) as u64;
        let mine: Vec<&PitchRegion> = plan
            .pitch
            .iter()
            .filter(|r| r.start < end as u64 + near && r.end + near > start as u64 && r.delta_c.iter().any(|d| *d != 0.0))
            .collect();
        if o.first && (!piece.stands || mine.iter().any(|r| o.patches.get(&key(r)).is_none())) {
            let steady = sings.steady.start - start..sings.steady.end - start;
            let note = o.held(&o.source.samples[start * STEREO..end * STEREO], steady, sings.recorded, &|f| f.checked_sub(start));
            say(Made { note: Arc::new(note), stand_in: true });
        }
        // And of the rest of the piece, which only the time stage hears, what
        // the song has made of it already.
        let (from, to) = (piece.from as u64, (piece.from + piece.audio.frames()) as u64);
        let beside: Vec<(&PitchRegion, Arc<Vec<Patch>>)> = plan
            .pitch
            .iter()
            .filter(|r| r.start < to && r.end > from && !mine.iter().any(|m| std::ptr::eq(*m, *r)))
            .filter_map(|r| Some((r, o.patches.get(&key(r))?)))
            .collect();
        let mut made: Vec<(&PitchRegion, Arc<Vec<Patch>>)> = mine
            .into_iter()
            .map(|region| {
                let key = key(region);
                let patches = o.patches.get(&key).unwrap_or_else(|| {
                    if self.renderer.as_ref().is_none_or(|r| r.0 != rate) {
                        self.renderer = None;
                    }
                    let (_, renderer) = self.renderer.get_or_insert_with(|| (rate, render::Renderer::new(rate)));
                    let made = Arc::new(renderer.region(&o.source.samples, STEREO, &analysis, region, Backend::default()));
                    o.patches.put(key, Arc::clone(&made));
                    made
                });
                (region, patches)
            })
            .collect();
        made.extend(beside);
        made.sort_by_key(|(r, _)| r.start);
        let audio = piece.played(o, &analysis, &made, verdict);
        // Where the note stands in what came out, inside the clip's trim.
        let place = |f: usize| (piece.heard_at(f).round().max(0.0) as usize).min(audio.frames());
        let (mut a, mut b) = (place(start), place(end));
        if let Some((from, to)) = piece.window(o) {
            if b.min(to) as f64 - a.max(from) as f64 >= LEAST_S * f64::from(rate) {
                (a, b) = (a.max(from), b.min(to));
            }
        }
        if b <= a {
            return None;
        }
        let steady = place(sings.steady.start).clamp(a, b) - a..place(sings.steady.end).clamp(a, b) - a;
        Some(o.held(&audio.samples[a * STEREO..b * STEREO], steady, sings.planned, &|f| place(f).checked_sub(a)))
    }
}

impl Order {
    /// **Where the note's centre was sung, and where it is tuned to**, cents of
    /// MIDI: what the window draws its bar at. `None` for one that is not a
    /// note of the clip's.
    fn centre(&self, plan: &Plan) -> Option<(f64, f64)> {
        let own;
        let rows = match &self.edits {
            Some(rows) => &**rows,
            None => {
                own = melody::edits(&self.clip).unwrap_or_else(|| ClipEdits::snapshot_from(&self.heard.analysis));
                &own
            }
        };
        let row = rows.notes.iter().find(|r| [r.start, r.vowel, r.end] == self.note)?;
        let sung = f64::from(row.centre_mc) / 1000.0;
        // A plan that moves no pitch is one nothing is asked of, or that of
        // an entry a newer build wrote: it plays as it was sung.
        Some((sung, if plan.pitch_is_identity() { sung } else { plan::tuned_c(row, &self.macros, rows.baked) }))
    }

    /// The note with its round, at the clip's own level. `at` says where a
    /// frame of the take is in `note`.
    fn held(&self, note: &[f32], steady: std::ops::Range<usize>, voice: Option<Voice>, at: &dyn Fn(usize) -> Option<usize>) -> HeldNote {
        let (period, sway) = voice.map_or((None, Vec::new()), |v| (Some(v.period), v.sway));
        let sway: Vec<(usize, f32)> = sway.into_iter().filter_map(|(f, c)| Some((at(f)?, c))).collect();
        let mut sound = sustain::hold(note, STEREO, self.source.rate, steady, period, &sway);
        let gain = self.clip.gain as f32;
        if gain != 1.0 {
            sound.samples.iter_mut().for_each(|s| *s *= gain);
        }
        HeldNote { hold: self.id, slot: self.at.slot.0 as usize, gen: self.at.gen, sound }
    }
}

/// **What the stages of the song's chain decide by the whole of what they are
/// handed**: whether a quantize cuts or stretches, by which algorithm, and by
/// which the clip's own stretch goes. A second round one note is another
/// material than the take it is from, without its rests, so a piece that
/// decided for itself would be another render than the song's.
///
/// Asked of the take as it was recorded. The song asks the audio its stage
/// before has made of it, which has the same edges in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Verdict {
    fit: Fit,
    moved: Mode,
    stretched: Mode,
}

impl Verdict {
    fn of(clip: &ArrClip, take: &Clip) -> Self {
        let mode = Mode::from_key(&clip.stretch_mode).unwrap_or_default();
        Self {
            fit: Fit::from_key(&clip.warp_fit).unwrap_or_default().pick(take),
            moved: mode.for_warp(take),
            stretched: mode.pick(take, clip.stretch),
        }
    }
}

/// How a voice goes over the steady part of a note.
struct Voice {
    /// One period of the pitch the note is tuned to, in frames.
    period: f64,
    /// How far the voice is above it, `(frame of the take, cents)`, a hop at
    /// a time.
    sway: Vec<(usize, f32)>,
}

/// **Where a note is sung steadily**, in the take's frames, and how the voice
/// goes there: as recorded and as the plan has it. No voice for one that is
/// not sung.
struct Sings {
    steady: std::ops::Range<usize>,
    recorded: Option<Voice>,
    planned: Option<Voice>,
}

impl Sings {
    /// Past the way into the vowel and short of the way out of the note: the
    /// longest stretch of voice between the two. `centre` is
    /// [`Order::centre`].
    fn of(analysis: &Analysis, plan: &Plan, vowel: usize, end: usize, centre: Option<(f64, f64)>) -> Self {
        let rate = f64::from(analysis.rate);
        let len = (end - vowel) as f64;
        let a = vowel as f64 + (0.06 * rate).min(len * 0.2);
        let b = end as f64 - (0.06 * rate).min(len * 0.15);
        let hops = analysis.hops_in(a as u64, b as u64);
        let (mut best, mut run, mut voiced) = (0..0, 0..0, 0);
        for h in hops.clone().filter(|h| analysis.f0_cents[*h].is_finite()) {
            voiced += 1;
            // A hop or two without a pitch in the middle of a vowel is a
            // creak and not its end.
            run = if run.is_empty() || h > run.end + 2 { h..h + 1 } else { run.start..h + 1 };
            if run.len() > best.len() {
                best = run.clone();
            }
        }
        if voiced * 2 < hops.len() || (best.len() as f64) * analysis.hop_s < 0.04 {
            return Self { steady: a as usize..b as usize, recorded: None, planned: None };
        }
        let moved = |h: usize| {
            let own = plan.pitch.iter().find(|r| (r.hop0..r.hop0 + r.delta_c.len() as u64).contains(&(h as u64)));
            own.map_or(0.0, |r| r.delta_c[h - r.hop0 as usize])
        };
        let voice = |centre: Option<f64>, cents: &dyn Fn(usize) -> f32| {
            let curve: Vec<(usize, f64)> = best
                .clone()
                .map(|h| (analysis.frame_of(h) as usize, f64::from(cents(h))))
                .filter(|(_, c)| c.is_finite())
                .collect();
            let mut c: Vec<f64> = curve.iter().map(|(_, c)| *c).collect();
            c.sort_by(f64::total_cmp);
            let middle = *c.get(c.len() / 2)?;
            // A centre the voice is nowhere near is not this voice's, and the
            // pitch it is mostly at stands in for it.
            let at = centre.filter(|c| (c - middle).abs() < ASTRAY_C).unwrap_or(middle);
            Some(Voice { period: rate / hz_of_cents(at), sway: curve.into_iter().map(|(f, c)| (f, (c - at) as f32)).collect() })
        };
        let at = |h: usize, low: f64, high: f64| (analysis.frame_of(h) as f64).clamp(low, high) as usize;
        Self {
            steady: at(best.start, a, b)..at(best.end, a, b),
            recorded: voice(centre.map(|c| c.0), &|h| analysis.f0_cents[h]),
            planned: voice(centre.map(|c| c.1), &|h| analysis.f0_cents[h] + moved(h)),
        }
    }
}

/// **A short piece of a take round one note**, as a take of its own. It
/// starts where a hop is centred, so its curves are the take's.
struct Piece {
    /// Its first frame in the take, and the hop there.
    from: usize,
    hop: usize,
    audio: Arc<Clip>,
    /// Where a frame of the take is heard, and where the piece begins there:
    /// both before the clip's stretch.
    way: melody::Way,
    zero: f64,
    /// Its own moves and its own quantize. **Where the plan moves any note of
    /// the clip, the song renders the clip's quantize as part of the plan's
    /// moves and not by its own fit** ([`Sung::clip`]): then these are the
    /// song's own anchors, and `warp` is empty.
    moves: Vec<(u64, u64)>,
    warp: Vec<(u64, u64)>,
    /// What the clip's stretch is given of it, once it is moved.
    keep: std::ops::Range<usize>,
    stretch: f64,
    /// Nothing of it moves in time.
    stands: bool,
}

/// Where the song's map has frame `f` of the take, as its time stage reads it:
/// what is behind the last anchor keeps its own length.
fn lands(map: &[(u64, u64)], f: usize) -> i64 {
    let f = f as i64;
    let next = map.partition_point(|k| k.0 as i64 <= f);
    let pair = |i: usize| map.get(i).map(|k| (k.0 as i64, k.1 as i64));
    let (from, to) = if next == 0 { (0, 0) } else { pair(next - 1).unwrap_or((0, 0)) };
    match pair(next) {
        Some((a, b)) if a > from => to + ((f - from) as f64 * (b - to) as f64 / (a - from) as f64).round() as i64,
        _ => to + f - from,
    }
}

/// **`[a, b)` and what is left of the moves its ends are in the middle of**,
/// as far as `reach` on either side. An end in a stretch that keeps its own
/// length is where it is.
fn whole_moves(map: &[(u64, u64)], a: usize, b: usize, reach: usize) -> (usize, usize) {
    let mut knots: Vec<(usize, usize)> = map.iter().map(|k| (k.0 as usize, k.1 as usize)).collect();
    if knots.first().is_some_and(|k| k.0 > 0 && k.1 > 0) {
        knots.insert(0, (0, 0));
    }
    let moves = |i: usize| knots[i + 1].0 - knots[i].0 != knots[i + 1].1 - knots[i].1;
    let (mut lo, mut hi) = (a, b);
    let mut i = knots.partition_point(|k| k.0 <= a);
    while i > 0 && i < knots.len() && knots[i].0 > knots[i - 1].0 && moves(i - 1) && a - knots[i - 1].0 <= reach {
        lo = knots[i - 1].0;
        i -= 1;
    }
    let mut i = knots.partition_point(|k| k.0 < b);
    while i > 0 && i < knots.len() && knots[i].0 > knots[i - 1].0 && moves(i - 1) && knots[i].0 - b <= reach {
        hi = knots[i].0;
        i += 1;
    }
    (lo, hi)
}

impl Piece {
    fn round(o: &Order, analysis: &Analysis, plan: &Plan, start: usize, end: usize) -> Self {
        let (rate, frames) = (o.source.rate, o.source.frames());
        let round = (ROUND_S * f64::from(rate)) as usize;
        let way = melody::Way::new(&o.clip, plan, rate, frames as u64);
        let map = melody::warp_with(&o.clip, plan, rate, frames as u64).filter(|m| !super::past_the_ceiling(frames, m));
        let (a, b) = (start.saturating_sub(round), (end + round).min(frames));
        let (lo, hi) = map.as_ref().map_or((a, b), |m| whole_moves(m, a, b, (REACH_S * f64::from(rate)) as usize));
        let beside = (BESIDE_S * f64::from(rate)) as usize;
        // Four hops are a whole number of frames at every rate there is.
        let step = analysis.hop_frames().max(1.0e-9);
        let first = if map.is_some() { a.min(lo.saturating_sub(beside)) } else { a };
        let hop = (first as f64 / step / 4.0).floor() as usize * 4;
        let from = ((hop as f64 * step).round() as usize).min(start);
        let to = if map.is_some() { (hi + beside).min(frames) } else { b };
        let samples = o.source.samples[from * STEREO..to * STEREO].to_vec();
        let audio = Arc::new(Clip { samples, rate, source: o.source.source.clone() });
        let Some(map) = map else {
            let (moves, warp) = way.between(from as u64, to as u64);
            let stands = moves.is_empty() && warp.is_empty() && way.stretch() == 1.0;
            let zero = way.at(from as f64);
            return Self { from, hop, audio, zero, stretch: way.stretch(), way, moves, warp, keep: 0..usize::MAX, stands };
        };
        // The song's own anchors, counted from the piece's start. What is in
        // front of the first whole move is a copy, and so is what is behind the
        // last, as long as it is in the take.
        let zero = lands(&map, lo) - (lo - from) as i64;
        let mut moves: Vec<(u64, u64)> = Vec::new();
        let inside = map.iter().map(|k| k.0 as usize).filter(|k| *k > lo && *k < hi);
        for k in std::iter::once(lo).chain(inside).chain((hi < frames).then_some(hi)) {
            moves.push(((k - from) as u64, (lands(&map, k) - zero).max(0) as u64));
        }
        if moves.iter().all(|m| m.0 == m.1) {
            moves.clear();
        }
        // The stretch gets as much as it always had: it costs by the second.
        let at = |f: usize| (lands(&map, f) - zero).max(0) as usize;
        let keep = if first < a { at(a) } else { 0 }..if to > b { at(b) } else { usize::MAX };
        let stands = moves.is_empty() && way.stretch() == 1.0;
        let zero = (zero + keep.start as i64) as f64;
        Self { from, hop, audio, zero, stretch: way.stretch(), way, moves, warp: Vec::new(), keep, stands }
    }

    /// Where a frame of the take is heard, in frames of what [`Self::played`]
    /// answers.
    fn heard_at(&self, f: usize) -> f64 {
        (self.way.at(f as f64) - self.zero) * self.stretch
    }

    /// The stretch of it the clip's trim leaves, where there is one.
    fn window(&self, o: &Order) -> Option<(usize, usize)> {
        let clip = &o.clip;
        let len = if clip.loop_s > 1.0e-6 && (clip.len_s <= 0.0 || clip.loop_s < clip.len_s) { clip.loop_s } else { clip.len_s };
        let rate = f64::from(o.source.rate);
        let before = self.zero * self.stretch;
        let at = |s: f64| (s * rate - before).round().max(0.0) as usize;
        let to = if len > 0.0 { at(clip.offset_s + len) } else { usize::MAX };
        (clip.offset_s > 0.0 || len > 0.0).then(|| (at(clip.offset_s), to))
    }

    /// **The piece as the song plays it**: through the chain, with `made` for
    /// its notes' new pitches.
    ///
    /// Through it twice, the clip's stretch by itself the second time, as it
    /// stands in the chain: a clip has one word for the algorithm of both,
    /// and the whole take may have answered each of them its own.
    fn played(&self, o: &Order, analysis: &Analysis, made: &[(&PitchRegion, Arc<Vec<Patch>>)], verdict: Verdict) -> Arc<Clip> {
        let (rate, from, to) = (self.audio.rate, self.from as u64, (self.from + self.audio.frames()) as u64);
        let own = self.analysis(analysis, to);
        let patches = Arc::new(Patches::default());
        let mut pitch = Vec::with_capacity(made.len());
        for (region, made) in made {
            let skip = (self.hop as u64).saturating_sub(region.hop0) as usize;
            let region = PitchRegion {
                start: region.start.saturating_sub(from),
                end: region.end.min(to).saturating_sub(from),
                hop0: region.hop0.saturating_sub(self.hop as u64),
                delta_c: region.delta_c.get(skip..).unwrap_or_default().into(),
            };
            let laid = made.iter().filter(|p| p.end > from && p.start < to).map(|p| {
                let (a, b) = (p.start.max(from), p.end.min(to));
                let at = |f: u64| (f - p.start) as usize * STEREO;
                Patch { start: a - from, end: b - from, samples: p.samples[at(a)..at(b)].to_vec() }
            });
            let key = PatchKey {
                content: own.content,
                heard: own.content,
                heard_at: rate,
                rate,
                range: o.heard.range,
                region: render::region_key(&region, Backend::default()),
            };
            patches.put(key, Arc::new(laid.collect()));
            pitch.push(region);
        }
        let anchors = self.moves.iter().map(|&(src, dst)| TimeAnchor { src, dst }).collect();
        let heard = Arc::new(Listened { analysis: Arc::new(own), range: o.heard.range, drifts: Drifts::default() });
        let sung = Sung::new(&heard, Plan { pitch, anchors }, &patches).map(|s| s.job(&self.audio));
        let whole = ArrClip { start_s: 0.0, offset_s: 0.0, len_s: 0.0, loop_s: 0.0, warp: Vec::new(), ..o.clip.clone() };
        let moved = ArrClip {
            stretch: 1.0,
            stretch_mode: verdict.moved.key().to_owned(),
            warp: self.warp.clone(),
            warp_fit: verdict.fit.key().to_owned(),
            warp_rate: rate,
            ..whole.clone()
        };
        let mut audio = stretched_clip_audio(&moved, Arc::clone(&self.audio), &o.path, &mut HashMap::new(), sung.as_ref());
        let keep = self.keep.start.min(audio.frames())..self.keep.end.min(audio.frames());
        if keep.start < keep.end && keep != (0..audio.frames()) {
            let samples = audio.samples[keep.start * STEREO..keep.end * STEREO].to_vec();
            audio = Arc::new(Clip { samples, rate, source: audio.source.clone() });
        }
        let stretched = ArrClip { stretch_mode: verdict.stretched.key().to_owned(), ..whole };
        stretched_clip_audio(&stretched, audio, &o.path, &mut HashMap::new(), None)
    }

    fn analysis(&self, whole: &Analysis, to: u64) -> Analysis {
        let (from, frames) = (self.from as u64, self.audio.frames() as u64);
        let hops = self.hop.min(whole.hops())..(self.hop + analysis::hop_count(frames, whole.rate, whole.hop_s)).min(whole.hops());
        // One that begins in the piece and goes on behind it is one of them,
        // as far as it goes: the time stage plays nothing of a note before the
        // place it begins, and has to be told where that is.
        let own = |d: &&Detected| d.start >= from && d.start < to;
        let notes = whole.notes.iter().filter(own).map(|d| {
            let end = d.end.min(to);
            Detected { start: d.start - from, vowel: d.vowel.min(end) - from, end: end - from, ..*d }
        });
        Analysis {
            frames,
            f0_cents: Arc::from(&whole.f0_cents[hops.clone()]),
            voiced: Arc::from(&whole.voiced[hops.clone()]),
            energy_db: Arc::from(&whole.energy_db[hops.clone()]),
            alt_cents: whole.alt_cents.as_ref().and_then(|a| a.get(hops)).map(Arc::from),
            notes: notes.collect(),
            analysed_to_s: frames as f64 / f64::from(whole.rate.max(1)),
            ..whole.clone()
        }
    }
}

#[cfg(test)]
#[path = "hold_tests.rs"]
mod tests;
