//! **A plugin this computer does not have**, through the host's own roads: a
//! song names it in a bay where the last song had something playing, or where
//! nothing was. Its bay is empty and silent, its name and its settings stay in
//! the song whatever is saved while it is missing, and it is said by name
//! until it is not missing any more.

use super::*;
use crate::builtin_fx::ANALOG_PATH;

const GONE: &str = "/not/on/this/computer/Gone.vst3";
const LOST: &str = "/not/on/this/computer/Lost.vst3";
const BLOCK: usize = 512;

/// The reconcile's load of one bay, over `host`'s ledger and shelf.
fn seat(host: &mut Host, app: &mut TangentApp, e: &mut Engine, p: &Bridge, sb: SeatBay, want: Option<&str>) {
    seat_in(host, app, e, p, sb, want, true);
}

/// [`seat`], as part of a whole desk's (`restoring`) or of a pick.
fn seat_in(host: &mut Host, app: &mut TangentApp, e: &mut Engine, p: &Bridge, sb: SeatBay, want: Option<&str>, restoring: bool) {
    let road = BayRoad {
        app,
        bridge: p,
        engine: Some(&mut *e),
        ledger: &mut host.ledger,
        displaced: &mut host.displaced,
        shelf: &host.shelf,
        restoring,
        error: &mut host.error,
        missing: &mut host.missing,
    };
    DesktopApp::load_bay(road, p.engine_bay(sb).expect("a bay with a lane"), want.map(str::to_owned));
}

/// Four tracks: a vacant one, a tone, a held note, a drum track.
fn small_desk() -> Settings {
    let mut s = wide_desk();
    s.rows.truncate(4);
    s.rows[1].kind = Some(RowKind::Audio);
    s.rows[2].kind = Some(RowKind::Midi);
    s.rows[3].kind = Some(RowKind::Midi);
    let kit = bay_of(&s, 3, Rack::Chain(0), 0);
    s.plugins.insert(kit, DRUMPAD_PATH.to_owned());
    s
}

fn roll(e: &mut Engine, blocks: usize) -> Vec<f32> {
    let mut all = Vec::new();
    let mut out = vec![0.0f32; BLOCK * 2];
    for _ in 0..blocks {
        out.fill(0.0);
        e.render_offline(&mut out);
        all.extend_from_slice(&out);
    }
    all
}

/// The app's window, a few frames of it at a time.
struct Window(egui::Context);

impl Window {
    fn of(app: &mut TangentApp) -> Self {
        let ctx = egui::Context::default();
        app.install_fonts(&ctx);
        Self(ctx)
    }

    /// What is painted that says something did not load, and where, once
    /// `events` have been answered and a message on its way out has gone.
    fn said(&self, app: &mut TangentApp, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
        fn walk(shape: &egui::epaint::Shape, said: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::epaint::Shape::Text(t) => said.push((t.galley.text().to_owned(), t.visual_bounding_rect().center())),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, said)),
                _ => {}
            }
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1300.0, 900.0));
        let mut said = Vec::new();
        for events in events.into_iter().map(|e| vec![e]).chain((0..90).map(|_| Vec::new())) {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let out = self.0.run(raw, |ctx| app.frame(ctx));
            said.clear();
            out.shapes.iter().for_each(|c| walk(&c.shape, &mut said));
        }
        said.retain(|(text, _)| text.contains("did not load"));
        said
    }

    /// The message at `pos` clicked away.
    fn click(&self, app: &mut TangentApp, pos: egui::Pos2) -> Vec<(String, egui::Pos2)> {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // And the hand goes elsewhere: a message under it does not age.
        let away = egui::Event::PointerMoved(egui::pos2(650.0, 890.0));
        self.said(app, vec![egui::Event::PointerMoved(pos), button(true), button(false), away])
    }
}

/// **Whatever bay it is, a plugin that does not load leaves it empty**: a
/// track's first rack and its second, a pad, each strip, both of the master's
/// racks. The last song's unit is out of the engine, and the ledger goes on
/// naming the missing plugin, so it is not tried again every frame.
///
/// Revert check: without the unload in `load_bay`'s refusal the first bay
/// still holds the comp.
#[test]
fn a_plugin_that_does_not_load_leaves_its_bay_empty_whatever_the_bay() {
    const TAG: &str = "missing-everywhere";
    let dir = scratch(TAG);
    let s = small_desk();
    let track = |row, rack, bay| bay_of(&s, row, rack, bay);
    let bays = [
        track(1, Rack::Chain(0), 0),
        track(1, Rack::Chain(0), 2),
        track(1, Rack::Chain(1), 1),
        track(2, Rack::Chain(0), 0),
        track(3, Rack::Pad(36), 0),
        SeatBay::new(Node::Drums, Rack::Chain(0), 0),
        SeatBay::new(Node::Click, Rack::Chain(0), 0),
        SeatBay::new(Node::Fx, Rack::Chain(0), 0),
        SeatBay::new(Node::Master, Rack::Chain(0), 0),
        SeatBay::new(Node::Master, Rack::Chain(1), 2),
    ];
    let mut app = open(TAG, s.clone(), &Arrangement::default(), &dir);
    let mut host = Host::at(&dir);
    let (mut e, p) = live(&mut app, &mut host);
    for sb in bays {
        let at = p.engine_bay(sb).expect("a bay with a lane");
        seat(&mut host, &mut app, &mut e, &p, sb, Some(COMP_PATH));
        roll(&mut e, 2);
        assert!(e.insert_at(at.0, at.1).is_some(), "fixture: {sb} did not take the comp");
        seat(&mut host, &mut app, &mut e, &p, sb, Some(GONE));
        assert_eq!(
            e.insert_at(at.0, at.1).map(|l| l.bundle.clone()),
            None,
            "{sb}: the last song's unit is still seated under the missing plugin's name"
        );
        assert_eq!(host.ledger.get(&at).map(String::as_str), Some(GONE), "{sb}: the missing plugin is tried again every frame");
        roll(&mut e, 2);
    }
    cleanup(&dir, &[TAG]);
}

/// **And it is taken out the way a removal takes it out**, to the sample: an
/// effect on a track's first rack and its second and on both of the master's,
/// with a tone going through it, and an instrument holding a note, which then
/// makes nothing at all.
///
/// Revert check: without the unload the effect goes on cutting the tone and
/// the instrument goes on playing, so neither is what a removal leaves.
#[test]
fn a_plugin_that_does_not_load_takes_the_last_one_out_as_a_removal_does() {
    const TAG: &str = "missing-heard";
    let dir = scratch(TAG);
    wav(&dir.join("media").join("tone.wav"), 0.25, false);
    let desk = small_desk();
    let mut doc = Arrangement::default();
    doc.add_clip(audio(1, "tone.wav"));
    let mut played = Arrangement::default();
    played.add_clip(notes(2, 60));
    let track = |row, rack, bay| bay_of(&desk, row, rack, bay);
    let subjects = [
        (track(1, Rack::Chain(0), 0), TRIM_PATH, &doc),
        (track(1, Rack::Chain(1), 1), TRIM_PATH, &doc),
        (SeatBay::new(Node::Master, Rack::Chain(0), 0), TRIM_PATH, &doc),
        (SeatBay::new(Node::Master, Rack::Chain(1), 1), TRIM_PATH, &doc),
        (track(2, Rack::Chain(0), 0), ANALOG_PATH, &played),
    ];
    for (sb, unit, doc) in subjects {
        // `None` leaves the unit alone; otherwise the bay is loaded with what
        // is given, a removal or the plugin that is not there.
        let heard = |then: Option<Option<&str>>| {
            let mut s = desk.clone();
            s.plugins.insert(sb, unit.to_owned());
            let mut app = open(TAG, s, doc, &dir);
            let mut host = Host::at(&dir);
            if unit == TRIM_PATH {
                host.shelve(sb, TRIM_PATH, &state(TRIM_PATH, &[(0, 0.0)], &[]));
            }
            let (mut e, p) = live(&mut app, &mut host);
            e.set_transport(1, 0);
            e.set_rolling(true);
            let mut out = roll(&mut e, 12);
            if let Some(want) = then {
                seat(&mut host, &mut app, &mut e, &p, sb, want);
            }
            out.extend(roll(&mut e, 40));
            out
        };
        let (kept, removed, missing) = (heard(None), heard(Some(None)), heard(Some(Some(GONE))));
        assert!(kept.iter().any(|v| v.abs() > 1e-3), "fixture: {sb} is silent");
        assert!(kept != removed, "fixture: {sb}: taking the unit out changes nothing");
        assert!(missing != kept, "{sb}: the last song's unit plays on under the missing plugin's name");
        assert!(missing == removed, "{sb}: the unit is not taken out as a removal takes it out");
        if unit == ANALOG_PATH {
            let tail = &missing[missing.len() - 8 * BLOCK * 2..];
            assert!(tail.iter().all(|v| v.abs() < 1e-6), "the track of a missing instrument still sounds");
        }
    }
    cleanup(&dir, &[TAG]);
}

/// **A save leaves a missing plugin's settings alone**, on the shelf and in
/// the project's copy of it, however often: the comp the last song had there
/// is not written over them, neither while it is still seated (a refusal that
/// could not empty the bay, a bay the reconcile has not reached) nor once the
/// bay is empty. A bay the ledger marks to be built again keeps its file too,
/// even where the same unit plays there: it plays the last song's settings.
/// The unit beside them, seated as the desk wants it, is written as it plays.
///
/// Revert check: with `keep_states` asking whatever is seated, the missing
/// plugin's file is gone after the first save.
#[test]
fn a_missing_plugins_settings_stay_in_the_song_through_every_save() {
    const TAG: &str = "missing-kept";
    let dir = scratch(TAG);
    let mut s = small_desk();
    let (gone, again, here) =
        (bay_of(&s, 1, Rack::Chain(0), 0), bay_of(&s, 1, Rack::Chain(0), 1), bay_of(&s, 1, Rack::Chain(0), 2));
    s.plugins.insert(gone, GONE.to_owned());
    s.plugins.insert(again, COMP_PATH.to_owned());
    s.plugins.insert(here, EQ_PATH.to_owned());
    let mut app = open(TAG, s, &Arrangement::default(), &dir);
    let home = dir.join("song");
    std::fs::create_dir_all(&home).expect("the song's folder");
    let mut host = Host::at(&dir);
    let own = b"what the missing plugin was set to".to_vec();
    let songs = state(COMP_PATH, &[(0, 0.2)], &[]);
    host.shelve(gone, GONE, &own);
    host.shelve(again, COMP_PATH, &songs);

    let mut e = Engine::offline(RATE, Timebase::new()).expect("a live engine");
    let mut p = Bridge::new();
    p.sync(&app, &mut e);
    let at = |sb| p.engine_bay(sb).expect("a bay with a lane");
    let last = state(COMP_PATH, &[(0, 0.9)], &[]);
    for sb in [gone, again] {
        e.load_insert_at(at(sb).0, at(sb).1, Some(Path::new(COMP_PATH)), Some(last.as_slice())).expect("the last song's comp");
    }
    seat(&mut host, &mut app, &mut e, &p, here, Some(EQ_PATH));
    roll(&mut e, 2);
    host.ledger.insert(at(gone), GONE.to_owned());
    host.ledger.insert(at(again), "\u{1f}reload".to_owned());

    let save = |host: &Host, app: &TangentApp, e: &Engine, when: &str| {
        DesktopApp::keep_states(app, &p, e, &host.ledger, &host.shelf);
        assert!(crate::shelf::mirror_into_home(&host.shelf, &home), "fixture: the project's copy did not land");
        for dir in [&host.shelf, &home.join("state")] {
            assert_eq!(
                crate::shelf::read_state(dir, gone, GONE),
                Some(own.clone()),
                "{when}: the missing plugin's settings are gone from {}",
                dir.display()
            );
            assert_eq!(
                crate::shelf::read_state(dir, again, COMP_PATH),
                Some(songs.clone()),
                "{when}: the last song's settings went over this song's"
            );
            assert!(crate::shelf::read_state(dir, here, EQ_PATH).is_some(), "{when}: the EQ was not written");
        }
    };
    save(&host, &app, &e, "with the last song's comp still seated");
    seat(&mut host, &mut app, &mut e, &p, gone, Some(GONE));
    save(&host, &app, &e, "with the bay empty");
    save(&host, &app, &e, "at the second save");
    assert_eq!(app.plugin(gone), Some(GONE), "the song no longer names the missing plugin");
    cleanup(&dir, &[TAG]);
}

/// **What did not load is said for as long as it is missing, each plugin
/// once**: through every load of the batch that works, on the band's line and
/// in the one message a person sees, and not once the last of them has been
/// taken out. Clicked away it stays away, until somebody picks another plugin
/// that does not load.
///
/// Revert check: with the sentence wiped by a load that works, it is gone
/// after the first comp.
#[test]
fn every_plugin_that_did_not_load_is_named_once_until_it_is_not_missing() {
    const TAG: &str = "missing-said";
    let dir = scratch(TAG);
    let s = small_desk();
    let bay = |row, n| bay_of(&s, row, Rack::Chain(0), n);
    let mut app = open(TAG, s.clone(), &Arrangement::default(), &dir);
    let mut host = Host::at(&dir);
    let (mut e, p) = live(&mut app, &mut host);
    let window = Window::of(&mut app);
    let mut then = |app: &mut TangentApp, sb: SeatBay, want: Option<&str>, restoring: bool| {
        seat_in(&mut host, app, &mut e, &p, sb, want, restoring);
        roll(&mut e, 2);
        host.error.clone()
    };
    let one = then(&mut app, bay(1, 0), Some(GONE), true).expect("a missing plugin is not said");
    assert!(one.starts_with("Gone.vst3 did not load on "), "{one}");
    assert_eq!(then(&mut app, bay(1, 1), Some(COMP_PATH), true), Some(one), "a load that worked wiped it");
    then(&mut app, bay(1, 2), Some(LOST), true);
    then(&mut app, bay(2, 0), Some(GONE), true);
    let all = "Gone.vst3 and Lost.vst3 did not load";
    assert_eq!(then(&mut app, bay(2, 1), Some(EQ_PATH), true).as_deref(), Some(all));
    let said = window.said(&mut app, Vec::new());
    assert_eq!(said.iter().map(|(t, _)| t.replace('\n', " ")).collect::<Vec<_>>(), [all], "not one message, or not on screen");

    assert_eq!(window.click(&mut app, said[0].1), [], "a click does not put it away");
    then(&mut app, bay(2, 1), None, true);
    assert_eq!(window.said(&mut app, Vec::new()), [], "it came back by itself");
    then(&mut app, bay(2, 1), Some(LOST), false);
    assert_eq!(window.said(&mut app, Vec::new()).len(), 1, "a plugin just picked did not load and nothing says so");

    for sb in [bay(1, 2), bay(2, 1)] {
        then(&mut app, sb, None, false);
    }
    assert_eq!(then(&mut app, bay(2, 1), Some(EQ_PATH), false).as_deref(), Some("Gone.vst3 did not load"));
    then(&mut app, bay(2, 0), None, false);
    assert_eq!(then(&mut app, bay(1, 0), None, false), None, "nothing is missing and it still says so");
    assert_eq!(window.said(&mut app, Vec::new()), []);
    cleanup(&dir, &[TAG]);
}

/// **Every save asks by `keep_states`, and another song's missing plugins are
/// not this one's.** A source scan, because `DesktopApp` cannot be built in a
/// test.
#[test]
fn the_host_saves_and_changes_songs_by_the_roads_driven_here() {
    let whole = include_str!("desktop.rs");
    let src = &whole[..whole.find("\nmod tests {").expect("the tests module")];
    let body = |name: &str| {
        let at = src.find(name).unwrap_or_else(|| panic!("`{name}` is gone"));
        &src[at..at + src[at..].find("\n    }\n").expect("its end")]
    };
    let save = body("fn save_plugin_states(&mut self)");
    assert!(save.contains("Self::keep_states(") && !save.contains("write_state"), "a save writes by lines of its own");
    let change = body("fn force_insert_reload(&mut self)");
    assert!(change.contains("self.plugins_missing.clear();") && change.contains("say_missing("), "the last song's are still said");
}
