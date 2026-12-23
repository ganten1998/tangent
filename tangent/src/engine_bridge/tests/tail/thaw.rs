//! **A frozen track in an exported part of a song is the live one** (the
//! owner's rule, `crate::thaw`): the files of a range with the track frozen are
//! the files with it unfrozen by hand, bit for bit, tails and all, on both
//! roads; everything else plays the frozen file as it did; and the song is
//! left as it stands.

use std::collections::HashMap;

use super::*;
use crate::builtin_fx::{AMP_PATH, HWINSERT_PATH};
use crate::desktop::{pass_word, StemWriter};
use crate::instrument::PadKit;
use crate::thaw::{standing, wake, Thaw};
use hunt::turned;
use tangent_ui::desk_id::Rack;
use tangent_ui::dialogs::{BUILTIN_PATH, DRUMPAD_PATH, KEYS_PATH};

mod hunted;

/// The bars every one of these desks is asked for: there is music before them,
/// in them and after them.
const PART: Option<(f64, f64)> = Some((0.5, 1.5));

impl Desk {
    /// The desk written and opened, with its own files in its media.
    fn opened(&mut self) -> TangentApp {
        drop(self.open());
        for (file, stereo) in &self.media {
            wav(&self.dir.join("media").join(file), stereo);
        }
        let mut app = app_with(self.corpus.settings.clone());
        app.open_project(&tangent_ui::arrangement::doc_in(&self.dir));
        app
    }

    /// A unit in any bay a track has.
    fn in_rack(&mut self, track: usize, rack: Rack, bay: u8, path: &'static str, state: Vec<u8>) {
        let sb = SeatBay::new(row(&self.corpus.settings, track), rack, bay);
        self.corpus.settings.plugins.insert(sb, path.to_owned());
        self.more.push((sb, path, state));
    }

    /// A convolver's state, all wet, with `ir` in it.
    fn reverb(&self, name: &str, ir: &[f32]) -> Vec<u8> {
        let file = self.dir.join(name);
        wav(&file, ir);
        let spec = crate::builtin_fx::spec_for(IR_PATH).expect("the convolver");
        let extra = vec![("ir_path".to_owned(), file.to_string_lossy().into_owned())];
        crate::builtin_fx::state_text(spec, &spec.defaults(), &extra).into_bytes()
    }

    /// `tracks` frozen as the desk freezes them, and the desk opened.
    fn frozen(&mut self, tracks: &[usize]) -> TangentApp {
        let app = self.opened();
        for &row in tracks {
            let took = self.pass(&app, &float(RATE), Some(row));
            let sides = &took.files[0].1;
            let stereo = (0..sides[0].len()).flat_map(|i| [sides[0][i], sides[1][i]]).collect();
            self.media.push((format!("held-{row}.wav"), stereo));
            let len_s = sides[0].len() as f64 / FS;
            self.corpus.settings.rows[row].frozen = Some(Frozen { path: format!("media/held-{row}.wav"), len_s });
        }
        self.opened()
    }

    /// The desk with nothing in `track`'s racks: frozen, it can only play its
    /// file.
    fn strip(&mut self, track: usize) {
        let node = row(&self.corpus.settings, track);
        self.corpus.settings.plugins.retain(|sb, _| sb.seat.node != node);
        self.corpus.live.retain(|(seat, ..)| *seat != track);
        self.more.retain(|(sb, ..)| sb.seat.node != node);
    }
}

/// The same files: their names, their lengths, every sample, and the pass's own
/// account of itself.
fn alike(what: &str, got: &Took, want: &Took) {
    assert_eq!((got.end, got.over), (want.end, want.over), "{what}");
    assert_eq!(got.files.len(), want.files.len(), "{what}");
    for ((name, a), (other, b)) in got.files.iter().zip(&want.files) {
        assert_eq!(name, other, "{what}");
        assert_eq!((a.len(), a[0].len()), (b.len(), b[0].len()), "{what}: {name}");
        for (a, b) in a.iter().zip(b) {
            let off = (0..a.len()).find(|&i| a[i].to_bits() != b[i].to_bits());
            assert_eq!(off, None, "{what}: {name} is another sound from this frame of {} on", a.len());
        }
    }
}

/// The part with its stems, through the racks and before them.
fn both_stems(rate: u32) -> [ProjectExportSpec; 2] {
    [false, true].map(|stems_dry| ProjectExportSpec { span: PART, stems: true, stems_dry, ..float(rate) })
}

/// **`make`'s desk exports the same files with `tracks` frozen as without**, a
/// tail of `least` seconds in them, and has nothing to say about it.
fn as_unfrozen_by_hand(what: &str, make: impl FnOnce() -> Desk, tracks: &[usize], specs: &[ProjectExportSpec], least: f64) {
    let mut d = make();
    let app = d.opened();
    let want: Vec<Took> = specs.iter().map(|s| d.pass(&app, s, None)).collect();
    let app = d.frozen(tracks);
    assert_eq!(app.frozen_lanes().len(), tracks.len(), "fixture: {what} is not frozen");
    let on_disk = std::fs::read(tangent_ui::arrangement::doc_in(&d.dir)).expect("the song's document");
    let song = || (app.arrangement().clone(), app.frozen_lanes(), app.plugins().clone(), app.project_dirty_exact());
    let before = song();
    for (spec, want) in specs.iter().zip(&want) {
        assert!(want.over.tail_s > least, "fixture: {what} has a tail of {} s", want.over.tail_s);
        alike(what, &d.pass(&app, spec, None), want);
        let said = d.build(&app, spec, None).1;
        assert_eq!(said.thaw.live().len(), tracks.len(), "{what}");
        assert_eq!(pass_word(&app, spec, &said.thaw, &said.refused, &said.unread), None, "{what}");
    }
    assert!(before == song(), "{what}: the export changed the song");
    assert!(on_disk == std::fs::read(tangent_ui::arrangement::doc_in(&d.dir)).expect("the document"), "{what}: the document was written");
}

/// A desk whose first two tracks have names of their own, whatever they hold.
fn named(tag: &str, tracks: usize) -> Desk {
    let mut d = Desk::new(tag, tracks);
    for (row, name) in ["Lead", "Bed"].into_iter().enumerate() {
        d.corpus.settings.rows[row].name = name.to_owned();
    }
    d
}

/// Two audio tracks, the first with sound in the part and after it.
fn two(tag: &str, tracks: usize) -> Desk {
    let mut d = named(tag, tracks);
    d.clip(0, "n0.wav", 0.0, 1.25);
    d.clip(0, "n2.wav", 3.0, 0.5);
    d.clip(1, "n1.wav", 0.25, 1.0);
    d.clip(1, "n3.wav", 2.0, 2.0);
    d
}

/// The first track as an instrument's: notes in the part, one held into the
/// END and one after it.
fn an_instrument(tag: &str, path: &str) -> Desk {
    let mut d = named(tag, 2);
    d.played(0, &[(0.25, 45), (0.75, 57), (1.3, 60), (3.0, 64)], 4.0);
    d.clip(1, "n1.wav", 0.25, 1.0);
    bay(&mut d.corpus.settings, 0, 0, path);
    d
}

/// **An audio track, an instrument and a kit**, each with what rings in every
/// rack it has: the chain, the second chain, an amp's pedals, the pads'.
///
/// Red with `Thaw::read` naming nobody: the reverb stops at the END. Red with
/// only the first chain asked for what rings: a track with nothing but a second
/// row plays its file.
#[test]
fn a_frozen_track_rings_out_from_every_rack_it_has() {
    let specs = both_stems(RATE);
    let audio = || {
        let mut d = two("live-audio", 2);
        d.convolver(0, &hall(6.0, 5.0));
        d
    };
    as_unfrozen_by_hand("a reverb", audio, &[0], &specs, 5.0);
    for (tag, path) in [("live-keys", KEYS_PATH), ("live-dx7", BUILTIN_PATH)] {
        let keys = || {
            let mut d = an_instrument(tag, path);
            d.convolver_at(0, 1, &hall(4.0, 4.0));
            d
        };
        as_unfrozen_by_hand(tag, keys, &[0], &specs, 3.0);
    }
    let second = || {
        let mut d = two("live-second", 2);
        let ir = d.reverb("second.wav", &hall(4.0, 4.0));
        d.in_rack(0, Rack::Chain(1), 0, IR_PATH, ir);
        d
    };
    as_unfrozen_by_hand("the second row", second, &[0], &specs, 3.0);
    let amp = || {
        let mut d = two("live-amp", 2);
        d.unit(0, AMP_PATH, dialled(AMP_PATH, &[]));
        d.in_rack(0, Rack::Pedal(0), 0, TRIM_PATH, dialled(TRIM_PATH, &[(0, 0.4)]));
        let ir = d.reverb("pedal.wav", &hall(4.0, 4.0));
        d.in_rack(0, Rack::Pedal(2), 0, IR_PATH, ir);
        d
    };
    as_unfrozen_by_hand("an amp's pedals", amp, &[0], &specs, 3.0);
    as_unfrozen_by_hand("a pad's rack", a_kit, &[0], &specs, 3.0);
}

/// A kit of two pads, one with a hall in its own rack.
fn a_kit() -> Desk {
    let mut d = an_instrument("live-kit", DRUMPAD_PATH);
    d.corpus.doc.clips.clear();
    d.played(0, &[(0.25, 36), (0.75, 38), (1.4, 36), (3.0, 38)], 4.0);
    d.clip(1, "n1.wav", 0.25, 1.0);
    d.corpus.kits = vec![(0, vec![(36, "kick.wav"), (38, "snare.wav")])];
    let ir = d.reverb("pad.wav", &hall(4.0, 4.0));
    d.in_rack(0, Rack::Pad(36), 0, IR_PATH, ir);
    d
}

/// **A frozen track among the others**: in a folder that rings, sent to a
/// return that rings, keying another track and keyed by one, muted, soloed and
/// under another's solo, with a dial of its reverb drawn, and chosen alone or
/// left out.
#[test]
fn a_frozen_track_rings_out_wherever_it_stands_on_the_desk() {
    let specs = both_stems(RATE);
    let folder = || {
        let mut d = two("live-folder", 3);
        d.corpus.settings.rows[1].folder = true;
        d.corpus.settings.rows[2].in_folder = true;
        d.corpus.doc.clips.iter_mut().filter(|c| c.lane == 1).for_each(|c| c.lane = 2);
        d.corpus.doc.clips.iter_mut().filter(|c| c.lane == 0).for_each(|c| c.lane = 2);
        d.clip(0, "n0.wav", 0.0, 4.0);
        d.convolver_at(2, 0, &hall(4.0, 4.0));
        d.convolver_at(1, 0, &hall(2.0, 2.0));
        d
    };
    as_unfrozen_by_hand("in a folder", folder, &[2], &specs, 4.0);
    let sent = || {
        let mut d = two("live-sent", 2);
        d.corpus.settings.rows[0].sends.push(tangent_ui::desk_model::Send { to: Node::Fx, level: 0.7, pre: false });
        d.corpus.settings.reverb_mix = 0.7;
        d.convolver_at(34, 0, &hall(4.0, 12.0));
        d.convolver_at(0, 0, &hall(3.0, 9.0));
        d
    };
    as_unfrozen_by_hand("sent to the return", sent, &[0], &specs, 4.0);
    let keyed = |key: usize, by: usize| {
        let mut d = two("live-key", 2);
        d.seated(by, 0, COMP_PATH, dialled(COMP_PATH, &[(0, 0.1), (1, 0.9)]));
        let (seat, from) = (legacy_sb(&d.corpus.settings, by, 0), row(&d.corpus.settings, key));
        d.corpus.settings.insert_keys.set(seat, Some(from));
        d.convolver_at(0, 1, &hall(3.0, 3.0));
        d.convolver_at(1, 1, &hall(3.0, 3.0));
        d
    };
    as_unfrozen_by_hand("another's key", || keyed(0, 1), &[0], &specs, 2.5);
    as_unfrozen_by_hand("keyed by another", || keyed(1, 0), &[0], &specs, 2.5);
    as_unfrozen_by_hand("both frozen", || keyed(1, 0), &[0, 1], &specs, 2.5);
    let turned_down = || {
        let mut d = two("live-curve", 2);
        d.unit(0, PLATE_PATH, turned(PLATE_PATH, &[("mix", 0.5)]));
        let spec = crate::builtin_fx::spec_for(PLATE_PATH).expect("the plate");
        let mix = spec.params.iter().find(|p| p.symbol == "mix").expect("its mix").id;
        d.corpus.doc.automation = Automation::from_curves(vec![curve(
            0,
            AutoParam::Plugin { bay: 0, id: mix },
            &[(0.0, 0.1, Shape::Linear), (1.4, 0.9, Shape::Linear), (2.0, 0.2, Shape::Linear)],
        )]);
        d
    };
    as_unfrozen_by_hand("a drawn dial", turned_down, &[0], &specs, 0.5);
    for (what, muted, solo) in [("muted", true, None), ("soloed", false, Some(0)), ("under another's solo", false, Some(1))] {
        let desk = || {
            let mut d = two("live-mute", 2);
            d.corpus.settings.rows[0].mute = muted;
            if let Some(row) = solo {
                d.corpus.settings.rows[row].solo = true;
            }
            d.convolver_at(0, 0, &hall(3.0, 3.0));
            d.convolver_at(1, 0, &hall(2.0, 2.0));
            d
        };
        as_unfrozen_by_hand(what, desk, &[0], &specs, 1.5);
    }
    for chosen in [0usize, 1] {
        let desk = || {
            let mut d = two("live-alone", 2);
            d.convolver_at(0, 0, &hall(3.0, 3.0));
            d.convolver_at(1, 0, &hall(2.0, 2.0));
            d
        };
        let id = desk().opened().track_ids()[chosen];
        let tracks = Some(std::iter::once(id).collect());
        let specs = specs.clone().map(|s| ProjectExportSpec { tracks: tracks.clone(), ..s });
        as_unfrozen_by_hand("selected tracks", desk, &[0], &specs, 1.5);
    }
}

/// **At every rate and at the varispeed.** Red with the frozen file placed as
/// well as the track played.
#[test]
fn a_frozen_track_rings_out_at_every_rate_and_speed() {
    for (rate, speed) in [(44_100u32, 1.0f64), (96_000, 1.0), (48_000, 0.8), (44_100, 1.15)] {
        let desk = || {
            let mut d = two("live-rates", 2);
            d.dial(speed);
            d.convolver_at(0, 0, &hall(4.0, 4.0));
            d
        };
        as_unfrozen_by_hand(&format!("{rate} at {speed}"), desk, &[0], &both_stems(rate), 2.5);
    }
}

/// **A Melody's moved notes are in it**, worked out for the pass. Red with
/// `MelodyHost::songbook` asked for a render's clips without the thawed
/// track's: it was sung as it was recorded.
#[test]
fn a_frozen_track_is_exported_with_the_notes_melody_moved() {
    use tangent_melody::synth::{sing, to_interleaved_stereo, VoiceSpec};
    let notes = [(5_730.0, 0.40), (5_920.0, 0.35), (6_140.0, 0.45), (5_860.0, 0.30)];
    let take = to_interleaved_stereo(&sing(&VoiceSpec::new(RATE).rest(0.2).notes(&notes, 0.18)).0);
    let heard = tangent_melody::analysis::analyse(&take, 2, RATE, &[], &tangent_melody::analysis::Options::default());
    let sung = |moved: bool| {
        let mut d = Desk::new("live-melody", 2);
        d.media.push(("take.wav".to_owned(), take.clone()));
        d.clip(0, "take.wav", 0.0, 2.0);
        d.clip(1, "n1.wav", 0.25, 4.0);
        if moved {
            let mut edits = tangent_melody::model::ClipEdits::snapshot_from(&heard);
            assert!(edits.shift(&[1, 2], 300), "fixture: no note moved");
            tangent_ui::melody::set_edits(&mut d.corpus.doc.clips[0], Some(&edits));
        }
        d.unit(0, tangent_ui::melody::UNIT, dialled(tangent_ui::melody::UNIT, &[]));
        d.convolver_at(0, 1, &hall(3.0, 3.0));
        d
    };
    as_unfrozen_by_hand("melody", || sung(true), &[0], &both_stems(RATE), 2.5);
    // And there was something to hear.
    let part = |moved: bool| {
        let mut d = sung(moved);
        let app = d.opened();
        d.pass(&app, &both_stems(RATE)[0], None).files.swap_remove(0).1
    };
    assert!(part(true) != part(false), "fixture: the moved notes change nothing");
}

/// **Everything else plays the frozen file**: the whole song, a range that ends
/// with it, and a frozen track with nothing in its racks, whose files are the
/// same with the racks emptied. And no other pass plays a track live.
#[test]
fn a_whole_song_plays_the_frozen_file() {
    let desk = || {
        let mut d = two("file", 2);
        d.convolver_at(0, 0, &hall(4.0, 4.0));
        d
    };
    let mut d = desk();
    let app = d.frozen(&[0]);
    let song_s = app.arr_span_s();
    let specs: Vec<ProjectExportSpec> = [None, Some((0.0, song_s)), Some((1.0, song_s - 1.0e-4)), Some((1.0, song_s + 2.0))]
        .into_iter()
        .map(|span| ProjectExportSpec { span, stems: true, ..float(RATE) })
        .collect();
    let took: Vec<Took> = specs.iter().map(|s| d.pass(&app, s, None)).collect();
    for spec in &specs {
        assert_eq!(d.build(&app, spec, None).1.thaw, Thaw::default(), "{:?}", spec.span);
    }
    // A freeze of the other track, whatever the song's own range.
    assert_eq!(d.build(&app, &both_stems(RATE)[0], Some(1)).1.thaw, Thaw::default());
    d.strip(0);
    let app = d.opened();
    for (spec, got) in specs.iter().zip(&took) {
        alike("the file", got, &d.pass(&app, spec, None));
    }
    assert_eq!(Thaw::read(&app, PART), Thaw::default(), "a track with nothing that rings was played live");
}

/// **A frozen drum track plays its file**, in an export and on the desk: the
/// same as the track with its kit taken off it, and so with a keyboard or an FM
/// voice beside the kit, which rest with the track. Red with `lane_kit_alone`
/// asked of a frozen lane as of any other: a kit alone is a lane that stops
/// before its clips, and the track was silent.
#[test]
fn a_frozen_kit_plays_its_file() {
    for beside in [None, Some(BUILTIN_PATH), Some(KEYS_PATH)] {
        let mut d = a_kit();
        if let Some(voice) = beside {
            bay(&mut d.corpus.settings, 0, 2, voice);
        }
        let app = d.frozen(&[0]);
        let spec = ProjectExportSpec { stems: true, ..float(RATE) };
        let (got, heard) = (d.pass(&app, &spec, None), Window::new(&d, &app).play(1.0));
        d.strip(0);
        let app = d.opened();
        let (want, bare) = (d.pass(&app, &spec, None), Window::new(&d, &app).play(1.0));
        assert!(want.files[1].1[0].iter().any(|s| s.abs() > 0.1), "fixture: the file is silent");
        alike(&format!("a kit and {beside:?}"), &got, &want);
        assert!(heard.iter().zip(&bare).all(|(a, b)| a.to_bits() == b.to_bits()), "{beside:?}: the desk plays something else");
    }
}

/// What can keep a frozen track from being live, and how the receipt puts it.
type Lack = (&'static str, fn() -> Desk, fn(&mut Desk), &'static str);

const LACKS: [Lack; 7] = [
    ("a plugin that is not there", reverbed, |d| {
        let sb = SeatBay::new(row(&d.corpus.settings, 0), Rack::Chain(0), 2);
        d.corpus.settings.plugins.insert(sb, "/nowhere/Gone.vst3".to_owned());
    }, "a plugin on it would not load (Gone"),
    ("a clip's file", reverbed, |d| gone(d, "n0.wav"), "a clip's file could not be read (n0"),
    ("a pad's file", a_kit, |d| gone(d, "snare.wav"), "a pad's sample could not be read (snare"),
    ("a sample", || {
        let spec = crate::builtin_fx::spec_for(SAMPLER_PATH).expect("the sampler");
        let extra = vec![("sample_path".to_owned(), "media/tone.wav".to_owned())];
        let mut d = an_instrument("lack-sample", SAMPLER_PATH);
        d.corpus.live.push((0, 0, SAMPLER_PATH, crate::builtin_fx::state_text(spec, &spec.defaults(), &extra).into_bytes()));
        d.convolver_at(0, 1, &hall(3.0, 3.0));
        d
    }, |d| gone(d, "tone.wav"), "a sampler's sample could not be read (tone"),
    ("an impulse", reverbed, |d| {
        std::fs::remove_file(d.dir.join("ir-0-0.wav")).expect("the impulse");
    }, "its impulse response"),
    ("outboard gear", reverbed, |d| {
        d.seated(0, 2, HWINSERT_PATH, dialled(HWINSERT_PATH, &[]));
    }, "its Tangent Insert plays through outboard gear"),
    ("a cartridge", || {
        let mut d = an_instrument("lack-cart", BUILTIN_PATH);
        d.convolver_at(0, 1, &hall(3.0, 3.0));
        d
    }, |d| d.corpus.settings.rows[0].dx7.cart = "/nowhere/bank.syx".to_owned(), "its cartridge could not be read (bank"),
];

fn reverbed() -> Desk {
    let mut d = two("lack", 3);
    d.convolver_at(0, 0, &hall(4.0, 4.0));
    d
}

/// A file of the media that is not there when the desk is next opened.
fn gone(d: &mut Desk, file: &str) {
    std::fs::write(d.dir.join("gone"), file).expect("a note of it");
}

/// The desk opened, less the file [`gone`] took from it.
fn lacking(d: &mut Desk) -> TangentApp {
    let app = d.opened();
    if let Ok(file) = std::fs::read_to_string(d.dir.join("gone")) {
        std::fs::remove_file(d.dir.join("media").join(file)).expect("a file of the desk");
    }
    app
}

/// **A track that cannot be live plays its file, whole, and the receipt says
/// which and why**; the one beside it is live all the same. Never refused, and
/// nothing in it silent.
///
/// The frozen track that lacks something is held against itself with its racks
/// emptied, which can only play its file. Red with any one of the reasons not
/// asked: the track came out without its plugin, its clip, its pad. Of the whole
/// song nothing is said, whose file has it all: red with the bays of a track
/// that plays its file asked for what they lack.
#[test]
fn a_frozen_track_that_cannot_be_live_plays_its_file_and_says_so() {
    for (what, make, lose, why) in LACKS {
        // A second frozen track, with nothing wrong with it.
        let beside = |d: &mut Desk| {
            d.convolver_at(1, 0, &hall(3.0, 3.0));
            d.clip(1, "n4.wav", 5.0, 0.5);
        };
        let spec = &both_stems(RATE)[0];
        let mut d = make();
        beside(&mut d);
        let app = d.frozen(&[0, 1]);
        assert_eq!(Thaw::read(&app, PART).live().len(), 2, "fixture: {what}");
        lose(&mut d);
        let app = lacking(&mut d);
        assert_eq!(hw_refusal_for(&app, None), None, "{what}: the export was refused");
        let (_, said) = d.build(&app, spec, None);
        assert_eq!((said.refused, said.unread), (vec![], vec![]), "{what}: said to be missing from a file that has it");
        assert_eq!(said.thaw.live().iter().copied().collect::<Vec<_>>(), [app.track_ids()[1]], "{what}");
        let word = pass_word(&app, spec, &said.thaw, &[], &[]).unwrap_or_else(|| panic!("{what}: nothing said"));
        let opens = format!("{} is frozen and could not be played live, because ", app.channel_display_name(0));
        assert!(word.starts_with(&opens) && word.contains(why), "{what}: {word}");
        assert!(word.ends_with("so its own reverb and echo stop at the end of the range."), "{what}: {word}");
        assert!(!word.contains(app.channel_display_name(1)), "{what}: {word}");
        let whole = d.build(&app, &ProjectExportSpec { stems: true, ..float(RATE) }, None).1;
        assert_eq!((whole.refused, whole.unread, whole.thaw), (vec![], vec![], Thaw::default()), "{what}: of the whole song");
        let got = d.pass(&app, spec, None);
        d.strip(0);
        let app = d.opened();
        alike(what, &got, &d.pass(&app, spec, None));
    }
}

/// **What is lost to two tracks is said for each**: a file both cut their clips
/// from is missing from the one that is not frozen, and the other plays its
/// file. A plugin nobody hears, bypassed, keeps no track from being live. Red
/// with a file asked about once a pass, whichever track came to it first, and
/// red with the bypassed plugin counted.
#[test]
fn a_file_two_tracks_play_is_asked_about_for_each() {
    // Its clip comes after the other's in the song, and before it.
    for (frozen, file) in [(1usize, "n0.wav"), (0, "n4.wav")] {
        let mut d = reverbed();
        d.convolver_at(1, 0, &hall(3.0, 3.0));
        d.clip(0, "n4.wav", 0.0, 0.5);
        d.clip(1, file, 0.0, 0.5);
        d.clip(1, "n4.wav", 5.0, 0.5);
        drop(d.frozen(&[frozen]));
        gone(&mut d, file);
        let app = lacking(&mut d);
        let (_, said) = d.build(&app, &both_stems(RATE)[0], None);
        assert!(!said.thaw.any(), "track {frozen} was played live without its clip");
        assert_eq!(said.unread.len(), 1, "{:?}", said.unread);
    }

    let mut d = reverbed();
    let sb = SeatBay::new(row(&d.corpus.settings, 0), Rack::Chain(0), 2);
    d.corpus.settings.bypass.insert(sb);
    drop(d.frozen(&[0]));
    d.corpus.settings.plugins.insert(sb, "/nowhere/Gone.vst3".to_owned());
    d.corpus.settings.bypass.insert(sb);
    let app = d.opened();
    let (_, said) = d.build(&app, &both_stems(RATE)[0], None);
    assert!(said.thaw.any() && said.refused.is_empty(), "{:?}", said.refused);
}

/// **Of a frozen track that is in none of the export's files nothing is said**:
/// a mix of selected tracks that leaves it out, or stems of others. A stem that
/// carries it, a bus's or that of a track it plays into, is spoken of like the
/// track itself. Red with every track held said, whichever files were asked for.
#[test]
fn a_track_that_is_in_no_file_is_not_spoken_of() {
    let mut d = reverbed();
    d.corpus.settings.rows[2].name = "Bus".to_owned();
    kind(&mut d.corpus.settings, &[2], ChannelKind::Bus);
    drop(d.frozen(&[0]));
    bay(&mut d.corpus.settings, 0, 2, "/nowhere/Gone.vst3");
    let mut said = |of: &[usize], master: bool| {
        let app = d.opened();
        let ids = app.track_ids();
        let spec = ProjectExportSpec { master, tracks: Some(of.iter().map(|r| ids[*r]).collect()), ..both_stems(RATE)[0].clone() };
        let (_, said) = d.build(&app, &spec, None);
        assert!(!said.thaw.any(), "fixture: played live without its plugin");
        pass_word(&app, &spec, &said.thaw, &said.refused, &said.unread)
    };
    assert_eq!(said(&[1], true), None, "a mix without it");
    assert_eq!(said(&[1, 2], true), None, "a mix without it, and a bus");
    assert_eq!(said(&[1], false), None, "the stem of another track");
    for (of, master) in [(&[0usize, 1][..], true), (&[0], false), (&[2], false)] {
        let word = said(of, master).unwrap_or_else(|| panic!("{of:?}: nothing said of what is in it"));
        assert!(word.starts_with("Lead is frozen and could not be played live"), "{word}");
    }
    let (from, into) = (row(&d.corpus.settings, 0), row(&d.corpus.settings, 1));
    d.corpus.settings.routes.add(Route::new(from, Target::Node(into)));
    let app = d.opened();
    let spec = ProjectExportSpec { master: false, tracks: Some([app.track_ids()[1]].into()), ..both_stems(RATE)[0].clone() };
    let (_, held) = d.build(&app, &spec, None);
    assert!(pass_word(&app, &spec, &held.thaw, &[], &[]).is_some(), "the track it plays into");
}

/// **A frozen track's outboard gear holds up no export**: its file plays, so
/// the song is not made to run in real time, and is refused by neither road.
/// Its own freeze still is. Red with the bays of a frozen track counted.
#[test]
fn a_frozen_track_with_a_tangent_insert_does_not_refuse_the_export() {
    let mut d = reverbed();
    drop(d.frozen(&[0]));
    bay(&mut d.corpus.settings, 0, 2, HWINSERT_PATH);
    let app = d.opened();
    assert!(hw_inserts_in_circuit(&app, None).is_empty());
    assert!(hw_refusal_for(&app, None).is_none() && hw_refusal_for(&app, Some(0)).is_some());
    drop(d.build(&app, &ProjectExportSpec { stems: true, ..float(RATE) }, None));
    d.corpus.settings.rows[0].frozen = None;
    let app = d.opened();
    assert!(hw_refusal_for(&app, None).is_some(), "an unfrozen one no longer refuses it");
}

/// The desk as the window drives it: one engine, its bridge, the clips placed
/// as `reload_clips` places them, and the frame's push. The window itself takes
/// a screen to build; its own wiring is held by
/// `desktop::tests::the_window_plays_a_frozen_track_live_for_its_pass_alone`.
struct Window {
    e: Engine,
    b: Bridge,
    /// The transport's generation.
    gen: u64,
}

/// A pass the window has begun.
struct Running {
    thaw: Thaw,
    files: PassFiles,
    names: Vec<String>,
    end: u64,
}

impl Window {
    fn new(d: &Desk, app: &TangentApp) -> Self {
        let mut w = Self::just_opened(d, app);
        w.callbacks(8);
        w
    }

    /// Before its first callback.
    fn just_opened(d: &Desk, app: &TangentApp) -> Self {
        let (e, b) = d.live(app);
        let mut w = Self { e, b, gen: 1 };
        w.furnish(app);
        w
    }

    /// What the live engine is handed besides its racks.
    fn furnish(&mut self, app: &TangentApp) {
        for row in (0..app.desk_extent()).filter(|r| app.row_holds(*r, BUILTIN_PATH)) {
            self.e.set_builtin_voice(self.b.lane(row).expect("its lane").slot, dx7_voice(app, row));
        }
        for (row, lane) in self.b.lanes_holding(app, DRUMPAD_PATH) {
            let mut kit = PadKit::default();
            for (pad, path) in app.drumpad_paths_of(row).iter().enumerate() {
                let Some(path) = path else { continue };
                kit.pads[pad] = Some(Arc::new(tangent_record::decode::decode(path, RATE).expect("a pad")));
            }
            self.e.attach(lane.slot, lane.gen, LanePart::Kit(Box::new(kit))).expect("room");
        }
        self.lay(app);
    }

    /// `DesktopApp::reload_clips`, as far as the engine hears it.
    fn lay(&mut self, app: &TangentApp) {
        let doc = app.clip_doc().expect("the clips' document");
        let (placed, midi, unread) =
            export_clip_placement(app.arrangement(), &self.b.frozen_lanes(app), RATE, &Default::default(), |rel| {
                Arrangement::resolve(&doc, rel)
            });
        assert!(unread.is_empty(), "{unread:?}");
        self.e.set_clips_slotted(self.b.slot_clips(placed));
        self.e.set_midi_slotted(self.b.slot_midi(midi));
        self.b.clips_laid();
    }

    /// One frame: the push, and the clips a pass that began or ended owes. First
    /// what the last one ended with, a list its ring had no room for sent again.
    fn frame(&mut self, app: &TangentApp, pass: Option<&Thaw>) {
        self.e.retire_tick();
        self.b.set_thaw(standing(pass, Some(&self.e)));
        let synced = self.b.sync(app, &mut self.e);
        for (row, slot) in synced.made_dx7 {
            self.e.set_builtin_voice(slot, dx7_voice(app, row));
        }
        if self.b.owes_clips() {
            self.lay(app);
        }
    }

    fn callbacks(&mut self, n: usize) -> Vec<f32> {
        let mut heard = Vec::new();
        for _ in 0..n {
            let mut out = vec![0.0f32; 512 * 2];
            self.e.render_offline(&mut out);
            heard.extend(out);
        }
        heard
    }

    /// `s` seconds of the song from its top.
    fn play(&mut self, s: f64) -> Vec<f32> {
        self.gen += 1;
        self.e.land_gains_at(self.gen);
        self.e.set_transport(self.gen, 0);
        self.e.set_rolling(true);
        self.callbacks((s * FS) as usize / 512)
    }

    fn stop(&mut self) {
        self.e.set_rolling(false);
        self.callbacks(8);
    }

    /// `DesktopApp::start_bounce`, from its rule to the first frame that rolls.
    fn press(&mut self, app: &TangentApp, span: Option<(f64, f64)>, dir: &Path) -> Running {
        let spec = &ProjectExportSpec { span, stems: true, ..float(RATE) };
        let mut thaw = Thaw::read(app, spec.span);
        thaw.hold_what_the_desk_lacks(app, &self.e, &self.b, &HashMap::new());
        if thaw.any() {
            for (row, slot) in wake(app, &mut self.b, &mut self.e, thaw).made_dx7 {
                self.e.set_builtin_voice(slot, dx7_voice(app, row));
            }
            assert!(self.b.owes_clips(), "the woken track's clips are not owed");
            self.lay(app);
        }
        let plan = PassPlan::read(app, &self.e, &self.b, spec.span, 1.0);
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join(spec.stems_folder())).expect("the export's folders");
        let wav_spec = crate::desktop::export_wav_spec(spec, RATE);
        let bext = tangent_record::wav::Bext::new(tangent_record::wav::Wallclock::from_unix(0, 0), wav_spec);
        let mut names = vec!["mix.wav".to_owned()];
        let create = |name: &str| {
            let path = dir.join(name);
            (path.clone(), tangent_record::wav::WavWriter::create(&path, wav_spec, &bext).expect("a file"))
        };
        let mut stems = Vec::new();
        for (row, file) in stem_files(app, spec) {
            names.push(format!("{}/{file}", spec.stems_folder()));
            let (path, writer) = create(names.last().expect("named"));
            stems.push(StemWriter { lane: self.b.lane(row).expect("its lane").slot.0 as usize, path, writer, loud: false });
        }
        let slots: Vec<Slot> = stems.iter().map(|s| Slot(s.lane as u32)).collect();
        let watch = plan.watch(PassFiles::count(true, stems.len()));
        let end = watch.end();
        let files = PassFiles::new(Some(create("mix.wav")), stems, false, watch).with_limit(self.b.thaw().too_much(app));
        self.e.park_tape_motor();
        self.e.set_live_play(false);
        plan.arm(&self.e);
        self.gen += 1;
        self.e.land_gains_at(self.gen);
        crate::pass::arm_live(&self.e, &slots, &[], false, self.gen);
        let thaw = self.b.thaw().clone();
        self.frame(app, Some(&thaw));
        self.e.set_transport(self.gen, plan.first);
        self.e.set_rolling(true);
        Running { thaw, files, names, end }
    }

    /// `s` seconds of the pass, or all of it, the window emptying the tap.
    fn run(&mut self, app: &TangentApp, pass: &mut Running, s: f64) {
        for _ in 0..(s * FS) as usize / (4 * 512) {
            if pass.files.done() {
                return;
            }
            self.callbacks(4);
            self.frame(app, Some(&pass.thaw));
            pass.files.take_tap(&mut self.e);
        }
    }

    /// The pass is over: the song stands still, and the next frame's push has
    /// no pass to ask.
    fn over(&mut self, app: &TangentApp, pass: Running, dir: &Path) -> Option<Took> {
        self.e.set_rolling(false);
        crate::pass::end_live(&self.e);
        self.frame(app, None);
        let (names, end, over) = (pass.names, pass.end, pass.files.over());
        let (master, stems) = pass.files.into_files();
        let writers = master.into_iter().chain(stems.into_iter().map(|s| (s.path, s.writer)));
        for (_, w) in writers {
            w.finish().expect("closed");
        }
        let files = names.into_iter().map(|n| (n.clone(), read(&dir.join(&n)))).collect();
        Some(Took { files, over: over?, end })
    }
}

/// What a realtime pass of these desks is tried on: an audio track, both
/// keyboards, an amp with its pedals and a kit, each ringing in its own racks.
fn live_desks() -> [(&'static str, fn() -> Desk); 6] {
    [
        ("audio", || {
            let mut d = two("rt-audio", 2);
            d.convolver_at(0, 0, &hall(3.0, 3.0));
            d
        }),
        ("plate", || {
            let mut d = two("rt-plate", 2);
            d.seated(0, 0, PLATE_PATH, dialled(PLATE_PATH, &[]));
            d
        }),
        ("keys", || {
            let mut d = an_instrument("rt-keys", KEYS_PATH);
            d.convolver_at(0, 1, &hall(3.0, 3.0));
            d
        }),
        ("dx7", || {
            let mut d = an_instrument("rt-dx7", BUILTIN_PATH);
            d.convolver_at(0, 1, &hall(3.0, 3.0));
            d
        }),
        ("amp", || {
            let mut d = two("rt-amp", 2);
            d.unit(0, AMP_PATH, dialled(AMP_PATH, &[]));
            let ir = d.reverb("pedal.wav", &hall(3.0, 3.0));
            d.in_rack(0, Rack::Pedal(2), 0, IR_PATH, ir);
            d
        }),
        ("kit", a_kit),
    ]
}

/// **A realtime pass plays the frozen track live from its first frame, and the
/// desk has its file again after it**: the files are the ones with the track
/// unfrozen by hand, twice over, and what plays next is the frozen desk to the
/// bit.
///
/// The desk was playing the track live and was stopped and frozen in the middle
/// of its ring, so its racks are full of it. Red with `Engine::hush_lane` never
/// sent, from the first sample: the pass opens on what rang when the track was
/// frozen. Red with the keyboard kept and not replaced by it, and red with the
/// pads' racks left as they were.
#[test]
fn a_realtime_pass_plays_a_frozen_track_live_and_puts_it_back() {
    for (what, make) in live_desks() {
        let mut d = make();
        let hand = d.opened();
        let out = d.dir.join("rt");
        let want = {
            // Pressed at once: a plate's own slow sweep turns whether anything
            // is heard or not, from the block it was loaded or emptied in.
            let mut w = Window::just_opened(&d, &hand);
            let mut pass = w.press(&hand, PART, &out);
            w.run(&hand, &mut pass, 60.0);
            w.over(&hand, pass, &out).expect("a pass that never ended")
        };
        assert!(want.over.tail_s > 1.5, "fixture: {what}: {:?}", want.over);
        let app = d.frozen(&[0]);
        let after = Window::new(&d, &app).play(2.0);
        let mut w = Window::new(&d, &hand);
        w.play(1.0);
        w.stop();
        w.frame(&app, None);
        w.lay(&app);
        w.callbacks(4);
        for round in ["the first", "the second"] {
            let mut pass = w.press(&app, PART, &out);
            assert!(pass.thaw.any(), "{what}: {round} pass plays the file");
            w.run(&app, &mut pass, 60.0);
            assert_eq!(pass.files.failed(), None);
            let got = w.over(&app, pass, &out).expect("a pass that never ended");
            alike(&format!("{what}, {round}"), &got, &want);
            assert!(!w.b.thaw().any() && app.lane_frozen(0).is_some(), "{what}: the track is still live after {round} pass");
        }
        let heard = w.play(2.0);
        let off = heard.iter().zip(&after).position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(off, None, "{what}: the desk does not play the frozen file after the pass");
    }
}

/// **The wait after the END counts a woken track's own delay from the press**,
/// a block before the callback has it in the desk's figure. Red with
/// `tail_desk::desk_gap_s` going by that figure alone.
#[test]
fn a_woken_tracks_own_delay_is_part_of_the_wait() {
    let mut d = two("wait", 2);
    d.convolver_at(0, 0, &hall(1.0, 1.0));
    let hand = d.opened();
    let gap = |w: &Window, app: &TangentApp| crate::tail_desk::desk_gap_s(app, &w.e, &w.b);
    let by_hand = gap(&Window::new(&d, &hand), &hand);
    let app = d.frozen(&[0]);
    let mut w = Window::new(&d, &app);
    assert_eq!(w.e.latency_frames().1, 0, "fixture: something else on the desk is late");
    drop(wake(&app, &mut w.b, &mut w.e, Thaw::read(&app, PART)));
    assert!(gap(&w, &app) >= by_hand, "{} s, where the track by hand has {by_hand}", gap(&w, &app));
}

/// **Export pressed while the song plays opens on nothing of what was playing**:
/// the frozen track's file was on its way through the lines that align the desk,
/// and the track's own racks take its place. The same files as from a desk that
/// stood still.
#[test]
fn a_realtime_pass_pressed_while_the_song_plays_opens_clean() {
    let mut d = live_desks()[0].1();
    let app = d.frozen(&[0]);
    let out = d.dir.join("rt");
    let take = |playing: bool| {
        let mut w = Window::new(&d, &app);
        if playing {
            w.play(1.0);
        }
        let mut pass = w.press(&app, PART, &out);
        w.run(&app, &mut pass, 60.0);
        w.over(&app, pass, &out).expect("a pass that never ended")
    };
    let still = take(false);
    alike("pressed while it plays", &take(true), &still);
}

/// **The device's callback runs whenever it likes**, between a plan and what the
/// window tells the engine next too: an instrument frozen with its notes held,
/// and a song that was playing, leave nothing at the head of the export. The
/// same files as from a desk that has only just been opened.
///
/// Red with the fresh instruments sent behind the plan that wakes their lanes
/// (`Bridge::sync`): the keyboard played the notes it was frozen on into the
/// reverb that had just been emptied.
#[test]
fn a_callback_in_the_middle_of_the_waking_hears_nothing_of_before() {
    for (what, make) in live_desks() {
        let mut d = make();
        let hand = d.opened();
        let app = d.frozen(&[0]);
        let out = d.dir.join("rt");
        let take = |w: &mut Window| {
            w.b.blocks_between = 1;
            let mut pass = w.press(&app, PART, &out);
            assert!(pass.thaw.any(), "{what}: the pass plays the file");
            w.run(&app, &mut pass, 60.0);
            w.over(&app, pass, &out).expect("a pass that never ended")
        };
        let want = take(&mut Window::just_opened(&d, &app));
        let mut w = Window::new(&d, &hand);
        w.play(1.0);
        w.frame(&app, None);
        w.lay(&app);
        w.callbacks(4);
        alike(&format!("{what}, frozen as it played"), &take(&mut w), &want);
        w.play(1.0);
        alike(&format!("{what}, pressed as its file played"), &take(&mut w), &want);
    }
}

/// **An export begun the moment another was stopped opens clean**, on an engine
/// that had room for the plan which froze the track again and none for the word
/// to empty its racks. Red with that debt kept among the lanes that are live:
/// the second pass had nothing to wake, and opened on the tail of the first.
#[test]
fn an_export_begun_right_after_a_stopped_one_opens_clean() {
    let mut d = live_desks()[0].1();
    let app = d.frozen(&[0]);
    let out = d.dir.join("rt");
    let whole = |w: &mut Window| {
        let mut pass = w.press(&app, PART, &out);
        w.run(&app, &mut pass, 60.0);
        w.over(&app, pass, &out).expect("a pass that never ended")
    };
    let want = whole(&mut Window::new(&d, &app));
    let mut w = Window::new(&d, &app);
    let mut pass = w.press(&app, PART, &out);
    w.run(&app, &mut pass, 2.0);
    assert!(!pass.files.done(), "fixture: the pass is over before it is stopped");
    pass.files.stop();
    // Room for the plan alone.
    let beside = w.b.lane(1).expect("its lane");
    let room = (0..).take_while(|_| w.e.hush_lane(beside.slot, beside.gen).is_ok()).count();
    w.callbacks(1);
    for _ in 1..room {
        w.e.hush_lane(beside.slot, beside.gen).expect("room");
    }
    drop(w.over(&app, pass, &out));
    assert!(!w.b.thaw().any());
    w.callbacks(1);
    alike("right after", &whole(&mut w), &want);
}

/// **By every other way out the track is back on its file by the next frame**:
/// stopped in the part, stopped in its tail, a pass that lost audio, and an
/// engine that went with its device, with the pass still standing in the
/// window. Red with the pass's own word kept for as long as it stands
/// (`thaw::standing`): the new engine was woken for a pass it is not in.
///
/// Its racks hold nothing of the pass: unfrozen by hand after it, the desk is
/// silent until it plays. Red with them left as the pass left them
/// (`Bridge::sync`): the tail that was stopped rings on.
#[test]
fn every_way_out_of_a_pass_puts_the_frozen_track_back() {
    let mut d = live_desks()[0].1();
    let app = d.frozen(&[0]);
    let file = d.corpus.settings.rows[0].frozen.take();
    let by_hand = d.opened();
    d.corpus.settings.rows[0].frozen = file;
    let after = Window::new(&d, &app).play(1.0);
    let out = d.dir.join("rt");
    for way in ["stopped in the part", "stopped in the tail", "failed", "the engine went"] {
        let mut w = Window::new(&d, &app);
        let mut pass = w.press(&app, PART, &out);
        assert!(pass.thaw.any());
        w.run(&app, &mut pass, if way == "stopped in the part" { 0.5 } else { 2.0 });
        assert!(!pass.files.done(), "fixture: the pass is over before {way}");
        match way {
            "failed" => {
                // The window held up for longer than the tap can hold.
                w.e.set_whole_tail(Some(1.0e6));
                w.callbacks(40 * RATE as usize / 512);
                pass.files.take_tap(&mut w.e);
            }
            "the engine went" => {
                let (e, b) = d.live(&app);
                drop(b);
                w.e = e;
                w.b.engine_replaced();
                // The pass has not been told yet, and the push asks it.
                w.frame(&app, Some(&pass.thaw));
                assert!(!w.b.thaw().any(), "{way}: a new engine was woken for a pass it is not in");
            }
            _ => pass.files.stop(),
        }
        drop(w.over(&app, pass, &out));
        assert!(!w.b.thaw().any(), "{way}");
        if way == "the engine went" {
            continue;
        }
        let heard = w.play(1.0);
        let off = heard.iter().zip(&after).position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(off, None, "{way}: the desk does not play the frozen file after it");
        // At once: a lane that has rested for some seconds is emptied anyway.
        w.stop();
        w.frame(&by_hand, None);
        let left = w.callbacks(40).iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert_eq!(left, 0.0, "{way}: what the pass left in its racks rings on the desk");
    }
}

/// **A realtime pass that lost audio names the track it played live**, and the
/// way round it. Red with `PassFiles::with_limit` not said; with no frozen track
/// live the sentence is the old one.
#[test]
fn a_pass_the_computer_could_not_do_names_what_it_played_live() {
    let lost = |frozen: bool, outboard: bool| {
        let mut d = Desk::new("limit", 2);
        d.media.push(("long.wav".to_owned(), sound(40.0, noise(3))));
        d.clip(0, "n0.wav", 0.0, 1.0);
        d.clip(1, "long.wav", 0.0, 40.0);
        d.convolver_at(0, 0, &hall(38.0, 30.0));
        let app = if frozen { d.frozen(&[0]) } else { d.opened() };
        if outboard {
            bay(&mut d.corpus.settings, 1, 0, HWINSERT_PATH);
        }
        let app = if outboard { d.opened() } else { app };
        let mut w = Window::new(&d, &app);
        let mut pass = w.press(&app, Some((0.0, 35.0)), &d.dir.join("rt"));
        // Nobody empties the tap, which holds half a minute.
        w.callbacks((34.0 * FS) as usize / 512);
        pass.files.take_tap(&mut w.e);
        let said = pass.files.failed().expect("nothing was lost").to_owned();
        (said, app.channel_display_name(0).to_owned())
    };
    const OLD: &str = "the export could not keep up with the audio, and some of it is missing";
    assert_eq!(lost(false, false).0, OLD);
    let (said, name) = lost(true, false);
    let live = format!("{OLD}. {name} is frozen and was played live for this range");
    assert_eq!(said, format!("{live}; a full-speed export has no such limit."));
    // Outboard gear plays in real time alone, so there is no such way round.
    assert_eq!(lost(true, true).0, format!("{live}."));
}

/// **What the desk lacks at the press keeps the track on its file**: a bay with
/// nothing in it, a file of the live desk's that could not be read, a loop that
/// is down, a cartridge that is gone. And a desk that lacks nothing holds
/// nobody.
#[test]
fn a_realtime_pass_leaves_a_track_the_desk_cannot_play_on_its_file() {
    let held = |d: &Desk, app: &TangentApp, refused: &HashMap<PathBuf, String>| {
        let (e, b) = d.live(app);
        let mut thaw = Thaw::read(app, PART);
        assert!(thaw.any(), "fixture: nothing to hold");
        thaw.hold_what_the_desk_lacks(app, &e, &b, refused);
        thaw.word(app, &both_stems(RATE)[0])
    };
    for (what, make, lose, why) in LACKS {
        let mut d = make();
        drop(d.frozen(&[0]));
        let app = d.opened();
        assert_eq!(held(&d, &app, &HashMap::new()), None, "{what}: held with nothing missing");
        lose(&mut d);
        let missing = std::fs::read_to_string(d.dir.join("gone")).ok();
        let app = d.opened();
        // The live desk remembers what it could not read, by path.
        let refused: HashMap<PathBuf, String> =
            missing.iter().map(|f| (d.dir.join("media").join(f), "No such file".to_owned())).collect();
        let why = match what {
            "a plugin that is not there" => "a plugin on it is not loaded (Gone",
            "outboard gear" => "its Tangent Insert's loop is down",
            _ => why,
        };
        let word = held(&d, &app, &refused).unwrap_or_else(|| panic!("{what}: played live"));
        assert!(word.contains(why), "{what}: {word}");
        assert!(!word.contains(".)"), "{what}, a sentence inside the sentence: {word}");
    }
}

/// **What a track only keeps is not missing from it**: the plugins of a pad
/// whose kit has gone, and the pedals of an amp that has. Red by either road
/// with those bays asked for like the rest: the track played its file for the
/// want of a plugin nobody would have heard.
#[test]
fn a_plugin_a_track_only_keeps_holds_no_track_on_its_file() {
    for rack in [Rack::Pad(36), Rack::Pedal(2)] {
        let mut d = reverbed();
        drop(d.frozen(&[0]));
        let sb = SeatBay::new(row(&d.corpus.settings, 0), rack, 0);
        d.corpus.settings.plugins.insert(sb, "/nowhere/Gone.vst3".to_owned());
        let app = d.opened();
        let spec = &both_stems(RATE)[0];
        let (_, said) = d.build(&app, spec, None);
        let (e, b) = d.live(&app);
        let mut thaw = Thaw::read(&app, PART);
        thaw.hold_what_the_desk_lacks(&app, &e, &b, &HashMap::new());
        let speed = pass_word(&app, spec, &said.thaw, &said.refused, &said.unread);
        assert_eq!((speed, thaw.word(&app, spec)), (None, None), "{rack:?}: at full speed, and in real time");
        assert!(said.thaw.any() && thaw.any(), "{rack:?}");
        // With nothing else in its racks it has nothing that rings.
        d.strip(0);
        d.corpus.settings.plugins.insert(sb, "/nowhere/Gone.vst3".to_owned());
        assert_eq!(Thaw::read(&d.opened(), PART), Thaw::default(), "{rack:?}");
    }
}

/// **A plugin that did not get its settings back is named**, whatever its
/// format: the receipt has the engine's sentence and nothing beside it. A source
/// scan, because no maker's plugin is there to be asked. Red with one format's
/// bare word: "because the state header is malformed".
#[test]
fn every_format_names_the_plugin_that_lost_its_settings() {
    let src = include_str!("../../../instrument.rs");
    let src = &src[..src.find("\nmod tests {").expect("the engine's tests")];
    let restores: Vec<&str> = src.match_indices("inst.load_state(").map(|(at, _)| &src[at..at + 200]).collect();
    assert!(restores.len() >= 2, "the restores are gone");
    for restore in restores {
        assert!(restore.contains("'s saved settings were not restored: {e}\""), "{restore}");
    }
}

/// **A file only a track that plays its frozen file would have wanted is
/// missing from nothing** in a realtime pass, and is wanted again by one that
/// plays the track live; one another track plays too is always wanted. Red with
/// `thaw::idle_files` naming none.
#[test]
fn a_file_nobody_plays_is_not_missing_from_a_realtime_pass() {
    let mut d = reverbed();
    d.clip(0, "n0.wav", 0.0, 0.5);
    d.clip(0, "n4.wav", 1.0, 0.5);
    d.clip(1, "n4.wav", 0.0, 0.5);
    let app = d.frozen(&[0]);
    let (e, mut b) = d.live(&app);
    let idle = |b: &Bridge| {
        let files = crate::thaw::idle_files(&app, &e, b);
        ["n0.wav", "n4.wav"].map(|f| files.iter().any(|p| p.ends_with(f)))
    };
    assert_eq!(idle(&b), [true, false]);
    b.set_thaw(Thaw::read(&app, PART));
    assert!(b.thaw().any(), "fixture: the track is not played live");
    assert_eq!(idle(&b), [false, false]);
}
