//! What the host promises about a note held in the Melody window, on the desk
//! of `melody_host::tests`: a real document, a real file and a singer whose
//! every note is known.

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

/// **An idle desk pays nothing for it**: no thread is hired and nothing is
/// asked for until a note is held.
#[test]
fn a_desk_with_no_hand_on_it_hires_nobody() {
    let mut rig = Rig::new("hold-idle", on_take(0.0));
    rig.play(4);
    assert!(!rig.hold.hired && rig.hold.ids == 0);
}
