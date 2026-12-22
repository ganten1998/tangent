//! What the host promises about a clip under a Tangent Melody, on a desk with
//! a real document, real files and a synthetic singer whose every note is
//! known.

use std::f64::consts::PI;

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
struct Desk {
    dir: PathBuf,
    settings: Settings,
    doc: Arrangement,
    app: TangentApp,
    host: MelodyHost,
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
    fn new(tag: &str, clips: Vec<ArrClip>) -> Self {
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

    fn bypass(&mut self, off: bool) {
        let bay = self.bay();
        if off {
            self.settings.bypass.insert(bay);
        } else {
            self.settings.bypass.remove(&bay);
        }
        self.reopen();
    }

    fn turn(&mut self, macros: TrackMacros) {
        let mut doc = melody::doc(&self.doc);
        doc.tracks.insert(self.settings.desk_ids()[0].to_string(), macros);
        melody::set_doc(&mut self.doc, &doc);
        self.reopen();
    }

    /// Change a clip's notes, from its entry or from what was heard.
    fn edit(&mut self, clip: u64, change: impl FnOnce(&mut ClipEdits)) {
        let heard = self.host.singers.get(&clip).and_then(|s| s.heard.clone()).expect("a clip that was listened to");
        let c = self.doc.clips.iter_mut().find(|c| c.id == clip).expect("the clip");
        let mut edits = melody::edits(c).unwrap_or_else(|| ClipEdits::snapshot_from(&heard.analysis));
        change(&mut edits);
        melody::set_edits(c, Some(&edits));
        self.reopen();
    }

    fn source(&mut self, clip: &ArrClip) -> (PathBuf, Decoded) {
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
    fn rest(&mut self) -> HashMap<u64, Played> {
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

    fn id(&self) -> u64 {
        self.doc.clips[0].id
    }

    fn hearing(&self, clip: u64) -> Hearing {
        self.host.told.get(&clip).map(|h| h.hearing.clone()).expect("a reached clip")
    }

    fn made(&self) -> usize {
        self.host.patches.made.load(Ordering::Relaxed)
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

fn on_take(at: f64) -> ArrClip {
    ArrClip { kind: ClipKind::Audio, path: "media/take.wav".to_owned(), start_s: at, ..ArrClip::default() }
}

fn centred(pct: f32) -> TrackMacros {
    TrackMacros { center: pct, ..TrackMacros::default() }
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
    // Stretched whatever the clip's own quantize is: a slice leaves a hole
    // where a note got longer.
    let sliced = ArrClip { warp_fit: "slice".to_owned(), ..clip.clone() };
    assert_eq!(sung.clip(&sliced, RATE, 200_000).warp_fit, "stretch");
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
    let whole = tangent_melody::render::render(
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
    let key = |n: u64| PatchKey { content: 1, heard_at: RATE, rate: RATE, range: Range::Voice, region: n };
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
/// from another rate is out by thousands of frames.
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
    let heard = listen(&source, Range::Voice, None, Some(&shelf));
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
    let plan = Plan { pitch: Vec::new(), anchors: vec![plan::TimeAnchor { src: 0, dst: 1 }] };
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

/// **A render nobody wants any more is dropped where it stands**: no region of
/// it is made and nothing is stretched, so the one that replaced it is not
/// behind it in the line.
/// Undone (the stop not asked between the stages), it answers with a take
/// that has notes missing.
#[test]
fn a_render_called_off_makes_nothing() {
    let mut desk = Desk::new("called-off", vec![ArrClip { stretch: 1.3, ..on_take(0.0) }]);
    let id = desk.id();
    desk.rest();
    desk.edit(id, |e| assert!(e.shift(&[1], 100)));
    desk.rest();
    let made = desk.made();
    let sung = desk.host.singers[&id].sung.clone().expect("an edit").job();
    let (path, decoded) = desk.source(&on_take(0.0));
    sung.stop.store(true, Ordering::Relaxed);
    let clip = desk.app.arrangement().clips[0].clone();
    let source = Arc::clone(decoded.audio());
    let mut renders = HashMap::new();
    let left = stretched_clip_audio(&clip, Arc::clone(&source), &path, &mut renders, Some(&sung));
    assert_eq!(left.frames(), source.frames(), "it was stretched for nobody");
    let job = Job::Render { key: (path.clone(), 0, String::new()), clip, path, source, sung };
    assert!(matches!(work(job), Done::Rendered { audio: None, failed: None, .. }));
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
    ] {
        assert!(body(road).contains(asks), "{road} no longer asks `{asks}`");
    }
    // The tick stands in front of the reload it owes.
    let tick = src.find("self.melody.tick(&self.app, &mut self.stretch_cache").expect("the tick");
    assert!(tick < src.find("self.run_warm(ctx);").expect("the reload's own door"));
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
