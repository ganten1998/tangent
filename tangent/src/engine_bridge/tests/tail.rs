//! **An export ends at digital silence, and never before**: whole passes, from
//! a project's document to the files on the disk, by the hand every road uses
//! (`pass::PassFiles`, `PassPlan`). The rule on its own is `crate::tail`'s to
//! hold.
//!
//! What a file is held against is an ENDLESS render: the same engine of the
//! same desk with no lane ever stood down, pulled for as long as is asked,
//! whatever it sounds like.

use super::*;
use crate::builtin_fx::{ECHO_PATH, IR_PATH, TAPE_PATH};
use crate::pass::PassFiles;
use crate::tail::{Ending, Over, SILENCE};
use crate::tail_desk::PassPlan;
use tangent_ui::ports::{ExportDepth, ProjectExportSpec};

mod hunt;
mod thaw;
mod wild;

const FS: f64 = RATE as f64;

/// A float WAV of interleaved stereo at the corpus's rate.
fn wav(path: &Path, stereo: &[f32]) {
    let spec = tangent_record::wav::WavSpec {
        sample_rate: RATE,
        channels: 2,
        format: tangent_record::wav::SampleFormat::Float32,
    };
    let bext = tangent_record::wav::Bext::new(tangent_record::wav::Wallclock::from_unix(0, 0), spec);
    let mut w = tangent_record::wav::WavWriter::create(path, spec, &bext).expect("a file");
    w.write_interleaved(stereo).expect("its audio");
    w.finish().expect("closed");
}

/// Stereo out of a function of seconds, `s` seconds of it.
fn sound(s: f64, at: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..(s * FS) as usize).flat_map(|i| [at(i as f64 / FS) as f32; 2]).collect()
}

fn noise(seed: u64) -> impl Fn(f64) -> f64 {
    move |t| {
        let mut x = ((t * FS).round() as u64 ^ seed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        x ^= x >> 31;
        x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 29;
        (x as f64 / u64::MAX as f64).mul_add(2.0, -1.0)
    }
}

/// `down` decibels under full scale.
fn db(down: f64) -> f64 {
    10f64.powf(-down / 20.0)
}

/// An impulse `s` seconds long that falls 60 dB in `t60`: a hall.
fn hall(s: f64, t60: f64) -> Vec<f32> {
    let n = noise(7);
    sound(s, move |t| 0.05 * n(t) * db(60.0 * t / t60))
}

/// A desk of audio tracks, each with the clips and the units it is given, in a
/// folder of its own.
struct Desk {
    corpus: Corpus,
    /// The units in the bays the legacy desk had no seat for.
    more: Vec<(SeatBay, &'static str, Vec<u8>)>,
    /// What a file of its media holds in place of the corpus's own.
    media: Vec<(String, Vec<f32>)>,
    dir: PathBuf,
}

impl Desk {
    fn new(tag: &str, tracks: usize) -> Self {
        // Every render of one test is of the same bits.
        crate::units::convolver::ONE_PHASE.set(Some(0));
        let mut s = blank();
        kind(&mut s, &(0..tracks).collect::<Vec<_>>(), ChannelKind::Audio);
        let doc = Arrangement::default();
        let corpus = Corpus { name: "tail", settings: s, doc, live: vec![], kits: vec![], freeze: vec![] };
        Self { corpus, more: vec![], media: vec![], dir: scratch(tag) }
    }

    fn unit(&mut self, track: usize, path: &'static str, state: Vec<u8>) {
        bay(&mut self.corpus.settings, track, 0, path);
        self.corpus.live.push((track, 0, path, state));
    }

    /// The convolver on `track`, all wet, with `ir` in it.
    fn convolver(&mut self, track: usize, ir: &[f32]) {
        let file = self.dir.join(format!("ir-{track}.wav"));
        wav(&file, ir);
        let spec = crate::builtin_fx::spec_for(IR_PATH).expect("the convolver");
        let extra = vec![("ir_path".to_owned(), file.to_string_lossy().into_owned())];
        self.unit(track, IR_PATH, crate::builtin_fx::state_text(spec, &spec.defaults(), &extra).into_bytes());
    }

    /// A clip of `track` from `at` seconds for `len`, playing `file`.
    fn clip(&mut self, track: usize, file: &str, at: f64, len: f64) {
        self.corpus.doc.add_clip(ArrClip { len_s: len, ..audio(track, file, at) });
    }

    /// The song at `speed` times its own.
    fn dial(&mut self, speed: f64) {
        let mut v = tangent_ui::varispeed::Varispeed::with_range(50, 200);
        v.set_percent((speed * 100.0) as f32);
        self.corpus.settings.varispeed = v;
    }

    /// Written to its folder, its desk in its document, and opened.
    fn open(&mut self) -> TangentApp {
        self.corpus.doc.desk = Some(TangentApp::desk_snapshot_of(&self.corpus.settings));
        open(&self.corpus, &self.dir)
    }

    /// [`Desk::open`], with `file` of its media holding `stereo` instead of
    /// what the corpus puts there.
    fn open_with(&mut self, file: &str, stereo: &[f32]) -> TangentApp {
        drop(self.open());
        wav(&self.dir.join("media").join(file), stereo);
        let mut app = app_with(self.corpus.settings.clone());
        app.open_project(&tangent_ui::arrangement::doc_in(&self.dir));
        app
    }

    /// The engine that renders a pass of `app`, and its bridge.
    fn built(&self, app: &TangentApp, spec: &ProjectExportSpec, freeze: Option<usize>) -> Built {
        let (built, said) = self.build(app, spec, freeze);
        assert!(said.refused.is_empty() && said.unread.is_empty(), "{:?} {:?}", said.refused, said.unread);
        built
    }

    /// The desk's live engine, every unit of it loaded.
    fn live(&self, app: &TangentApp) -> (Engine, Bridge) {
        let (mut live, bridge) = live_engine(&self.corpus, app);
        for (sb, unit, state) in &self.more {
            let at = bridge.engine_bay(*sb).expect("the bay's lane");
            live.load_insert_at(at.0, at.1, Some(Path::new(unit)), Some(state)).expect("it loads").expect("its bay");
        }
        (live, bridge)
    }

    /// [`Desk::built`], with what the build says of it.
    fn build(&self, app: &TangentApp, spec: &ProjectExportSpec, freeze: Option<usize>) -> (Built, Said) {
        let (live, live_bridge) = self.live(app);
        self.build_beside((&live, &live_bridge), app, spec, freeze)
    }

    /// The same, beside a live desk that has been at work.
    fn build_beside(
        &self,
        live: (&Engine, &Bridge),
        app: &TangentApp,
        spec: &ProjectExportSpec,
        freeze: Option<usize>,
    ) -> (Built, Said) {
        let build = match freeze {
            Some(row) => BuildFor::Freeze(app.track_ids()[row]),
            None => BuildFor::Export(spec.clone()),
        };
        let mut ctx = Furnish { live: Some(live), ..Furnish::default() };
        let built = full_build_with(app, spec.rate, Timebase::new(), build, &mut ctx).expect("an offline engine");
        (built, Said { refused: ctx.refused, unread: ctx.unread, thaw: ctx.thaw })
    }

    fn pass(&self, app: &TangentApp, spec: &ProjectExportSpec, freeze: Option<usize>) -> Took {
        self.write(self.built(app, spec, freeze), app, spec, freeze)
    }

    fn write(&self, built: Built, app: &TangentApp, spec: &ProjectExportSpec, freeze: Option<usize>) -> Took {
        let out = self.dir.join("out");
        let (files, over, end) = render_pass(built, app, spec, freeze, &out);
        let files = files.into_iter().map(|(name, ..)| (name.clone(), read(&out.join(&name)))).collect();
        Took { files, over, end }
    }

    /// The desk's mix for `frames` frames, whatever it sounds like.
    fn endless(&self, app: &TangentApp, spec: &ProjectExportSpec, frames: u64) -> Vec<f32> {
        let Built { engine: mut e, bridge } = self.built(app, spec, None);
        let ratio = f64::from(app.varispeed_ratio()).clamp(0.5, 2.0);
        let plan = PassPlan::read(app, &e, &bridge, spec.span, ratio);
        plan.arm(&e);
        e.set_whole_tail(Some(1.0e6));
        e.set_transport(1, plan.first);
        e.set_rolling(true);
        let mut all = Vec::with_capacity(frames as usize * 2);
        while (all.len() as u64) < frames * 2 {
            let mut block = vec![0.0f32; 1024 * 2];
            e.render_offline(&mut block);
            all.extend(block);
        }
        all
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        crate::units::convolver::ONE_PHASE.set(None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A WAV's samples as they stand in it, no rate and no channel changed.
fn read(path: &Path) -> Vec<Vec<f32>> {
    crate::wavread::read(path).expect("a wav").channels
}

/// What a build says is missing from it, and the frozen tracks it plays live.
struct Said {
    refused: Vec<String>,
    unread: Vec<String>,
    thaw: Thaw,
}

/// What a pass wrote.
struct Took {
    files: Vec<(String, Vec<Vec<f32>>)>,
    over: Over,
    end: u64,
}

impl Took {
    fn master(&self) -> &[Vec<f32>] {
        &self.files[0].1
    }
}

fn float(rate: u32) -> ProjectExportSpec {
    ProjectExportSpec { rate, depth: ExportDepth::Float32, ..Default::default() }
}

/// **A file is the endless render up to its last sound, true zeros from there,
/// and what the endless render goes on to is all under the limit.**
fn is_the_endless_render(what: &str, got: &Took, endless: &[f32]) {
    let file = got.master();
    let (keep, len) = (got.over.keep as usize, got.over.len as usize);
    assert_eq!(file[0].len(), len, "{what}: the file is not as long as it was said to be");
    assert!(endless.len() / 2 >= len + RATE as usize, "{what}: the endless render is too short to say anything");
    for (ch, side) in file.iter().enumerate() {
        let off = side[..keep].iter().enumerate().find(|(i, s)| s.to_bits() != endless[i * 2 + ch].to_bits());
        assert_eq!(off, None, "{what}: the file parts from the endless render at this frame of {keep}, side {ch}");
        assert!(side[keep..].iter().all(|s| *s == 0.0), "{what}: the end is not true zeros");
    }
    let missed = endless[keep * 2..].iter().position(|s| s.abs() >= SILENCE);
    assert_eq!(missed.map(|i| i / 2), None, "{what}: sound this many frames after the last one kept is in no file");
}

/// **A reverb of eight seconds and one of twenty are in the file whole.**
///
/// Eight is the time it takes to fall 60 dB, so it crosses the park's -80 dBFS
/// long before it is silent: red with `Engine::set_whole_tail` never said (the
/// lane is stood down eight seconds after that, and the file parts from the
/// endless render there). Twenty is the longest impulse the desk makes: red
/// with the two seconds that were always added.
#[test]
fn a_long_reverb_is_in_the_file_to_its_last_bit() {
    for (what, ir, least) in [("eight seconds", hall(20.0, 8.0), 17.0), ("twenty", hall(20.0, 20.0), 19.9)] {
        let mut d = Desk::new("reverb", 1);
        d.clip(0, "n0.wav", 0.0, 0.5);
        d.convolver(0, &ir);
        let app = d.open();
        let spec = float(RATE);
        let got = d.pass(&app, &spec, None);
        assert_eq!((got.over.ending, got.end), (Ending::Quiet, RATE as u64 / 2), "{what}");
        assert!(got.over.tail_s > least && got.over.tail_s < 20.6, "{what}: a tail of {} s", got.over.tail_s);
        is_the_endless_render(what, &got, &d.endless(&app, &spec, got.over.len + 6 * RATE as u64));
    }
}

/// **A gap in what rings is not the end**: an echo that comes back twelve
/// seconds after the one before it is in the file, at its place, and the
/// silence after the last is not. Red with the wait at its three seconds
/// whatever the desk holds.
#[test]
fn an_echo_after_a_long_silence_is_not_lost() {
    let mut d = Desk::new("gap", 1);
    d.clip(0, "n0.wav", 0.0, 0.25);
    // Three knocks, twelve seconds from the second to the third.
    d.convolver(0, &sound(16.01, |t| if [0.0, 4.0, 16.0].iter().any(|k| (t - k).abs() < 1.0e-6) { 0.5 } else { 0.0 }));
    let app = d.open();
    let got = d.pass(&app, &float(RATE), None);
    assert_eq!(got.over.ending, Ending::Quiet);
    // The clip's quarter second, sixteen later.
    assert!((got.over.tail_s - 16.0).abs() < 0.02, "a tail of {} s", got.over.tail_s);
    is_the_endless_render("the echo", &got, &d.endless(&app, &float(RATE), got.over.len + 20 * RATE as u64));
}

/// **A hosted plugin is waited for by its own word**, and one that calls its
/// tail endless is waited for longer and not for ever.
///
/// A sound that comes back nine seconds after the last one, out of a unit the
/// host knows nothing of but what it reports: endless, it is in the file and
/// the pass still ends of itself; twelve seconds, the same; nothing, and there
/// is no way to know. Red with the endless answer read as no tail.
#[test]
fn a_hosted_plugin_that_says_its_tail_is_endless_is_heard_out() {
    let mut d = Desk::new("endless", 1);
    d.clip(0, "n0.wav", 0.0, 0.25);
    d.convolver(0, &sound(9.01, |t| if [0.0, 9.0].iter().any(|k| (t - k).abs() < 1.0e-6) { 0.5 } else { 0.0 }));
    let app = d.open();
    let spec = float(RATE);
    for (says, tail_s) in [(u32::MAX, 9.0), (12 * RATE, 9.0), (0, 0.0)] {
        let mut built = d.built(&app, &spec, None);
        let bay = desk_bays(&app).into_iter().next().expect("a bay").0;
        let at = built.bridge.engine_bay(bay).expect("the bay's seat");
        built.engine.report_tail(at.0, at.1, says);
        let (_, over, _) = render_pass(built, &app, &spec, None, &d.dir.join("out"));
        assert_eq!(over.ending, Ending::Quiet, "says {says}");
        assert!((over.tail_s - tail_s).abs() < 0.02, "says {says}: a tail of {} s", over.tail_s);
    }
}

/// **The echo unit at its longest and fed back hard**: every repeat over its
/// tape's own hiss is in the file, 1.5 s apart. The hiss never stops, so the
/// pass ends by its level and says so. Red with the pass ended a fixed time
/// past the END.
#[test]
fn no_repeat_of_the_longest_echo_is_lost() {
    let mut d = Desk::new("echo", 1);
    d.clip(0, "n0.wav", 0.0, 0.2);
    // Three quarters of each repeat comes round again.
    d.unit(0, ECHO_PATH, dialled(ECHO_PATH, &[(0, 1.0), (1, 0.6)]));
    let app = d.open();
    let spec = float(RATE);
    let got = d.pass(&app, &spec, None);
    assert_eq!(got.over.ending, Ending::Steady, "{:?}", got.over);
    assert!(got.over.said().expect("nothing said").contains("never gets quiet"));
    assert!(got.over.tail_s > 40.0, "the repeats cannot have sunk into the hiss in {} s", got.over.tail_s);
    let file = &got.master()[0];
    let endless = d.endless(&app, &spec, got.over.len + RATE as u64);
    // To the fade, the endless render's own samples.
    let fade = got.over.keep as usize - 2 * RATE as usize;
    let off = (0..fade).find(|&i| file[i].to_bits() != endless[i * 2].to_bits());
    assert_eq!(off, None, "the file parts from the endless render before the fade");
    // And what the fade took is hiss: nothing in the last ten seconds stands
    // out of it any more.
    let level = |from: usize| {
        let part = &endless[from * 2..(from + RATE as usize / 10) * 2];
        (part.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / part.len() as f64).sqrt()
    };
    let last: Vec<f64> = (0..100).map(|k| level(fade - (k + 1) * RATE as usize / 10)).collect();
    let (low, high) = last.iter().fold((f64::MAX, 0.0f64), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(high < 2.0 * low, "a repeat still stood out of the hiss when it was faded: {low:e} to {high:e}");
}

/// **A song that is dry at its END ends there**, to the frame, at every rate
/// and speed: the two seconds that were always added are gone. Red with any
/// tail added.
#[test]
fn a_dry_song_is_as_long_as_its_span() {
    let mut d = Desk::new("dry", 1);
    d.clip(0, "n0.wav", 0.0, 0.7);
    let app = d.open();
    for rate in [44_100, 48_000, 96_000] {
        let got = d.pass(&app, &float(rate), None);
        assert_eq!(got.over.ending, Ending::Quiet);
        assert_eq!(got.master()[0].len() as f64, (0.7 * f64::from(rate)).round(), "at {rate}");
        // Mono, 16 and 24 bits: the same length, whatever it is written in.
        for (mono, depth) in [(true, ExportDepth::Float32), (false, ExportDepth::Pcm16), (true, ExportDepth::Pcm24)] {
            let other = d.pass(&app, &ProjectExportSpec { mono, depth, ..float(rate) }, None);
            assert_eq!(other.master().len(), if mono { 1 } else { 2 });
            assert_eq!(other.master()[0].len(), got.master()[0].len(), "at {rate}, mono {mono}, {depth:?}");
        }
    }
}

/// **At every rate and at the varispeed the tail is whole**, and the file is
/// the span divided by the speed and what rings after it.
///
/// The desk is heard at 48 kHz, and at any other rate a reverb is as long and
/// as loud as it is there: red with an impulse played sample for sample at
/// whatever rate the file is asked for, which at 96 kHz was half the reverb,
/// and red with its level left as it was, twice as loud there.
#[test]
fn a_tail_is_whole_at_every_rate_and_speed() {
    let mut loud = None;
    for (rate, speed) in [(44_100u32, 1.0f64), (96_000, 1.0), (48_000, 0.8), (44_100, 1.15)] {
        let what = format!("{rate} at {speed}");
        let mut d = Desk::new("rates", 1);
        d.dial(speed);
        d.clip(0, "n0.wav", 0.0, 1.0);
        d.convolver(0, &hall(5.0, 4.0));
        let app = d.open();
        assert!((f64::from(app.varispeed_ratio()) - speed).abs() < 1.0e-6, "{what}: the dial did not reach the app");
        let spec = float(rate);
        let got = d.pass(&app, &spec, None);
        assert_eq!(got.over.ending, Ending::Quiet, "{what}");
        assert_eq!(got.end, (f64::from(rate) / f64::from(app.varispeed_ratio()) - 1.0e-6).ceil() as u64, "{what}");
        assert!((got.over.tail_s - 5.0 / speed).abs() < 0.15, "{what}: a tail of {} s", got.over.tail_s);
        is_the_endless_render(&what, &got, &d.endless(&app, &spec, got.over.len + 4 * u64::from(rate)));
        // Half a second of the tail, half a second into it.
        let from = got.end as usize + (0.5 * f64::from(rate) / speed) as usize;
        let part = &got.master()[0][from..from + (0.5 * f64::from(rate) / speed) as usize];
        let level = (part.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / part.len() as f64).sqrt();
        let first: f64 = *loud.get_or_insert(level);
        assert!((level / first - 1.0).abs() < 0.1, "{what}: a tail at {level}, where the first was at {first}");
    }
}

/// **What stands on the first frame of a song is in the file from its first
/// sample**, through an impulse as without one. Red with the impulse left to
/// fade up as it does when it lands on a desk that is playing: the first ten
/// milliseconds of the song came up from nothing.
#[test]
fn a_song_that_begins_with_a_hit_has_all_of_it() {
    let song = |tag: &str, wet: bool| {
        let mut d = Desk::new(tag, 1);
        d.clip(0, "n0.wav", 0.0, 0.25);
        if wet {
            d.convolver(0, &[1.0, 1.0]);
        }
        let app = d.open();
        d.pass(&app, &float(RATE), None)
    };
    let (dry, wet) = (song("dry", false), song("wet", true));
    let late = crate::units::convolver::CONV_PARTITION;
    for (a, b) in dry.master().iter().zip(wet.master()) {
        assert!(a[..200].iter().any(|s| s.abs() > 0.05), "fixture: nothing stands on the first frames");
        let worst = (0..a.len()).map(|i| (a[i] - b[i + late]).abs()).fold(0.0, f32::max);
        assert!(worst < 1.0e-5, "the wire of an impulse is {worst} away from the song it was given");
    }
}

/// **A span in the middle of the music is followed by its own tail and nothing
/// of the next bar.**
///
/// Two songs that part company at the span's END, in a clip, in the notes, in
/// a mute drawn on that very frame and in a held note that goes on past it, are
/// the same file. Red with `Engine::set_song_end` never said: the next bar was
/// in the two seconds of every such export.
#[test]
fn what_comes_after_the_end_of_a_span_is_not_in_its_file() {
    let song = |tag: &str, after: bool| {
        let mut d = Desk::new(tag, 3);
        kind(&mut d.corpus.settings, &[2], ChannelKind::Midi);
        bay(&mut d.corpus.settings, 2, 0, tangent_ui::dialogs::KEYS_PATH);
        // One that rings, one that runs through the END, and the keys.
        d.clip(0, "n0.wav", 0.0, 1.0);
        d.convolver(0, &hall(6.0, 5.0));
        d.clip(1, "tone.wav", 0.5, 1.0);
        let held = if after { 4.0 } else { 0.75 };
        d.corpus.doc.add_clip(ArrClip {
            len_s: 6.0,
            notes: vec![
                ArrNote { at_s: 0.5, dur_s: held, key: 60, vel: 100, muted: false },
                ArrNote { at_s: 1.0 + if after { 0.0 } else { 1.0 }, dur_s: 1.0, key: 72, vel: 120, muted: false },
            ],
            ..midi(2, &[])
        });
        let mut curves = vec![curve(0, AutoParam::Mute, &[(0.0, 0.0, Shape::Hold)])];
        if after {
            d.clip(1, "n1.wav", 1.6, 1.0);
            d.clip(0, "n2.wav", 1.0, 1.0);
            curves = vec![curve(0, AutoParam::Mute, &[(0.0, 0.0, Shape::Hold), (1.0, 1.0, Shape::Hold)])];
        }
        d.corpus.doc.automation = Automation::from_curves(curves);
        d
    };
    let spec = ProjectExportSpec { span: Some((0.25, 1.0)), stems: true, ..float(RATE) };
    let took: Vec<Took> = [("with", true), ("without", false)]
        .into_iter()
        .map(|(tag, after)| {
            let mut d = song(tag, after);
            let app = d.open();
            d.pass(&app, &spec, None)
        })
        .collect();
    assert_eq!(took[0].end, RATE as u64 * 3 / 4);
    assert_eq!(took[0].files.len(), 4, "the master and three stems");
    assert!(took[0].over.tail_s > 5.9, "the reverb was cut {} s after the END", took[0].over.tail_s);
    assert_eq!(took[0].over, took[1].over);
    for ((name, a), (_, b)) in took[0].files.iter().zip(&took[1].files) {
        for (x, y) in a.iter().zip(b) {
            let off = (0..x.len()).find(|&i| x[i].to_bits() != y[i].to_bits());
            assert_eq!(off, None, "{name}: what comes after the END is in it, from this frame");
        }
    }
}

/// **The END of a span is no click**: a tone that runs on past it is brought to
/// nothing on that frame, a step at a time no larger than the tone's own. Red
/// with `CLIP_STOP_FADE` at one frame.
#[test]
fn a_clip_cut_by_the_end_of_a_span_does_not_click() {
    let mut d = Desk::new("click", 1);
    d.clip(0, "tone.wav", 0.0, 1.0);
    // At its crest on the END: 0.5 to nothing in one frame.
    let app = d.open_with("tone.wav", &sound(1.0, |t| 0.5 * (std::f64::consts::TAU * 100.0 * t).cos()));
    let spec = ProjectExportSpec { span: Some((0.0, 0.5)), ..float(RATE) };
    let got = d.pass(&app, &spec, None);
    let file = &got.master()[0];
    assert_eq!(file.len(), RATE as usize / 2, "a dry span ends at its END");
    assert!(file[..RATE as usize / 4].iter().any(|s| s.abs() > 0.2), "the tone is not in the file");
    let own = file[..RATE as usize / 4].windows(2).skip(1_000).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let end = &file[file.len() - 400..];
    let step = end.windows(2).map(|w| (w[1] - w[0]).abs()).chain([end[399].abs()]).fold(0.0, f32::max);
    assert!(step < 1.5 * own, "a step of {step} at the END, where the tone's own are {own}");
}

/// **Every file of a pass is one length and the stems are still the mix**, at
/// the varispeed as at the song's own speed.
///
/// Red with each file ended by itself; and at 0.8 and 1.15 red with the stem
/// tap pushed in the song's frames, as it was: a stem was written at the song's
/// speed beside a master at the dial's.
#[test]
fn the_stems_and_the_mix_are_one_length_and_add_up() {
    for speed in [1.0f64, 0.8, 1.15] {
        let mut d = Desk::new("stems", 3);
        d.dial(speed);
        d.clip(0, "n0.wav", 0.0, 1.0);
        d.clip(1, "n1.wav", 0.25, 0.75);
        d.clip(2, "n2.wav", 0.5, 0.5);
        d.convolver(1, &hall(3.0, 3.0));
        d.convolver(2, &hall(1.0, 1.0));
        let app = d.open();
        let got = d.pass(&app, &ProjectExportSpec { stems: true, ..float(RATE) }, None);
        assert_eq!(got.files.len(), 4);
        assert!(got.over.tail_s > 2.9 / speed, "{speed}: the longest tail was cut");
        for (name, file) in &got.files {
            assert_eq!(file[0].len() as u64, got.over.len, "{speed}: {name}");
        }
        let mix = &got.master()[0];
        let worst = (0..mix.len())
            .map(|i| (mix[i] - got.files[1..].iter().map(|(_, f)| f[0][i]).sum::<f32>()).abs())
            .fold(0.0, f32::max);
        assert!(worst < 2.0e-6, "{speed}: the stems are {worst} away from the mix");
        // The dry stems are of the same pass and the same length as each other.
        let dry = d.pass(&app, &ProjectExportSpec { stems: true, stems_dry: true, ..float(RATE) }, None);
        assert!(dry.files.iter().all(|(_, f)| f[0].len() as u64 == dry.over.len), "{speed}: dry");
    }
}

/// **A tape that hisses for ever is faded out, and the receipt says so.** Red
/// with the level never asked about: ten minutes of hiss.
#[test]
fn a_hiss_that_never_stops_is_faded_out_and_said() {
    let mut d = Desk::new("hiss", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.unit(0, TAPE_PATH, dialled(TAPE_PATH, &[]));
    let app = d.open();
    let got = d.pass(&app, &float(RATE), None);
    assert_eq!(got.over.ending, Ending::Steady);
    assert!((got.over.tail_s - 32.0).abs() < 1.0, "{}", got.over.tail_s);
    let said = got.over.said().expect("nothing was said");
    assert!(said.contains("never gets quiet") && said.contains("faded out"), "{said}");
    let file = &got.master()[0];
    let peak = |s: f64| {
        let at = got.end as usize + (s * FS) as usize;
        file[at..at + RATE as usize / 5].iter().fold(0.0f32, |m, v| m.max(v.abs()))
    };
    assert!(peak(29.0) > 0.0 && peak(31.75) < 0.2 * peak(29.0), "it was not faded: {} then {}", peak(29.0), peak(31.75));
}

/// **A tail that swells before it falls is whole**: a reversed reverb that
/// rises for fifteen seconds. Red with one stretch that does not fall taken for
/// a sound that never ends.
#[test]
fn a_reversed_reverb_is_not_cut_while_it_swells() {
    let mut d = Desk::new("reverse", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    let n = noise(3);
    d.convolver(0, &sound(16.0, |t| 0.05 * n(t) * db(3.0 * (15.0 - t).max(0.0) + 60.0 * (t - 15.0).max(0.0))));
    let app = d.open();
    let got = d.pass(&app, &float(RATE), None);
    assert_eq!(got.over.ending, Ending::Quiet);
    assert!((got.over.tail_s - 16.0).abs() < 0.6, "{}", got.over.tail_s);
    is_the_endless_render("the reversed reverb", &got, &d.endless(&app, &float(RATE), got.over.len + 6 * RATE as u64));
}

/// **A one-shot with a hole in it plays to its end**, its clip long over: the
/// whole sample is part of the song. Red with `PassFiles` never asking whether
/// one is still playing: the pass ended three seconds into the hole.
#[test]
fn a_pad_with_a_hole_in_its_sample_plays_to_its_end() {
    let mut d = Desk::new("pad", 1);
    kind(&mut d.corpus.settings, &[0], ChannelKind::Midi);
    bay(&mut d.corpus.settings, 0, 0, tangent_ui::dialogs::DRUMPAD_PATH);
    d.corpus.doc.add_clip(ArrClip { len_s: 0.5, ..midi(0, &[(0.0, 36)]) });
    d.corpus.kits = vec![(0, vec![(36, "kick.wav")])];
    // A knock, six seconds of nothing, a knock.
    let app = d.open_with("kick.wav", &sound(6.6, |t| if t < 0.1 || (6.5..6.55).contains(&t) { 0.5 } else { 0.0 }));
    let got = d.pass(&app, &float(RATE), None);
    assert_eq!((got.over.ending, got.end), (Ending::Quiet, RATE as u64 / 2));
    assert!((got.over.tail_s - 6.05).abs() < 0.06, "the second knock was lost: a tail of {} s", got.over.tail_s);
}

/// **A frozen track plays as the track did, tail and all**, and its file is as
/// long as what it holds. At the varispeed too: the clip is rendered at the
/// song's own speed and varied with the song. Red with a freeze's file ended
/// two seconds past the END, and red at 0.8 with the freeze rendered at the
/// dial, which varied it twice.
#[test]
fn a_frozen_track_rings_out_as_the_track_did() {
    for speed in [1.0f64, 0.8] {
        let mut d = Desk::new("freeze", 2);
        d.dial(speed);
        d.corpus.settings.rows[0].gain = 0.8;
        d.corpus.settings.rows[0].pan = -0.4;
        d.clip(0, "n0.wav", 0.25, 0.5);
        d.clip(1, "n1.wav", 0.0, 0.5);
        d.convolver(0, &hall(8.0, 6.0));
        let app = d.open();
        let spec = float(RATE);
        let live = d.pass(&app, &spec, None);
        let frozen = d.pass(&app, &float(RATE), Some(0));
        let file = &frozen.files[0].1;
        assert_eq!(frozen.over.ending, Ending::Quiet);
        assert!(frozen.over.tail_s > 7.9, "{speed}: the freeze was cut {} s after the END", frozen.over.tail_s);
        let len_s = file[0].len() as f64 / FS;
        assert!((len_s - (0.75 + frozen.over.tail_s)).abs() < 0.01, "{speed}: {len_s} s of file");
        // Onto the track, as `finish_freeze` lands it.
        std::fs::copy(d.dir.join("out/frozen-01.wav"), d.dir.join("media/frozen-01.wav")).expect("landed");
        d.corpus.settings.rows[0].frozen = Some(Frozen { path: "media/frozen-01.wav".into(), len_s });
        let app = d.open();
        assert_eq!(app.frozen_lanes().len(), 1, "the track is not frozen");
        let again = d.pass(&app, &spec, None);
        assert!(again.over.len.abs_diff(live.over.len) < 1_000, "{speed}: {:?} and live {:?}", again.over, live.over);
        // A frozen track's rack is stood down and its delay with it, so the
        // whole desk plays that much sooner. At another speed the two are read
        // a hair of a frame apart.
        let late = (crate::units::convolver::CONV_PARTITION as f64 / speed) as usize;
        let near = if speed == 1.0 { 2.0e-6 } else { 1.0e-4 };
        for (a, b) in again.master().iter().zip(live.master()) {
            assert!(b.len() - late > 8 * RATE as usize, "{speed}: there is no tail to hold it against");
            let worst = a.iter().zip(&b[late..]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < near, "{speed}: the frozen track is {worst} away from the live one");
        }
    }
}

/// **A realtime pass writes the files the full speed one does**: from the first
/// frame that rolls, through the tail to digital silence, whatever the size of
/// the callbacks and however rarely the window comes round to empty the tap.
///
/// An engine driven as the live one is: parked, then told where the song ends,
/// located and rolled, and pulled in callbacks the watch knows nothing of. Red
/// with the tap opened at once (`PassTap::from` at 0): the parked callbacks
/// stood at the head of the file.
#[test]
fn a_realtime_pass_writes_the_same_files() {
    let mut d = Desk::new("realtime", 2);
    d.clip(0, "n0.wav", 0.0, 1.0);
    d.clip(1, "n1.wav", 0.25, 1.0);
    d.convolver(1, &hall(6.0, 5.0));
    let app = d.open();
    let spec = ProjectExportSpec { stems: true, span: Some((0.125, 0.75)), ..float(RATE) };
    let want = d.pass(&app, &spec, None);

    let Built { engine: mut e, bridge } = d.built(&app, &spec, None);
    let plan = PassPlan::read(&app, &e, &bridge, spec.span, 1.0);
    let out = d.dir.join("realtime");
    std::fs::create_dir_all(&out).expect("a folder");
    let wav_spec = crate::desktop::export_wav_spec(&spec, RATE);
    let bext = tangent_record::wav::Bext::new(tangent_record::wav::Wallclock::from_unix(0, 0), wav_spec);
    let create = |name: &str| {
        let path = out.join(name);
        (path.clone(), tangent_record::wav::WavWriter::create(&path, wav_spec, &bext).expect("a file"))
    };
    let stems: Vec<crate::desktop::StemWriter> = stem_files(&app, &spec)
        .into_iter()
        .map(|(row, name)| {
            let (path, writer) = create(&name);
            let lane = bridge.lane(row).expect("a lane").slot.0 as usize;
            crate::desktop::StemWriter { lane, path, writer, loud: false }
        })
        .collect();
    let slots: Vec<Slot> = stems.iter().map(|s| Slot(s.lane as u32)).collect();
    let mut files = PassFiles::new(Some(create("mix.wav")), stems, false, plan.watch(3));
    let callback = |e: &mut Engine, n: usize| {
        let mut out = vec![0.0f32; n * 2];
        e.render_offline(&mut out);
    };
    // The desk stands parked, and the pass is asked for.
    callback(&mut e, 512);
    plan.arm(&e);
    crate::pass::arm_live(&e, &slots, &[], false, 7);
    for _ in 0..5 {
        callback(&mut e, 512);
    }
    e.land_gains_at(7);
    e.set_transport(7, plan.first);
    e.set_rolling(true);
    let mut calls = 0;
    while !files.done() {
        callback(&mut e, [512, 256, 700][calls % 3]);
        calls += 1;
        // The window is held up for a second now and then.
        if calls % 100 < 10 {
            files.take_tap(&mut e);
        }
        assert!(calls < 20_000, "the pass never ended");
    }
    assert_eq!(files.failed(), None);
    assert_eq!(files.over(), Some(want.over));
    let (master, stems) = files.into_files();
    let written: Vec<PathBuf> = master
        .into_iter()
        .chain(stems.into_iter().map(|s| (s.path, s.writer)))
        .map(|(path, w)| {
            w.finish().expect("closed");
            path
        })
        .collect();
    for (path, (name, want)) in written.iter().zip(&want.files) {
        let got = read(path);
        assert_eq!(got[0].len(), want[0].len(), "{name}");
        for (a, b) in got.iter().zip(want) {
            let off = (0..a.len()).find(|&i| a[i].to_bits() != b[i].to_bits());
            assert_eq!(off, None, "{name}: the realtime file parts from the full speed one at this frame");
        }
    }

    // And the desk is the live desk again: the song rolls past where it ended.
    crate::pass::end_live(&e);
    callback(&mut e, 512);
    assert_eq!(e.transport_position(), plan.first + RATE as u64 * 5 / 8, "the song ran on when the pass was over");
    e.set_rolling(true);
    callback(&mut e, 512);
    assert_eq!(e.transport_position(), plan.first + RATE as u64 * 5 / 8 + 512);
}

/// **Audio that found no room in the tap fails the pass**, and is never a
/// file with a stretch missing and nothing said. Red with `stem_lost_at` never
/// written.
#[test]
fn a_realtime_pass_that_lost_audio_is_not_kept() {
    let mut d = Desk::new("lost", 1);
    d.clip(0, "n0.wav", 0.0, 1.0);
    let app = d.open();
    let spec = float(RATE);
    let Built { engine: mut e, bridge } = d.built(&app, &spec, None);
    // A span of forty seconds: what is lost is lost in it.
    let plan = PassPlan::read(&app, &e, &bridge, Some((0.0, 40.0)), 1.0);
    plan.arm(&e);
    crate::pass::arm_live(&e, &[], &[], false, 7);
    let mut files = PassFiles::new(None, Vec::new(), false, plan.watch(0));
    e.set_transport(7, plan.first);
    e.set_rolling(true);
    // Thirty one seconds in which nobody comes to empty it.
    let mut out = vec![0.0f32; 2048 * 2];
    for _ in 0..31 * RATE as usize / 2048 {
        e.render_offline(&mut out);
    }
    files.take_tap(&mut e);
    assert!(files.failed().is_some_and(|why| why.contains("missing")), "{:?}", files.failed());
}

/// **A pass that could not read what the desk has says so**, by name: a reverb
/// whose file is gone by the time of the export plays on the desk and is not in
/// the file. Red with the bay never asked what it did not get back.
#[test]
fn what_a_pass_could_not_read_is_said() {
    let mut d = Desk::new("gone", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.convolver(0, &hall(1.0, 1.0));
    let app = d.open();
    let (live, live_bridge) = live_engine(&d.corpus, &app);
    let unread = || {
        let mut ctx = Furnish { live: Some((&live, &live_bridge)), ..Furnish::default() };
        full_build_with(&app, RATE, Timebase::new(), BuildFor::Export(float(RATE)), &mut ctx).expect("an offline engine");
        ctx.unread
    };
    assert_eq!(unread(), Vec::<String>::new());
    std::fs::remove_file(d.dir.join("ir-0.wav")).expect("the impulse");
    let said = unread();
    assert!(said.len() == 1 && said[0].contains("impulse response did not load"), "{said:?}");
}
