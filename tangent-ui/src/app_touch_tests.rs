//! The hand on the transport row, in the app: a button lights where it would
//! take a press and nowhere else, a press is shown from its own frame to the
//! release, and nothing leaves one showing.
//!
//! Nothing here reaches a real home, on the terms `app_arrange_tests.rs`
//! states.

use super::*;
use egui::{Event, Modifiers, PointerButton, ViewportId, ViewportInfo};

const QUIET: Caps = Caps { persist_global_settings: false, ..Caps::DESKTOP };
const SCREEN: Vec2 = Vec2::new(1300.0, 900.0);

const ROW: [Hit; 8] = [
    Hit::TapTempo,
    Hit::Record,
    Hit::Play,
    Hit::Stop,
    Hit::Pause,
    Hit::Capture,
    Hit::ProjectMenu,
    Hit::OpenSetup,
];

/// The app in a window, with a clock and a hand of the test's own.
struct Bench {
    ctx: egui::Context,
    app: TangentApp,
    t: f64,
    focused: bool,
    windows: egui::ViewportIdMap<ViewportInfo>,
    /// What the last frame painted.
    painted: Vec<egui::epaint::ClippedShape>,
}

impl Bench {
    fn new(tag: &str) -> Self {
        let mut s = Settings { show_welcome: false, show_recorder: true, ..Settings::default() };
        s.plugins.clear();
        let ctx = egui::Context::default();
        let app = TangentApp::with_license(&ctx, s, QUIET, tiers::free(tag));
        let windows = std::iter::once((ViewportId::ROOT, ViewportInfo::default())).collect();
        let mut b = Self { ctx, app, t: 10.0, focused: true, windows, painted: Vec::new() };
        b.frame(vec![]);
        b.frame(vec![]);
        b.acted();
        b
    }

    fn input(&self, events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            time: Some(self.t),
            focused: self.focused,
            viewports: self.windows.clone(),
            events,
            ..Default::default()
        }
    }

    /// A frame, a sixtieth of a second after the last.
    fn frame(&mut self, events: Vec<Event>) {
        self.t += 1.0 / 60.0;
        let input = self.input(events);
        self.painted = self.ctx.run(input, |ctx| self.app.frame(ctx)).shapes;
    }

    /// The moulded paint the last frame put within ten points of `at`.
    fn paint_at(&self, at: Pos2) -> Vec<(Pos2, egui::Color32)> {
        let near = Rect::from_center_size(at, Vec2::splat(20.0));
        let meshes = self.painted.iter().filter_map(|c| match &c.shape {
            egui::Shape::Mesh(m) => Some(m),
            _ => None,
        });
        meshes.flat_map(|m| &m.vertices).filter(|v| near.contains(v.pos)).map(|v| (v.pos, v.color)).collect()
    }

    /// Frames until a tap's hold is well over.
    fn wait(&mut self) {
        for _ in 0..12 {
            self.frame(vec![]);
        }
    }

    /// The middle of `on`'s button.
    fn at(&self, on: Hit) -> Pos2 {
        let (band, view) = (self.app.last_band, self.app.recorder_layout_view());
        recorder_panel::a11y_nodes(band, &view)
            .iter()
            .map(|n| n.rect.center())
            .find(|c| recorder_panel::hit_test(band, &view, *c) == Some(on))
            .unwrap_or_else(|| panic!("{on:?} has no button"))
    }

    fn go(&mut self, to: Pos2) {
        self.frame(vec![Event::PointerMoved(to)]);
    }

    fn click(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
    }

    fn press(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos), Self::click(pos, PointerButton::Primary, true)]);
    }

    fn release(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos), Self::click(pos, PointerButton::Primary, false)]);
    }

    /// What the band was given to draw: the button, and whether it is down.
    fn shown(&self) -> Option<(Hit, bool)> {
        self.app.recorder_layout_view().touch.map(|t| (t.on, t.down))
    }

    /// Whether any of the row's buttons has done its work since this was last
    /// asked, and put back.
    fn acted(&mut self) -> bool {
        let asked = self.app.take_recorder_request().is_some();
        while self.app.take_recorder_request().is_some() {}
        let tapped = !std::mem::take(&mut self.app.tap_times).is_empty();
        let set_up = std::mem::take(&mut self.app.setup_open);
        let project = self.app.dialog.take_if(|d| matches!(d, Dialog::Project { .. })).is_some();
        asked || tapped || set_up || project
    }

    /// How many times this module asked for a frame in the last one. egui says
    /// so once the next has begun, so an empty one is begun.
    fn asks(&self) -> usize {
        let _ = self.ctx.run(self.input(vec![]), |_| {});
        self.ctx.repaint_causes().iter().filter(|c| c.file.ends_with("app_touch.rs")).count()
    }
}

/// **Every button of the row lights under the hand, goes down on the frame of
/// the press and does its work then.** Off the row nothing lights.
///
/// Proof it bites: `sense_row` called after the band is painted, and Tap is
/// painted down a frame late; the gear left out of `is_row_button`, and it
/// never lights.
#[test]
fn every_button_lights_and_goes_down_on_the_frame_it_acts() {
    for on in ROW {
        let mut b = Bench::new("row-lights");
        let at = b.at(on);
        assert_eq!(b.shown(), None, "{on:?}: lit with no hand on it");
        b.go(at);
        assert_eq!(b.shown(), Some((on, false)));
        assert!(!b.acted(), "{on:?}: acted before it was pressed");
        b.frame(vec![]);
        let over = b.paint_at(at);
        b.press(at);
        assert_eq!(b.shown(), Some((on, true)));
        // The folder and the gear open something over themselves.
        if !matches!(on, Hit::ProjectMenu | Hit::OpenSetup) {
            let first = b.paint_at(at);
            b.frame(vec![]);
            assert!(!first.is_empty() && first != over, "{on:?}: the frame of the press paints it up");
            assert!(first == b.paint_at(at), "{on:?}: the press is painted a frame late");
        }
        assert!(b.acted(), "{on:?}: went down and did nothing");
        b.release(at);
        b.wait();
        assert_eq!(b.shown(), Some((on, false)), "{on:?}: the hand is still on it");
        assert!(!b.acted(), "{on:?}: acted on the release");
        b.go(Pos2::new(at.x, b.app.last_band.bottom() + 60.0));
        assert_eq!(b.shown(), None, "{on:?}: the hand has gone");
    }
    // Not the knobs, the digits or the empty band.
    let mut b = Bench::new("row-only");
    let band = b.app.last_band;
    let mut others = 0;
    let mut x = band.left() + 2.0;
    while x < band.right() {
        let at = Pos2::new(x, band.center().y);
        let hit = recorder_panel::hit_test(band, &b.app.recorder_layout_view(), at);
        if !hit.is_some_and(|h| h.is_row_button()) {
            b.go(at);
            assert_eq!(b.shown(), None, "{hit:?} at {at:?} is not the row's");
            others += 1;
        }
        x += 23.0;
    }
    assert!(others > 20, "the band had only {others} other places on it");
}

/// **Where a button would not take the press, nothing lights**, hovered or
/// pressed: under a question, the drum pads, a menu, the input menu and the
/// band's own panels, under the cover over a long job, on a TAP a held tempo
/// refuses, and in a host with no transport.
///
/// Proof it bites: with the conditions out of `band_press`, `band_refuses` and
/// the hover, every one of these states is named.
#[test]
fn nothing_lights_where_a_press_would_not_be_taken() {
    type Setup = fn(&mut Bench);
    let refusals: [(&str, &[Hit], Setup); 10] = [
        ("a question", &ROW, |b| b.app.dialog = Some(Dialog::About { supporter: false })),
        ("the drum pads", &ROW, |b| {
            b.app.open_drumpad();
            b.app.drumpad_windowed = false;
            b.app.drumpad_pos = Some(b.app.last_band.min);
        }),
        ("a menu", &ROW, |b| {
            let ctx = b.ctx.clone();
            b.app.open_menu_at(&ctx, Pos2::new(20.0, 700.0));
        }),
        ("the input menu", &ROW, |b| b.app.open_input_menu(0)),
        ("the setup panel", &ROW, |b| b.app.setup_open = true),
        ("an effect's panel", &ROW, |b| b.app.fx_open = Some(recorder_panel::Fx::Reverb)),
        ("the pitch range", &ROW, |b| b.app.vari_open = true),
        ("the cover", &ROW, |b| b.app.set_splash_up(true)),
        ("a held tempo", &[Hit::TapTempo], |b| b.app.recorder.take_counting = true),
        ("no transport", &[Hit::Record, Hit::Play, Hit::Stop, Hit::Pause, Hit::Capture], |b| {
            b.app.caps.capture_devices = false;
        }),
    ];
    let mut bad = Vec::new();
    for (what, refused, set) in refusals {
        for on in ROW {
            let mut b = Bench::new("row-refused");
            let at = b.at(on);
            set(&mut b);
            b.frame(vec![]);
            b.go(at);
            let want = !refused.contains(&on);
            if b.shown() != want.then_some((on, false)) {
                bad.push(format!("{on:?} under {what}: {:?}", b.shown()));
            }
            if what == "the cover" {
                // The host takes the press before the app sees it.
                continue;
            }
            // What the state itself put there is not the button's doing.
            let panel = b.app.setup_open;
            b.acted();
            b.app.setup_open = panel;
            b.press(at);
            let panel = panel && b.app.setup_open;
            if b.shown() != want.then_some((on, true)) {
                bad.push(format!("{on:?} pressed under {what}: {:?}", b.shown()));
            }
            if (b.acted() && !panel) != want {
                bad.push(format!("{on:?} pressed under {what}: it acted ({})", !want));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// **Play and Pause answer the hand whatever the song is doing.** A press that
/// finds nothing left to do, Pause with the song stopped or Play while it
/// rolls, still lands on a button that is there and takes it, and one that lay
/// dead under the hand would look broken. The spec says so (16.1).
///
/// Proof it bites: have `row_button_at` turn Play down while the song rolls and
/// Pause while it does not, and all four states are named.
#[test]
fn play_and_pause_light_whatever_the_song_is_doing() {
    type Setup = fn(&mut recorder::RecorderState);
    let states: [(&str, Setup); 4] = [
        ("stopped", |_| {}),
        ("rolling", |r| r.playing = true),
        ("waiting on a count", |r| r.play_pending = true),
        ("recording", |r| (r.playing, r.arr_recording) = (true, true)),
    ];
    let mut bad = Vec::new();
    for (what, set) in states {
        for on in [Hit::Play, Hit::Pause] {
            let mut b = Bench::new("row-rolls");
            set(&mut b.app.recorder);
            b.frame(vec![]);
            let at = b.at(on);
            b.go(at);
            let over = b.shown();
            b.press(at);
            if (over, b.shown()) != (Some((on, false)), Some((on, true))) {
                bad.push(format!("{on:?} with the song {what}: {over:?}, then {:?}", b.shown()));
            }
            assert!(b.acted(), "{on:?} with the song {what}: the host was not asked");
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// **An export owns the transport**: the buttons it takes off the band are not
/// there to light. Stop, which ends it, is, and so is the cassette.
#[test]
fn an_export_leaves_only_what_works_to_light() {
    let mut b = Bench::new("row-export");
    let seats = ROW.map(|on| (on, b.at(on)));
    b.app.recorder.state = recorder::RecordState::Rolling;
    b.app.recorder.exporting = true;
    b.frame(vec![]);
    for (on, at) in seats {
        b.go(at);
        let works = matches!(on, Hit::Stop | Hit::Capture);
        assert_eq!(b.shown(), works.then_some((on, false)), "{on:?} under an export");
    }
}

/// **The hand belongs to what it took hold of.** A knob or a digit held and
/// carried over the row lights nothing there, nor does any other button of the
/// mouse, and with the canvas editor's panel in the way there is no row to
/// light.
///
/// Proof it bites: leave `busy` out of `row_button_under_hand`, and the knob
/// lights Stop; leave out the editor and its panel does.
#[test]
fn a_hand_that_holds_something_else_lights_nothing() {
    let mut b = Bench::new("row-busy");
    let stop = b.at(Hit::Stop);
    let band = b.app.last_band;
    let knob = {
        let v = b.app.recorder_layout_view();
        recorder_panel::knob_rect(band, &v, Hit::SetMaster(0.5)).expect("the master's knob").center()
    };
    let digit = {
        let v = b.app.recorder_layout_view();
        (0..260)
            .map(|i| Pos2::new(band.left() + i as f32 * 5.0, band.top() + band.height() * 0.4))
            .find(|p| recorder_panel::lcd_part_at(band, &v, *p).is_some())
            .expect("a number on the LCD")
    };
    for (what, from) in [("a knob", knob), ("a digit", digit), ("the desk", Pos2::new(650.0, 700.0))] {
        b.press(from);
        assert_eq!(b.shown(), None, "{what} is no button of the row");
        b.go(stop);
        assert_eq!(b.shown(), None, "{what} held, and carried over Stop");
        b.release(stop);
        b.wait();
        assert_eq!(b.shown(), Some((Hit::Stop, false)), "{what} let go over Stop");
        b.acted();
        b.go(Pos2::new(650.0, 700.0));
    }

    let mut b = Bench::new("row-editor");
    b.app.arrangement.clips.push(crate::arrangement::ArrClip {
        id: 1,
        kind: crate::arrangement::ClipKind::Midi,
        len_s: 4.0,
        ..Default::default()
    });
    b.app.arrangement_open = true;
    b.app.midi_edit_windowed = false;
    b.app.open_midi_editor_for_test(1);
    b.frame(vec![]);
    assert!(b.app.midi_edit_on_canvas(), "the fixture's editor is not on the canvas");
    let stop = b.at(Hit::Stop);
    b.go(stop);
    assert_eq!(b.shown(), Some((Hit::Stop, false)), "the editor is open, and not over it");
    b.app.midi_edit_rect = Some(b.app.last_band);
    b.go(stop);
    assert_eq!(b.shown(), None, "the editor is over it");
}

/// **A right-click is not a press.** It opens the band's menu, and the button
/// under it neither goes down nor does anything.
///
/// Proof it bites: `any_pressed` for `primary_pressed` in `sense_row`; leave
/// out `menu`, and the button lights for the one frame before the menu is up.
#[test]
fn a_right_click_shows_no_press() {
    let mut b = Bench::new("row-right");
    let at = b.at(Hit::Stop);
    b.go(at);
    b.frame(vec![Bench::click(at, PointerButton::Secondary, true)]);
    assert_eq!(b.shown(), None);
    b.frame(vec![Bench::click(at, PointerButton::Secondary, false)]);
    assert_eq!(b.shown(), None, "the frame the menu opens on");
    b.frame(vec![]);
    assert!(b.app.menu_state.is_some(), "no menu opened");
    assert_eq!(b.shown(), None, "the menu is up");
    assert!(!b.acted());
}

/// **On macOS a ctrl-click is a right-click**, here as in the press handler.
///
/// Proof it bites: the `secondary` line out of `band_press`.
#[test]
#[cfg(target_os = "macos")]
fn a_ctrl_click_shows_no_press() {
    let mut b = Bench::new("row-ctrl");
    let at = b.at(Hit::Stop);
    b.go(at);
    let modifiers = Modifiers { ctrl: true, ..Modifiers::NONE };
    let press = Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers };
    b.t += 1.0 / 60.0;
    let input = egui::RawInput { modifiers, ..b.input(vec![press]) };
    let _ = b.ctx.run(input, |ctx| b.app.frame(ctx));
    assert_eq!(b.shown(), None, "a ctrl-click went down as a press");
    assert!(!b.acted());
}

/// **Off the window, or under another one, the hand is not on the row.**
/// macOS goes on telling the window with the keyboard where the pointer is
/// while something of ours lies over it there.
///
/// Proof it bites: leave `window_over` out of `row_button_under_hand`.
#[test]
fn a_hand_that_is_not_on_this_window_lights_nothing() {
    let mut b = Bench::new("row-left");
    let at = b.at(Hit::Play);
    b.go(at);
    assert_eq!(b.shown(), Some((Hit::Play, false)));
    b.frame(vec![Event::PointerGone]);
    assert_eq!(b.shown(), None, "the pointer has left the window");

    // Another window of ours, on a desktop where the main one is not at zero.
    let corner = Vec2::new(200.0, 120.0);
    let place = |r: Rect| ViewportInfo { inner_rect: Some(r), outer_rect: Some(r), ..Default::default() };
    let root = place(Rect::from_min_size(corner.to_pos2(), SCREEN));
    b.windows.insert(ViewportId::ROOT, root);
    let spec = crate::shell::SurfaceSpec { id: "row-over", size: Vec2::new(200.0, 100.0), ..Default::default() };
    let _ = b.ctx.run(egui::RawInput::default(), |ctx| {
        crate::shell::surface(ctx, Caps::DESKTOP, &spec, &mut |_, _| {});
    });
    let floats = ViewportId::from_hash_of("row-over");
    let panel = ViewportId::from_hash_of("row-panel");
    let over = place(Rect::from_center_size(at + corner, Vec2::new(200.0, 100.0)));
    let aside = place(Rect::from_center_size(at + corner + Vec2::new(0.0, 400.0), Vec2::new(200.0, 100.0)));
    for (what, id, win, focused, lit) in [
        ("a floating window over it", floats, over.clone(), true, false),
        ("the same one put aside", floats, aside, true, true),
        ("the same one minimised", floats, ViewportInfo { minimized: Some(true), ..over.clone() }, true, true),
        ("a panel's window behind this one", panel, over.clone(), true, true),
        ("a panel's window in front of it", panel, over, false, false),
    ] {
        b.focused = focused;
        b.windows.retain(|k, _| *k == ViewportId::ROOT);
        b.windows.insert(id, win);
        b.go(at);
        assert_eq!(b.shown(), lit.then_some((Hit::Play, false)), "{what}");
    }
}

/// **A press stays down until the button is let go**, wherever the hand slides
/// to, over another button included, and however long it takes. Let go there,
/// it is over at once, for it has been seen.
///
/// Proof it bites: end the press when the pointer leaves the button.
#[test]
fn a_press_slid_off_its_button_stays_down_until_the_release() {
    let mut b = Bench::new("row-slide");
    let (stop, play) = (b.at(Hit::Stop), b.at(Hit::Play));
    b.press(stop);
    b.acted();
    for to in [play, Pos2::new(650.0, 700.0), Pos2::new(-40.0, -40.0)] {
        for _ in 0..12 {
            b.go(to);
            assert_eq!(b.shown(), Some((Hit::Stop, true)), "with the hand at {to:?}");
        }
    }
    assert_eq!(b.asks(), 0, "a button held down asks for frames");
    b.release(play);
    assert_eq!(b.shown(), Some((Hit::Play, false)), "let go over Play");
    assert!(!b.acted(), "the release did something");
}

/// **A tap is shown for a tenth of a second, even one whose press and release
/// land in one frame**, and then the app rests: one frame is asked for, for
/// when it is over, and none after it.
///
/// Proof it bites: `HOLD_S` at nothing, and the tap is never seen.
#[test]
fn a_tap_in_one_frame_is_seen_and_the_app_rests_after_it() {
    for whole in [true, false] {
        let mut b = Bench::new("row-tap");
        let at = b.at(Hit::Stop);
        b.go(at);
        let (down, up) =
            (Bench::click(at, PointerButton::Primary, true), Bench::click(at, PointerButton::Primary, false));
        if whole {
            b.frame(vec![down, up]);
        } else {
            b.frame(vec![down]);
            b.frame(vec![up]);
        }
        let since = b.t - if whole { 0.0 } else { 1.0 / 60.0 };
        assert!(b.acted());
        assert_eq!(b.shown(), Some((Hit::Stop, true)), "whole {whole}: the tap was not seen");
        assert_eq!(b.asks(), 1, "whole {whole}: nothing will end it");

        // Frames something else asked for, in the middle of it. Each has to
        // ask again, because egui forgets what was asked for before it.
        b.frame(vec![]);
        b.frame(vec![]);
        assert_eq!(b.shown(), Some((Hit::Stop, true)), "whole {whole}: over too soon");
        assert_eq!(b.asks(), 1, "whole {whole}: a frame in the middle lost the end of it");

        // The frame that was asked for, a millisecond late: it is the last.
        b.t = since + HOLD_S + 0.001 - 1.0 / 60.0;
        b.frame(vec![]);
        assert_eq!(b.shown(), Some((Hit::Stop, false)), "whole {whole}: still down after {HOLD_S} s");
        assert_eq!(b.asks(), 0, "whole {whole}: the hold is over and frames are asked for");
        b.wait();
        assert_eq!(b.asks(), 0, "whole {whole}: the hand on the button asks for frames");
    }
}

/// **The frame asked for is one frame, at the end**: run as the host runs them,
/// each when the last one asked, the hold takes the frame of the release, the
/// one egui draws after any event, and the one that ends it.
///
/// Proof it bites: asked for with `request_repaint`, the hold is a loop;
/// without the frame's length put back, the last frame comes early and has to
/// ask for another.
#[test]
fn the_hold_costs_one_frame() {
    let ctx = egui::Context::default();
    let mut hand = Bench::new("row-cost");
    hand.app.row_hand.press = Some(Press { on: Hit::Stop, since: 0.0, held: false, focused: true });
    // The app's own frame asks for things of its own, so this drives the one
    // function by itself.
    let mut run = |t: f64| {
        let input = egui::RawInput { time: Some(t), ..Default::default() };
        let out = ctx.run(input, |ctx| hand.app.sense_row(ctx));
        out.viewport_output[&ViewportId::ROOT].repaint_delay.as_secs_f64()
    };
    // egui's own first frames ask for more.
    let mut t = 0.0;
    let mut delay = run(t);
    let mut frames = Vec::new();
    while delay < 10.0 {
        t += delay.max(1.0 / 60.0);
        frames.push(t);
        delay = run(t);
        assert!(frames.len() < 20, "the hold never ends: {frames:?}");
    }
    assert!(t >= HOLD_S, "it ended at {t}");
    assert!(frames.len() <= 3, "the hold took {frames:?}");
}

/// **Nothing leaves a button down.** The release goes to somebody else, a
/// panel, another app, the cover over a long job, or the window is put away,
/// and the button comes up all the same, and stays up when the window comes
/// back with egui still holding the press.
///
/// Proof it bites: with `gone` out of `sense_row`, each of the four is named;
/// with `held` read afresh each frame, each that lasted one frame is.
#[test]
fn a_press_never_sticks() {
    type Then = fn(&mut Bench);
    let ends: [(&str, Then, Then); 4] = [
        ("the focus went", |b| b.focused = false, |b| b.focused = true),
        (
            "the window was hidden",
            |b| b.windows.entry(ViewportId::ROOT).or_default().minimized = Some(true),
            |b| b.windows.entry(ViewportId::ROOT).or_default().minimized = None,
        ),
        ("the cover came up", |b| b.app.set_splash_up(true), |b| b.app.set_splash_up(false)),
        (
            "a system panel took the release",
            |b| {
                b.app.set_host_gesture(crate::host::Gesture { mouse_known: true, mouse_down: false, ..Default::default() });
            },
            |b| b.app.set_host_gesture(crate::host::Gesture::default()),
        ),
    ];
    let mut bad = Vec::new();
    for (what, went, back) in ends {
        for (on, briefly) in [(Hit::Stop, false), (Hit::ProjectMenu, false), (Hit::Stop, true)] {
            let mut b = Bench::new("row-sticks");
            let at = b.at(on);
            b.press(at);
            // The folder's press opened a window, which stays.
            assert_eq!(b.shown(), Some((on, true)));
            b.frame(vec![]);
            assert_eq!(b.shown(), Some((on, true)), "{on:?} came up by itself");
            went(&mut b);
            if briefly {
                // For one frame, inside the time a tap is shown for.
                b.frame(vec![]);
            } else {
                b.wait();
                if b.shown().is_some_and(|s| s.1) {
                    bad.push(format!("{on:?} is still down after {what}"));
                }
                assert_eq!(b.asks(), 0, "{on:?} after {what}: frames are asked for");
            }
            back(&mut b);
            b.wait();
            if b.shown().is_some_and(|s| s.1) {
                bad.push(format!("{on:?} is down after {what} and came back (briefly {briefly})"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // And what changes the whole window under a held button does not hold it.
    let changes: [(&str, Then); 2] = [
        ("a project opened", |b| b.app.new_project()),
        ("the theme changed", |b| {
            let t = crate::theme::factory().into_iter().find(|t| t.name == "Sandstone").expect("a factory theme");
            t.apply(&mut b.app.settings);
        }),
    ];
    for (what, change) in changes {
        let mut b = Bench::new("row-changes");
        let at = b.at(Hit::Stop);
        b.press(at);
        change(&mut b);
        b.frame(vec![]);
        assert_eq!(b.shown(), Some((Hit::Stop, true)), "{what}, and the hand still holds it");
        b.release(at);
        b.wait();
        assert!(!b.shown().is_some_and(|s| s.1), "Stop is still down after {what}");
    }
    // A press that was never heard to end is over when the next one lands.
    let mut b = Bench::new("row-next");
    let (stop, play) = (b.at(Hit::Stop), b.at(Hit::Play));
    b.press(stop);
    b.press(play);
    assert_eq!(b.shown(), Some((Hit::Play, true)));
}

/// **A press that brings the window forward is a press like any other.** The
/// click can arrive before the news that the window has the keyboard, and the
/// button stays down until it is let go. Once the focus has been there, losing
/// it ends the press as ever, and the system's word that the hand is up ends
/// one it never came to.
///
/// Proof it bites: ask `sense_row` for the focus and not for its loss, and the
/// button is up again a tenth of a second into the hold.
#[test]
fn a_press_that_brings_the_window_forward_stays_down() {
    let down = Some((Hit::Stop, true));
    for late in [1, 3, 30] {
        let mut b = Bench::new("row-front");
        let at = b.at(Hit::Stop);
        b.focused = false;
        b.press(at);
        assert!(b.acted(), "the press did nothing");
        for n in 0..late + 12 {
            assert_eq!(b.shown(), down, "{n} frames in, with the focus {late} late");
            b.focused = n + 1 >= late;
            b.frame(vec![]);
        }
        assert_eq!(b.shown(), down, "with the focus {late} late");
        assert_eq!(b.asks(), 0, "a button held down asks for frames");
        // Lost again, for one frame.
        b.focused = false;
        b.frame(vec![]);
        assert_eq!(b.shown(), None, "the focus went");
        b.focused = true;
        b.frame(vec![]);
        assert_eq!(b.shown(), None, "the focus came back, and the press with it");
        b.release(at);
        assert_eq!(b.shown(), Some((Hit::Stop, false)));
    }
    for told in [false, true] {
        let mut b = Bench::new("row-behind");
        let at = b.at(Hit::Stop);
        b.focused = false;
        b.press(at);
        b.wait();
        assert_eq!(b.shown(), down, "the focus never came, and the button is held");
        if told {
            b.app.set_host_gesture(crate::host::Gesture { mouse_known: true, mouse_down: false, ..Default::default() });
            b.frame(vec![]);
        } else {
            b.release(at);
        }
        assert_eq!(b.shown(), Some((Hit::Stop, false)), "let go (told by the system: {told})");
    }
}

/// **A button pressed from the keyboard goes down for as long as a tap does.**
/// One that refuses does not.
///
/// Proof it bites: leave `show_key_press` out of `nudge_focused`.
#[test]
fn a_key_on_a_focused_button_shows_the_press() {
    for held in [false, true] {
        let mut b = Bench::new("row-keys");
        b.app.settings.screen_reader_mode = true;
        b.app.recorder.take_counting = held;
        b.frame(vec![]);
        let (band, view) = (b.app.last_band, b.app.recorder_layout_view());
        let at = b.at(Hit::TapTempo);
        let id = recorder_panel::a11y_nodes(band, &view)
            .iter()
            .find(|n| n.rect.contains(at) && recorder_panel::hit_test(band, &view, n.rect.center()) == Some(Hit::TapTempo))
            .expect("TAP's node")
            .id;
        b.acted();
        b.ctx.memory_mut(|m| m.request_focus(id));
        // Enter, which is bound to nothing else.
        let key = egui::Key::Enter;
        b.frame(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert_eq!(b.acted(), !held, "held {held}: the key pressed it, or did not");
        // The key brings the next frame, as every event does.
        assert!(b.ctx.has_requested_repaint(), "held {held}: no frame will show it");
        b.frame(vec![]);
        assert_eq!(b.shown(), (!held).then_some((Hit::TapTempo, true)), "held {held}");
        b.wait();
        assert_eq!(b.shown(), None, "held {held}: the key's press is still down");
        assert_eq!(b.asks(), 0);
    }
}

/// **A film has no hand in it.** The copy of the band that a take and a stream
/// are drawn from is the same with a button held down in the window as with no
/// hand there.
///
/// Proof it bites: give `paint_composite` the app's `touch`.
#[test]
fn a_filmed_band_never_shows_the_hand() {
    let mut b = Bench::new("row-filmed");
    let mut film = |touch: Option<RowTouch>| {
        b.app.row_hand.touch = touch;
        let out = b.ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
            b.app.paint_composite(&painter, frame, recorder::DisplayShows::default(), None);
        });
        let mut asked = crate::moulded::Asked::default();
        out.shapes.iter().for_each(|c| asked.shape(c.clip_rect, &c.shape));
        (out.shapes.len(), asked.sum())
    };
    // Once for the words' first layout, which the later ones share.
    film(None);
    let bare = film(None);
    assert!(bare.0 > 50, "the film has only {} shapes in it", bare.0);
    for on in ROW {
        for down in [false, true] {
            assert_eq!(film(Some(RowTouch { on, down })), bare, "{on:?} (down {down}) is in the film");
        }
    }
}

/// **What the band opens stays open at any zoom.** A window of the least size
/// is 560 points wide, and a zoom of 1.5 makes 373 of them, which is less than
/// the gear's panel would like: the panel is as wide as the window then.
///
/// Proof it bites: the floor of `SetupLayout`'s width as it was, 380 points
/// whatever the window, and the app is gone at the first zoom past 1.4.
#[test]
fn a_panel_of_the_band_lives_through_every_zoom() {
    use recorder_panel::SetupShape;
    type Open = fn(&mut TangentApp);
    let panels: [(&str, Open); 5] = [
        ("the gear's", |a| (a.setup_open, a.setup_shape) = (true, SetupShape::Machine)),
        ("the cassette's", |a| (a.setup_open, a.setup_shape) = (true, SetupShape::Take)),
        ("the red button's", |a| (a.setup_open, a.setup_shape) = (true, SetupShape::Rolling)),
        ("an effect's", |a| a.fx_open = Some(recorder_panel::Fx::Reverb)),
        ("the pitch range's", |a| a.vari_open = true),
    ];
    let mut bad = Vec::new();
    for (what, open) in panels {
        let mut b = Bench::new("row-zoom");
        // egui's own steps, up to the most it goes to.
        for tenths in 10..=50 {
            let window = Rect::from_min_size(Pos2::ZERO, crate::settings::MIN_WINDOW * 10.0 / tenths as f32);
            open(&mut b.app);
            let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for _ in 0..2 {
                    b.t += 1.0 / 60.0;
                    let input = egui::RawInput { screen_rect: Some(window), ..b.input(vec![]) };
                    let _ = b.ctx.run(input, |ctx| b.app.frame(ctx));
                }
            }));
            if drawn.is_err() {
                bad.push(format!("{what} panel at {tenths} tenths, {} points wide", window.width()));
                break;
            }
            // An effect and the range go with a dial there is no room for.
            let gone = !b.app.setup_open && b.app.fx_open.is_none() && !b.app.vari_open;
            assert!(!gone || tenths > 10, "{what} panel closed by itself");
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
