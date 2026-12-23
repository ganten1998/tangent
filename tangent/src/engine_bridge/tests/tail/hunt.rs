//! **Attempts to make an export lose sound**, each held against the endless
//! render, sample by sample: every unit at its longest, several in a row on
//! every road out, and the two ends of a span on a tempo whose bars are not
//! whole frames.

use super::*;
use crate::builtin_fx::{ANALOG_PATH, HWINSERT_PATH, UNITS};
use crate::thaw::Thaw;

const KITS: &str = tangent_ui::dialogs::DRUMPAD_PATH;
/// The legacy seats of the effects return and the master.
const FX: usize = 34;
const MASTER: usize = 35;

/// `unit`'s state with the dials it names turned, the rest at rest.
pub(super) fn turned(unit: &str, dials: &[(&str, f32)]) -> Vec<u8> {
    let spec = crate::builtin_fx::spec_for(unit).expect("a built-in");
    let at = |symbol: &str| spec.params.iter().position(|p| p.symbol == symbol).unwrap_or_else(|| panic!("{unit}: {symbol}"));
    dialled(unit, &dials.iter().map(|&(s, v)| (at(s), v)).collect::<Vec<_>>())
}

/// An impulse that is a knock at each of `at`, in seconds.
fn knocks(at: &[f64]) -> Vec<f32> {
    let last = at.iter().fold(0.0, |a: f64, b| a.max(*b));
    sound(last + 0.01, |t| if at.iter().any(|k| (t - k).abs() < 1.0e-6) { 0.5 } else { 0.0 })
}

impl Desk {
    /// A unit in any seat of the legacy desk: a row, the return, the master.
    pub(super) fn seated(&mut self, seat: usize, slot: usize, path: &'static str, state: Vec<u8>) {
        bay(&mut self.corpus.settings, seat, slot, path);
        self.corpus.live.push((seat, slot, path, state));
    }

    /// A convolver in any seat, all wet, with `ir` in it.
    pub(super) fn convolver_at(&mut self, seat: usize, slot: usize, ir: &[f32]) {
        let file = self.dir.join(format!("ir-{seat}-{slot}.wav"));
        wav(&file, ir);
        let spec = crate::builtin_fx::spec_for(IR_PATH).expect("the convolver");
        let extra = vec![("ir_path".to_owned(), file.to_string_lossy().into_owned())];
        self.seated(seat, slot, IR_PATH, crate::builtin_fx::state_text(spec, &spec.defaults(), &extra).into_bytes());
    }

    /// The track as a MIDI one with `keys` on it, `len` seconds of them.
    pub(super) fn played(&mut self, track: usize, keys: &[(f64, u8)], len: f64) {
        kind(&mut self.corpus.settings, &[track], ChannelKind::Midi);
        self.corpus.doc.add_clip(ArrClip { len_s: len, ..midi(track, keys) });
    }

    /// **The pass, held against the endless render**: all of it when it rang
    /// out to silence, and everything before the fade when it did not, where
    /// what the fade took has to be a level that stays.
    fn whole(&self, what: &str, app: &TangentApp, spec: &ProjectExportSpec) -> Took {
        let got = self.pass(app, spec, None);
        let rate = f64::from(spec.rate);
        let on = if got.over.ending == Ending::Quiet { 8.0 } else { 22.0 };
        let endless = self.endless(app, spec, got.over.len + (on * rate) as u64);
        match got.over.ending {
            Ending::Quiet => is_the_endless_render(what, &got, &endless),
            Ending::Steady => {
                let fade = got.over.keep as usize - (2.0 * rate) as usize;
                for (ch, side) in got.master().iter().enumerate() {
                    let off = (0..fade).find(|&i| side[i].to_bits() != endless[i * 2 + ch].to_bits());
                    assert_eq!(off, None, "{what}: the file parts from the endless render before the fade");
                }
                // The loudest hundredth of a second of the ten before the fade,
                // and of the ten after it began.
                let moment = (rate / 100.0) as usize * 2;
                let loudest = |from: usize| {
                    endless[from * 2..(from + (10.0 * rate) as usize) * 2]
                        .chunks(moment)
                        .map(|c| c.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>())
                        .fold(0.0, f64::max)
                };
                let (was, is) = (loudest(fade - (10.0 * rate) as usize), loudest(fade + (10.0 * rate) as usize));
                let fell = 10.0 * (was / is).log10();
                assert!(fell < 2.0, "{what}: it was still falling, {fell:.2} dB in twenty seconds, when it was faded");
            }
            other => panic!("{what}: {other:?}"),
        }
        got
    }
}

/// **Every unit Tangent has, as it comes and with every dial at its top, loses
/// nothing**, and none of them runs to the ten minutes. A unit added to the
/// registry is asked the same.
#[test]
fn no_unit_loses_its_tail_as_it_comes_or_at_its_most() {
    // The hardware loop renders in no offline engine, the convolver has its
    // own tests, and the voices are played below.
    for unit in UNITS.iter().filter(|u| !u.voice && ![HWINSERT_PATH, IR_PATH].contains(&u.path)) {
        for top in [false, true] {
            let mut d = Desk::new("unit", 1);
            d.clip(0, "n0.wav", 0.0, 0.2);
            let all: Vec<(usize, f32)> = (0..unit.params.len()).filter(|_| top).map(|i| (i, 1.0)).collect();
            d.unit(0, unit.path, dialled(unit.path, &all));
            let app = d.open();
            d.whole(&format!("{} at its top: {top}", unit.class), &app, &float(RATE));
        }
    }
}

/// **Gaps in a row add up wherever they stand**: a track, its folder, the
/// return it is sent to and the master, each holding the sound back for four
/// seconds and letting nothing through before. Twelve seconds of nothing after
/// the END, and then the song's last sound.
#[test]
fn what_every_rack_in_a_row_holds_back_is_waited_for() {
    let mut d = Desk::new("row", 3);
    d.corpus.settings.rows[1].folder = true;
    d.corpus.settings.rows[2].in_folder = true;
    d.clip(2, "n0.wav", 0.0, 0.25);
    d.convolver_at(2, 0, &knocks(&[4.0]));
    d.convolver_at(1, 0, &knocks(&[4.0]));
    d.convolver_at(MASTER, 0, &knocks(&[4.0]));
    let app = d.open();
    let got = d.whole("in a row", &app, &float(RATE));
    assert_eq!(got.over.ending, Ending::Quiet);
    assert!((got.over.tail_s - 12.0).abs() < 0.05, "{:?}", got.over);
}

/// **A quiet hit into the longest reverse there is comes out whole**, through
/// three of them in a row, each at its longest swell, edge and pre-delay: the
/// sound begins under anything a file can hold and is loudest seconds later,
/// so the silence before it is no end.
///
/// Undone (the Verb's row left out of `unit_gap_s`), the pass is over before
/// the swell has come and the file is empty from there.
#[test]
fn a_quiet_hit_into_the_longest_reverse_is_whole() {
    let mut d = Desk::new("reverse", 1);
    d.corpus.settings.rows[0].gain = 1.0e-4;
    d.clip(0, "n0.wav", 0.0, 0.02);
    let reverse = [("kind", 1.0), ("time", 1.0), ("edge", 1.0), ("predelay", 1.0), ("shape", 1.0), ("mix", 1.0)];
    for slot in 0..3 {
        d.seated(0, slot, crate::builtin_fx::VERB_PATH, turned(crate::builtin_fx::VERB_PATH, &reverse));
    }
    let app = d.open();
    let got = d.whole("three reverses", &app, &float(RATE));
    eprintln!("{:?}", got.over);
    assert_eq!(got.over.ending, Ending::Quiet);
    assert!(got.over.tail_s > 6.0, "it ended before the swell: {:?}", got.over);
}

/// **A send that is heard only through the return**: the track's fader down
/// and its send before the fader, a reverb on the return and Return 0's own
/// plate and tape behind it.
#[test]
fn what_is_heard_only_through_the_return_rings_out() {
    for (tag, folder) in [("own", false), ("held", true)] {
        let mut d = Desk::new(tag, 2);
        d.corpus.settings.rows[0].gain = 0.0;
        d.corpus.settings.rows[0].sends.push(tangent_ui::desk_model::Send { to: Node::Fx, level: 0.8, pre: true });
        d.corpus.settings.reverb_mix = 0.7;
        d.corpus.settings.delay_mix = 0.5;
        d.clip(0, "n0.wav", 0.0, 0.25);
        d.convolver_at(FX, 0, &hall(6.0, 5.0));
        if folder {
            // And the track itself holds it back.
            d.convolver_at(0, 0, &knocks(&[5.0]));
        }
        let app = d.open();
        let got = d.whole(tag, &app, &float(RATE));
        assert!(got.over.tail_s > if folder { 10.0 } else { 5.0 }, "{tag}: {:?}", got.over);
    }
}

/// **An instrument with a long release rings to its last bit**: the analog at
/// its longest, the keys and the six operators, let go of on the END, and a pedal
/// nobody lifts with them.
#[test]
fn an_instrument_with_a_long_release_rings_out() {
    let long: &[(&str, &[(&str, f32)])] = &[
        ("analog", &[("a_release", 1.0), ("f_release", 1.0), ("a_sustain", 1.0)]),
        ("arp", &[("a_release", 1.0), ("arp_mode", 0.4)]),
        ("ensemble", &[("a_release", 1.0), ("ensemble", 1.0)]),
    ];
    for (tag, dials) in long {
        let mut d = Desk::new(tag, 1);
        d.played(0, &[(0.0, 45), (0.2, 52)], 0.5);
        d.corpus.doc.clips[0].pedal = vec![tangent_ui::arrangement::ArrPedal { at_s: 0.1, cc: 64, value: 127 }];
        d.unit(0, ANALOG_PATH, turned(ANALOG_PATH, dials));
        let app = d.open();
        assert_eq!(d.whole(tag, &app, &float(RATE)).over.ending, Ending::Quiet, "{tag}");
    }
    for (tag, path) in [("keys", tangent_ui::dialogs::KEYS_PATH), ("dx7", tangent_ui::dialogs::BUILTIN_PATH)] {
        for patch in [0usize, 5, 11] {
            let mut d = Desk::new(tag, 1);
            d.played(0, &[(0.0, 33), (0.2, 52)], 0.5);
            bay(&mut d.corpus.settings, 0, 0, path);
            d.corpus.settings.rows[0].dx7.patch = patch;
            d.corpus.settings.rows[0].keys.patch = patch.min(9);
            let app = d.open();
            d.whole(&format!("{tag} {patch}"), &app, &float(RATE));
        }
    }
}

/// **The next bar's first note is not in a span's file, at any tempo**, and its
/// own first note is.
///
/// A bar at 130 is 88615.38 frames. One clip over all of them and a clip a bar,
/// the next bar's note left out or not: the third bar is the same file, and its
/// own downbeat is in it from the first frames. In the one clip, both notes
/// stand a frame before their bars. Red with a note let through on the frame
/// before the END: the next downbeat was struck there and rang whole in the
/// tail. Red with the downbeat a frame before the span let go by.
#[test]
fn a_bar_that_is_not_whole_frames_takes_its_own_notes_and_no_others() {
    let bar = 240.0 / 130.0;
    let (from, head) = (2usize, 1588.4 / FS);
    let song = |tag: &str, one: bool, own: bool, after: bool| {
        let mut d = Desk::new(tag, 1);
        kind(&mut d.corpus.settings, &[0], ChannelKind::Midi);
        bay(&mut d.corpus.settings, 0, 0, tangent_ui::dialogs::KEYS_PATH);
        let on = (0..8usize).filter(|&k| (own && k == from) || (after && k == from + 1) || k == from + 2);
        let note = |at_s: f64| ArrNote { at_s, dur_s: 0.4 * bar, key: 64, vel: 110, muted: false };
        if one {
            let notes = on.map(|k| note(k as f64 * bar - head)).collect();
            d.corpus.doc.add_clip(ArrClip { start_s: head, len_s: 9.0 * bar, notes, ..midi(0, &[]) });
        } else {
            for k in on {
                d.corpus.doc.add_clip(ArrClip { start_s: k as f64 * bar, len_s: bar, notes: vec![note(0.0)], ..midi(0, &[]) });
            }
        }
        let app = d.open();
        let span = Some((from as f64 * bar, (from + 1) as f64 * bar));
        d.pass(&app, &ProjectExportSpec { span, ..float(RATE) }, None)
    };
    for one in [false, true] {
        let (with, without) = (song("with", one, true, true), song("out", one, true, false));
        assert_eq!(with.over, without.over, "one clip {one}: the next bar's note is in the tail");
        assert!(with.master()[0].iter().zip(&without.master()[0]).all(|(x, y)| x.to_bits() == y.to_bits()), "one clip {one}: the next bar");
        assert!(with.master()[0][..2_000].iter().any(|s| s.abs() > 1.0e-3), "one clip {one}: its own downbeat is not in it");
        let none = song("none", one, false, true);
        assert!(none.master()[0].iter().all(|s| *s == 0.0), "one clip {one}: a span with nothing in it is not silent");
    }
}

/// **A clip that ends on the END is whole to its last frame**: nothing fades
/// the last of a song. A sixteenth at 120 is 5512.5 frames of 44100, and a clip
/// that starts on one and is three long is rounded up twice, a frame past the
/// END. Red with that frame taken for running on past it.
#[test]
fn a_clip_that_ends_with_the_song_is_not_faded() {
    for span in [None, Some((0.0, 0.5))] {
        let mut d = Desk::new("last", 1);
        d.clip(0, "tone.wav", 0.125, 0.375);
        if span.is_some() {
            d.clip(0, "n1.wav", 0.8, 0.1);
        }
        let app = d.open_with("tone.wav", &sound(1.0, |_| 0.25));
        let got = d.pass(&app, &ProjectExportSpec { span, ..float(44_100) }, None);
        let (side, end) = (&got.master()[0], got.end as usize);
        assert_eq!(end, 22_050);
        let low = side[end - 600..end - 2].iter().fold(1.0f32, |a, s| a.min(*s));
        assert!(low > 0.249, "{span:?}: the end of the clip was faded to {low}");
    }
}

/// **A span that ends a hair before the song ends with it**: the frozen file
/// goes on to its last bit. Red with the two compared as they stand.
#[test]
fn a_span_to_the_very_end_is_the_whole_song() {
    let mut d = Desk::new("hair", 1);
    d.clip(0, "n0.wav", 0.0, 1.0);
    bay(&mut d.corpus.settings, 0, 0, PLATE_PATH);
    d.corpus.live.push((0, 0, PLATE_PATH, dialled(PLATE_PATH, &[])));
    d.corpus.settings.rows[0].frozen = Some(Frozen { path: "media/frozen-02.wav".into(), len_s: 9.0 });
    // Eight seconds that fall, with nothing at all between the third and the
    // eighth.
    let app = d.open_with("frozen-02.wav", &sound(9.0, |t| if (3.0..8.0).contains(&t) { 0.0 } else { 0.2 * db(4.0 * t) }));
    for span in [None, Some((0.0, 1.0)), Some((0.0, 1.0 - 1.0e-9)), Some((0.25, 0.9995)), Some((0.0, 2.5))] {
        let got = d.pass(&app, &ProjectExportSpec { span, ..float(RATE) }, None);
        let from = span.map_or(0.0, |s| s.0);
        let len = got.master()[0].len() as f64 / FS + from;
        assert_eq!(got.over.ending, Ending::Quiet);
        assert!((len - 9.0).abs() < 0.01, "{span:?}: the frozen track is in the file for {len} s of its nine");
        assert_eq!(Thaw::read(&app, span), Thaw::default(), "{span:?}");
    }
    // One cut short of the song plays the track live, and there is nothing to
    // say; where it cannot, what became of the track's own ring is said, after
    // what else is not in the file.
    let mut thaw = Thaw::read(&app, Some((0.0, 0.5)));
    assert!(thaw.any(), "a frozen track is cut and plays its file");
    assert_eq!(crate::desktop::pass_word(&app, &float(RATE), &thaw, &[], &[]), None);
    thaw.keep_on_file(app.track_ids()[0], "a plugin on it would not load");
    let said = crate::desktop::pass_word(&app, &float(RATE), &thaw, &[], &[]).expect("a frozen track was cut and nothing said");
    assert!(said.contains("is frozen") && said.contains("end of the range"), "{said}");
    let said = crate::desktop::pass_word(&app, &float(RATE), &thaw, &["x.vst3 (gone)".to_owned()], &["a clip".to_owned()]);
    let said = said.expect("something is missing and nothing said");
    assert!(said.starts_with("Missing from it: a plugin that would not load, x.vst3 (gone), and one more. "), "{said}");
    assert!(said.contains("is frozen"), "{said}");
}

/// **A one-shot nobody hears holds nothing open**, and one somebody hears is
/// whole. Red with every lane's asked: a muted pad of twelve seconds kept the
/// pass going to its end.
#[test]
fn a_one_shot_on_a_muted_track_holds_no_pass_open() {
    for (muted, left_out) in [(false, false), (true, false), (false, true)] {
        let mut d = Desk::new("muted", 2);
        d.clip(1, "n1.wav", 0.0, 0.5);
        bay(&mut d.corpus.settings, 0, 0, KITS);
        d.played(0, &[(0.0, 36)], 0.5);
        d.corpus.settings.rows[0].mute = muted;
        d.corpus.kits = vec![(0, vec![(36, "kick.wav")])];
        let app = d.open_with("kick.wav", &sound(12.0, |t| if t < 0.1 || t > 11.9 { 0.5 } else { 0.0 }));
        // On its own fader, or by an export of the other track alone.
        let tracks = left_out.then(|| std::iter::once(app.track_ids()[1]).collect());
        let mut built = d.built(&app, &ProjectExportSpec { tracks, ..float(RATE) }, None);
        let plan = PassPlan::read(&app, &built.engine, &built.bridge, None, 1.0);
        plan.arm(&built.engine);
        built.engine.set_transport(1, plan.first);
        built.engine.set_rolling(true);
        let mut files = PassFiles::new(None, vec![], false, plan.watch(1));
        // The mix is the one file watched, and none is written.
        let mut heard = 0usize;
        while files.pull(&mut built.engine) {
            heard += 1024;
            assert!(heard < 20 * RATE as usize, "the pass did not end");
        }
        assert_eq!(heard > 10 * RATE as usize, !muted && !left_out, "muted {muted}, left out {left_out}: the pass listened for {} s", heard as f64 / FS);
    }
}

/// **A one-shot that stays level plays to its own end**, forty seconds of it,
/// and one that loops, which no note off ever reaches, is ended like any other
/// hum and said. Red with the first faded at thirty seconds, and with the
/// second waited for: ten minutes of it.
#[test]
fn a_level_one_shot_is_whole_and_an_endless_one_is_ended() {
    for loops in [false, true] {
        let mut d = Desk::new("shot", 1);
        d.played(0, &[(0.0, 60)], 0.5);
        let spec = crate::builtin_fx::spec_for(SAMPLER_PATH).expect("the sampler");
        let mut dials = spec.defaults();
        for (symbol, value) in [("mode", 1.0), ("loop", f32::from(u8::from(loops)))] {
            dials[spec.params.iter().position(|p| p.symbol == symbol).expect("a dial")] = value;
        }
        let extra = vec![("sample_path".to_owned(), "media/tone.wav".to_owned())];
        d.unit(0, SAMPLER_PATH, crate::builtin_fx::state_text(spec, &dials, &extra).into_bytes());
        let app = d.open_with("tone.wav", &sound(40.0, |t| 0.2 * (t * 440.0 * std::f64::consts::TAU).sin()));
        let got = d.whole("a one-shot", &app, &float(RATE));
        let want = if loops { (Ending::Steady, 32.0) } else { (Ending::Quiet, 39.5) };
        assert!(got.over.ending == want.0 && (got.over.tail_s - want.1).abs() < 0.1, "loops {loops}: {:?}", got.over);
    }
}

/// **A short click into a long echo is in the file for as long as it can be
/// heard over the echo's own hiss.** A check on a real unit and no proof of the
/// loudest moment ([`crate::tail`]): it is green without it too. What is red
/// there is `a_short_echo_falling_into_a_hiss_is_not_faded_while_it_is_heard`.
#[test]
fn a_click_into_a_long_echo_is_not_faded_with_the_hiss() {
    let mut d = Desk::new("click", 1);
    d.clip(0, "tone.wav", 0.0, 0.1);
    d.unit(0, ECHO_PATH, turned(ECHO_PATH, &[("time", 1.0), ("feedback", 0.7), ("mix", 1.0)]));
    let n = noise(5);
    let app = d.open_with("tone.wav", &sound(1.0, |t| if t < 0.003 { 0.5 * n(t) } else { 0.0 }));
    let got = d.whole("a click", &app, &float(RATE));
    assert!(got.over.tail_s > 45.0, "{:?}", got.over);
}

/// **A fader that comes back up on what still rings is waited for**, on a song
/// that has ended: six seconds of mute drawn over a plate's tail. Red with the
/// watch never told where the song rests, and red with the song at rest on the
/// very point that lifts the mute, which was never reached.
#[test]
fn a_tail_that_is_muted_and_let_back_in_is_whole() {
    let mut d = Desk::new("let", 1);
    // Whole blocks, so both renders read the curve on the same frames.
    d.clip(0, "n0.wav", 0.0, 24.0 * 1024.0 / FS);
    d.unit(0, PLATE_PATH, turned(PLATE_PATH, &[("decay", 1.0), ("mix", 1.0)]));
    let mute = |to: f64| curve(0, AutoParam::Mute, &[(0.0, 0.0, Shape::Hold), (1.0, 1.0, Shape::Hold), (7.0, to, Shape::Hold)]);
    d.corpus.doc.automation = Automation::from_curves(vec![mute(0.0)]);
    let app = d.open();
    let got = d.whole("let back in", &app, &float(RATE));
    assert!(got.over.tail_s > 10.0, "{:?}", got.over);
    // And a curve that only goes on, moving nothing, is not waited for.
    d.corpus.doc.automation = Automation::from_curves(vec![curve(0, AutoParam::Gain, &[(0.0, 0.5, Shape::Linear), (300.0, 0.5, Shape::Linear)])]);
    let app = d.open();
    let built = d.built(&app, &float(RATE), None);
    let watch = PassPlan::read(&app, &built.engine, &built.bridge, None, 1.0).watch(1);
    assert!(watch.end() == 24 * 1024 && watch.waits_to() == watch.end(), "a level line holds the pass to {}", watch.waits_to());
}

/// **A curve left standing past the last clip does not make a hiss longer**: a
/// song cut short leaves such things behind. Red with the hiss waited out for
/// as long as anything moves: eighty seconds of it.
#[test]
fn a_curve_far_past_the_song_does_not_keep_a_hiss_going() {
    let mut d = Desk::new("stale", 2);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.unit(0, TAPE_PATH, dialled(TAPE_PATH, &[]));
    d.corpus.doc.automation = Automation::from_curves(vec![curve(1, AutoParam::Gain, &[(0.0, 0.5, Shape::Linear), (60.0, 1.0, Shape::Linear)])]);
    let app = d.open();
    let got = d.whole("a stale curve", &app, &float(RATE));
    assert!(got.over.ending == Ending::Steady && got.over.tail_s < 33.0, "{:?}", got.over);
}

/// **A master that is silent does not end the stems that sound**, and every
/// file is one length.
#[test]
fn a_silent_master_waits_for_the_stems() {
    let mut d = Desk::new("silent", 2);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.clip(1, "n1.wav", 0.0, 0.25);
    d.convolver(0, &hall(7.0, 6.0));
    d.corpus.settings.master_gain = 0.0;
    let app = d.open();
    let got = d.pass(&app, &ProjectExportSpec { stems: true, ..float(RATE) }, None);
    assert!(got.master()[0].iter().all(|s| *s == 0.0), "fixture: the master sounds");
    assert!(got.over.tail_s > 6.9, "{:?}", got.over);
    assert!(got.files.iter().all(|(_, f)| f[0].len() as u64 == got.over.len));
}

/// **A key that comes late is part of the road**: the gap of what keys a rack
/// and the rack's own add up. Red with the sidechains left out of
/// `tail_desk::desk_gap_s`.
#[test]
fn a_sidechain_is_a_road_through_the_desk() {
    let gap = |keyed: bool| {
        let mut d = Desk::new("key", 2);
        d.clip(0, "n0.wav", 0.0, 0.25);
        d.clip(1, "n1.wav", 0.0, 0.25);
        d.convolver_at(0, 0, &knocks(&[5.0]));
        d.seated(1, 0, COMP_PATH, dialled(COMP_PATH, &[]));
        d.convolver_at(1, 1, &knocks(&[4.0]));
        if keyed {
            let (seat, from) = (legacy_sb(&d.corpus.settings, 1, 0), row(&d.corpus.settings, 0));
            d.corpus.settings.insert_keys.set(seat, Some(from));
        }
        let app = d.open();
        d.whole("keyed", &app, &float(RATE));
        let built = d.built(&app, &float(RATE), None);
        crate::tail_desk::desk_gap_s(&app, &built.engine, &built.bridge)
    };
    let (apart, keyed) = (gap(false), gap(true));
    assert!((5.0..5.2).contains(&apart) && (9.0..9.2).contains(&keyed), "{apart} and {keyed}");
}

/// **What could not be read is said for every kind of file**: a clip, a pad and
/// a sample whose files are gone are each a sentence, once. Red with the
/// failure passed over: the export was silent there and said "Exported".
#[test]
fn every_file_that_could_not_be_read_is_said() {
    let mut d = Desk::new("gone", 3);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.clip(0, "n0.wav", 0.6, 0.5);
    bay(&mut d.corpus.settings, 1, 0, KITS);
    d.played(1, &[(0.0, 36)], 0.5);
    d.corpus.kits = vec![(1, vec![(36, "kick.wav")])];
    let spec = crate::builtin_fx::spec_for(SAMPLER_PATH).expect("the sampler");
    let extra = vec![("sample_path".to_owned(), "media/tone.wav".to_owned())];
    d.played(2, &[(0.0, 60)], 0.5);
    d.unit(2, SAMPLER_PATH, crate::builtin_fx::state_text(spec, &spec.defaults(), &extra).into_bytes());
    let app = d.open();
    let (live, live_bridge) = live_engine(&d.corpus, &app);
    let unread = || {
        let mut ctx = Furnish { live: Some((&live, &live_bridge)), ..Furnish::default() };
        full_build_with(&app, RATE, Timebase::new(), BuildFor::Export(float(RATE)), &mut ctx).expect("an offline engine");
        ctx.unread
    };
    assert_eq!(unread(), Vec::<String>::new());
    for f in ["n0.wav", "kick.wav", "tone.wav"] {
        std::fs::remove_file(d.dir.join("media").join(f)).expect("a file of the desk");
    }
    let said = unread();
    assert_eq!(said.len(), 3, "{said:?}");
    for (what, file) in [("clip", "n0.wav"), ("pad", "kick.wav"), ("sample", "tone.wav")] {
        assert!(said.iter().any(|s| s.contains(what) && s.contains(file)), "{what}: {said:?}");
    }
}

/// An engine driven as the live one is, and the files of its pass.
fn realtime(d: &Desk, app: &TangentApp, span: Option<(f64, f64)>) -> (Engine, PassFiles, PathBuf) {
    let spec = ProjectExportSpec { span, ..float(RATE) };
    let Built { engine: e, bridge } = d.built(app, &spec, None);
    let plan = PassPlan::read(app, &e, &bridge, span, 1.0);
    let path = d.dir.join("realtime.wav");
    let wav_spec = crate::desktop::export_wav_spec(&spec, RATE);
    let bext = tangent_record::wav::Bext::new(tangent_record::wav::Wallclock::from_unix(0, 0), wav_spec);
    let w = tangent_record::wav::WavWriter::create(&path, wav_spec, &bext).expect("a file");
    let files = PassFiles::new(Some((path.clone(), w)), vec![], false, plan.watch(1));
    plan.arm(&e);
    crate::pass::arm_live(&e, &[], &[], false, 7);
    e.land_gains_at(7);
    e.set_transport(7, plan.first);
    e.set_rolling(true);
    (e, files, path)
}

/// `s` seconds of callbacks.
fn play(e: &mut Engine, s: f64) {
    let mut out = vec![0.0f32; 512 * 2];
    for _ in 0..(s * FS) as usize / 512 {
        e.render_offline(&mut out);
    }
}

/// **A window held up for longer than the wait loses no second knock**: a pad
/// with a hole in it is over by the time the window comes round to the hole.
/// Red with the pad asked about as it is NOW and not as it was under the frames
/// being read: the pass ended in the hole.
#[test]
fn a_realtime_pass_read_late_still_hears_the_hole_out() {
    let mut d = Desk::new("late", 1);
    bay(&mut d.corpus.settings, 0, 0, KITS);
    d.played(0, &[(0.0, 36)], 0.5);
    d.corpus.kits = vec![(0, vec![(36, "kick.wav")])];
    let app = d.open_with("kick.wav", &sound(6.6, |t| if t < 0.1 || (6.5..6.55).contains(&t) { 0.5 } else { 0.0 }));
    let (mut e, mut files, _) = realtime(&d, &app, None);
    play(&mut e, 8.0);
    files.take_tap(&mut e);
    play(&mut e, 4.0);
    files.take_tap(&mut e);
    assert_eq!(files.failed(), None);
    let over = files.over().expect("the pass is not over");
    assert!((over.tail_s - 6.05).abs() < 0.06, "the second knock was lost: {over:?}");
}

/// **What is lost after a pass was over costs it nothing**, and what is lost
/// while it was still listening costs it everything, in the tail as anywhere.
/// Red with the count of lost frames asked whatever they were.
#[test]
fn a_pass_that_was_over_before_the_ring_ran_full_is_kept() {
    let mut d = Desk::new("after", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    let app = d.open();
    let (mut e, mut files, _) = realtime(&d, &app, None);
    // Forty seconds in a ring of thirty: the pass is over in the first four.
    play(&mut e, 40.0);
    files.take_tap(&mut e);
    assert_eq!(files.failed(), None);
    assert_eq!(files.over().map(|o| o.ending), Some(Ending::Quiet));
    // The same with a tail that is still ringing when the ring is full.
    let mut d = Desk::new("in", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.convolver(0, &knocks(&[0.0, 14.0]));
    let app = d.open();
    let (mut e, mut files, _) = realtime(&d, &app, None);
    play(&mut e, 10.0);
    files.take_tap(&mut e);
    assert!(!files.done());
    play(&mut e, 40.0);
    files.take_tap(&mut e);
    assert!(files.failed().is_some() || files.over().is_some_and(|o| o.tail_s > 13.9), "{:?}", files.over());
}

/// **Stop in the tail keeps what there is and says so.**
#[test]
fn a_pass_stopped_in_its_tail_keeps_what_rang() {
    let mut d = Desk::new("stopped", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.convolver(0, &hall(8.0, 7.0));
    let app = d.open();
    let (mut e, files, path) = realtime(&d, &app, None);
    let mut files = files.with_word(Some("Missing from it: a clip.".to_owned()));
    play(&mut e, 3.0);
    files.take_tap(&mut e);
    files.stop();
    crate::pass::end_live(&e);
    let over = files.over().expect("stopped");
    assert_eq!(over.ending, Ending::Stopped);
    assert!(files.said().is_some_and(|s| s.starts_with("It was stopped by hand") && s.ends_with(" Missing from it: a clip.")), "{:?}", files.said());
    let (master, _) = files.into_files();
    master.expect("a master").1.finish().expect("closed");
    let file = read(&path);
    assert_eq!(file[0].len() as u64, over.len);
    assert!((over.tail_s - 2.5).abs() < 0.02, "{over:?}");
}

/// **A disk that fills up in the tail fails the pass, with the system's own
/// word**, on the block it happens on.
///
/// In a process of its own, under a limit on how large a file may grow: this
/// test runs itself again there.
#[cfg(unix)]
#[test]
fn a_disk_that_fills_up_in_the_tail_fails_the_pass() {
    const CHILD: &str = "TANGENT_TAIL_FULL_DISK";
    if std::env::var_os(CHILD).is_none() {
        let me = std::env::current_exe().expect("this binary");
        let name = concat!(module_path!(), "::a_disk_that_fills_up_in_the_tail_fails_the_pass");
        let name = name.split_once("::").expect("a crate").1;
        // 2 MB or 4: a stereo float file is past it in eleven seconds.
        let run = format!("trap '' XFSZ; ulimit -f 4096; exec \"$0\" --exact {name} --nocapture");
        let out = std::process::Command::new("/bin/sh").args(["-c", &run]).arg(me).env(CHILD, "1").output().expect("a shell");
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
        return;
    }
    let mut d = Desk::new("full", 1);
    d.clip(0, "n0.wav", 0.0, 0.5);
    // Impulses short enough to be written whole, and a tail longer than the
    // disk has room for.
    for slot in 0..3 {
        d.convolver_at(0, slot, &hall(4.5, 40.0));
    }
    let app = d.open();
    let (mut e, mut files, _) = realtime(&d, &app, None);
    for _ in 0..40 {
        play(&mut e, 0.5);
        files.take_tap(&mut e);
    }
    // Two shells count the limit in two sizes.
    let at = files.ringing_s().expect("the disk was full before the tail");
    assert!((3.0..11.0).contains(&at), "fixture: full {at} s into the tail");
    assert!(files.failed().is_some(), "a full disk went by unsaid: {:?}", files.over());
    assert!(files.over().is_none());
}
