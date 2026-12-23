//! **Desks out of a seed, with some of their tracks frozen**, each export held
//! against the same one with those tracks unfrozen by hand: at full speed, in
//! real time, and with something of a frozen track's gone.
//!
//! The frozen file is a loud tone in every one of them, so whoever plays it is
//! heard. `TANGENT_SEEDS=0..300` tries more desks than the suite does.

use super::*;
use crate::desktop::{effect_params_from, mirror_sampler_samples};
use crate::engine_bridge::{export_left_out, send_bus_of};
use std::ops::Range;
use wild::{asked, wild, Ask, Dice};

/// The seeds the suite tries.
const FULL_SPEED: Range<u64> = 0..4;
const FALLBACK: Range<u64> = 1..4;
const REALTIME: Range<u64> = 0..2;

/// The desk of `seed` in a folder of its own, some of its racked tracks, and a
/// part of its song.
fn a_desk(tag: &str, seed: u64, ask: Ask) -> Option<(Desk, Vec<usize>, (f64, f64), Dice)> {
    let dir = scratch(&format!("wild-{tag}-{seed}"));
    let w = wild(seed, ask, &dir);
    crate::units::convolver::ONE_PHASE.set(Some(0));
    let corpus = Corpus { name: "wild", settings: w.settings, doc: w.doc, live: w.live, kits: w.kits, freeze: vec![] };
    let mut dice = Dice(seed ^ 0xABCD);
    let mut tracks: Vec<usize> = w.racked.iter().copied().filter(|_| dice.yes(0.5)).collect();
    if tracks.is_empty() {
        tracks.push(*w.racked.first()?);
    }
    Some((Desk { corpus, more: w.more, media: w.media, dir }, tracks, w.span, dice))
}

fn seeds(of_the_suite: Range<u64>) -> Range<u64> {
    let Ok(asked) = std::env::var("TANGENT_SEEDS") else { return of_the_suite };
    let (from, to) = asked.split_once("..").expect("a range, 0..300");
    from.parse().expect("a number")..to.parse().expect("a number")
}

impl Desk {
    /// `tracks` frozen, a tone of nine seconds in place of each one's file.
    fn held(&mut self, tracks: &[usize]) -> TangentApp {
        for r in tracks {
            self.media.push((format!("held-{r}.wav"), sound(9.0, |t| 0.4 * (std::f64::consts::TAU * 333.0 * t).sin())));
            self.corpus.settings.rows[*r].frozen = Some(Frozen { path: format!("media/held-{r}.wav"), len_s: 9.0 });
        }
        self.opened()
    }
}

/// **Whatever the desk, a part of its song is the same file with tracks frozen
/// as with them unfrozen by hand**, in the mix and in every stem, wet and dry,
/// of the tracks that were asked for, at each rate. Red with `Thaw::read` naming
/// nobody.
#[test]
fn any_desk_exports_a_part_the_same_frozen_and_by_hand() {
    for seed in seeds(FULL_SPEED) {
        let ask = Ask { turning: true, hiss: seed % 7 == 0, steady: false };
        let Some((mut d, tracks, span, mut dice)) = a_desk("speed", seed, ask) else { continue };
        let app = d.opened();
        let specs = [0, 1].map(|_| asked(&mut dice, span, &app));
        let want = [0, 1].map(|n: usize| d.pass(&app, &specs[n], None));
        let app = d.held(&tracks);
        for (spec, want) in specs.iter().zip(&want) {
            let what = format!("seed {seed}, tracks {tracks:?} frozen, {spec:?}");
            let (_, said) = d.build(&app, spec, None);
            assert_eq!(said.thaw.live().len(), tracks.len(), "{what}");
            assert_eq!(pass_word(&app, spec, &said.thaw, &said.refused, &said.unread), None, "{what}");
            alike(&what, &d.pass(&app, spec, None), want);
        }
    }
}

/// **A track that lost a plugin plays its file, and those beside it are as live
/// as by hand**, on any desk. The sentence names the ones that lost something
/// and nobody else. Red without `full_build_with`'s second plan: the lane was
/// still live in the first, and its file went through its racks again.
#[test]
fn any_desk_with_a_plugin_gone_exports_that_track_from_its_file() {
    let mut tried = 0;
    for seed in seeds(FALLBACK) {
        let ask = Ask { turning: true, hiss: false, steady: false };
        let Some((mut d, tracks, span, mut dice)) = a_desk("gone", seed, ask) else { continue };
        let node = row(&d.corpus.settings, tracks[0]);
        let app = d.held(&tracks);
        let out = app.out_of_circuit();
        let kept = &d.corpus.settings.plugins;
        let chain = kept.iter().find(|(sb, path)| {
            let instrument = is_instrument_sentinel(path);
            sb.seat.node == node && matches!(sb.seat.rack, Rack::Chain(_)) && !instrument && !out.contains(sb)
        });
        let Some(sb) = chain.map(|(sb, _)| *sb) else { continue };
        d.corpus.settings.plugins.insert(sb, "/nowhere/Gone.vst3".to_owned());
        d.more.retain(|(at, ..)| *at != sb);
        let s = d.corpus.settings.clone();
        d.corpus.live.retain(|(seat, bay, ..)| *seat >= s.rows.len() || legacy_sb(&s, *seat, *bay) != sb);
        let app = d.opened();
        let spec = ProjectExportSpec { tracks: None, ..asked(&mut dice, span, &app) };
        let what = format!("seed {seed}, tracks {tracks:?} frozen, {sb:?} gone, {spec:?}");
        let (_, said) = d.build(&app, &spec, None);
        let live: Vec<usize> = (0..8).filter(|r| app.track_at(*r).is_some_and(|id| said.thaw.is_live(id))).collect();
        assert_eq!(live, tracks[1..], "{what}");
        let word = pass_word(&app, &spec, &said.thaw, &said.refused, &said.unread).expect("nothing said");
        assert!(word.starts_with(&format!("{} is frozen and could not be played live", app.channel_display_name(tracks[0]))), "{what}: {word}");
        let got = d.pass(&app, &spec, None);
        // The others unfrozen by hand, and the one that lost it as it stands.
        for r in &tracks[1..] {
            d.corpus.settings.rows[*r].frozen = None;
        }
        let app = d.opened();
        alike(&what, &got, &d.pass(&app, &spec, None));
        // With nothing in its racks it can only play its file. A kit's stays: a
        // desk with one kit fewer is another desk.
        if d.corpus.kits.iter().all(|(r, _)| *r != tracks[0]) {
            d.strip(tracks[0]);
            let app = d.opened();
            alike(&what, &got, &d.pass(&app, &spec, None));
        }
        tried += 1;
    }
    assert!(tried > 0, "fixture: no track had a plugin to lose");
}

/// Everything the window hands the live engine that `Window` does not.
fn furnish(w: &mut Window, app: &TangentApp) {
    let e = &mut w.e;
    e.set_monitor_on(false);
    e.set_drums(app.drums_gain(), app.drums_pan());
    let gains = app.gains();
    e.set_master_gain(gains.master);
    e.set_fx_return(gains.fx_return);
    let [reverb, delay, chorus, phaser, hpf, lpf, gain, limiter] = app.effect_sends();
    e.set_effects(crate::effects::Sends { reverb, delay, chorus, phaser, hpf, lpf, gain, limiter });
    e.set_effect_params(effect_params_from(app.effect_params()));
    e.set_varispeed(app.varispeed_ratio());
    e.set_metronome_enabled(false);
    e.set_tempo(app.tempo_bpm());
    let sig = app.time_signature();
    e.set_meter(u32::from(sig.beats), u32::from(sig.unit));
    e.set_maps(crate::instrument::Maps { tempo: app.live_tempo_map(), meter: app.live_meter_map() });
    let auto = app.engine_automation();
    let _ = e.set_send_curves(w.b.send_curves(&auto, &send_bus_of));
    e.set_automation_slotted(w.b.slot_automation(&auto));
    for (row, lane) in w.b.lanes_holding(app, DRUMPAD_PATH) {
        e.set_pad_params(lane.slot, &app.drum_kit_params_of(row));
    }
    assert!(mirror_sampler_samples(e, RATE, app.kit_doc().as_deref()).is_empty());
}

fn window(d: &Desk, app: &TangentApp) -> Window {
    let mut w = Window::just_opened(d, app);
    furnish(&mut w, app);
    w
}

/// `DesktopApp::start_bounce`, for any spec.
fn press(w: &mut Window, app: &TangentApp, spec: &ProjectExportSpec, dir: &Path) -> Running {
    let mut thaw = Thaw::read(app, spec.span);
    thaw.hold_what_the_desk_lacks(app, &w.e, &w.b, &HashMap::new());
    if thaw.any() {
        for (row, slot) in wake(app, &mut w.b, &mut w.e, thaw).made_dx7 {
            w.e.set_builtin_voice(slot, dx7_voice(app, row));
        }
        w.lay(app);
    } else {
        w.b.set_thaw(thaw);
    }
    let ratio = f64::from(app.varispeed_ratio()).clamp(0.5, 2.0);
    let from_s = spec.span.map_or(0.0, |s| s.0.max(0.0));
    let plan = PassPlan::read(app, &w.e, &w.b, spec.span, ratio).starting_on((from_s * FS) as u64);
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join(spec.stems_folder())).expect("folders");
    let wav_spec = crate::desktop::export_wav_spec(spec, RATE);
    let bext = tangent_record::wav::Bext::new(tangent_record::wav::Wallclock::from_unix(0, 0), wav_spec);
    let mut names = Vec::new();
    let create = |name: &str| {
        let path = dir.join(name);
        (path.clone(), tangent_record::wav::WavWriter::create(&path, wav_spec, &bext).expect("a file"))
    };
    let master = spec.master.then(|| {
        names.push("mix.wav".to_owned());
        create("mix.wav")
    });
    let (mut stems, mut own) = (Vec::new(), Vec::new());
    if spec.stems {
        for (row, file) in stem_files(app, spec) {
            names.push(format!("{}/{file}", spec.stems_folder()));
            let (path, writer) = create(names.last().expect("named"));
            let lane = w.b.lane(row).expect("its lane").slot;
            stems.push(StemWriter { lane: lane.0 as usize, path, writer, loud: false });
            if app.is_folder(row) {
                own.push(lane);
            }
        }
    }
    let slots: Vec<Slot> = stems.iter().map(|s| Slot(s.lane as u32)).collect();
    let watch = plan.watch(PassFiles::count(master.is_some(), stems.len()));
    let end = watch.end();
    let files = PassFiles::new(master, stems, spec.mono, watch).with_limit(w.b.thaw().too_much(app));
    if let Some(out) = export_left_out(app, spec) {
        w.b.set_left_out(Some(out));
        w.b.sync(app, &mut w.e);
    }
    w.e.park_tape_motor();
    w.e.set_live_play(false);
    plan.arm(&w.e);
    w.gen += 1;
    w.e.land_gains_at(w.gen);
    crate::pass::arm_live(&w.e, &slots, &own, spec.stems_dry, w.gen);
    let thaw = w.b.thaw().clone();
    w.frame(app, Some(&thaw));
    w.e.set_transport(w.gen, plan.first);
    w.e.set_rolling(true);
    Running { thaw, files, names, end }
}

fn whole(w: &mut Window, app: &TangentApp, spec: &ProjectExportSpec, dir: &Path, block: usize) -> Took {
    let mut pass = press(w, app, spec, dir);
    let mut calls = 0;
    while !pass.files.done() {
        for _ in 0..4 {
            let mut out = vec![0.0f32; block * 2];
            w.e.render_offline(&mut out);
        }
        w.frame(app, Some(&pass.thaw));
        pass.files.take_tap(&mut w.e);
        calls += 1;
        assert!(calls * 4 * block < 700 * RATE as usize, "it never ended");
    }
    assert_eq!(pass.files.failed(), None);
    let took = w.over(app, pass, dir).expect("over");
    w.b.set_left_out(None);
    w.b.sync(app, &mut w.e);
    took
}

/// The level of what `got` and `want` differ by, over the level of `want`; the
/// shorter padded.
fn apart(got: &[Vec<f32>], want: &[Vec<f32>]) -> f64 {
    let power = |f: &dyn Fn(usize, usize) -> f64| -> f64 {
        (0..want.len()).map(|c| (0..got[c].len().max(want[c].len())).map(|i| f(c, i).powi(2)).sum::<f64>()).sum()
    };
    let at = |of: &[Vec<f32>], c: usize, i: usize| f64::from(of[c].get(i).copied().unwrap_or(0.0));
    let off = power(&|c, i| at(got, c, i) - at(want, c, i));
    if off == 0.0 { 0.0 } else { (off / power(&|c, i| at(want, c, i)).max(1.0e-30)).sqrt() }
}

/// **In real time too**, on a desk opened with the tracks frozen and on one they
/// were frozen on while it stood, whatever the size of its blocks. Red with
/// `thaw::wake` leaving the lanes on their files.
///
/// To a rounding and not to the bit: a convolver's blocks fall where they fall
/// from the moment it was loaded or emptied. Two passes by hand differ by as
/// much. Units that turn by themselves are not among these, nor instruments that
/// never play a note the same way twice.
///
/// Seeds 16 and 20 are over the bound and are no fault: an EQ or an amp behind
/// the convolver makes its rounding louder, to 2e-4 of a quiet stem. At their
/// varispeed two passes by hand that begin a block apart differ by half.
#[test]
fn any_desk_exports_a_part_in_realtime_the_same_frozen_and_by_hand() {
    for seed in seeds(REALTIME) {
        let ask = Ask { turning: false, hiss: false, steady: true };
        let Some((mut d, tracks, span, mut dice)) = a_desk("rt", seed, ask) else { continue };
        let hand = d.opened();
        let spec = ProjectExportSpec { rate: RATE, ..asked(&mut dice, span, &hand) };
        let block = dice.of(&[512usize, 256, 128, 480, 333]);
        let out = d.dir.join("rt");
        let want = [0, 16].map(|callbacks| {
            let mut w = window(&d, &hand);
            w.callbacks(callbacks);
            whole(&mut w, &hand, &spec, &out, block)
        });
        let mut stood = window(&d, &hand);
        let app = d.held(&tracks);
        stood.callbacks(8);
        stood.frame(&app, None);
        stood.lay(&app);
        stood.callbacks(8);
        for (way, w, want) in [("opened frozen", &mut window(&d, &app), &want[0]), ("frozen since", &mut stood, &want[1])] {
            let got = whole(w, &app, &spec, &out, block);
            for ((name, a), (_, b)) in got.files.iter().zip(&want.files) {
                let off = apart(a, b);
                assert!(off < 1.0e-5, "seed {seed}, tracks {tracks:?} {way}, {spec:?}: {name} is {off:.1e} another sound");
            }
        }
    }
}

/// **An engine with no room for the plan leaves the track on its file**, for the
/// whole of the pass, and that is said. Red with `thaw::wake` not asking whether
/// the plan went: the track was to be live from whichever block had room for it.
/// And one that finds room only after it had none for the word to empty the
/// racks, red with that word's going unasked: the track woke with whatever it
/// had been frozen on still in it.
#[test]
fn a_busy_engine_plays_the_frozen_file_and_says_so() {
    let mut d = live_desks()[0].1();
    let app = d.frozen(&[0]);
    let spec = ProjectExportSpec { span: PART, stems: true, ..float(RATE) };
    let out = d.dir.join("rt");
    let busy = |blocks_between: usize| {
        let mut w = window(&d, &app);
        w.callbacks(8);
        w.b.blocks_between = blocks_between;
        let lane = w.b.lane(0).expect("its lane");
        // No callback runs, so nothing is taken out again.
        while w.e.hush_lane(lane.slot, lane.gen).is_ok() {}
        w
    };
    let got = [0, 1].map(|blocks_between| {
        let pass = press(&mut busy(blocks_between), &app, &spec, &out);
        assert!(!pass.thaw.any(), "a track is live that the engine was never told of, {blocks_between} between");
        let word = pass.thaw.word(&app, &spec).expect("nothing said");
        assert!(word.contains("because the audio engine was busy"), "{word}");
        whole(&mut busy(blocks_between), &app, &spec, &out, 512)
    });
    d.strip(0);
    let app = d.opened();
    let want = whole(&mut window(&d, &app), &app, &spec, &out, 512);
    alike("busy", &got[0], &want);
    alike("busy until the plan", &got[1], &want);
}

/// **Whatever is exported the moment a realtime pass was stopped is what it
/// would have been alone**: the whole song, which plays the frozen file, the
/// same part again, and another part. So is one at full speed, a freeze of the
/// other track, and one on the engine that stands in place of an engine that
/// went in the middle of the pass. Red with the clips not owed again once a pass
/// is over (`Bridge::owes_clips`): the whole song played the live track's.
#[test]
fn whatever_follows_a_stopped_pass_at_once_is_what_it_is_alone() {
    let mut d = live_desks()[0].1();
    let app = d.frozen(&[0]);
    let spec = |span| ProjectExportSpec { span, stems: true, ..float(RATE) };
    let out = d.dir.join("rt");
    let stopped = |after_s: f64| {
        let mut w = window(&d, &app);
        let mut pass = press(&mut w, &app, &spec(PART), &out);
        assert!(pass.thaw.any(), "fixture: the pass plays the file");
        w.run(&app, &mut pass, after_s);
        assert!(!pass.files.done(), "fixture: over before it is stopped");
        pass.files.stop();
        drop(w.over(&app, pass, &out));
        // The one block the window cannot be quicker than. The track that is not
        // frozen waits as long for the reverb beside it, and would still have
        // that much of the stopped pass to play, as it has with nothing frozen.
        w.callbacks(1);
        w
    };
    for span in [None, PART, Some((0.25, 1.0))] {
        let want = whole(&mut window(&d, &app), &app, &spec(span), &out, 512);
        for after_s in [0.5, 2.0] {
            let got = whole(&mut stopped(after_s), &app, &spec(span), &out, 512);
            alike(&format!("{span:?}, {after_s} s into another"), &got, &want);
        }
    }
    let want = whole(&mut window(&d, &app), &app, &spec(PART), &out, 512);
    let mut w = window(&d, &app);
    let mut pass = press(&mut w, &app, &spec(PART), &out);
    w.run(&app, &mut pass, 0.5);
    w.e = d.live(&app).0;
    w.b.engine_replaced();
    w.frame(&app, Some(&pass.thaw));
    drop(w.over(&app, pass, &out));
    w.furnish(&app);
    furnish(&mut w, &app);
    w.callbacks(1);
    alike("on another engine", &whole(&mut w, &app, &spec(PART), &out, 512), &want);
    let w = stopped(2.0);
    for (what, span, freeze) in [("at full speed", PART, None), ("a freeze", None, Some(1))] {
        let beside = |w: &Window| d.write(d.build_beside((&w.e, &w.b), &app, &spec(span), freeze).0, &app, &spec(span), freeze);
        alike(what, &beside(&w), &beside(&window(&d, &app)));
    }
}
