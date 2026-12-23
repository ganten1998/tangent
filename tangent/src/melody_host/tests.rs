//! What the host promises about a clip under a Tangent Melody, on a desk with
//! a real document, real files and a synthetic singer whose every note is
//! known.

use std::f64::consts::PI;

use tangent_melody::clicks;
use tangent_melody::model::GridSnap;
use tangent_melody::synth::{sing, to_interleaved_stereo, VoiceSpec};
use tangent_ui::arrangement::ClipKind;
use tangent_ui::desk_id::{Rack, SeatBay};
use tangent_ui::host::Caps;
use tangent_ui::settings::Settings;

use super::*;
use crate::desktop::{audio_clip_passes, export_clip_placement};
use crate::instrument::Placed;

const RATE: u32 = 48_000;

/// Five notes with a breath between them, a take somebody might tune.
fn take() -> Vec<f32> {
    let notes = [(5_730.0, 0.40), (5_920.0, 0.35), (6_140.0, 0.45), (5_860.0, 0.30), (5_770.0, 0.50)];
    to_interleaved_stereo(&sing(&VoiceSpec::new(RATE).rest(0.2).notes(&notes, 0.18)).0)
}

fn write(path: &Path, rate: u32, samples: &[f32]) {
    let spec = tangent_record::wav::WavSpec {
        sample_rate: rate,
        channels: 2,
        format: tangent_record::wav::SampleFormat::Float32,
    };
    let bext = tangent_record::wav::Bext::new(tangent_record::wav::Wallclock::from_unix(0, 0), spec);
    let mut w = tangent_record::wav::WavWriter::create(path, spec, &bext).expect("a take");
    w.write_interleaved(samples).expect("its audio");
    w.finish().expect("closed");
}

/// **A desk's clips and the host that answers for them**, without the window:
/// the reload's own questions in the reload's own order. That the real reload
/// asks the same ones is `the_desk_asks_melody_on_every_road`'s to hold.
pub(super) struct Desk {
    dir: PathBuf,
    settings: Settings,
    doc: Arrangement,
    pub(super) app: TangentApp,
    pub(super) host: MelodyHost,
    renders: HashMap<StretchKey, Decoded>,
    decodes: HashMap<PathBuf, Decoded>,
    ctx: egui::Context,
    now: Instant,
    held: bool,
    /// Every set of answers the window was handed.
    told: Vec<HashMap<u64, Heard>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Desk {
    /// One audio track with a Melody in its first bay, and `clips` on it.
    pub(super) fn new(tag: &str, clips: Vec<ArrClip>) -> Self {
        let dir = std::env::temp_dir().join(format!("tangent-melody-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("media")).expect("a project");
        write(&dir.join("media/take.wav"), RATE, &take());
        let mut settings = Settings::default();
        settings.plugins.clear();
        settings.rows[0].kind = Some(tangent_ui::recorder::ChannelKind::Audio.row_kind());
        let mut doc = Arrangement::default();
        for c in clips {
            doc.add_clip(c);
        }
        let app = Self::open_app(&settings, &doc, &dir);
        let mut desk = Self {
            dir,
            settings,
            doc,
            app,
            host: MelodyHost::default(),
            renders: HashMap::new(),
            decodes: HashMap::new(),
            ctx: egui::Context::default(),
            now: Instant::now(),
            held: false,
            told: Vec::new(),
        };
        desk.seat(true);
        desk
    }

    fn open_app(settings: &Settings, doc: &Arrangement, dir: &Path) -> TangentApp {
        let path = tangent_ui::arrangement::doc_in(dir);
        doc.save_to(&path);
        let ctx = egui::Context::default();
        let mut app =
            TangentApp::with_license(&ctx, settings.clone(), Caps::NONE, crate::composite::tiers::free("melody"));
        app.open_project(&path);
        app
    }

    fn reopen(&mut self) {
        self.app = Self::open_app(&self.settings, &self.doc, &self.dir);
    }

    fn bay(&self) -> SeatBay {
        SeatBay::new(Node::Track(self.settings.desk_ids()[0]), Rack::Chain(0), 0)
    }

    fn seat(&mut self, on: bool) {
        let bay = self.bay();
        if on {
            self.settings.plugins.insert(bay, melody::UNIT.to_owned());
        } else {
            self.settings.plugins.remove(&bay);
        }
        self.reopen();
    }

    pub(super) fn bypass(&mut self, off: bool) {
        let bay = self.bay();
        if off {
            self.settings.bypass.insert(bay);
        } else {
            self.settings.bypass.remove(&bay);
        }
        self.reopen();
    }

    pub(super) fn turn(&mut self, macros: TrackMacros) {
        let mut doc = melody::doc(&self.doc);
        doc.tracks.insert(self.settings.desk_ids()[0].to_string(), macros);
        melody::set_doc(&mut self.doc, &doc);
        self.reopen();
    }

    /// Change a clip's notes, from its entry or from what was heard.
    pub(super) fn edit(&mut self, clip: u64, change: impl FnOnce(&mut ClipEdits)) {
        let heard = self.host.singers.get(&clip).and_then(|s| s.heard.clone()).expect("a clip that was listened to");
        let c = self.doc.clips.iter_mut().find(|c| c.id == clip).expect("the clip");
        let mut edits = melody::edits(c).unwrap_or_else(|| ClipEdits::snapshot_from(&heard.analysis));
        change(&mut edits);
        melody::set_edits(c, Some(&edits));
        self.reopen();
    }

    pub(super) fn source(&mut self, clip: &ArrClip) -> (PathBuf, Decoded) {
        let path = Arrangement::resolve(&self.app.clip_doc().expect("a document"), &clip.path);
        let decoded = self
            .decodes
            .entry(path.clone())
            .or_insert_with_key(|p| Decoded::of(tangent_record::decode::decode(p, RATE).expect("the take")))
            .clone();
        (path, decoded)
    }

    /// One frame: the tick, and a reload. What each clip was placed with.
    fn frame(&mut self) -> HashMap<u64, Played> {
        self.host.tick(&self.app, &mut self.renders, self.now);
        let clips = self.app.arrangement().clips.clone();
        let sources: Vec<(PathBuf, Decoded)> = clips.iter().map(|c| self.source(c)).collect();
        let mut pass = self.host.open(&self.app, &self.ctx, self.now);
        pass.held = self.held;
        let (mut files, mut live) = (HashSet::new(), HashSet::new());
        let mut out = HashMap::new();
        for (clip, (path, decoded)) in clips.iter().zip(&sources) {
            files.insert(path.clone());
            // As recorded, the clip's own quantize and stretch in it: the
            // decode's own handle when it has neither.
            let bare = stretched_clip_audio(clip, Arc::clone(decoded.audio()), path, &mut HashMap::new(), None);
            let audio = if Arc::ptr_eq(&bare, decoded.audio()) { decoded.clone() } else { Decoded::around(bare) };
            let plain = Played { audio, stand_in: None, settled: true };
            let played = self.host.play(&mut pass, clip, path, decoded.audio(), plain, &self.renders);
            out.insert(clip.id, played);
        }
        if let Some(heard) = self.host.close(pass, Some(&files), &mut live) {
            self.told.push(heard);
        }
        self.renders.retain(|k, _| live.contains(k));
        out
    }

    /// Frames until nothing is owed, and what the clips play then.
    pub(super) fn rest(&mut self) -> HashMap<u64, Played> {
        let began = Instant::now();
        loop {
            let played = self.frame();
            let busy = !self.host.pending.is_empty()
                || self.host.look.is_some()
                || self.host.ears.values().any(|e| e.asked.is_some());
            if !busy {
                return played;
            }
            assert!(began.elapsed() < Duration::from_secs(120), "the crew never finished");
            std::thread::sleep(Duration::from_millis(2));
            self.now += REST;
        }
    }

    pub(super) fn id(&self) -> u64 {
        self.doc.clips[0].id
    }

    fn hearing(&self, clip: u64) -> Hearing {
        self.host.told.get(&clip).map(|h| h.hearing.clone()).expect("a reached clip")
    }

    pub(super) fn made(&self) -> usize {
        self.host.patches.made.load(Ordering::Relaxed)
    }

    /// The project's file `name`, written over.
    fn overwrite(&self, name: &str, samples: &[f32]) {
        write(&self.dir.join("media").join(name), RATE, samples);
    }

    /// What a device that reopens does to the desk: every decode and render
    /// is dropped, and the next frame finds new ones.
    fn restart(&mut self) {
        self.host.stop_listening();
        self.decodes.clear();
        self.renders.clear();
    }

    /// The first track plays a file of its own, or its clips again.
    fn freeze(&mut self, on: bool) {
        let file = tangent_ui::desk_model::Frozen { path: "media/take.wav".to_owned(), len_s: 1.0 };
        self.settings.rows[0].frozen = on.then_some(file);
        self.reopen();
    }

    /// The listenings nobody has begun, and whether each one's decode is one
    /// the desk still holds.
    fn in_line(&self) -> Vec<bool> {
        let held = |c: &Arc<Clip>| self.decodes.values().any(|d| Arc::ptr_eq(d.audio(), c));
        let jobs = locked(&self.host.crew.board.jobs);
        jobs.listens.iter().map(|j| matches!(j, Job::Listen { source, .. } if held(source))).collect()
    }

    /// A crew that is there and never takes a job, so that what is in line
    /// can be looked at.
    fn idle_crew(&mut self) {
        self.host.crew.hired = Crew::workers();
    }

    /// The clips as an export at `rate` places them.
    fn export(&mut self, rate: u32) -> Vec<Placed> {
        let book = self.host.songbook(&self.app, None, &self.decodes, RATE);
        let doc = self.app.clip_doc().expect("a document");
        let (placed, _, unread) =
            export_clip_placement(self.app.arrangement(), &self.app.frozen_lanes(), rate, &book, |rel| {
                Arrangement::resolve(&doc, rel)
            });
        assert!(unread.is_empty());
        placed
    }
}

pub(super) fn on_take(at: f64) -> ArrClip {
    ArrClip { kind: ClipKind::Audio, path: "media/take.wav".to_owned(), start_s: at, ..ArrClip::default() }
}

pub(super) fn centred(pct: f32) -> TrackMacros {
    TrackMacros { center: pct, ..TrackMacros::default() }
}

/// How many samples of an export can be heard.
fn loud(placed: &[Placed]) -> usize {
    placed.iter().flat_map(|p| &p.clip.samples).filter(|s| s.abs() > 0.01).count()
}

/// Where two buffers of one length differ, first and last frame.
fn differ(a: &[f32], b: &[f32]) -> Option<(usize, usize)> {
    let at = |i: usize| a[i].to_bits() != b[i].to_bits();
    let first = (0..a.len().min(b.len())).find(|i| at(*i))?;
    let last = (0..a.len().min(b.len())).rev().find(|i| at(*i))?;
    Some((first / 2, last / 2))
}

// ── R1: nothing asked, nothing changed ────────────────────────────────────

/// **A clip nobody edited plays the decode itself**, under a live Melody that
/// has listened to it: the very `Arc`, on the desk and in an export's chain.
/// Undone (an identity plan given a render of its own), the desk plays a copy.
#[test]
fn an_unedited_clip_under_a_live_melody_plays_the_decode_itself() {
    let mut desk = Desk::new("untouched", vec![on_take(0.0)]);
    let id = desk.id();
    let played = desk.rest();
    let (path, decoded) = desk.source(&on_take(0.0));
    assert!(Arc::ptr_eq(played[&id].audio.audio(), decoded.audio()), "the desk copied an untouched take");
    assert_eq!(desk.hearing(id), Hearing::Ready);
    let notes = desk.host.told[&id].analysis.as_ref().expect("its notes").notes.len();
    assert_eq!(notes, 5, "the take has five notes");
    assert!(desk.host.shown(&desk.app.arrangement().clips[0], &path, decoded.audio()).is_none());
    // An edit that ends where it began is no edit.
    desk.edit(id, |e| {
        e.shift(&[1], 70);
        e.shift(&[1], -70);
    });
    assert!(Arc::ptr_eq(desk.rest()[&id].audio.audio(), decoded.audio()));
    assert_eq!(desk.made(), 0);
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    assert!(book.of(id).is_none());
}

/// **The keys of a clip Melody leaves alone are today's, byte for byte**, and
/// every key a moved voice goes through names what moved it.
/// Undone (the signature left out of the tag), two pitches share a render.
#[test]
fn a_plan_with_nothing_in_it_keeps_every_key_as_it_was() {
    let mut desk = Desk::new("keys", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    let path = Path::new("take.wav");
    let clip = ArrClip {
        stretch: 1.25,
        warp: vec![(10_000, 11_000), (60_000, 58_000)],
        warp_rate: RATE,
        ..desk.doc.clips[0].clone()
    };
    let (stretch, _) = stretch_key(&clip, path).expect("a stretch");
    let (warp, ..) = warp_plan(&clip, path, RATE).expect("a warp");
    assert_eq!(tagged(stretch.clone(), ""), stretch);
    assert_eq!(tagged(warp.clone(), ""), warp);

    let key_of = |desk: &mut Desk, change: &dyn Fn(&mut ClipEdits)| {
        desk.doc.clips[0].extra.clear();
        desk.edit(id, |e| change(e));
        desk.rest();
        let sung = desk.host.singers[&id].sung.clone().expect("an edit");
        (sung.key(&clip, path, RATE, 200_000).expect("a render"), sung)
    };
    // A note moved in pitch alone: the clip's own quantize and stretch are
    // spelled as they were, with the voice after them.
    let (up, sung) = key_of(&mut desk, &|e| assert!(e.shift(&[1], 100)));
    assert_eq!((&up.0, up.1), (&stretch.0, stretch.1));
    assert!(up.2.starts_with(&format!("{}|melody:", stretch.2)), "{}", up.2);
    assert!(matches!(sung.clip(&clip, RATE, 200_000), Cow::Borrowed(_)), "the quantize was rewritten for nothing");
    let (higher, _) = key_of(&mut desk, &|e| assert!(e.shift(&[1], 101)));
    assert_ne!(up, higher, "two pitches share a render");
    // A note moved in time alone: a different warp, and no voice to name.
    let (late, sung) = key_of(&mut desk, &|e| assert!(e.move_notes(&[1], 1_200)));
    assert!(!late.2.contains("melody:") && late.2 != stretch.2, "{}", late.2);
    assert_eq!(sung.tag(RATE), "");
    // The voice's own time stage whatever the clip's own quantize is: a slice
    // leaves a hole where a note got longer, and a warp a step. And under a
    // name of its own, so no warp of the same map ever stands in for it.
    let sliced = ArrClip { warp_fit: "slice".to_owned(), ..clip.clone() };
    assert_eq!(sung.clip(&sliced, RATE, 200_000).warp_fit, sung.voice_fit());
    assert!(sung.voice_fit().starts_with(VOICE_FIT));
    let warp_key = |c: &ArrClip| warp_plan(c, path, RATE).expect("a map").0;
    let moved = sung.clip(&clip, RATE, 200_000);
    assert_ne!(warp_key(&moved), warp_key(&ArrClip { warp_fit: "stretch".to_owned(), ..moved.clone().into_owned() }));
    let (later, _) = key_of(&mut desk, &|e| assert!(e.move_notes(&[1], 1_201)));
    assert_ne!(late, later, "two timings share a render");
    // The same edit at another rate is another render.
    assert_ne!(sung.key(&clip, path, 44_100, 183_750), Some(late));
}

// ── rendering by region ───────────────────────────────────────────────────

/// **Moving one note renders that note**, and the rest of the take keeps its
/// regions, its bits and its length.
/// Undone (`Patches::get` answering `None`), the second edit renders five.
#[test]
fn moving_one_note_renders_its_region_and_no_other() {
    let mut desk = Desk::new("region", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.turn(centred(1.0));
    let before = desk.rest().remove(&id).expect("the clip");
    let regions = desk.made();
    assert_eq!(regions, 5, "five notes with a breath between them are five regions");
    let note = desk.host.told[&id].analysis.as_ref().expect("heard").notes[2];
    desk.edit(id, |e| assert!(e.shift(&[2], 200)));
    let after = desk.rest().remove(&id).expect("the clip");
    assert_eq!(desk.made(), regions + 1, "one note was moved");
    let (a, b) = (&before.audio.audio().samples, &after.audio.audio().samples);
    assert_eq!(a.len(), b.len());
    let (first, last) = differ(a, b).expect("the note was moved");
    let reach = (0.2 * f64::from(RATE)) as u64;
    assert!(first as u64 + reach > note.start && (last as u64) < note.end + reach, "{first}..{last} is not {note:?}");
    // And back: nothing at all is rendered.
    desk.edit(id, |e| assert!(e.shift(&[2], -200)));
    let back = desk.rest().remove(&id).expect("the clip");
    assert_eq!(desk.made(), regions + 1);
    assert_eq!(differ(a, &back.audio.audio().samples), None);
}

/// **Cranking the TIME dial puts no click in the voice**: the whole chain the
/// desk plays and an export writes, at every stop of the dial, holds none that
/// the take does not. It is the time stage's own answer to the bit, however
/// many threads laid it; and the dial back at nothing plays the decode itself.
/// Undone (`Sung::timed` answering `None`, so that the warp renders it), the
/// first stop has four of them.
#[test]
fn the_time_dial_puts_no_click_in_a_voice() {
    let mut desk = Desk::new("dial", vec![on_take(0.13)]);
    let id = desk.id();
    desk.rest();
    let (_, decoded) = desk.source(&on_take(0.13));
    let ear = |x: &[f32]| -> Vec<f32> { x.chunks_exact(2).map(|f| f[0]).collect() };
    for (dial, center) in [(0.25f32, 0.0f32), (0.5, 0.0), (0.75, 0.0), (1.0, 0.0), (1.0, 1.0)] {
        desk.turn(TrackMacros { quantize: dial, center, ..TrackMacros::default() });
        let played = desk.rest().remove(&id).expect("the clip");
        let sung = desk.host.singers[&id].sung.clone().expect("a turned dial");
        assert!(!sung.plan.anchors.is_empty(), "the dial at {dial} moves nothing, so this proves nothing");
        let render = &played.audio.audio().samples;
        let voice = render::render(&decoded.audio().samples, STEREO, RATE, &sung.heard.analysis, &sung.plan, Backend::default());
        let voice = voice.as_deref().unwrap_or(&decoded.audio().samples);
        let whole = time::render(voice, STEREO, &sung.heard.analysis, &sung.plan.pitch, &sung.plan.anchors).expect("a moved voice");
        assert_eq!(whole.len(), render.len(), "the dial at {dial}");
        // And as long as the desk draws the clip before the render is there.
        let map: Vec<Anchor> =
            sung.plan.anchors.iter().map(|a| Anchor { from: a.src as usize, to: a.dst as usize }).collect();
        assert_eq!(render.len() / STEREO, crate::warp::projected_frames(decoded.audio().frames(), &map), "the dial at {dial}");
        let from = |n: usize| {
            let mut last = (0.0, 0.0);
            for a in &sung.plan.anchors {
                let next = (a.dst as f64, a.src as f64);
                if (n as f64) < next.0 {
                    return last.1 + (n as f64 - last.0) * (next.1 - last.1) / (next.0 - last.0);
                }
                last = next;
            }
            last.1 + n as f64 - last.0
        };
        let found = clicks::added(&ear(voice), &ear(render), RATE, &from);
        assert!(found.is_empty(), "the dial at {dial}: {} clicks, {found:?}", found.len());
        assert_eq!(differ(&whole, render), None, "the dial at {dial}");
    }
    desk.turn(TrackMacros::default());
    assert!(Arc::ptr_eq(desk.rest()[&id].audio.audio(), decoded.audio()));
}

/// **One note moved in time works out that note's moves**: the way into it and
/// the way out of it. Every other path of a turned dial is kept, and moved back
/// it asks for nothing.
/// Undone (`Paths::get` answering `None`), the moved note works out six.
#[test]
fn moving_one_note_in_time_leaves_the_others_paths() {
    let mut desk = Desk::new("paths", vec![on_take(0.13)]);
    let id = desk.id();
    desk.rest();
    let made = |d: &Desk| d.host.patches.paths.made.load(Ordering::Relaxed);
    desk.turn(TrackMacros { quantize: 0.6, ..TrackMacros::default() });
    let before = desk.rest().remove(&id).expect("the clip");
    let all = made(&desk);
    assert!(all >= 5, "{all} moves for five notes off the grid");
    desk.edit(id, |e| assert!(e.move_notes(&[2], 600)));
    desk.rest();
    let one = made(&desk) - all;
    assert!((1..=3).contains(&one), "one note moved and {one} moves were worked out");
    desk.edit(id, |e| assert!(e.move_notes(&[2], -600)));
    let back = desk.rest().remove(&id).expect("the clip");
    assert_eq!(made(&desk), all + one, "a note put back was worked out again");
    assert_eq!(differ(&before.audio.audio().samples, &back.audio.audio().samples), None);
}

/// **A note moved in time alone is rendered from what its range hears**: how a
/// voice is played longer is read off the melody, so a high voice heard as a
/// bass, or as an instrument, is another render of the same moves, under
/// another key, and the desk plays the one an export writes. Back on the first
/// range it is the first render again. Undone (a fit that names nothing it
/// heard), all three ranges share a key, the desk goes on with the first one's
/// render, and the file holds other samples.
#[test]
fn a_new_range_is_another_render_of_the_same_moves() {
    let mut desk = Desk::new("ranges in time", vec![on_take(0.0)]);
    let notes = [(7_230.0, 0.40), (7_420.0, 0.35), (7_640.0, 0.45), (7_360.0, 0.30), (7_270.0, 0.50)];
    desk.overwrite("take.wav", &to_interleaved_stereo(&sing(&VoiceSpec::new(RATE).rest(0.2).notes(&notes, 0.18)).0));
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| {
        let end = e.notes[1].t_end;
        assert!(e.set_end(1, end + 7_000));
        assert!(e.move_notes(&[3], 1_100));
    });
    let mut keys = Vec::new();
    let mut heard = Vec::new();
    for range in [Range::Voice, Range::Bass, Range::Instrument, Range::Voice] {
        desk.turn(TrackMacros { range, ..TrackMacros::default() });
        let played = desk.rest().remove(&id).expect("the clip");
        assert!(played.settled, "{range:?}");
        let sung = desk.host.singers[&id].sung.clone().expect("an edit");
        assert_eq!((sung.heard.range, sung.pitch), (range, None), "a move in time alone, on the range that was asked for");
        let file = desk.export(RATE);
        assert_eq!(differ(&played.audio.audio().samples, &file[0].clip.samples), None, "{range:?}: the desk is not the file");
        let clip = &desk.app.arrangement().clips[0];
        keys.push(sung.key(clip, Path::new("take.wav"), RATE, 200_000).expect("a render"));
        heard.push(played.audio.audio().samples.clone());
    }
    assert!(keys[0] != keys[1] && keys[0] != keys[2] && keys[1] != keys[2], "two ranges share a key");
    assert_eq!(keys[0], keys[3]);
    assert!(differ(&heard[0], &heard[1]).is_some(), "the ranges hear the same, so this proves nothing");
    assert_eq!(differ(&heard[0], &heard[3]), None);
}

/// **The kept paths have a limit too**, and the ones in use outlive it.
/// Undone (no `retain`), all 40,000 stay.
#[test]
fn the_kept_paths_stay_under_their_number() {
    let key = |n: u64| PatchKey { content: 1, heard: 1, heard_at: RATE, rate: RATE, range: Range::Voice, region: n };
    let paths = Paths::default();
    for n in 0..(2 * MOST_PATHS as u64) {
        paths.put(key(n), Arc::default());
        assert!(paths.get(&key(0)).is_some(), "the path in use was thrown away at {n}");
    }
    let held = locked(&paths.kept).1.len();
    assert!(held <= MOST_PATHS && held >= MOST_PATHS / 2, "{held}");
}

/// What the assembler lays down is the renderer's own whole-file answer, to
/// the bit, from cold and from kept regions.
/// Undone (the patches not laid), the notes are where they were sung.
#[test]
fn regions_assembled_are_the_whole_render() {
    let mut desk = Desk::new("whole", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.turn(TrackMacros { center: 0.8, correct: 0.6, ..TrackMacros::default() });
    let played = desk.rest().remove(&id).expect("the clip");
    let (_, decoded) = desk.source(&on_take(0.0));
    let sung = desk.host.singers[&id].sung.clone().expect("an edit");
    let whole = render::render(
        &decoded.audio().samples,
        STEREO,
        RATE,
        &sung.heard.analysis,
        &sung.plan,
        Backend::default(),
    )
    .expect("a moved voice");
    assert_eq!(differ(&whole, &played.audio.audio().samples), None);
}

/// **The kept regions never hold more than their room**, whatever is put in,
/// and the one longest unused is the one that goes.
/// Undone (no `while`), the store holds all forty.
#[test]
fn the_kept_regions_stay_inside_their_bytes() {
    let region = |n: usize| Arc::new(vec![Patch { start: 0, end: 1_000, samples: vec![n as f32; 2_000] }]);
    let key = |n: u64| PatchKey { content: 1, heard: 1, heard_at: RATE, rate: RATE, range: Range::Voice, region: n };
    let one = Patches::size(&region(0));
    let kept = Patches::with_room(one * 4 + one / 2);
    for n in 0..40 {
        kept.put(key(n), region(n as usize));
        // Still wanted: read back after every other one.
        assert!(kept.get(&key(0)).is_some(), "the region in use was thrown away at {n}");
        let held = locked(&kept.kept);
        assert!(held.bytes <= kept.most, "{} bytes in {}", held.bytes, kept.most);
        assert_eq!(held.bytes, held.regions.values().map(|(_, r)| Patches::size(r)).sum::<usize>());
    }
    assert!([37, 38, 39].iter().all(|n| kept.get(&key(*n)).is_some()));
    assert!(kept.get(&key(20)).is_none());
    // One bigger than the room is played and not kept, and costs nobody theirs.
    kept.put(key(99), Arc::new(vec![Patch { start: 0, end: 50_000, samples: vec![0.0; 100_000] }]));
    assert!(kept.get(&key(99)).is_none() && kept.get(&key(39)).is_some());
    // The same region again replaces itself.
    for _ in 0..10 {
        kept.put(key(39), region(1));
    }
    assert!(locked(&kept.kept).bytes <= kept.most);
}

// ── a hand on a note ──────────────────────────────────────────────────────

/// **Nothing is rendered for a place the hand is passing through**: a note
/// dragged through twenty pitches starts no render until it stands still, and
/// then one. Undone (`settled` answering `true`), the first of them starts one.
#[test]
fn a_place_a_hand_passes_through_is_never_rendered() {
    let mut desk = Desk::new("drag", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.held = true;
    for _ in 0..20 {
        desk.edit(id, |e| assert!(e.shift(&[1], 10)));
        desk.frame();
        desk.now += Duration::from_millis(16);
        assert!(desk.host.pending.is_empty(), "a render was started under a moving hand");
        assert!(desk.host.looks_again().is_some(), "nobody will look at it again");
        assert_eq!(desk.hearing(id), Hearing::Rendering);
    }
    // Held still, it is rendered where it stands.
    desk.now += REST;
    desk.frame();
    assert_eq!(desk.host.pending.len(), 1);
    desk.rest();
    assert_eq!(desk.made(), 1, "one place, one region");
    // Let go, it is not kept waiting at all.
    desk.held = false;
    desk.edit(id, |e| assert!(e.shift(&[1], 10)));
    desk.frame();
    assert_eq!(desk.host.pending.len(), 1);
}

/// A drag in a window of its own is a hand on the desk: the pass is begun
/// from the main window, whose own pointer is up.
/// Undone (the main window's pointer asked alone), the drag reads as let go.
#[test]
fn a_button_down_in_another_window_is_a_hand_on_the_desk() {
    let (ctx, child) = (egui::Context::default(), egui::ViewportId::from_hash_of("melody"));
    // The question is asked inside the main window's pass, as the desk asks it.
    let frame = |id: egui::ViewportId, events: Vec<egui::Event>| {
        let viewports = [egui::ViewportId::ROOT, child].map(|id| (id, egui::ViewportInfo::default()));
        ctx.begin_pass(egui::RawInput {
            viewport_id: id,
            viewports: viewports.into_iter().collect(),
            events,
            ..Default::default()
        });
        let down = held(&ctx);
        let _ = ctx.end_pass();
        down
    };
    let button = |pressed: bool| egui::Event::PointerButton {
        pos: egui::pos2(5.0, 5.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(child, vec![button(true)]);
    assert!(frame(egui::ViewportId::ROOT, Vec::new()), "the hand in the other window was not seen");
    frame(child, vec![button(false)]);
    assert!(!frame(egui::ViewportId::ROOT, Vec::new()));
}

/// The settling rule by itself.
#[test]
fn an_edit_is_rendered_once_it_stands_still() {
    let key = |n: i64| (PathBuf::from("a"), n, String::new());
    let t = Instant::now();
    let mut seen = None;
    assert!(settled(&mut seen, &key(1), true, t), "a clip first seen is rendered at once");
    assert!(!settled(&mut seen, &key(2), true, t), "a moving one waits");
    assert!(!settled(&mut seen, &key(2), true, t + REST / 2));
    assert!(settled(&mut seen, &key(2), true, t + REST));
    assert!(settled(&mut seen, &key(3), false, t + REST), "nothing is held: a key or an undo");
    // The first edit of a clip that had none is a drag like any other.
    let mut none = Some((None, t));
    assert!(!settled(&mut none, &key(1), true, t + REST * 9));
}

/// **While a render is owed the clip plays its last one, and the first time
/// itself**: never nothing, never a stand-in for the length, and never a
/// render of another stretch or another take.
/// Undone (`Last` dropped when a new render is asked for), the second edit is
/// heard as recorded until it lands.
#[test]
fn an_owed_render_is_stood_in_for_by_the_last_one() {
    let mut desk = Desk::new("stand-in", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    let (_, decoded) = desk.source(&on_take(0.0));
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let first = desk.frame().remove(&id).expect("the clip");
    assert!(Arc::ptr_eq(first.audio.audio(), decoded.audio()), "the first time it plays as recorded");
    assert!(first.stand_in.is_none() && !first.settled);
    assert_eq!(desk.hearing(id), Hearing::Rendering);
    assert!(desk.host.owes());
    let one = desk.rest().remove(&id).expect("the clip");
    assert!(one.settled && !Arc::ptr_eq(one.audio.audio(), decoded.audio()));
    assert_eq!(desk.hearing(id), Hearing::Ready);
    assert!(!desk.host.owes());
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let waiting = desk.frame().remove(&id).expect("the clip");
    assert!(Arc::ptr_eq(waiting.audio.audio(), one.audio.audio()), "it fell back to the unedited take");
    assert!(!waiting.settled);
    // The picture is of what plays.
    let (path, _) = desk.source(&on_take(0.0));
    let shown = desk.host.shown(&desk.app.arrangement().clips[0], &path, decoded.audio()).expect("a picture");
    assert!(Arc::ptr_eq(shown.audio(), one.audio.audio()));
    desk.rest();
    // Stretched, its old render is at the wrong seconds: the stretched take
    // stands in, and the render it was has no part in it.
    desk.doc.clips[0].stretch = 1.5;
    desk.reopen();
    let stretched = desk.frame().remove(&id).expect("the clip");
    assert!(!stretched.settled);
    let want = decoded.audio().seconds() * 1.5;
    assert!((stretched.audio.audio().seconds() - want).abs() < 0.01, "{}", stretched.audio.audio().seconds());
}

// ── heard is exported ─────────────────────────────────────────────────────

/// **What was heard is what is written, to the bit**, for a clip that is
/// edited in pitch and time, quantized, stretched, trimmed and looped, on a
/// track with macros up. Undone (`export_clip_placement` passing `None`), the
/// file holds the take as recorded.
#[test]
fn an_export_at_the_desks_rate_is_the_desk_to_the_bit() {
    let clip = ArrClip {
        offset_s: 0.31,
        len_s: 4.1,
        loop_s: 1.9,
        fade_in_s: 0.02,
        fade_out_s: 0.05,
        stretch: 1.2,
        gain: 0.7,
        warp: vec![(9_600, 9_600), (37_000, 38_400), (62_000, 60_000), (92_000, 91_200)],
        warp_rate: RATE,
        ..on_take(1.0)
    };
    let mut desk = Desk::new("export", vec![clip]);
    let id = desk.id();
    desk.rest();
    desk.turn(TrackMacros { center: 0.5, correct: 0.4, ..TrackMacros::default() });
    desk.edit(id, |e| {
        assert!(e.shift(&[1], 230));
        assert!(e.move_notes(&[2], 900));
    });
    let played = desk.rest().remove(&id).expect("the clip");
    assert!(played.settled);
    let clip = desk.app.arrangement().clips[0].clone();
    let live = audio_clip_passes(&clip, played.audio.audio(), f64::from(RATE), clip.gain as f32);
    let file = desk.export(RATE);
    assert_eq!(live.len(), 3, "two whole passes and a part");
    assert_eq!(live.len(), file.len());
    for (a, b) in live.iter().zip(&file) {
        assert_eq!((a.start, a.offset, a.len, a.fade_in, a.fade_out), (b.start, b.offset, b.len, b.fade_in, b.fade_out));
        assert_eq!(a.gain.to_bits(), b.gain.to_bits());
        assert_eq!(a.clip.samples.len(), b.clip.samples.len());
        assert_eq!(differ(&a.clip.samples, &b.clip.samples), None);
    }
    // And it is an edit: the same clip without its Melody is other audio.
    desk.seat(false);
    let bare = desk.export(RATE);
    assert!(bare[0].clip.samples != file[0].clip.samples);
}

/// **An export at another rate moves the notes that were heard**: it takes the
/// desk's analysis there and never makes one of its own.
/// Undone (the plan's frames read as they stand), the notes are moved where
/// nobody sang them.
#[test]
fn an_export_at_another_rate_takes_the_desks_notes_with_it() {
    let mut desk = Desk::new("rate", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| {
        assert!(e.shift(&[2], 300));
        assert!(e.move_notes(&[3], 1_500));
    });
    let live = desk.rest().remove(&id).expect("the clip");
    let listened = Arc::clone(&desk.host.singers[&id].heard.as_ref().expect("heard").analysis);
    let file = desk.export(44_100);
    assert!(Arc::ptr_eq(&listened, &desk.host.singers[&id].heard.as_ref().expect("heard").analysis));
    let (a, b) = (live.audio.audio(), &file[0].clip);
    assert_eq!(b.rate, 44_100);
    assert!((a.seconds() - b.seconds()).abs() < 0.001, "{} s became {} s", a.seconds(), b.seconds());
    // The same moves at the same seconds: where the voice sounds in one it
    // sounds in the other.
    let level = |c: &Clip, at: f64| -> f64 {
        let (from, n) = ((at * f64::from(c.rate)) as usize, (0.02 * f64::from(c.rate)) as usize);
        let sum: f64 = (from..from + n).map(|f| f64::from(c.samples.get(f * 2).copied().unwrap_or(0.0)).powi(2)).sum();
        (sum / n as f64).sqrt()
    };
    for i in 0..((a.seconds() / 0.02) as usize) {
        let at = i as f64 * 0.02;
        let (x, y) = (level(a, at), level(b, at));
        assert!((x - y).abs() < 0.05 + 0.25 * x.max(y), "at {at:.2} s the desk has {x:.3} and the file {y:.3}");
    }
}

/// **Every engine built off the desk plays the edits**, an export's and a
/// freeze's, handed the desk's own songbook or none at all.
/// Undone (`full_build_with` falling back to an empty book), the engine that
/// was handed nothing plays the take as recorded.
#[test]
fn an_engine_built_without_a_songbook_makes_its_own() {
    use crate::engine_bridge::{full_build_with, BuildFor, Furnish};
    let mut desk = Desk::new("furnish", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[0], 400)));
    desk.rest();
    let track = desk.settings.desk_ids()[0];
    let hear = |desk: &Desk, book: Option<Songbook>, build: BuildFor| {
        let mut ctx = Furnish { melody: book, ..Furnish::default() };
        let built = full_build_with(&desk.app, RATE, tangent_record::audio::Timebase::new(), build, &mut ctx);
        let mut e = built.expect("an engine").engine;
        e.set_transport(1, 0);
        e.set_rolling(true);
        let mut heard = vec![0.0f32; RATE as usize * 2];
        heard.chunks_mut(1_024).for_each(|b| e.render_offline(b));
        heard
    };
    for build in [|_: TrackId| BuildFor::Export(Default::default()), BuildFor::Freeze] {
        let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
        let handed = hear(&desk, Some(book), build(track));
        let alone = hear(&desk, None, build(track));
        let bare = hear(&desk, Some(Songbook::default()), build(track));
        assert!(handed.iter().any(|s| s.abs() > 0.001), "the desk is silent");
        assert_eq!(differ(&handed, &alone), None);
        assert!(differ(&handed, &bare).is_some(), "the edit is not in the engine");
    }
}

/// **A weld of tuned clips is marked**, so the track's Melody leaves the new
/// clip alone, and a weld of clips nothing was done to is not.
/// Undone (`baked` answering `None`), the track would tune the weld again.
#[test]
fn a_weld_is_baked_when_its_file_holds_an_edit() {
    let mut desk = Desk::new("weld", vec![on_take(0.0), on_take(4.0)]);
    let (a, b) = (desk.doc.clips[0].id, desk.doc.clips[1].id);
    desk.rest();
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    let clips = desk.app.arrangement().clips.clone();
    let both: Vec<&ArrClip> = clips.iter().collect();
    assert_eq!(baked(&both, &book, RATE), None, "nothing was done to these");
    desk.edit(b, |e| assert!(e.shift(&[0], 100)));
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    assert!(book.of(a).is_none() && book.of(b).is_some());
    let mark = baked(&both, &book, RATE).expect("one of them was tuned");
    assert!(mark.baked && mark.notes.is_empty());
    // The mark goes through the document, and the macros stop at it.
    let mut welded = on_take(0.0);
    melody::set_edits(&mut welded, Some(&mark));
    assert_eq!(melody::edits(&welded), Some(mark));
    desk.doc.clips[0].extra = welded.extra.clone();
    desk.turn(centred(1.0));
    desk.rest();
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    assert!(book.of(a).is_none(), "the track tuned a clip that was tuned already");
    // And a weld of a baked clip is baked, whatever plays today.
    desk.seat(false);
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    assert!(baked(&[&welded], &book, RATE).is_some());
}

// ── the clip's time ───────────────────────────────────────────────────────

/// **The window's map and the engine's warp are one map**: `ClipMap::heard_s`
/// places a source frame where `warp::project_frame` renders it, within a
/// frame, over random quantizes, trims, stretches and rates. The two live in
/// two crates, and a drag and a render would part company without a word.
/// Undone (`ClipMap` reading a quantize at the rate it was made at), a map
/// from another rate is out by hundreds of frames.
#[test]
fn the_windows_time_map_is_the_warps() {
    use tangent_melody::plan::TimeMap;
    let mut rng = tangent_melody::synth::Lcg::new(7);
    let mut unit = move || f64::from(rng.next_u32()) / f64::from(u32::MAX);
    for round in 0..400 {
        let made_at = [44_100u32, 48_000, 96_000][(unit() * 3.0) as usize % 3];
        let rate = [44_100u32, 48_000, 96_000][(unit() * 3.0) as usize % 3];
        let frames = (f64::from(rate) * (1.0 + 20.0 * unit())) as u64;
        let span = frames as f64 * f64::from(made_at) / f64::from(rate);
        let (mut from, mut to) = (span * 0.1 * unit(), 0.0);
        to += from * (0.6 + 0.8 * unit());
        let mut warp = Vec::new();
        while from < span * 1.05 && warp.len() < 40 {
            warp.push((from as u64, to as u64));
            let step = f64::from(made_at) * (0.05 + unit());
            from += step;
            to += step * (0.55 + 1.3 * unit());
        }
        let clip = ArrClip {
            start_s: 30.0 * unit(),
            offset_s: 2.0 * unit(),
            stretch: 0.5 + 1.5 * unit(),
            warp,
            warp_rate: made_at,
            ..on_take(0.0)
        };
        let map = melody::ClipMap::new(&clip, rate, frames);
        let anchors = warp_plan(&clip, Path::new("a"), rate).map_or(Vec::new(), |(_, a, ..)| a);
        for i in 0..=60 {
            let at = (frames as f64 * f64::from(i) / 60.0) as usize;
            let rendered = crate::warp::project_frame(frames as usize, &anchors, at) as f64;
            let heard = (map.heard_s(at as f64) - clip.start_s + clip.offset_s) / clip.stretch * f64::from(rate);
            assert!((rendered - heard).abs() <= 1.0, "round {round}, frame {at} of {frames}: {rendered} and {heard}");
        }
    }
}

/// **A quantize after Melody lines up the hits where Melody left them.**
/// Undone (the attacks handed back as found), they are where they were sung.
#[test]
fn a_quantize_reads_the_attacks_where_the_plan_put_them() {
    let mut desk = Desk::new("attacks", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    let note = desk.host.told[&id].analysis.as_ref().expect("heard").notes[2];
    let hits = || vec![Transient { at: note.vowel as usize, strength: 1.0 }];
    let (path, decoded) = desk.source(&on_take(0.0));
    let ask = |desk: &Desk| desk.host.where_moved(&desk.app.arrangement().clips[0], &path, decoded.audio(), hits())[0].at;
    assert_eq!(ask(&desk), note.vowel as usize);
    desk.edit(id, |e| assert!(e.move_notes(&[2], 1_000)));
    desk.rest();
    assert_eq!(ask(&desk), note.vowel as usize + 1_000);
}

/// **A tempo that changes under a quantized voice moves the voice**, with no
/// edit made and nothing touched on the clip.
/// Undone (the tick not comparing the maps), nobody asks for the clips.
#[test]
fn a_new_tempo_is_a_new_plan() {
    let mut desk = Desk::new("tempo", vec![on_take(0.0)]);
    let id = desk.id();
    let grid = GridSnap { exp: 0, ..GridSnap::default() };
    desk.turn(TrackMacros { quantize: 1.0, grid, ..TrackMacros::default() });
    let at_first = desk.rest().remove(&id).expect("the clip");
    desk.doc.tempo = TempoMap::constant(97.0);
    desk.settings.record_export.tempo_bpm = 97.0;
    desk.reopen();
    assert!(desk.host.tick(&desk.app, &mut desk.renders, desk.now), "a new tempo did not ask for the clips");
    let then = desk.rest().remove(&id).expect("the clip");
    assert!(at_first.audio.audio().samples != then.audio.audio().samples, "the voice stayed on the old grid");
    assert!(!desk.host.tick(&desk.app, &mut desk.renders, desk.now), "a desk at rest keeps asking");
}

// ── bypass, remove, put back ──────────────────────────────────────────────

/// **A bypassed Melody, and one taken out, play as recorded that instant, and
/// one put back acts again without listening**: its render is still there
/// after a bypass, and after a removal its regions are.
/// Undone (a resting clip's render swept), the un-bypass owes a render.
#[test]
fn bypass_and_remove_play_as_recorded_and_put_back_does_not_listen_again() {
    let mut desk = Desk::new("bypass", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let sung = desk.rest().remove(&id).expect("the clip");
    let (_, decoded) = desk.source(&on_take(0.0));
    let heard = Arc::clone(&desk.host.singers[&id].heard.as_ref().expect("heard").analysis);
    let made = desk.made();

    desk.bypass(true);
    let off = desk.frame().remove(&id).expect("the clip");
    assert!(Arc::ptr_eq(off.audio.audio(), decoded.audio()) && off.settled, "a bypass is heard at once");
    assert!(desk.host.told[&id].analysis.is_some(), "a bypassed window forgot its notes");
    desk.bypass(false);
    let on = desk.frame().remove(&id).expect("the clip");
    assert!(on.settled && Arc::ptr_eq(on.audio.audio(), sung.audio.audio()), "the bypass threw the render away");

    desk.seat(false);
    let out = desk.frame().remove(&id).expect("the clip");
    assert!(Arc::ptr_eq(out.audio.audio(), decoded.audio()) && out.settled);
    assert!(desk.host.told.is_empty(), "the window was left with a clip nobody reaches");
    assert!(desk.renders.is_empty(), "a render nobody can hear was kept");
    desk.seat(true);
    desk.frame();
    assert!(desk.host.ears.values().all(|e| e.asked.is_none()), "it listened again");
    let back = desk.rest().remove(&id).expect("the clip");
    assert_eq!(differ(&back.audio.audio().samples, &sung.audio.audio().samples), None);
    assert_eq!(desk.made(), made, "a region was rendered twice");
    assert!(Arc::ptr_eq(&heard, &desk.host.singers[&id].heard.as_ref().expect("heard").analysis));
}

// ── what the window is told ───────────────────────────────────────────────

/// **The window is told when something changed and never when nothing did**: a
/// desk at rest asks for no frame.
/// Undone (`close` answering every time), it is told twenty times over.
#[test]
fn the_window_is_told_only_what_is_new() {
    let mut desk = Desk::new("told", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    let hearings: Vec<Hearing> = desk.told.iter().map(|h| h[&id].hearing.clone()).collect();
    assert_eq!(hearings, [Hearing::Listening, Hearing::Ready]);
    assert!(desk.told[0][&id].analysis.is_none() && desk.told[1][&id].analysis.is_some());
    let said = desk.told.len();
    for _ in 0..20 {
        assert!(!desk.host.tick(&desk.app, &mut desk.renders, desk.now));
        desk.frame();
        desk.now += REST;
    }
    assert_eq!(desk.told.len(), said, "a desk at rest went on telling the window");
    assert!(desk.host.looks_again().is_none());
}

/// **Another range is another listening, and the notes stay on the page while
/// it is made**; going back to the first costs nothing.
/// Undone (the last listening not acting meanwhile), the page goes blank.
#[test]
fn a_new_range_listens_again_with_the_old_notes_on_the_page() {
    let mut desk = Desk::new("range", vec![on_take(0.0)]);
    let id = desk.id();
    desk.turn(centred(1.0));
    let voice = desk.rest().remove(&id).expect("the clip");
    let first = desk.host.told[&id].analysis.clone().expect("heard");
    desk.turn(TrackMacros { range: Range::Instrument, ..centred(1.0) });
    let meanwhile = desk.frame().remove(&id).expect("the clip");
    let now = &desk.host.told[&id];
    assert_eq!(now.hearing, Hearing::Listening);
    assert!(Arc::ptr_eq(now.analysis.as_ref().expect("the old notes"), &first));
    assert!(Arc::ptr_eq(meanwhile.audio.audio(), voice.audio.audio()), "the edits went quiet while it listened");
    desk.rest();
    let second = desk.host.told[&id].analysis.clone().expect("heard");
    assert!(!Arc::ptr_eq(&first, &second));
    desk.turn(centred(1.0));
    desk.frame();
    assert!(Arc::ptr_eq(desk.host.told[&id].analysis.as_ref().expect("heard"), &first));
}

/// A file the decoder refused says so on the clip, in the decoder's words.
#[test]
fn a_refused_file_says_why() {
    let desk = Desk::new("refused", vec![on_take(0.0)]);
    let mut pass = desk.host.open(&desk.app, &desk.ctx, desk.now);
    pass.refuse(desk.id(), "that runs past three hours");
    assert_eq!(pass.heard[&desk.id()].hearing, Hearing::Refused("that runs past three hours".to_owned()));
    // A clip no Melody reaches has nobody to tell.
    pass.refuse(9_999, "nothing");
    assert_eq!(pass.heard.len(), 1);
}

/// **A voice the renderer cannot move plays as it was recorded, says so, and
/// is not tried again on every frame.**
/// Undone (the failure not remembered), the clip says it is still rendering.
#[test]
fn a_render_that_fails_plays_the_take_and_says_so() {
    let mut desk = Desk::new("failed", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    desk.host.tick(&desk.app, &mut desk.renders, desk.now);
    desk.frame();
    // The answer a panicking chain gives, in place of the good one.
    desk.rest();
    let key = desk.host.singers[&id].last.as_ref().expect("a render").key.clone();
    desk.renders.clear();
    desk.host.singers.get_mut(&id).expect("the clip").last = None;
    locked(&desk.host.crew.board.done).push(Done::Rendered { key, audio: None, failed: Some("no".to_owned()) });
    let played = desk.frame().remove(&id).expect("the clip");
    let (_, decoded) = desk.source(&on_take(0.0));
    assert!(Arc::ptr_eq(played.audio.audio(), decoded.audio()));
    assert_eq!(desk.hearing(id), Hearing::Refused("no".to_owned()));
    for _ in 0..5 {
        desk.frame();
        assert!(desk.host.pending.is_empty(), "it is tried again every frame");
    }
    // Another edit is another try.
    desk.edit(id, |e| assert!(e.shift(&[1], 1)));
    assert!(desk.rest()[&id].settled);
    assert_eq!(desk.hearing(id), Hearing::Ready);
    // One that fails after others were heard is drawn as it plays, too.
    desk.idle_crew();
    desk.edit(id, |e| assert!(e.shift(&[1], 1)));
    desk.frame();
    let key = desk.host.pending.keys().next().expect("a render asked for").clone();
    desk.host.crew.board.post(Done::Rendered { key, audio: None, failed: Some("no".to_owned()) });
    let played = desk.frame().remove(&id).expect("the clip");
    let (path, decoded) = desk.source(&on_take(0.0));
    assert!(Arc::ptr_eq(played.audio.audio(), decoded.audio()));
    let clip = &desk.app.arrangement().clips[0];
    assert!(desk.host.shown(clip, &path, decoded.audio()).is_none(), "the picture is of a render nobody hears");
}

// ── listening ─────────────────────────────────────────────────────────────

/// **A decode heard once is not heard again**: not when the file is decoded
/// again with the same sound in it, and not by the next session, which reads
/// what the last one kept. Other sound under the same path is.
/// Undone (`listen` not asking what is known), the second decode is analysed
/// again.
#[test]
fn the_same_sound_is_listened_to_once() {
    let mut desk = Desk::new("again", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    let first = desk.host.told[&id].analysis.clone().expect("heard");
    // Decoded again: the caches were cleared under it.
    desk.decodes.clear();
    desk.rest();
    assert!(Arc::ptr_eq(&first, desk.host.told[&id].analysis.as_ref().expect("heard")));
    // The next session, with the kept file marked so that it can be told.
    let kept: Vec<PathBuf> = std::fs::read_dir(desk.dir.join("state"))
        .expect("the project's state folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().contains("melody-"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    desk.host = MelodyHost::default();
    desk.rest();
    let second = desk.host.told[&id].analysis.clone().expect("heard");
    assert_eq!((second.content, &second.notes), (first.content, &first.notes));
    let bits = |a: &Analysis| a.f0_cents.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&first), bits(&second));
    // Another take over the same path: heard, and the old answer dropped.
    let mut other = take();
    other.truncate(2 * RATE as usize * 2);
    write(&desk.dir.join("media/take.wav"), RATE, &other);
    desk.decodes.clear();
    desk.rest();
    let third = desk.host.told[&id].analysis.clone().expect("heard");
    assert_ne!(third.content, first.content);
    assert!(third.notes.len() < 5);
    let left = std::fs::read_dir(desk.dir.join("state"))
        .expect("the state folder")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("melody-"))
        .count();
    assert_eq!(left, 1, "the old take's answer was left behind");
}

/// A sine is a note, and a project without a folder is not given one.
/// Undone (`write` not asking for the folder), it is made.
#[test]
fn a_project_without_a_folder_is_not_given_one() {
    let samples: Vec<f32> = (0..RATE as usize)
        .flat_map(|i| [(2.0 * PI * 220.0 * i as f64 / f64::from(RATE)).sin() as f32 * 0.3; 2])
        .collect();
    let source = Clip { samples, rate: RATE, source: PathBuf::from("tone.wav") };
    let nowhere = std::env::temp_dir().join(format!("tangent-melody-{}-nowhere", std::process::id()));
    let shelf = disk::Shelf { project: nowhere.clone(), file: "media/tone.wav".to_owned() };
    let heard = listen(&source, Range::Voice, None, Some(&shelf), &|| true).expect("an answer");
    assert_eq!(heard.analysis.notes.len(), 1);
    assert!(!nowhere.exists(), "listening made a project folder");
}

/// **A note let go does not wait behind a listening**, and comes before the
/// renders a project opening asked for.
/// Undone (a listening handed out first), the render waits.
#[test]
fn a_render_never_waits_for_a_listening() {
    let board = Board::default();
    let source = Arc::new(Clip { samples: vec![0.0; 8], rate: RATE, source: PathBuf::new() });
    let hear = |n: usize| Job::Listen {
        ear: (PathBuf::from(n.to_string()), Range::Voice),
        source: Arc::clone(&source),
        known: None,
        shelf: None,
        edited: Vec::new(),
        stop: Arc::default(),
    };
    {
        let mut jobs = locked(&board.jobs);
        (0..3).for_each(|n| jobs.listens.push_back(hear(n)));
    }
    // The worker that never listens has nothing to do, so it is not asked;
    // the others take the listenings in the order they came.
    for want in ["0", "1"] {
        match board.next(true) {
            Some(Job::Listen { ear, .. }) => assert_eq!(ear.0, PathBuf::from(want)),
            _ => panic!("no listening was handed out"),
        }
    }
    let heard = Arc::new(Listened {
        analysis: Arc::new(Analysis::empty(RATE, 4, 0)),
        range: Range::Voice,
        drifts: Drifts::default(),
    });
    let plan = Plan { pitch: Vec::new(), anchors: vec![TimeAnchor { src: 0, dst: 1 }] };
    let sung = Sung::new(&heard, plan, &Arc::default()).expect("an edit");
    locked(&board.jobs).renders.push_back(Job::Render {
        key: (PathBuf::new(), 0, String::new()),
        clip: on_take(0.0),
        path: PathBuf::new(),
        source,
        sung,
    });
    for listens in [true, false] {
        if !listens {
            locked(&board.jobs).over = true;
        }
        match board.next(listens) {
            Some(Job::Render { .. }) => assert!(listens),
            Some(Job::Listen { .. }) => panic!("the listening went first"),
            None => assert!(!listens),
        }
    }
}

/// **Everything the crew does is work somebody waits for**: a listening, a
/// render a project opening asked for and one of a clip that was just
/// changed. Asked of the system by the worker itself, as it takes each up.
/// Undone (the crew hired at `Utility`), all three are done at `Utility`.
#[test]
#[cfg(target_os = "macos")]
fn every_job_is_done_as_one_somebody_waits_for() {
    let source = Arc::new(Clip { samples: vec![0.0; 8], rate: RATE, source: PathBuf::new() });
    let heard = Arc::new(Listened {
        analysis: Arc::new(Analysis::empty(RATE, 4, 0)),
        range: Range::Voice,
        drifts: Drifts::default(),
    });
    let render = || {
        let plan = Plan { pitch: Vec::new(), anchors: vec![TimeAnchor { src: 0, dst: 1 }] };
        let sung = Sung::new(&heard, plan, &Arc::default()).expect("an edit");
        sung.stop.store(true, Ordering::Relaxed);
        let key = (PathBuf::new(), 0, String::new());
        Job::Render { key, clip: on_take(0.0), path: PathBuf::new(), source: Arc::clone(&source), sung }
    };
    let hear = Job::Listen {
        ear: (PathBuf::new(), Range::Voice),
        source: Arc::clone(&source),
        known: None,
        shelf: None,
        edited: Vec::new(),
        stop: Arc::new(AtomicBool::new(true)),
    };
    let (mut crew, wake) = (Crew::default(), egui::Context::default());
    for (job, now) in [(render(), true), (render(), false), (hear, false)] {
        crew.hand(job, now, &wake);
    }
    let until = Instant::now() + Duration::from_secs(30);
    while locked(&crew.board.was).len() < 3 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    let was = locked(&crew.board.was).clone();
    assert_eq!(was.iter().filter(|(listening, _)| *listening).count(), 1, "{was:?}");
    assert_eq!(was.len(), 3, "{was:?}");
    assert!(was.iter().all(|(_, class)| *class == Some(Class::UserInitiated)), "{was:?}");
}

/// **The window's own thread is told how to say it may wait**, by there being
/// a desk at all. Undone (nobody telling it), there is nothing to call.
#[test]
#[cfg(target_os = "macos")]
fn the_windows_thread_can_say_that_it_may_wait() {
    let _host = MelodyHost::default();
    let quietly = *tangent_ui::melody_panel::QUIETLY.get().expect("the window's thread was told nothing");
    let said = std::thread::spawn(move || {
        quietly();
        background::own_class()
    });
    assert_eq!(said.join().expect("its answer"), Some(Class::Utility));
}

/// **A render nobody wants any more is dropped where it stands**: no region of
/// it is made and nothing is stretched, so the one that replaced it is not
/// behind it in the line.
/// Undone (the stop not asked after the pitch stage), it is stretched for
/// nobody.
#[test]
fn a_render_called_off_makes_nothing() {
    let mut desk = Desk::new("called-off", vec![ArrClip { stretch: 1.3, ..on_take(0.0) }]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    desk.rest();
    let made = desk.made();
    let (path, decoded) = desk.source(&on_take(0.0));
    let sung = desk.host.singers[&id].sung.clone().expect("an edit").job(decoded.audio());
    sung.stop.store(true, Ordering::Relaxed);
    let clip = desk.app.arrangement().clips[0].clone();
    let source = Arc::clone(decoded.audio());
    let mut renders = HashMap::new();
    let left = stretched_clip_audio(&clip, Arc::clone(&source), &path, &mut renders, Some(&sung));
    assert_eq!(left.frames(), source.frames(), "it was stretched for nobody");
    let job = Job::Render { key: (path.clone(), 0, String::new()), clip, path, source, sung };
    assert!(matches!(work(job), Some(Done::Rendered { audio: None, failed: None, .. })));
    assert_eq!(desk.made(), made);
}

/// **Two clips of one edit share one render**: a take cut in twenty under one
/// macro is rendered once and held once.
#[test]
fn clips_with_the_same_edit_share_the_audio() {
    let part = |at: f64, offset_s: f64| ArrClip { offset_s, len_s: 0.5, ..on_take(at) };
    let mut desk = Desk::new("shared", (0..6).map(|i| part(f64::from(i), 0.4 * f64::from(i))).collect());
    desk.turn(centred(1.0));
    let played = desk.rest();
    let first = played.values().next().expect("a clip").audio.audio();
    assert!(played.values().all(|p| p.settled && Arc::ptr_eq(p.audio.audio(), first)));
    assert_eq!(desk.renders.len(), 1);
}

// ── a file, a device or a project that changes under the desk ─────────────

/// **An export of a file that was written over holds the new file**: at the
/// desk's rate, at another, and when the new one is longer. The desk still
/// holds the old recording and its regions, and none of them is in it.
/// Undone (`render` keying a region by what was listened to), the old note is
/// laid over the silence.
#[test]
fn an_export_never_lays_an_old_recording_over_a_new_file() {
    let mut desk = Desk::new("written-over", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 300)));
    assert!(desk.rest()[&id].settled);
    let made = desk.made();
    assert!(loud(&desk.export(RATE)) > 10_000, "the take cannot be heard");
    assert_eq!(desk.made(), made, "the desk's own regions were not used for its own file");
    for silence in [vec![0.0f32; take().len()], vec![0.0f32; take().len() * 2]] {
        desk.overwrite("take.wav", &silence);
        for rate in [RATE, 44_100] {
            assert_eq!(loud(&desk.export(rate)), 0, "{} samples of silence at {rate}", silence.len());
        }
    }
}

/// **And the desk never plays a region an export made of the new file.**
/// Undone (a region kept under what was listened to), the desk has a hole
/// where the note is.
#[test]
fn the_desk_never_plays_what_an_export_made_of_another_file() {
    let mut desk = Desk::new("poisoned", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 300)));
    desk.overwrite("take.wav", &vec![0.0f32; take().len()]);
    assert_eq!(loud(&desk.export(RATE)), 0);
    let played = desk.rest().remove(&id).expect("the clip");
    assert!(played.settled);
    let (_, decoded) = desk.source(&on_take(0.0));
    let sung = desk.host.singers[&id].sung.clone().expect("an edit");
    let whole =
        render::render(&decoded.audio().samples, STEREO, RATE, &sung.heard.analysis, &sung.plan, Backend::default())
            .expect("a moved voice");
    assert_eq!(differ(&whole, &played.audio.audio().samples), None);
}

/// **An export at another rate leaves the desk's regions alone**: what it
/// renders is kept for its own length, where twenty clips cut from one take
/// share it, and not where the next edit's regions are.
/// Undone (one store for both), the desk holds the export's regions too.
#[test]
fn an_exports_regions_are_not_kept_among_the_desks() {
    let part = |at: f64, offset_s: f64| ArrClip { offset_s, len_s: 0.8, ..on_take(at) };
    let mut desk = Desk::new("stores", vec![part(0.0, 0.0), part(1.0, 0.8)]);
    desk.turn(centred(1.0));
    desk.rest();
    let ids: Vec<u64> = desk.doc.clips.iter().map(|c| c.id).collect();
    desk.edit(ids[1], |e| assert!(e.shift(&[4], 100)));
    desk.rest();
    let held = |desk: &Desk| (desk.made(), locked(&desk.host.patches.kept).bytes);
    let before = held(&desk);
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    let doc = desk.app.clip_doc().expect("a document");
    let resolve = |rel: &str| Arrangement::resolve(&doc, rel);
    for rate in [44_100, 96_000] {
        let _ = export_clip_placement(desk.app.arrangement(), &[], rate, &book, resolve);
    }
    assert_eq!(held(&desk), before, "the desk keeps audio it never plays");
    // The two clips differ in one note, so the second renders one region.
    let elsewhere = book.of(ids[0]).and_then(|s| s.elsewhere.clone()).expect("a store of the book's own");
    assert_eq!(elsewhere.made.load(Ordering::Relaxed), 2 * (5 + 1), "at two rates");
}

/// **A device that reopens at the same rate changes nothing that is heard**:
/// the clip goes on with its last render and its notes stay on the page while
/// the new decode is read, and nothing is rendered again.
/// Undone (`Sound::like` asking for the very decode), it falls back to the
/// take as recorded, with an empty page.
#[test]
fn a_device_that_reopens_at_the_same_rate_is_not_heard() {
    let mut desk = Desk::new("reopened", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let on = desk.rest().remove(&id).expect("the clip");
    let notes = desk.host.told[&id].analysis.clone().expect("heard");
    let made = desk.made();
    let on_the_page = |desk: &Desk| desk.host.told[&id].analysis.as_ref().is_some_and(|a| Arc::ptr_eq(a, &notes));
    for bypassed in [false, true] {
        desk.bypass(bypassed);
        desk.frame();
        desk.restart();
        // A reload before the file is decoded again asks nothing about it.
        let pass = desk.host.open(&desk.app, &desk.ctx, desk.now);
        assert!(pass.heard[&id].analysis.as_ref().is_some_and(|a| Arc::ptr_eq(a, &notes)));
        assert_eq!(pass.owing.contains(&id), !bypassed, "nobody has looked at the clip");
        let first = desk.frame().remove(&id).expect("the clip");
        assert!(on_the_page(&desk), "the page went blank (bypassed: {bypassed})");
        if bypassed {
            assert!(Arc::ptr_eq(first.audio.audio(), desk.source(&on_take(0.0)).1.audio()));
            continue;
        }
        assert!(Arc::ptr_eq(first.audio.audio(), on.audio.audio()), "it fell back to the take as recorded");
        assert!(!first.settled && desk.host.owes() && desk.host.pending.is_empty(), "nobody has read the decode yet");
        let then = desk.rest().remove(&id).expect("the clip");
        assert!(then.settled && Arc::ptr_eq(then.audio.audio(), on.audio.audio()), "it was rendered again");
        assert!(!desk.host.owes() && desk.made() == made && on_the_page(&desk));
    }
}

/// **A frozen track's clip still at work is owed to a pass that plays it**
/// (`thaw::Thaw`), and to nobody else: playback and every other export have the
/// track's file. Red with the frozen lanes left out of what is asked for by
/// name.
#[test]
fn a_frozen_clip_at_work_is_owed_to_a_pass_that_plays_it_live() {
    let mut desk = Desk::new("thawed", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    desk.freeze(true);
    desk.frame();
    assert!(!desk.host.owes() && desk.host.owes_any(&[id]), "the clip is said to be ready");
    desk.rest();
    assert!(!desk.host.owes_any(&[id]), "the clip is owed for good");
}

/// **A song's first save is not heard**: its folder is moved to where it was
/// asked for, every file in it has another path, and a tuned clip goes on with
/// the render it has, a stretched one too, which is seconds to make again. A
/// clip whose file is outside the project keeps it where it is.
///
/// Undone (nothing taken along), the first frame in the new folder plays the
/// take as recorded with an empty page.
#[test]
fn a_song_that_moves_house_keeps_its_renders() {
    let mut desk = Desk::new("house", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let on = desk.rest().remove(&id).expect("the clip");
    let notes = desk.host.told[&id].analysis.clone().expect("heard");
    let made = desk.made();

    let to = desk.dir.with_extension("saved");
    let _ = std::fs::remove_dir_all(&to);
    assert!(desk.app.save_project_first(&to), "the song was not saved");
    let old = std::mem::replace(&mut desk.dir, to);
    assert!(!old.exists(), "fixture: the folder was copied and not moved");
    assert!(desk.source(&on_take(0.0)).0.starts_with(&desk.dir), "fixture: the files are read in the old place");
    desk.decodes.retain(|path, _| path.starts_with(&desk.dir));

    let first = desk.frame().remove(&id).expect("the clip");
    assert!(Arc::ptr_eq(first.audio.audio(), on.audio.audio()), "it fell back to the take as recorded");
    assert!(desk.host.told[&id].analysis.as_ref().is_some_and(|a| Arc::ptr_eq(a, &notes)), "the page went blank");
    let then = desk.rest().remove(&id).expect("the clip");
    assert!(then.settled && Arc::ptr_eq(then.audio.audio(), on.audio.audio()), "it was rendered again");
    assert!(!desk.host.owes() && desk.made() == made);
}

/// **What stands in is never another take's**, however alike the two files
/// are: one that shows is not stood in for at all, and one that hides between
/// the samples that are compared is found out when the crew has read it, with
/// nothing rendered from it on the old take's notes.
/// Undone (a render handed out before the listening is back), one is begun
/// from the new file on the old one's notes.
#[test]
fn another_take_under_the_same_name_is_not_stood_in_for() {
    let mut desk = Desk::new("alike", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let on = desk.rest().remove(&id).expect("the clip");
    let old = desk.host.told[&id].analysis.clone().expect("heard").content;

    // Quieter between two of the samples the print reads, in the note that is
    // moved, and nowhere else. A render is owed while nobody has read it.
    let mut hidden = take();
    let step = (hidden.len() / 512) | 1;
    let at = step * (hidden.len() / step / 3);
    hidden[at + 1..at + step].iter_mut().for_each(|s| *s *= 0.5);
    desk.overwrite("take.wav", &hidden);
    desk.restart();
    desk.edit(id, |e| assert!(e.shift(&[1], 10)));
    let first = desk.frame().remove(&id).expect("the clip");
    assert!(Arc::ptr_eq(first.audio.audio(), on.audio.audio()), "the change was meant to hide");
    assert!(desk.host.pending.is_empty(), "it is rendered on the notes of another take");
    // What is heard in the end is each file's own, the first one's again too.
    for content_is_old in [false, true] {
        if content_is_old {
            desk.overwrite("take.wav", &take());
            desk.restart();
        }
        let (_, decoded) = desk.source(&on_take(0.0));
        let then = desk.rest().remove(&id).expect("the clip");
        let sung = desk.host.singers[&id].sung.clone().expect("an edit");
        assert_eq!(sung.heard.analysis.content == old, content_is_old);
        let whole =
            render::render(&decoded.audio().samples, STEREO, RATE, &sung.heard.analysis, &sung.plan, Backend::default())
                .expect("a moved voice");
        assert_eq!(differ(&whole, &then.audio.audio().samples), None);
    }

    let other: Vec<f32> = take().iter().map(|s| s * 0.5).collect();
    desk.overwrite("take.wav", &other);
    desk.restart();
    let first = desk.frame().remove(&id).expect("the clip");
    let (_, decoded) = desk.source(&on_take(0.0));
    assert!(Arc::ptr_eq(first.audio.audio(), decoded.audio()), "another take was played for this one");
}

/// **A listening nobody waits for any more is not done**: not when the device
/// went and took the decodes with it, not when the clip was deleted, and not
/// when the project was left. The decodes it held go with it, and one that has
/// begun stops where it is.
/// Undone (`withdraw` taking nothing out of the line), the new decodes stand
/// behind the old ones.
#[test]
fn a_listening_nobody_waits_for_leaves_the_line() {
    let named = |n: usize| ArrClip { path: format!("media/take-{n}.wav"), ..on_take(n as f64 * 4.0) };
    let mut desk = Desk::new("line", (0..6).map(named).collect());
    (0..6).for_each(|n| desk.overwrite(&format!("take-{n}.wav"), &take()[..RATE as usize]));
    desk.idle_crew();
    let held = |desk: &Desk| desk.decodes.values().map(|d| Arc::downgrade(d.audio())).collect::<Vec<_>>();
    let gone = |was: &[Weak<Clip>]| was.iter().all(|w| w.upgrade().is_none());

    desk.frame();
    assert_eq!(desk.in_line(), [true; 6]);
    let was = held(&desk);
    desk.restart();
    assert!(desk.in_line().is_empty() && gone(&was), "the old decodes are still held");
    // And with nobody to say so: decoded again under the same names.
    desk.frame();
    desk.decodes.clear();
    desk.frame();
    assert_eq!(desk.in_line(), [true; 6], "a decode nobody holds is still in line");

    desk.doc.clips.truncate(3);
    desk.reopen();
    desk.frame();
    assert_eq!(desk.in_line(), [true; 3], "a deleted clip's file is still in line");

    // One is begun, and the project is left while it is.
    let begun = desk.host.crew.board.next(true).expect("a listening");
    assert!(desk.host.forget().is_empty());
    assert!(desk.in_line().is_empty());
    assert!(work(begun).is_none(), "it was listened to for nobody");
}

/// **A listening called off stops within a second of audio**, wherever it
/// is, and keeps nothing of a take it has not heard to the end.
/// Undone (nobody asked while the audio is read), a take of half a minute is
/// asked about three times.
#[test]
fn a_listening_called_off_midway_stops() {
    let project = std::env::temp_dir().join(format!("tangent-melody-{}-midway", std::process::id()));
    std::fs::create_dir_all(project.join("media")).expect("a project");
    write(&project.join("media/take.wav"), RATE, &take());
    let shelf = disk::Shelf { project: project.clone(), file: "media/take.wav".to_owned() };
    let source = Clip { samples: take().repeat(10), rate: RATE, source: PathBuf::new() };
    let looks = std::cell::Cell::new(0usize);
    let hear = |until: usize| {
        looks.set(0);
        let wanted = || {
            looks.set(looks.get() + 1);
            looks.get() <= until
        };
        let kept = |p: &Path| std::fs::read_dir(p.join("state")).map_or(0, |d| d.count());
        (listen(&source, Range::Voice, None, Some(&shelf), &wanted).is_some(), kept(&project))
    };
    let seconds = source.seconds() as usize;
    for until in [0, 1, 2, seconds / 2, seconds] {
        assert_eq!(hear(until), (false, 0), "called off at look {until}");
        assert_eq!(looks.get(), until + 1, "it went on");
    }
    assert_eq!(hear(usize::MAX), (true, 1));
    assert!(looks.get() > seconds, "{} looks at {seconds} s of audio", looks.get());
    let _ = std::fs::remove_dir_all(&project);
}

/// **An answer about a decode that was replaced is not taken in**, however
/// late it comes.
/// Undone (`land` taking any answer for the file), the tuned clip drops back
/// to the take as recorded and is rendered again.
#[test]
fn an_old_decodes_answer_changes_nothing() {
    let mut desk = Desk::new("late", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    let on = desk.rest().remove(&id).expect("the clip");
    let (path, decoded) = desk.source(&on_take(0.0));
    let old = Arc::new(Clip { samples: decoded.audio().samples.clone(), rate: RATE, source: path.clone() });
    let heard = Arc::clone(desk.host.singers[&id].heard.as_ref().expect("heard"));
    desk.host.crew.board.post(Done::Listened {
        ear: (path, Range::Voice),
        sound: Sound::of(&old),
        heard: Ok(Arc::new(Listened {
            analysis: Arc::new(Analysis::empty(RATE, old.frames() as u64, 7)),
            range: Range::Voice,
            drifts: heard.drifts.clone(),
        })),
        learned: HashMap::new(),
    });
    let played = desk.frame().remove(&id).expect("the clip");
    assert!(played.settled && Arc::ptr_eq(played.audio.audio(), on.audio.audio()));
    assert!(desk.host.ears.values().all(|e| e.asked.is_none()), "it is listened to again");
}

/// **A clip is planned on the range its own track asks for**, and on no other
/// that happened to be heard first in the same file.
/// Undone (a landing handing its analysis to every edited clip of the file),
/// the second track's clip is planned on the first one's range.
#[test]
fn a_file_on_two_tracks_is_heard_for_each_ones_range() {
    let mut desk = Desk::new("ranges", vec![on_take(0.0), ArrClip { lane: 1, ..on_take(0.0) }]);
    desk.settings.rows[1].kind = desk.settings.rows[0].kind.clone();
    let tracks: Vec<TrackId> = desk.settings.desk_ids()[..2].to_vec();
    let bay = SeatBay::new(Node::Track(tracks[1]), Rack::Chain(0), 0);
    desk.settings.plugins.insert(bay, melody::UNIT.to_owned());
    let mut doc = melody::doc(&desk.doc);
    doc.tracks.insert(tracks[1].to_string(), TrackMacros { range: Range::Instrument, ..TrackMacros::default() });
    melody::set_doc(&mut desk.doc, &doc);
    desk.reopen();
    desk.rest();
    let wants: HashMap<u64, Range> =
        desk.doc.clips.iter().map(|c| (c.id, [Range::Voice, Range::Instrument][c.lane])).collect();
    assert_eq!(desk.host.told.len(), 2, "both tracks have a Melody");
    for id in wants.keys() {
        desk.edit(*id, |e| assert!(e.shift(&[1], 100)));
    }
    desk.rest();
    // The next session, with nothing kept.
    std::fs::remove_dir_all(desk.dir.join("state")).expect("the kept answers");
    desk.host = MelodyHost::default();
    desk.idle_crew();
    desk.frame();
    let jobs: Vec<Job> = std::mem::take(&mut locked(&desk.host.crew.board.jobs).listens).into();
    assert_eq!(jobs.len(), 2);
    let mut read: Vec<(Range, Vec<Range>)> = Vec::new();
    // One at a time, in either order, with a frame after each.
    for job in jobs {
        let Job::Listen { ear: (_, range), edited, .. } = &job else { panic!("a render before a listening") };
        read.push((*range, edited.iter().map(|(clip, _)| wants[clip]).collect()));
        desk.host.crew.board.post(work(job).expect("an answer"));
        desk.frame();
        for (id, want) in &wants {
            let on = desk.host.singers.get(id).and_then(|s| s.heard.as_ref()).map(|h| h.range);
            assert!(on.is_none_or(|r| r == *want), "a clip that asks for {want:?} is planned on {on:?}");
        }
    }
    assert!(wants.keys().all(|id| desk.host.singers[id].heard.is_some()));
    assert!(read.iter().all(|(range, edits)| edits == &[*range]), "edits are read for a range nobody asked: {read:?}");
}

/// **Nothing of one project is left standing in the next**, whose clips have
/// the same ids: not its notes in the window, and not its renders in the
/// cache.
/// Undone (`rest` keeping whatever the id had), the bypassed clip shows the
/// last song's notes.
#[test]
fn another_project_begins_with_nothing_of_the_last_one() {
    for told in [true, false] {
        let mut a = Desk::new("left", vec![on_take(0.0)]);
        a.rest();
        let id = a.id();
        a.edit(id, |e| assert!(e.shift(&[1], 100)));
        a.rest();
        let notes = a.host.told[&id].analysis.clone().expect("heard");
        let mut b = Desk::new("entered", vec![on_take(0.0)]);
        assert_eq!(b.id(), id, "ids begin again in every document");
        b.overwrite("take.wav", &take()[..RATE as usize]);
        (b.host, b.renders) = (std::mem::take(&mut a.host), std::mem::take(&mut a.renders));
        // Forgotten as the desk forgets it, and by the paths alone.
        if told {
            assert!(b.host.forget().is_empty(), "what the window is told at once");
            assert!(b.host.singers.is_empty() && b.host.ears.is_empty());
        }
        b.bypass(true);
        b.frame();
        let shown = b.host.told.get(&id).and_then(|h| h.analysis.clone());
        assert!(shown.is_none_or(|a| !Arc::ptr_eq(&a, &notes)), "the window was given another song's notes");
        assert!(b.renders.is_empty(), "the last song's audio is kept for this one's clip");
        b.bypass(false);
        b.rest();
        assert_ne!(b.host.told[&id].analysis.as_ref().expect("heard").content, notes.content);
    }
}

/// **A bypassed Melody acts on nothing**: a quantize finds the attacks where
/// they were sung, and a zoom draws the take that plays.
/// Undone (both asking what the window was told, which a bypass keeps), the
/// quantize is off by the note's move and the zoom draws the edited render.
#[test]
fn a_bypassed_melody_moves_no_attack_and_draws_no_render() {
    let mut desk = Desk::new("resting", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    let note = desk.host.told[&id].analysis.as_ref().expect("heard").notes[2];
    let (path, decoded) = desk.source(&on_take(0.0));
    desk.edit(id, |e| assert!(e.move_notes(&[2], 1_000)));
    desk.rest();
    let ask = |desk: &Desk| {
        let clip = &desk.app.arrangement().clips[0];
        let hits = vec![Transient { at: note.vowel as usize, strength: 1.0 }];
        let at = desk.host.where_moved(clip, &path, decoded.audio(), hits)[0].at;
        (at, desk.host.shown(clip, &path, decoded.audio()).is_some())
    };
    let sung = note.vowel as usize;
    assert_eq!(ask(&desk), (sung + 1_000, true));
    desk.bypass(true);
    desk.rest();
    assert_eq!(ask(&desk), (sung, false));
    desk.bypass(false);
    desk.rest();
    assert_eq!(ask(&desk), (sung + 1_000, true));
}

// ── a frozen lane, and a measure ──────────────────────────────────────────

/// **A frozen lane owes nothing and leaves nothing out**: a realtime export
/// does not wait for a render nobody would hear, and a normalize of one of its
/// clips measures it as it will play when the lane is thawed, which it does at
/// once.
/// Undone (`owe` not asking about the lane, and the songbook passing its clips
/// over whoever asks), the export is refused and the clip is measured as it
/// was recorded.
#[test]
fn a_frozen_lane_owes_nothing_and_is_measured_as_it_will_play() {
    let mut desk = Desk::new("frozen", vec![on_take(0.0)]);
    let id = desk.id();
    desk.rest();
    desk.freeze(true);
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    desk.frame();
    assert!(!desk.host.owes(), "a realtime export waits for a clip nobody hears");
    assert!(!desk.host.ready(&desk.app, &[id]), "and a normalize would render it with nothing on screen");
    desk.rest();
    assert!(desk.host.ready(&desk.app, &[id]));
    let of = |desk: &mut Desk, only: Option<&[u64]>| {
        desk.host.songbook(&desk.app, only, &desk.decodes, RATE).of(id).is_some()
    };
    assert!(of(&mut desk, Some(&[id])), "the clip was measured as it was recorded");
    assert!(!of(&mut desk, None), "an export plays the lane's file and not its clips");
    desk.freeze(false);
    assert!(desk.frame()[&id].settled, "a thaw is not heard at once");
}

/// **A measure waits for the crew instead of doing its work again**, whether
/// the listening is still in line or under way, and says beforehand that there
/// is something to wait for.
/// Undone (the songbook listening for itself), the crew's own is still out
/// when the answer is there, and (the answer not passed on) the clip goes on
/// playing as recorded until something else asks for it.
#[test]
fn a_measure_does_not_listen_to_what_the_crew_is_listening_to() {
    for idle in [true, false] {
        let mut desk = Desk::new(if idle { "in-line" } else { "under-way" }, vec![on_take(0.0)]);
        let id = desk.id();
        desk.overwrite("take.wav", &take().repeat(4));
        desk.turn(centred(1.0));
        assert!(!desk.host.ready(&desk.app, &[id]), "a clip nobody has looked at");
        if idle {
            desk.idle_crew();
        }
        assert!(!desk.frame()[&id].settled, "its length would be written down before anybody knows it");
        assert!(!desk.host.ready(&desk.app, &[id]), "a clip that is being listened to");
        assert!(desk.host.ready(&desk.app, &[id + 1]), "a clip no Melody reaches waits for nobody");
        let book = desk.host.songbook(&desk.app, Some(&[id]), &desk.decodes, RATE);
        assert!(book.of(id).is_some());
        assert!(desk.host.ears.values().all(|e| e.asked.is_none()), "the crew is still at it (idle: {idle})");
        assert!(desk.in_line().is_empty() && locked(&desk.host.crew.board.done).is_empty());
        assert!(desk.host.tick(&desk.app, &mut desk.renders, desk.now), "the desk was not told what it waited for");
        if !idle {
            desk.rest();
            assert!(desk.host.ready(&desk.app, &[id]));
        }
    }
}

/// **A time edit that has to be left out says so** on a clip with nothing
/// else to render, where there is no key to look a render up by.
/// Undone (the length asked after the key), the clip says it is ready.
///
/// The file is as long as a file may be: four gigabytes of silence that no
/// system maps until it is read, but one that counts them when they are asked
/// for would have to have them.
#[cfg(not(windows))]
#[test]
fn a_move_past_the_longest_clip_says_so() {
    let frames = tangent_record::decode::MAX_FRAMES;
    let mut desk = Desk::new("ceiling", vec![on_take(0.0)]);
    let id = desk.id();
    let short = desk.source(&on_take(0.0)).1;
    let path = desk.dir.join("media/take.wav");
    let source = Arc::new(Clip { samples: vec![0.0; frames * STEREO], rate: RATE, source: path.clone() });
    let last = frames as u64 - 48_000;
    let note = analysis::Detected { start: last, vowel: last + 10, end: last + 24_000, centre_c: 6_000.0, confidence: 1.0 };
    let analysis = Analysis { notes: Arc::from([note]), ..Analysis::empty(RATE, frames as u64, 1) };
    let mut edits = ClipEdits::snapshot_from(&analysis);
    assert!(edits.move_notes(&[0], 40_000));
    melody::set_edits(&mut desk.doc.clips[0], Some(&edits));
    desk.reopen();
    let heard = Arc::new(Listened { analysis: Arc::new(analysis), range: Range::Voice, drifts: Drifts::default() });
    let ear = Ear { sound: Sound::of(&source), heard: Some(heard), ..Ear::default() };
    desk.host.ears.insert((path.clone(), Range::Voice), ear);
    desk.host.tick(&desk.app, &mut desk.renders, desk.now);
    let mut pass = desk.host.open(&desk.app, &desk.ctx, desk.now);
    let clip = &desk.app.arrangement().clips[0];
    let plain = Played { audio: short, stand_in: None, settled: true };
    desk.host.play(&mut pass, clip, &path, &source, plain, &desk.renders);
    let sung = desk.host.singers[&id].sung.clone().expect("a move in time");
    assert!(sung.too_long(clip, RATE, frames) && sung.key(clip, &path, RATE, frames).is_none(), "fixture");
    assert!(matches!(&pass.heard[&id].hearing, Hearing::Refused(why) if why.contains("longest")), "{:?}", pass.heard[&id].hearing);
}

/// **A tempo an export saw first is still news to the desk.**
/// Undone (the songbook writing the maps the tick compares), nobody asks for
/// the clips, and the desk stays on the old grid.
#[test]
fn a_tempo_seen_by_an_export_first_still_reaches_the_desk() {
    let mut desk = Desk::new("tempo-seen", vec![on_take(0.0)]);
    let grid = GridSnap { exp: 0, ..GridSnap::default() };
    desk.turn(TrackMacros { quantize: 1.0, grid, ..TrackMacros::default() });
    desk.rest();
    let id = desk.id();
    let old = desk.host.singers[&id].sung.clone().expect("a quantized voice").plan.clone();
    desk.doc.tempo = TempoMap::constant(97.0);
    desk.settings.record_export.tempo_bpm = 97.0;
    desk.reopen();
    let book = desk.host.songbook(&desk.app, None, &desk.decodes, RATE);
    assert_ne!(book.of(id).expect("a quantized voice").plan, old, "the export is on the old grid");
    assert!(desk.host.tick(&desk.app, &mut desk.renders, desk.now), "a new tempo did not ask for the clips");
    assert!(!desk.host.tick(&desk.app, &mut desk.renders, desk.now), "and it asks once");
}

/// **What was kept was split at the attacks the detector finds today.** The
/// detector is not in the crate whose version the name carries, and an answer
/// split at others is another analysis.
/// Undone (the attacks not in the name), the kept answer is read whatever it
/// was split at.
#[test]
fn a_kept_answer_split_at_other_attacks_is_not_read() {
    let project = std::env::temp_dir().join(format!("tangent-melody-{}-split-at", std::process::id()));
    std::fs::create_dir_all(project.join("media")).expect("a project");
    write(&project.join("media/take.wav"), RATE, &take());
    let source = Clip { samples: take(), rate: RATE, source: project.join("media/take.wav") };
    let shelf = disk::Shelf { project: project.clone(), file: "media/take.wav".to_owned() };
    let hear = || listen(&source, Range::Voice, None, Some(&shelf), &|| true).expect("an answer");
    let first = hear();
    let attacks = crate::transient::pick(&crate::transient::analyse(&source).expect("a take"), ONSET_SENSITIVITY);
    let onsets = fold(attacks.iter().map(|t| t.at as u64));
    let content = first.analysis.content;
    let name = |onsets: u64| disk::Name { content, rate: RATE, range: Range::Voice, onsets };
    // An answer that can be told from a fresh one, kept under other attacks
    // and then under these.
    let marked = Analysis { notes: Arc::from([]), ..(*first.analysis).clone() };
    assert!(shelf.write(name(onsets ^ 1), &marked));
    assert_eq!(hear().analysis.notes, first.analysis.notes, "an answer split at other attacks was read");
    assert!(shelf.write(name(onsets), &marked));
    assert!(hear().analysis.notes.is_empty(), "the kept answer was not read at all");
    let _ = std::fs::remove_dir_all(&project);
}

// ── every road ────────────────────────────────────────────────────────────

/// **The desk asks Melody on every road that plays, draws, measures or writes
/// a clip.** A source scan, because `DesktopApp` cannot be built in a test:
/// each of these roads has once been the one that forgot a treatment the
/// others had.
#[test]
fn the_desk_asks_melody_on_every_road() {
    let whole = include_str!("../desktop.rs");
    let src = &whole[..whole.find("\nmod tests {").expect("the tests module")];
    let body = |name: &str| {
        let at = src.find(name).unwrap_or_else(|| panic!("no {name}"));
        &src[at..at + src[at..].find("\n    }\n").expect("its end")]
    };
    for (road, asks) in [
        ("    fn reload_clips(", "self.melody.play(&mut sung, clip, &path, &source, plain, &self.stretch_cache)"),
        ("    fn reload_clips(", "self.melody.close(sung, doc_path.is_some().then_some(&live_files), &mut live_stretches)"),
        ("    fn refresh_pictures(", "self.melody.shown(clip, &path, &decoded.clip)"),
        ("    fn normalize_clips(", "self.melody_book(Some(ids))"),
        ("    fn glue_audio_clips(", "self.melody_book(Some(ids))"),
        ("    fn glue_audio_clips(", "melody: crate::melody_host::baked(&picked, &book, rate)"),
        ("    fn start_offline_render(", "melody: Some(book)"),
        ("    fn start_bounce(", "self.melody.owes()"),
        // Every road to another session, and the one that empties the decodes
        // under this one.
        ("    fn switch_project(", "if self.app.project_doc() != left.as_deref() {\n            self.app.set_melody_heard(self.melody.forget());"),
        ("    fn adopt_fresh_from_template(", "self.app.set_melody_heard(self.melody.forget());"),
        ("            | tangent_ui::ports::ProjectRequest::NewDiscarding => {", "self.app.set_melody_heard(self.melody.forget());"),
        ("    fn start_engine(", "self.melody.stop_listening();"),
    ] {
        assert!(body(road).contains(asks), "{road} no longer asks `{asks}`");
    }
    // The tick stands in front of the reload it owes.
    let tick = src.find("self.melody.tick(&self.app, &mut self.stretch_cache").expect("the tick");
    assert!(tick < src.find("self.run_warm(ctx);").expect("the reload's own door"));
    // A measure that has to listen or render first says so on the screen.
    for arm in [
        "R::NormalizeClips(ids) if self.melody.ready(&self.app, &ids) => self.normalize_clips(&ids),",
        "self.announce(ctx, \"Normalising clips\", Some(detail), Chore::NormalizeClips(ids));",
        "Chore::NormalizeClips(ids) => self.normalize_clips(&ids),",
    ] {
        assert!(src.contains(arm), "a normalize that waits for Melody no longer goes through `{arm}`");
    }
    // Nothing hands the chain a clip without saying what Melody did to it.
    let bare = src.matches("stretched_clip_audio(").count();
    assert_eq!(bare, 4, "a new caller of the chain: does it ask Melody?");
}

/// What the brief asks to be measured, on a machine that is not busy:
/// `cg test --release -p tangent --bin tangent three_minutes -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, in release"]
fn three_minutes_of_voice() {
    let mut desk = Desk::new("measure", vec![on_take(0.0)]);
    let notes: Vec<(f32, f64)> = (0..300).map(|i| (5_700.0 + ((i * 7) % 12) as f32 * 100.0 + 20.0, 0.45)).collect();
    let voice = sing(&VoiceSpec::new(RATE).notes(&notes, 0.15)).0;
    write(&desk.dir.join("media/take.wav"), RATE, &to_interleaved_stereo(&voice));
    let id = desk.id();
    let (_, decoded) = desk.source(&on_take(0.0));
    println!("the take: {:.1} s, {} MB decoded", decoded.audio().seconds(), decoded.audio().samples.len() * 4 / 1_000_000);
    let t = Instant::now();
    desk.rest();
    println!("listening, everything in it: {:.2} s", t.elapsed().as_secs_f64());
    println!("notes: {}", desk.host.told[&id].analysis.as_ref().expect("heard").notes.len());
    let kept: u64 = std::fs::read_dir(desk.dir.join("state"))
        .expect("the state folder")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("melody-"))
        .map(|e| e.metadata().map_or(0, |m| m.len()))
        .sum();
    println!("kept on disk: {} KB", kept / 1_000);
    // From the frame that sees the edit to the render in the desk's hands:
    // what the ear adds to it is a frame before and a frame after.
    let app = |desk: &mut Desk, what: &str, change: &dyn Fn(&mut ClipEdits)| {
        desk.edit(id, |e| change(e));
        let t = Instant::now();
        desk.frame();
        while !desk.host.pending.is_empty() {
            std::thread::sleep(Duration::from_micros(200));
            desk.host.tick(&desk.app, &mut desk.renders, desk.now);
        }
        println!("{what}: {:.0} ms", t.elapsed().as_secs_f64() * 1_000.0);
        assert!(desk.rest()[&id].settled);
    };
    for _ in 0..3 {
        app(&mut desk, "one note moved in pitch", &|e| assert!(e.shift(&[40], 30)));
    }
    for _ in 0..3 {
        app(&mut desk, "one note moved in time", &|e| assert!(e.move_notes(&[40], 400)));
    }
    for dial in [0.4f32, 0.7, 1.0] {
        desk.turn(TrackMacros { quantize: dial, ..TrackMacros::default() });
        let t = Instant::now();
        desk.rest();
        println!("the time dial at {dial}, every note: {:.0} ms", t.elapsed().as_secs_f64() * 1_000.0);
        app(&mut desk, "one note moved in time under it", &|e| assert!(e.move_notes(&[40], 100)));
    }
    desk.turn(TrackMacros::default());
    desk.rest();
    desk.turn(centred(1.0));
    let t = Instant::now();
    desk.rest();
    println!("every note centred: {:.2} s", t.elapsed().as_secs_f64());
    for _ in 0..3 {
        app(&mut desk, "one note moved after that", &|e| assert!(e.shift(&[40], 100)));
    }
    let regions = locked(&desk.host.patches.kept).bytes;
    let render = desk.renders.values().map(|d| d.audio().samples.len() * 4).sum::<usize>();
    println!("held for it: the render {} MB, the regions {} MB", render / 1_000_000, regions / 1_000_000);
    desk.doc.clips[0].stretch = 1.1;
    desk.reopen();
    desk.rest();
    app(&mut desk, "one note moved in a take stretched by a tenth", &|e| assert!(e.shift(&[40], 100)));
}
