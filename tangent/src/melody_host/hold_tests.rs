//! What the host promises about a note held in the Melody window, on the desk
//! of `melody_host::tests`: a real document, a real file and a singer whose
//! every note is known.

use tangent_melody::synth::{above, sing, to_interleaved_stereo, Event, Onset, SynthNote, Vibrato, VoiceSpec};
use tangent_record::audio::Timebase;

use super::*;
use crate::desk_plan::Slot;
use crate::melody_host::tests::{centred, on_take, Desk};

const RATE: u32 = 48_000;
const LANE: LaneAt = LaneAt { slot: Slot(3), gen: 1 };
const BLOCK: usize = 512;

/// A desk with a hand on one of its notes and an engine to hear it on.
struct Rig {
    desk: Desk,
    hold: HoldDesk,
    engine: Option<Engine>,
    lane: Option<LaneAt>,
    busy: Option<&'static str>,
    held: Option<Held>,
    now: Instant,
}

fn engine() -> Engine {
    let e = Engine::offline(RATE, Timebase::new()).expect("offline");
    e.set_channel_gain(LANE.slot.0 as usize, 1.0);
    e.set_master_gain(1.0);
    e.set_rolling(false);
    e
}

impl Rig {
    fn new(tag: &str, clip: ArrClip) -> Self {
        let mut desk = Desk::new(tag, vec![clip]);
        desk.rest();
        desk.turn(centred(1.0));
        desk.rest();
        Self { desk, hold: HoldDesk::default(), engine: Some(engine()), lane: Some(LANE), busy: None, held: None, now: Instant::now() }
    }

    fn analysis(&self) -> Arc<Analysis> {
        let id = self.desk.id();
        Arc::clone(&self.desk.host.singers[&id].heard.as_ref().expect("listened to").analysis)
    }

    /// A button down on note `note`, as the window would say it.
    fn press(&mut self, press: u64, note: usize) {
        let (a, clip) = (self.analysis(), self.desk.id());
        let d = a.notes[note];
        let track = self.desk.app.track_ids()[0];
        self.held = Some(Held { press, track, clip, note: [d.start, d.vowel, d.end], rate: a.rate, edits: None });
    }

    /// The hand on it, that many cents up.
    fn drag(&mut self, note: usize, cents: i32) {
        let mut edits = ClipEdits::snapshot_from(&self.analysis());
        assert!(edits.shift(&[note], cents));
        self.held.as_mut().expect("a press").edits = Some(Arc::new(edits));
    }

    /// One frame of the desk.
    fn frame(&mut self) -> Sounding {
        self.now += Duration::from_millis(16);
        let clips = self.desk.app.arrangement().clips.clone();
        let found = clips.iter().map(|c| (c.id, self.desk.source(c))).collect::<HashMap<_, _>>();
        let lane = self.lane;
        let seam = Seam {
            engine: self.engine.as_mut(),
            lane: &|_| lane,
            source: &|c| found.get(&c.id).map(|(path, d)| (path.clone(), Arc::clone(d.audio()))),
            busy: self.busy,
        };
        let ctx = egui::Context::default();
        self.hold.agree(self.held.as_ref(), &self.desk.app, &self.desk.host, seam, &ctx, self.now)
    }

    /// Frames and audio together until the press sounds.
    fn until_it_sounds(&mut self) -> Vec<f32> {
        let began = Instant::now();
        loop {
            let said = self.frame();
            let out = self.hear(1);
            if matches!(said, Sounding::Press(p) if Some(p) == self.held.as_ref().map(|h| h.press)) {
                return out;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "it never sounded: {said:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// That many blocks of the left side, a frame of the desk before each.
    fn play(&mut self, blocks: usize) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..blocks {
            self.frame();
            out.extend(self.hear(1));
        }
        out
    }

    fn hear(&mut self, blocks: usize) -> Vec<f32> {
        let mut all = Vec::new();
        let mut out = vec![0.0f32; BLOCK * 2];
        for _ in 0..blocks {
            out.fill(0.0);
            if let Some(e) = self.engine.as_mut() {
                e.render_offline(&mut out);
            }
            all.extend(out.chunks_exact(2).map(|f| f[0]));
        }
        all
    }

    /// What the maker makes of the press, straight from its order.
    fn made(&mut self, first: bool) -> Vec<Made> {
        let held = self.held.clone().expect("a press");
        let clip = self.desk.app.arrangement().clips[0].clone();
        let found = self.desk.source(&clip);
        let macros = melody::macros(&melody::doc(self.desk.app.arrangement()), held.track);
        let source = |_: &ArrClip| Some((found.0.clone(), Arc::clone(found.1.audio())));
        let order = self.desk.host.order(9, LANE, &clip, &held, &macros, &source, first).expect("everything is there");
        let mut out = Vec::new();
        Maker::default().serve(&order, &mut |m| out.push(m));
        out
    }
}

fn loud(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, s| m.max(s.abs()))
}

/// The pitch of a steady voice, cents, by its strongest period.
fn cents(x: &[f32]) -> f64 {
    let x = &x[..x.len().min(8_192)];
    let like = |lag: usize| {
        let (a, b) = (&x[..x.len() - lag], &x[lag..]);
        let dot = |p: &[f32], q: &[f32]| p.iter().zip(q).map(|(a, b)| f64::from(a * b)).sum::<f64>();
        dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1.0e-12)
    };
    let (low, high) = (RATE as usize / 500, RATE as usize / 100);
    let all: Vec<f64> = (low - 1..=high + 1).map(like).collect();
    let most = all.iter().copied().fold(0.0, f64::max);
    // The shortest of the periods that are as good: the others are twice it.
    let at = (1..all.len() - 1).find(|i| all[*i] > most - 0.02 && all[*i] >= all[*i - 1] && all[*i] >= all[*i + 1]).expect("a period");
    let (a, b, c) = (all[at - 1], all[at], all[at + 1]);
    let lag = (low - 1 + at) as f64 + 0.5 * (a - c) / (a - 2.0 * b + c);
    tangent_melody::cents_of_hz(f64::from(RATE) / lag)
}

/// **The note that is held is the note the song plays**: with its pitch
/// corrected it is those samples to the bit, from the consonant to where its
/// round begins.
///
/// Revert check, performed: with the regions not laid over the piece the first
/// note differs from the song's from its two hundredth sample on.
#[test]
fn a_held_note_is_the_songs_own_to_the_bit() {
    let mut rig = Rig::new("hold-bits", on_take(2.0));
    let song = rig.desk.rest().remove(&rig.desk.id()).expect("the clip");
    let a = rig.analysis();
    for (i, d) in a.notes.iter().enumerate() {
        rig.press(i as u64 + 1, i);
        let made = rig.made(false).pop().expect("a note").note;
        let note = &song.audio.audio().samples[d.start as usize * 2..d.end as usize * 2];
        // As far as the fade in front of the round.
        let own = made.sound.wrap.saturating_sub(RATE as usize * 45 / 1000) * 2;
        assert!(own as f64 > f64::from(RATE) * 0.05, "note {i} is hardly played");
        let first = note[..own].iter().zip(&made.sound.samples).position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(first, None, "note {i} is not the song's at sample {first:?} of {own}");
        assert_eq!((made.slot, made.gen, made.hold), (3, 1, 9));
    }
}

/// **And so it is for a clip that is stretched, quantized, trimmed and turned
/// down**, with a note moved in time: as long as in the song, and at its pitch.
/// At its level too, by the stretch that goes by the waveform. The tonal one
/// carries its phases on from wherever it began, and how loud a voice comes
/// out of it hangs on all that went before: one of these notes is 2.6 dB
/// louder from its own piece than from the whole take, so there only the
/// pitch and the length are the song's.
///
/// Revert check, performed: with the piece's own quantize left out a note
/// begins 29 ms late; with its stretch, 33 ms early, its attack cut away.
#[test]
fn a_held_note_has_its_moves_in_time() {
    for mode in ["rhythmic", "tonal"] {
        let clip = ArrClip {
            stretch: 1.25,
            stretch_mode: mode.to_owned(),
            warp: vec![(0, 0), (40_000, 48_000), (90_000, 92_000), (110_000, 114_000)],
            warp_rate: RATE,
            warp_fit: "stretch".to_owned(),
            gain: 0.5,
            ..on_take(1.0)
        };
        let mut rig = Rig::new("hold-time", clip);
        let id = rig.desk.id();
        rig.desk.edit(id, |e| {
            e.notes[2].t_start += 2_400;
            e.notes[2].t_end += 2_400;
        });
        let song = rig.desk.rest().remove(&id).expect("the clip");
        let (a, clip) = (rig.analysis(), rig.desk.app.arrangement().clips[0].clone());
        let whole = song.audio.audio();
        let sung = rig.desk.host.singers[&id].sung.clone().expect("an edit");
        let way = melody::Way::new(&clip, &sung.plan, RATE, a.frames);
        for (i, d) in a.notes.iter().enumerate() {
            rig.press(i as u64 + 1, i);
            let made = rig.made(false).pop().expect("a note").note;
            let at = |f: u64| (way.at(f as f64) * way.stretch()).round() as usize;
            let (from, vowel, to) = (at(d.start), at(d.vowel), at(d.end).min(whole.frames()));
            let left = |x: &[f32], a: usize, b: usize| x[a * 2..b * 2].iter().step_by(2).copied().collect::<Vec<_>>();
            // The middle half of the vowel, in the song and in the hand, as
            // far as the fade in front of the round.
            let own = from + made.sound.wrap.saturating_sub(RATE as usize * 45 / 1000);
            // It begins where it begins in the song, but for the few
            // milliseconds a stretch may look about for its next piece.
            let rises = |x: Vec<f32>| x.iter().position(|s| s.abs() > 0.5 * loud(&x)).unwrap_or(0) as f64 * 1_000.0 / f64::from(RATE);
            let (there, here) = (rises(left(&whole.samples, from, own)), rises(left(&made.sound.samples, 0, own - from)));
            assert!((there - here).abs() < 25.0, "{mode}: note {i} begins at {here:.0} ms, and in the song at {there:.0}");
            let (p, q) = (vowel + (to - vowel) / 4, (to - (to - vowel) / 4).min(own));
            assert!(q > p + 4_096, "{mode}: note {i} is hardly played");
            let (there, here) = (left(&whole.samples, p, q), left(&made.sound.samples, p - from, q - from));
            let (want, got) = (cents(&there), cents(&here));
            assert!((want - got).abs() < 12.0, "{mode}: note {i} is at {got:.0} and in the song at {want:.0}");
            let rms = |x: &[f32]| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
            let level = rms(&here) / rms(&there);
            assert!(
                mode == "tonal" || (level - 0.5).abs() < 0.02,
                "{mode}: note {i} is held at {level:.2} of the clip, which is turned down to a half"
            );
            let ends = made.sound.wrap;
            assert!(
                ends <= to - from && ends * 2 > to - from,
                "{mode}: note {i} is {} long in the song, and its round begins at {ends}",
                to - from
            );
        }
    }
}

/// **The first a press hears is the take as it was recorded, where the note
/// has still to be rendered**, and nothing stands in for one that is there.
///
/// Revert check, performed: without the stand-in the first that comes is the
/// rendered one.
#[test]
fn the_take_stands_in_for_a_note_that_is_not_there_yet() {
    let mut rig = Rig::new("hold-stand-in", on_take(0.0));
    rig.press(1, 2);
    let kinds = |made: &[Made]| made.iter().map(|m| m.stand_in).collect::<Vec<_>>();
    let settled = rig.made(true);
    assert_eq!(kinds(&settled), [false], "its region is kept, so nothing has to stand in");
    let regions = rig.desk.made();
    rig.drag(2, 300);
    let (first, d) = (rig.made(true), rig.analysis().notes[2]);
    assert_eq!(kinds(&first), [true, false]);
    assert_eq!(rig.desk.made(), regions + 1, "one note was moved, and one region rendered");
    let clip = rig.desk.app.arrangement().clips[0].clone();
    let take = rig.desk.source(&clip).1;
    let own = &take.audio().samples[d.start as usize * 2..][..9_600];
    assert_eq!(&first[0].note.sound.samples[..9_600], own, "what stands in is not the take");
    assert_eq!(kinds(&rig.made(true)), [false], "asked again, it is the kept one");
    assert_eq!(rig.desk.made(), regions + 1);
}

/// **A note marked as none, and a breath of a note, are heard as recorded.**
#[test]
fn what_is_not_a_note_is_heard_as_it_was_recorded() {
    let mut rig = Rig::new("hold-ghost", on_take(0.0));
    let id = rig.desk.id();
    rig.desk.edit(id, |e| e.notes[1].flags |= tangent_melody::model::NOT_A_NOTE);
    rig.desk.rest();
    rig.press(1, 1);
    let (made, d) = (rig.made(false).pop().expect("a note").note, rig.analysis().notes[1]);
    let clip = rig.desk.app.arrangement().clips[0].clone();
    let take = rig.desk.source(&clip).1;
    assert_eq!(&made.sound.samples[..9_600], &take.audio().samples[d.start as usize * 2..][..9_600]);
    // Ten milliseconds of one.
    let held = rig.held.as_mut().expect("a press");
    held.note = [d.vowel, d.vowel, d.vowel + 480];
    let made = rig.made(false).pop().expect("a short one too").note;
    assert!(made.sound.wrap < made.sound.samples.len() / 2, "it does not go on");
    assert!(loud(&made.sound.samples) > 0.01);
}

/// **A press sounds, goes on, follows the hand and ends with it**: the whole
/// road, from what the window holds to what comes out of the engine.
///
/// Revert check, performed: with the edits left out of what an order is
/// compared by, the pitch stays where the press found it.
#[test]
fn a_press_sounds_follows_the_hand_and_ends_with_it() {
    let mut rig = Rig::new("hold-road", on_take(0.0));
    assert_eq!(rig.frame(), Sounding::Silent);
    assert_eq!(loud(&rig.hear(20)), 0.0);
    rig.press(5, 2);
    rig.until_it_sounds();
    let long = rig.play(300);
    let at = cents(&long[long.len() - 9_000..]);
    assert!(loud(&long[long.len() - 9_000..]) > 0.02, "it does not last");
    rig.drag(2, 300);
    let began = Instant::now();
    loop {
        let heard = rig.play(20);
        assert!(loud(&heard) > 0.02, "it broke off under the hand");
        if (cents(&heard[heard.len() - 8_192..]) - at - 300.0).abs() < 15.0 {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "the pitch never came");
        std::thread::sleep(Duration::from_millis(2));
    }
    rig.held = None;
    assert_eq!(rig.frame(), Sounding::Silent);
    let after = rig.hear(20);
    assert_eq!(loud(&after[3 * BLOCK..]), 0.0, "it went on when it was let go");
    assert!(rig.hold.now.is_none());
}

/// **Whatever ends a hold ends it for good**, and the next press is heard.
///
/// Revert check, performed: with `stands` not asked the note says it sounds
/// when its track is gone.
#[test]
fn every_way_a_hold_ends_is_the_end_of_it() {
    type Way = fn(&mut Rig);
    let ways: [(&str, Way, Way); 5] = [
        ("a take", |r| r.busy = Some("A take is being recorded."), |r| r.busy = None),
        ("another engine", |r| r.engine = Some(engine()), |_| {}),
        ("no engine", |r| r.engine = None, |r| r.engine = Some(engine())),
        ("its track gone", |r| r.lane = None, |r| r.lane = Some(LANE)),
        ("its slot another lane's", |r| r.lane = Some(LaneAt { gen: 2, ..LANE }), |r| r.lane = Some(LANE)),
    ];
    let mut rig = Rig::new("hold-ends", on_take(0.0));
    for (i, (what, go, back)) in ways.into_iter().enumerate() {
        rig.press(2 * i as u64 + 1, 2);
        rig.until_it_sounds();
        go(&mut rig);
        let said = rig.frame();
        assert!(!matches!(said, Sounding::Press(_)), "{what}: it says it sounds");
        assert_eq!(matches!(said, Sounding::Refused(..)), i == 0 || i == 2, "{what}: {said:?}");
        rig.play(4);
        assert_eq!(loud(&rig.play(20)), 0.0, "{what}: it sounds on");
        back(&mut rig);
        for _ in 0..20 {
            rig.play(1);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(loud(&rig.play(20)), 0.0, "{what}: it came back");
        rig.press(2 * i as u64 + 2, 2);
        rig.until_it_sounds();
        rig.held = None;
        rig.play(4);
    }
    // Another song's clip under the same number.
    rig.press(100, 2);
    rig.until_it_sounds();
    rig.hold.now.as_mut().expect("a press").file = "media/another.wav".to_owned();
    rig.play(4);
    assert_eq!(loud(&rig.play(20)), 0.0, "it sounds on in another song");
    // And what is about to be recorded or played ends it on the spot.
    rig.press(101, 2);
    rig.until_it_sounds();
    rig.hold.let_go(rig.engine.as_mut());
    rig.hear(3);
    assert_eq!(loud(&rig.play(20)), 0.0);
}

/// **A held note is made at the class of the rest of what somebody waits for
/// in Melody**, and its helpers are the thread's own (`background::beside`).
/// Undone (a plain thread), it has no class.
#[test]
#[cfg(target_os = "macos")]
fn a_held_note_is_made_for_somebody_who_waits() {
    let mut rig = Rig::new("hold-class", on_take(0.0));
    rig.press(1, 2);
    rig.until_it_sounds();
    let was = locked(&rig.hold.bench.was).clone();
    assert!(!was.is_empty() && was.iter().all(|c| *c == Some(Class::UserInitiated)), "{was:?}");
}

/// **An idle desk pays nothing for it**: no thread is hired and nothing is
/// asked for until a note is held.
#[test]
fn a_desk_with_no_hand_on_it_hires_nobody() {
    let mut rig = Rig::new("hold-idle", on_take(0.0));
    rig.play(4);
    assert!(!rig.hold.hired && rig.hold.ids == 0);
}

/// **A take on the maker's own bench**, with no desk round it: any voice, any
/// clip of it, and what the song's chain makes of the same.
struct Booth {
    source: Arc<Clip>,
    heard: Arc<Listened>,
    patches: Arc<Patches>,
    maker: Maker,
}

impl Booth {
    fn new(voice: &VoiceSpec) -> Self {
        Self::of(to_interleaved_stereo(&sing(voice).0))
    }

    fn of(samples: Vec<f32>) -> Self {
        let analysis = Arc::new(analysis::analyse(&samples, STEREO, RATE, &[], &Options::default()));
        Self {
            source: Arc::new(Clip { samples, rate: RATE, source: PathBuf::from("take") }),
            heard: Arc::new(Listened { analysis, range: Range::default(), drifts: Drifts::default() }),
            patches: Arc::default(),
            maker: Maker::default(),
        }
    }

    fn order(&self, clip: &ArrClip, edits: Option<&Arc<ClipEdits>>, macros: &TrackMacros, note: usize) -> Order {
        let d = self.heard.analysis.notes[note];
        Order {
            id: 1,
            at: LANE,
            clip: clip.clone(),
            path: PathBuf::from("take"),
            source: Arc::clone(&self.source),
            heard: Arc::clone(&self.heard),
            edits: edits.cloned(),
            macros: macros.clone(),
            maps: Default::default(),
            note: [d.start, d.vowel, d.end],
            note_rate: RATE,
            patches: Arc::clone(&self.patches),
            first: false,
        }
    }

    fn held(&mut self, order: &Order) -> HeldNote {
        let mut last = None;
        self.maker.serve(order, &mut |m| last = Some(m.note));
        Arc::into_inner(last.expect("a note")).expect("nobody else's")
    }

    /// What the song plays of the clip an order is about, from where the
    /// order's note begins in it.
    fn song(&mut self, order: &Order) -> Vec<f32> {
        let plan = self.maker.plan(order);
        let way = melody::Way::new(&order.clip, &plan, RATE, self.source.frames() as u64);
        let sung = Sung::new(&self.heard, plan, &self.patches).map(|s| s.job(&self.source));
        let all = stretched_clip_audio(&order.clip, Arc::clone(&self.source), &order.path, &mut HashMap::new(), sung.as_ref());
        let from = (way.at(order.note[0] as f64) * way.stretch()).round() as usize;
        all.samples[from.min(all.frames()) * STEREO..].to_vec()
    }
}

/// **What the song's chain decides by the whole take is not decided again by
/// the second of it a held note is made of**: the algorithm of a stretch and
/// of a quantize that were left to the material, and that a clip in which a
/// note was moved by hand is stretched where its quantize would have cut it.
///
/// Revert check, performed: with the algorithm left to the piece the first
/// stretched note is 1.5 dB quieter than in the song; with the quantize of a
/// piece beside a moved note left to its own fit it is another waveform, 6 dB
/// apart from the song's where it was 31.
#[test]
fn a_held_note_is_made_as_the_whole_take_is() {
    // Short notes with long rests: edges enough in the whole of it to be
    // cut, and none in a note by itself.
    let mut voice = VoiceSpec::new(RATE).rest(0.2);
    for cents in [5_730.0, 5_920.0, 6_140.0, 5_860.0, 5_770.0, 5_990.0] {
        voice = voice.note(SynthNote::new(cents, 0.42)).rest(1.1);
    }
    let mut booth = Booth::new(&voice);
    let notes = booth.heard.analysis.notes.clone();
    assert_eq!(notes.len(), 6);
    assert_eq!((Fit::Auto.pick(&booth.source), Mode::Auto.for_warp(&booth.source)), (Fit::Slice, Mode::Rhythmic));
    let (a, b) = (notes[1].start as usize, notes[1].end as usize);
    let alone = Clip { samples: booth.source.samples[a * STEREO..b * STEREO].to_vec(), rate: RATE, source: PathBuf::new() };
    assert_eq!((Fit::Auto.pick(&alone), Mode::Auto.for_warp(&alone)), (Fit::Stretch, Mode::Tonal));
    // Every attack 25 ms one way or the other.
    let mut warp = vec![(0, 0)];
    warp.extend(notes.iter().enumerate().map(|(i, d)| (d.start, if i % 2 == 0 { d.start + 1_200 } else { d.start - 1_200 })));
    let warp = |fit: &str| ArrClip { warp: warp.clone(), warp_rate: RATE, warp_fit: fit.to_owned(), ..on_take(0.0) };
    let mut moved = ClipEdits::snapshot_from(&booth.heard.analysis);
    assert!(moved.move_notes(&[5], 1_200));
    let moved = Arc::new(moved);
    let clips = [
        ("stretched", ArrClip { stretch: 1.2, ..on_take(0.0) }, None),
        ("quantized", warp(""), None),
        ("quantized and stretched", warp("stretch"), None),
        ("quantized with another note moved", warp(""), Some(&moved)),
        ("quantized in slices with another note moved", warp("slice"), Some(&moved)),
        ("quantized and a little longer", ArrClip { stretch: 1.015, ..warp("stretch") }, None),
        ("quantized and longer", ArrClip { stretch: 1.2, ..warp("") }, Some(&moved)),
    ];
    let rms = |x: &[f32]| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
    for (what, clip, edits) in clips {
        for i in 1..5 {
            let order = booth.order(&clip, edits, &TrackMacros::default(), i);
            let (song, held) = (booth.song(&order), booth.held(&order).sound);
            // As far as the fade in front of the round.
            let own = held.wrap - RATE as usize * 45 / 1_000;
            let (song, held) = (&song[..own * STEREO], &held.samples[..own * STEREO]);
            let rest: Vec<f32> = song.iter().zip(held).map(|(a, b)| a - b).collect();
            let apart = 20.0 * (rms(&rest) / rms(song)).max(1.0e-6).log10();
            let level = 20.0 * (rms(held) / rms(song)).log10();
            assert!(level.abs() < 0.1, "{what}: note {i} is held {level:+.1} dB from where the song has it");
            // A stretch over a quantize looks for its pieces from another
            // place in each, so there only the level is the same.
            assert!(apart < -18.0 || what == "quantized and longer", "{what}: note {i} is not the song's: {apart:.0} dB apart");
        }
    }
}

/// **And with what stands close behind it**: a long note that ends long after
/// the piece does, a few ms to a quarter of a second after the one that is
/// held; or a breath, a short soft note and a loud one, which say between them
/// how freely the breath gives time. The note is moved in time by a hand, by
/// the clip's quantize or by both, and is the song's to the bit all the same.
///
/// Revert check, performed: with a note that ends behind the piece left out of
/// it, 7 of the 100 are not the song's, the first by 0.0075 a quarter of a
/// second in; with 100 ms of the take behind a move and not 220, 4 are, by up
/// to 0.023.
#[test]
fn a_held_note_is_the_songs_whatever_is_close_behind_it() {
    let begin = |cents: f32| VoiceSpec::new(RATE).rest(0.2).note(SynthNote::new(cents, 0.42).level(-14.0));
    let mut voices: Vec<(String, VoiceSpec)> = Vec::new();
    for low in [0.0, 1_300.0] {
        for ms in [4, 8, 12, 20, 35, 60, 250] {
            let long = begin(5_730.0 - low).rest(f64::from(ms) / 1_000.0).note(SynthNote::new(6_020.0 - low, 4.5));
            voices.push((format!("{low} cents down, a long note {ms} ms behind"), long));
        }
        for level_db in [-26.0, -32.0, -38.0] {
            let breath = begin(5_730.0 - low)
                .event(Event::Breath { dur_s: 0.4, level_db })
                .note(SynthNote::new(5_900.0 - low, 0.13).level(-14.0))
                .note(SynthNote::new(6_100.0 - low, 0.8).onset(Onset::Legato(0.02)));
            voices.push((format!("{low} cents down, a breath at {level_db} dB behind"), breath));
        }
    }
    let mut wrong = Vec::new();
    for (behind, voice) in voices {
        let (x, truth) = sing(&voice.rest(0.4).note(SynthNote::new(5_860.0, 0.4)).rest(0.3));
        let mut booth = Booth::of(to_interleaved_stereo(&x));
        booth.heard = Arc::new(Listened { analysis: Arc::new(truth.to_analysis(RATE)), range: Range::default(), drifts: Drifts::default() });
        let notes = booth.heard.analysis.notes.clone();
        let edited = |go: &dyn Fn(&mut ClipEdits)| {
            let mut e = ClipEdits::snapshot_from(&booth.heard.analysis);
            go(&mut e);
            Some(Arc::new(e))
        };
        let by_hand = edited(&|e| e.notes[0].t_start -= 1_900);
        let shorter = edited(&|e| e.notes[0].t_end -= 1_900);
        let last = edited(&|e| assert!(e.move_notes(&[notes.len() - 1], 1_200)));
        let quantized = |by: i64| {
            let mut warp = vec![(0, 0)];
            warp.extend(notes.iter().enumerate().map(|(i, d)| (d.start, (d.start as i64 + if i % 2 == 0 { -by } else { by }) as u64)));
            ArrClip { warp, warp_rate: RATE, ..on_take(0.0) }
        };
        for (what, clip, edits) in [
            ("begun sooner", on_take(0.0), &by_hand),
            ("ended sooner", on_take(0.0), &shorter),
            ("quantized out with another note moved", quantized(1_200), &last),
            ("quantized in with another note moved", quantized(-1_200), &last),
            ("quantized and begun sooner", quantized(1_200), &by_hand),
        ] {
            let order = booth.order(&clip, edits.as_ref(), &TrackMacros::default(), 0);
            let (song, held) = (booth.song(&order), booth.held(&order).sound);
            let own = (held.wrap - RATE as usize * 45 / 1_000) * STEREO;
            let (song, held) = (&song[..own], &held.samples[..own]);
            if let Some(at) = song.iter().zip(held).position(|(a, b)| a.to_bits() != b.to_bits()) {
                let most = song.iter().zip(held).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                wrong.push(format!("{behind}, {what}: from sample {at} of {own}, by up to {most:.4}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} are not the song's:\n{}", wrong.len(), wrong.join("\n"));
}

/// **A note held past its end is at the pitch it is tuned to**, whatever the
/// voice did in it, wherever the hand has it and however the clip is
/// stretched: the maker hands the round how the voice goes about that pitch.
///
/// Revert check, performed: with the voice's way not handed over the first
/// is held 54 cents off; with the pitch a tape takes along left out, a short
/// one on it 26.
#[test]
fn a_held_note_goes_on_at_the_pitch_it_is_tuned_to() {
    let mut voice = VoiceSpec::new(RATE).rest(0.2);
    for (cents, s, sway, scoop) in [(5_730.0, 0.34, 80.0, 0.0), (5_020.0, 0.6, 90.0, 0.0), (6_140.0, 0.3, 0.0, -220.0), (5_450.0, 0.9, 70.0, -150.0), (5_620.0, 0.15, 0.0, 0.0), (6_010.0, 0.17, 30.0, 0.0)] {
        voice = voice.note(SynthNote::new(cents, s).scoop(scoop).vibrato(Vibrato::new(5.2, sway))).rest(0.4);
    }
    let mut booth = Booth::new(&voice);
    let notes = booth.heard.analysis.notes.clone();
    assert_eq!(notes.len(), 6);
    let mut up = ClipEdits::snapshot_from(&booth.heard.analysis);
    assert!(up.shift(&[0, 1, 2, 3, 4, 5], 300));
    let up = Arc::new(up);
    let tape = |stretch: f64| ArrClip { stretch, stretch_mode: "tape".to_owned(), ..on_take(0.0) };
    // The song's tape takes the pitch down by this much.
    let down = |stretch: f64| -1200.0 * stretch.log2();
    for (what, clip, edits, center, by) in [
        ("as sung", on_take(0.0), None, 0.0, 0.0),
        ("on its semitone", on_take(0.0), None, 1.0, 0.0),
        ("three semitones up", on_take(0.0), Some(&up), 0.0, 300.0),
        ("on a tape", tape(1.1), None, 1.0, down(1.1)),
        ("on a slower tape", tape(1.17), None, 1.0, down(1.17)),
        ("on a faster tape", tape(0.88), None, 1.0, down(0.88)),
    ] {
        for (i, d) in notes.iter().enumerate() {
            let order = booth.order(&clip, edits, &centred(center), i);
            let held = booth.held(&order).sound;
            let round: Vec<f32> = held.samples[held.wrap * STEREO..].iter().step_by(STEREO).copied().collect();
            let looped: Vec<f32> = round.iter().copied().cycle().take(RATE as usize * 3).collect();
            let sung = f64::from(d.centre_c);
            let want = by + if center == 0.0 { sung } else { (sung / 100.0).round() * 100.0 };
            let off = above(&looped, RATE, hz_of_cents(want));
            assert!(off.abs() < 5.0, "{what}: note {i} is held {off:+.0} cents off");
        }
    }
}
