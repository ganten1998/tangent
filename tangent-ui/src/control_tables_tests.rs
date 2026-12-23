//! The tables against the panels: every control a surface shows, at the
//! smallest window and at a large one, on a desk with a send, a route, a
//! folder and a bus on it.

use super::super::tests::headless_with;
use super::*;
use crate::arrangement_panel::LaneId;
use crate::control_name::PadKnob;
use crate::desk_id::Rack;
use crate::desk_model::{RowKind, Send, TrackRow};
use crate::host::Caps;
use crate::settings::Settings;
use egui::{Pos2, Vec2};
use std::collections::BTreeSet;
use std::fmt::Debug;

const BASS: Node = Node::Track(TrackId(500));
const ROOM: Node = Node::Track(TrackId(503));

/// The smallest window the app allows, and one as large as a screen gets.
const WINDOWS: [Vec2; 2] = [crate::settings::MIN_WINDOW, Vec2::new(3840.0, 2160.0)];

/// Four tracks: a bass that sends to a room twice (before and after its
/// fader) and is routed to it and to the interface; a folder; a voice in it;
/// and the room, a bus.
fn a_desk() -> (egui::Context, TangentApp) {
    use crate::routing::{Route, Routes, Target};
    let mut s = Settings { show_welcome: false, show_recorder: true, ..Settings::default() };
    let row = |id: u32, kind: RowKind, name: &str| {
        let mut r = TrackRow::vacant(TrackId(id));
        r.kind = Some(kind);
        r.added = true;
        r.name = name.to_owned();
        r
    };
    s.rows = vec![
        row(500, RowKind::Midi, "Bass"),
        row(501, RowKind::Audio, "Group"),
        row(502, RowKind::Audio, "Voice"),
        row(503, RowKind::Bus, "Room"),
    ];
    s.rows[0].sends =
        vec![Send { to: ROOM, level: 0.5, pre: true }, Send { to: ROOM, level: 0.25, pre: false }];
    s.rows[1].folder = true;
    s.rows[2].in_folder = true;
    s.next_track_id = 504;
    // What the shipped tracks have in their bays goes with those tracks.
    s.plugins.clear();
    s.routes = Routes(vec![
        Route::new(BASS, Target::Node(ROOM)),
        Route::new(BASS, Target::Hardware { first: 2, stereo: true }),
    ]);
    let (ctx, mut app) = headless_with(Caps::DESKTOP, s);
    app.dialog = None;
    (ctx, app)
}

fn frames(ctx: &egui::Context, app: &mut TangentApp, size: Vec2) {
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.frame(ctx));
    }
}

fn words(list: &[(Rect, ControlName)]) -> BTreeSet<String> {
    list.iter().map(|(_, n)| n.to_string()).collect()
}

/// Every one of `want` is among what is shown.
fn has(list: &[(Rect, ControlName)], want: &[&str]) {
    let said = words(list);
    let missing: Vec<&&str> = want.iter().filter(|w| !said.contains(**w)).collect();
    assert!(missing.is_empty(), "{missing:?} not shown, of {said:?}");
}

/// **What is shown against what is there**: each target is either one of the
/// `quiet` ones, and has no name, or it is in the list under the name a press
/// in its middle has.
fn agrees<H: Copy + Debug>(
    what: &str,
    shown: &[(Rect, ControlName)],
    targets: Vec<(Rect, H)>,
    press: impl Fn(Pos2) -> Option<H>,
    name: impl Fn(H) -> Option<ControlName>,
    quiet: impl Fn(H) -> bool,
) {
    let mut faults = Vec::new();
    let mut loud = 0;
    for (r, hit) in targets {
        let said = name(hit);
        if quiet(hit) {
            if let Some(said) = said {
                faults.push(format!("{hit:?} is called {said}"));
            }
            continue;
        }
        loud += 1;
        let Some(said) = said else {
            faults.push(format!("{hit:?} has no name"));
            continue;
        };
        if said.to_string().parse().ok() != Some(said) {
            faults.push(format!("no file can say {said}"));
        }
        if !shown.contains(&(r, said)) {
            faults.push(format!("{said} at {r:?} is not shown"));
        }
        let pressed = press(r.center());
        if pressed.and_then(&name) != Some(said) {
            faults.push(format!("a press on {said} is {pressed:?}"));
        }
    }
    if shown.len() != loud {
        faults.push(format!("{} shown, of {loud} there", shown.len()));
    }
    assert!(faults.is_empty(), "{what}: {faults:#?}");
}

/// **The band, at the smallest window and at a large one**: every control it
/// has there is shown under its name, and the ones without a name are the
/// doors, the fields, the readings and the button that starts a take.
///
/// Revert check, performed: answer `None` for `SetFx` and the reverb knob
/// "has no name".
#[test]
fn the_band_shows_every_control_it_has() {
    use band::Hit as H;
    for size in WINDOWS {
        let (ctx, mut app) = a_desk();
        frames(&ctx, &mut app, size);
        let shown = app.controls_on_screen(&ctx, Shown::Band);
        let (rect, view) = (app.last_band, app.recorder_layout_view());
        assert!(rect.is_positive(), "{size:?}: no band");
        agrees(
            "the band",
            &shown,
            band::control_targets(rect, &view),
            |p| band::hit_test(rect, &view, p),
            on_band,
            |hit| {
                matches!(
                    hit,
                    H::Type(_)
                        | H::Capture
                        | H::ProjectMenu
                        | H::OpenSetup
                        | H::PickCamera
                        | H::DismissClip
                        | H::CycleLufs
                        | H::ChooseFolder
                        | H::RevealFolder
                        | H::ToggleOpenWhenDone
                        | H::CycleCountIn
                        | H::EditTimeSignature
                        | H::Export
                )
            },
        );
        let once: BTreeSet<_> = shown.iter().map(|(_, n)| *n).collect();
        assert_eq!(once.len(), shown.len(), "{size:?}: a control of the band is shown twice");
        if size == WINDOWS[1] {
            let want = [
                "do:play", "do:stop", "do:pause", "do:record", "do:tap", "band:tempo", "band:master", "band:pitch",
                "band:fx:reverb", "band:fx:delay", "band:fx:chorus", "band:fx:phaser", "band:fx:highpass",
                "band:fx:lowpass", "band:fx:gain", "band:fx:limiter",
            ];
            assert_eq!(words(&shown), want.map(str::to_owned).into_iter().collect());
        }
    }
}

/// **The button that starts a take has no name**, by the owner's rule that
/// nothing but the button starts one, and nothing shown lies on it.
///
/// Revert check, performed: name it Record, as the transport's is, and the
/// first line finds the name.
#[test]
fn the_take_button_is_never_shown() {
    let (ctx, mut app) = a_desk();
    frames(&ctx, &mut app, WINDOWS[1]);
    assert_eq!(on_band(band::Hit::Capture), None);
    let targets = band::control_targets(app.last_band, &app.recorder_layout_view());
    let (button, _) = targets.into_iter().find(|(_, h)| *h == band::Hit::Capture).expect("no take button");
    for (r, name) in app.controls_on_screen(&ctx, Shown::Band) {
        assert!(!r.contains(button.center()), "{name} is on the take button");
    }
}

/// **The desk, at the smallest window and at a large one**: every control of
/// every strip in view is shown under its name.
///
/// Revert check, performed: answer `None` for `Mono` and the master's switch
/// "has no name".
#[test]
fn the_desk_shows_every_control_it_has() {
    use desk::Hit as H;
    for size in WINDOWS {
        let (ctx, mut app) = a_desk();
        app.mixer_open = true;
        frames(&ctx, &mut app, size);
        let shown = app.controls_on_screen(&ctx, Shown::Desk);
        let rect = app.mixer_rect.expect("no desk");
        let view = app.mixer_view_in(rect);
        agrees(
            "the desk",
            &shown,
            desk::Layout::new(rect, &view).targets(),
            |p| desk::hit_test(rect, &view, p),
            |hit| app.on_desk(hit),
            |hit| {
                matches!(
                    hit,
                    H::Add(_)
                        // One of ours, and an empty one.
                        | H::Insert(..)
                        | H::Routing(_)
                        | H::SendAdd(_)
                        | H::SendMore(_)
                        | H::InputChip(_)
                        | H::MetFile
                        | H::Db(_)
                        | H::Name(_)
                        | H::Remove(_)
                        // The bass's send before its fader.
                        | H::SendLevel(Column::Track(0), 0)
                )
            },
        );
        if size == WINDOWS[1] {
            has(
                &shown,
                &[
                    "t500:pan", "t500:gain", "t500:send", "t500:mute", "t500:solo", "t500:arm", "t500:phase",
                    "t500:theory", "t500:send:t503", "t501:folder", "t501:gain", "t502:gain", "t503:gain",
                    "met:level", "band:master", "master:mono",
                ],
            );
        }
    }
}

/// **The arrangement, at the smallest window and at a large one**, with an
/// automation row open on the bass and one on the master.
///
/// Revert check, performed: answer `None` for `ToTheory` and the header's
/// switch "has no name".
#[test]
fn the_arrangement_shows_every_control_it_has() {
    use timeline::Hit as H;
    for size in WINDOWS {
        let (ctx, mut app) = a_desk();
        app.arrangement_open = true;
        app.arr_auto_open.insert((BASS, AutoParam::Pan));
        app.arr_auto_open.insert((Node::Master, AutoParam::Gain));
        frames(&ctx, &mut app, size);
        let shown = app.controls_on_screen(&ctx, Shown::Arrangement);
        let rect = app.arrangement_rect.expect("no arrangement");
        let view = app.arrange_view(&[]);
        agrees(
            "the arrangement",
            &shown,
            timeline::targets(rect, &view),
            |p| timeline::hit_test(rect, &view, p),
            |hit| app.on_timeline(hit),
            |hit| {
                matches!(
                    hit,
                    H::HdrNumber(_)
                        | H::HdrBay(..)
                        | H::BusBay(..)
                        | H::HdrRouting(_)
                        | H::HdrInput(_)
                        | H::HdrName(_)
                        | H::HdrAdd(_)
                        | H::HeaderGrip
                        | H::AutoMenu(_)
                        | H::AutoParamPick(..)
                        | H::AutoClose(..)
                        | H::AutoArm(..)
                        | H::AutoBypass(..)
                        | H::ToolTempoLane
                        | H::ToolGrid
                        | H::ToolNav
                )
            },
        );
        if size == WINDOWS[1] {
            has(
                &shown,
                &[
                    "do:metronome", "do:snap", "band:master", "t500:gain", "t500:pan", "t500:send", "t500:mute",
                    "t500:solo", "t500:arm", "t500:phase", "t500:theory", "t501:folder", "t502:gain", "t503:gain",
                ],
            );
            let pans = shown.iter().filter(|(_, n)| *n == ControlName::strip(BASS, StripControl::Pan)).count();
            assert_eq!(pans, 2, "the bass's pan is on its header and on its automation row");
        }
    }
}

/// **The metronome's panel**: each place it says it has is the one a press
/// there lands on, its tempo is the band's, and the surface under it shows
/// nothing while it takes the presses.
///
/// Revert check, performed: without the guard on `met_menu` the desk goes on
/// showing its strips under the panel.
#[test]
fn the_metronomes_panel_shows_the_tempo_and_covers_what_is_under_it() {
    for (desk_open, under) in [(true, Shown::Desk), (false, Shown::Arrangement)] {
        for size in WINDOWS {
            let (ctx, mut app) = a_desk();
            app.mixer_open = desk_open;
            app.arrangement_open = !desk_open;
            frames(&ctx, &mut app, size);
            assert!(!app.controls_on_screen(&ctx, under).is_empty());
            assert!(app.controls_on_screen(&ctx, Shown::Metronome).is_empty(), "a panel that is not up");

            app.met_menu = Some(());
            frames(&ctx, &mut app, size);
            assert!(app.controls_on_screen(&ctx, under).is_empty(), "{under:?} shows through the panel");
            let stage = app.met_stage().expect("no stage");
            let anchor = app.met_anchor(stage);
            let targets = band::met_targets(stage, anchor);
            assert_eq!(targets.len(), 18, "{targets:?}");
            for (r, hit) in &targets {
                let pressed = band::met_hit_test(stage, anchor, r.center());
                match (hit, pressed) {
                    (band::MetHit::Tempo(_), Some(band::MetHit::Tempo(at))) => assert!((at - 0.5).abs() < 0.01),
                    _ => assert_eq!(pressed, Some(*hit)),
                }
            }
            agrees(
                "the metronome",
                &app.controls_on_screen(&ctx, Shown::Metronome),
                targets,
                |p| band::met_hit_test(stage, anchor, p),
                on_metronome,
                |hit| !matches!(hit, band::MetHit::Tempo(_)),
            );
            assert_eq!(on_metronome(band::MetHit::Tempo(0.5)), on_band(band::Hit::SetTempo(120.0)));
        }
    }
}

/// **The pads show the three knobs of the chosen pad**, of the track whose
/// kit it is, on the canvas and in their own window, and none for a pad with
/// nothing on it or a track that is gone.
///
/// Revert check, performed: name the pad by its place on the page and none of
/// pad 36's three is shown.
#[test]
fn the_pads_show_the_chosen_pads_knobs() {
    use pads::Hit as H;
    for in_window in [false, true] {
        for size in WINDOWS {
            let (ctx, mut app) = a_desk();
            app.settings.drumpad_window = in_window;
            app.drumpad_kits.entry(TrackId(502)).or_default().pads[36].path = "/x/snare.wav".to_owned();
            app.set_drumpad_lane(2);
            app.drumpad_open = true;
            app.drumpad_sel = 36;
            app.media_entries =
                ["a.wav", "b.wav"].map(|n| pads::MediaEntry { name: n.to_owned(), dir: false }).into();
            frames(&ctx, &mut app, size);
            assert_eq!(app.drumpad_rect.is_none(), in_window);
            let rect = app.drumpad_rect.or(app.drumpad_window_rect).expect("no pads");
            let view = app.drumpad_view();
            let targets = pads::targets(rect, &view);
            for (r, hit) in &targets {
                assert_eq!(pads::hit_test(rect, &view, r.center()), Some(*hit), "{size:?}");
            }
            let shown = app.controls_on_screen(&ctx, Shown::Pads);
            agrees(
                "the pads",
                &shown,
                targets,
                |p| pads::hit_test(rect, &view, p),
                |hit| on_pads(TrackId(502), 36, hit),
                |hit| !matches!(hit, H::Knob(_)),
            );
            let want = ["t502:pad:36:gain", "t502:pad:36:pan", "t502:pad:36:tune"];
            assert_eq!(words(&shown), want.map(str::to_owned).into_iter().collect());

            app.drumpad_sel = 37;
            assert!(app.controls_on_screen(&ctx, Shown::Pads).is_empty(), "knobs for an empty pad");
            app.drumpad_sel = 36;
            app.drumpad_lane = Some(TrackId(999));
            assert!(app.controls_on_screen(&ctx, Shown::Pads).is_empty(), "knobs of a track that is gone");
            assert_eq!(on_pads(TrackId(502), 36, H::Pad(0)), None, "a pad is played, not assigned");
        }
    }
    assert_eq!(
        on_pads(TrackId(502), 36, H::Knob(PadKnob::Tune)),
        Some(ControlName::Pad { track: TrackId(502), pad: 36, knob: PadKnob::Tune })
    );
}

/// **One control, one name, wherever it is shown.** A header's controls are
/// its strip's; the master is one name on the band, on the desk and in the
/// arrangement; and the click's fader is the metronome's level.
///
/// Revert check, performed: build the header's volume as a plain
/// `ControlName::Strip` of the master and the bus row says "master:gain".
#[test]
fn one_control_has_one_name_wherever_it_is_shown() {
    use desk::Hit as D;
    use timeline::Hit as A;
    let (_ctx, app) = a_desk();
    let c = Column::Track(2);
    for (header, strip) in [
        (A::Gain(2), D::Fader(c)),
        (A::Pan(2), D::Pan(c)),
        (A::Send(2), D::Send(c)),
        (A::Mute(2), D::Mute(c)),
        (A::Solo(2), D::Solo(c)),
        (A::Arm(2), D::Arm(c)),
        (A::Phase(2), D::Phase(c)),
        (A::ToTheory(2), D::ToTheory(c)),
        (A::HdrCollapse(2), D::Folder(c)),
    ] {
        let name = app.on_timeline(header).unwrap_or_else(|| panic!("{header:?} has no name"));
        assert_eq!(app.on_desk(strip), Some(name), "{header:?} and {strip:?}");
        assert!(name.to_string().starts_with("t502:"), "{header:?} is called {name}");
    }
    let master = Some(ControlName::Master);
    assert_eq!(on_band(band::Hit::SetMaster(0.5)), master);
    assert_eq!(app.on_desk(D::Fader(Column::Master)), master);
    assert_eq!(app.on_timeline(A::BusGain(Column::Master)), master);
    assert_eq!(app.on_desk(D::Fader(Column::Click)), Some(ControlName::MetLevel));
}

/// **A name goes with its track**: carry the room to the first row and the
/// first strip is the room, by the name it had on the last. And a row with no
/// track on it, where the desk's plus stands, is nobody.
///
/// Revert check, performed: name a row by its number and the first strip is
/// "t0" before anything is carried.
#[test]
fn a_name_goes_with_its_track() {
    let (ctx, mut app) = a_desk();
    app.mixer_open = true;
    frames(&ctx, &mut app, WINDOWS[1]);
    let first = |app: &TangentApp| {
        let shown = app.controls_on_screen(&ctx, Shown::Desk);
        let faders = shown.into_iter().filter(|(_, n)| matches!(n, ControlName::Strip(_, StripControl::Gain)));
        faders.min_by(|a, b| a.0.left().total_cmp(&b.0.left())).map(|(_, n)| n)
    };
    let gain = |node| Some(ControlName::strip(node, StripControl::Gain));
    assert_eq!(first(&app), gain(BASS));
    app.settings.rows.swap(0, 3);
    app.desk_index_dirty();
    frames(&ctx, &mut app, WINDOWS[1]);
    assert_eq!(first(&app), gain(ROOM));

    let past = app.desk_extent();
    assert_eq!(app.on_desk(desk::Hit::Fader(Column::Track(past))), None);
    assert_eq!(app.on_timeline(timeline::Hit::Gain(past)), None);
    assert_eq!(app.on_timeline(timeline::Hit::AutoDial(LaneId::Row(past), 0)), None);
}

/// **An automation row's dial is the control its curve moves**, by that
/// control's own name: the strip's four, a send, and a plugin's parameter by
/// the bay that is stored. The master draws its second rack first, so its
/// stored bay 0 is not the first one on its strip.
///
/// Revert check, performed: read the stored bay as a drawn slot and the
/// master's two are each other's.
#[test]
fn an_automation_dial_is_the_control_its_curve_moves() {
    let (_ctx, mut app) = a_desk();
    let plugin = |bay, id| AutoParam::Plugin { bay, id };
    let to_room = AutoParam::SendTo { to: TrackId(503) };
    for p in [AutoParam::Gain, AutoParam::Pan, AutoParam::Send, AutoParam::Mute, plugin(1, 7), to_room] {
        app.arr_auto_open.insert((BASS, p));
    }
    app.arr_auto_open.insert((Node::Master, plugin(0, 3)));
    app.arr_auto_open.insert((Node::Master, plugin(3, 3)));
    let dials = |lane: LaneId| -> Vec<ControlName> {
        (0..).map_while(|k| app.on_timeline(timeline::Hit::AutoDial(lane, k))).collect()
    };
    let param = |node, chain, bay, id| ControlName::Param { bay: SeatBay::new(node, Rack::Chain(chain), bay), id };
    let strip = |c| ControlName::strip(BASS, c);
    assert_eq!(
        dials(LaneId::Row(0)),
        [
            strip(StripControl::Gain),
            strip(StripControl::Pan),
            strip(StripControl::Send),
            strip(StripControl::Mute),
            ControlName::Send { from: BASS, to: ROOM },
            param(BASS, 0, 1, 7),
        ]
    );
    assert_eq!(dials(LaneId::Master), [param(Node::Master, 0, 0, 3), param(Node::Master, 1, 0, 3)]);
}

/// **A send and a route are called by where they go.** Of two sends to one
/// bus the one after the fader has the name, the one before it only while it
/// is alone; and a route out by the interface has none, since a name joins
/// two strips.
///
/// Revert check, performed: name both sends and the first row has a name it
/// shares with the second.
#[test]
fn a_send_and_a_route_are_called_by_where_they_go() {
    use desk::Hit as H;
    let (_ctx, mut app) = a_desk();
    let bass = Column::Track(0);
    let to_room = Some(ControlName::Send { from: BASS, to: ROOM });
    assert_eq!(app.on_desk(H::SendLevel(bass, 0)), None);
    assert_eq!(app.on_desk(H::SendLevel(bass, 1)), to_room);
    assert_eq!(app.on_desk(H::SendLevel(bass, 2)), None);
    assert_eq!(app.on_desk(H::RouteGain(bass, 0)), Some(ControlName::Route { from: BASS, to: ROOM }));
    assert_eq!(app.on_desk(H::RouteGain(bass, 1)), None);
    assert_eq!(app.on_desk(H::RouteGain(bass, 2)), None);
    app.settings.rows[0].sends.truncate(1);
    app.desk_index_dirty();
    assert_eq!(app.on_desk(H::SendLevel(bass, 0)), to_room);
}

/// **An open window of an in-house unit shows its controls by the bay it is
/// in**, once somebody watches, and a window that is closed shows none. On
/// the amp, a pedal's footswitch is the bypass of the pedal's own bay.
///
/// Revert check, performed: call the footswitches the amp's bypass and the
/// two pedals are missing; leave out the question whether the window is open
/// and the closed one goes on answering.
#[test]
fn an_open_face_shows_its_controls_by_its_bay() {
    const COMP: &str = "@tangent-comp";
    let (ctx, mut app) = a_desk();
    let amp = app.strip_slot_bay(StripRef::Row(0), 0).expect("the bass's first bay");
    let pedal = |n| pedal_bay(BASS, n).expect("a pedal");
    app.set_plugin(amp, Some(crate::faces_amp::AMP_PATH));
    for n in 0..crate::recorder::AMP_PEDALS {
        app.set_plugin(pedal(n), matches!(n, 0 | 3).then_some(COMP));
    }
    let ids = crate::faces_amp::ID_CEILING;
    let worst = crate::face::fit::a_worst_case_face(crate::faces_amp::AMP_PATH, ids, crate::faces_amp::STEPPED, true);
    app.set_bay_face(amp, worst.face);
    app.dialog = Some(Dialog::InsertFace { bay: amp, live: Box::default() });
    let size = Vec2::new(1600.0, 1000.0);
    frames(&ctx, &mut app, size);
    assert!(app.controls_on_screen(&ctx, Shown::Face(amp)).is_empty(), "a list nobody watches");

    app.watch_controls(&ctx, true);
    frames(&ctx, &mut app, size);
    let shown = app.controls_on_screen(&ctx, Shown::Face(amp));
    let mut want: BTreeSet<ControlName> = (0..ids as u32).map(|id| ControlName::Param { bay: amp, id }).collect();
    want.extend([amp, pedal(0), pedal(3)].map(ControlName::Bypass));
    assert_eq!(shown.iter().map(|(_, n)| *n).collect::<BTreeSet<_>>(), want);
    assert_eq!(shown.len(), want.len());
    assert!(app.controls_on_screen(&ctx, Shown::Face(pedal(0))).is_empty(), "a window that never opened");
    assert!(app.controls_on_screen(&ctx, Shown::Keys).is_empty(), "the other instrument's window");

    app.dialog = None;
    assert!(app.controls_on_screen(&ctx, Shown::Face(amp)).is_empty(), "a window that is closed");
}

/// **The Keys window shows the eight knobs of the sound it is on**, by the
/// track it is open on.
///
/// Revert check, performed: with the knobs not reported by `keys_panel` the
/// list is empty.
#[test]
fn the_keys_window_shows_its_sounds_knobs() {
    let (ctx, mut app) = a_desk();
    app.watch_controls(&ctx, true);
    app.settings.rows[0].keys.patch = 6;
    app.open_keys_picker(0);
    frames(&ctx, &mut app, Vec2::new(1600.0, 1000.0));
    let knobs: Vec<ControlName> = app.controls_on_screen(&ctx, Shown::Keys).into_iter().map(|(_, n)| n).collect();
    let want: Vec<ControlName> =
        (0..crate::dialogs::KEYS_PARAMS as u8).map(|knob| ControlName::Keys { track: TrackId(500), sound: 6, knob }).collect();
    assert_eq!(knobs, want);
}

/// **Every control of every panel is decided by name** (contract): no table
/// has an arm that takes whatever is left, so a control added to a panel does
/// not compile until it is named here or said to have none.
///
/// Revert check, performed: fold the last arm of the Keys table into
/// `_ => None` and the line is found.
#[test]
fn no_table_has_an_arm_for_the_rest() {
    let source = include_str!("control_tables.rs");
    let from = source.find("── the tables ──").expect("the tables' heading");
    let to = source.find("── what a surface shows ──").expect("the heading after them");
    let tables = &source[from..to];
    assert_eq!(tables.matches("match hit {").count() + tables.matches("match what {").count(), 7, "a table went missing");
    for line in tables.lines().map(str::trim) {
        let arm = line.split("=>").next().unwrap_or("");
        let rest = line.contains("=>") && arm.split('|').any(|p| p.trim() == "_" || p.trim().starts_with("_ if"));
        assert!(!rest, "an arm for the rest: {line}");
    }
}
