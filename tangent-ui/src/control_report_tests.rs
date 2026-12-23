//! What the plugin windows say they drew, and what they say to a screen
//! reader: every in-house face at the size it opens at and at the smallest a
//! hand can drag it to, each control pressed where it says it is.

use super::*;
use crate::desk_id::{Node, Rack, TrackId};
use crate::face::fit::{self, FaceShape};
use crate::face::{centred_row, slider_row, stepped_row, FaceStyle};
use crate::faces::{FaceAction, FaceLive};
use crate::{faces_amp, faces_analog, faces_sampler, faces_verb};
use egui::{Event, Pos2, Vec2, WidgetInfo, WidgetType};
use std::collections::BTreeSet;

fn bay(track: u32) -> SeatBay {
    SeatBay::new(Node::Track(TrackId(track)), Rack::Chain(0), 0)
}

fn style() -> FaceStyle {
    let p = crate::recorder_panel::palette(&crate::settings::Settings::default());
    FaceStyle::new(p.bg, p.lcd, p.lcd_face)
}

/// A window with something in it, drawn a frame at a time: the margin and the
/// dress of a face's own, at sixty frames a second.
struct Desk {
    ctx: egui::Context,
    size: Vec2,
    time: f64,
}

impl Desk {
    fn new(size: Vec2) -> Self {
        Desk { ctx: fit::a_ctx(crate::fonts::FontChoice::Courier), size, time: 0.0 }
    }

    /// One frame, and what each widget the keyboard came to in it is called.
    fn frame(&mut self, events: Vec<Event>, mut body: impl FnMut(&mut egui::Ui, &FaceStyle)) -> Vec<WidgetInfo> {
        self.time += 1.0 / 60.0;
        let st = style();
        let room = Vec2::new(self.size.x, self.size.y - crate::shell::CHROME_BAR_H);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, room)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                fit::dress(ui.style_mut(), &st.s);
                egui::Frame::NONE.inner_margin(egui::Margin::same(fit::MARGIN as i8)).show(ui, |ui| {
                    ui.label(egui::RichText::new("about").font(egui::FontId::new(10.0, crate::fonts::courier_bold())));
                    ui.add_space(4.0);
                    body(ui, &st);
                });
            });
        });
        let came = |e: egui::output::OutputEvent| match e {
            egui::output::OutputEvent::FocusGained(info) => Some(info),
            _ => None,
        };
        out.platform_output.events.into_iter().filter_map(came).collect()
    }

    /// **Tab through the window, and what a reader is told at each stop**: the
    /// last word it is given there, which is the one it keeps.
    fn walk(&mut self, stops: usize, mut body: impl FnMut(&mut egui::Ui, &FaceStyle)) -> Vec<WidgetInfo> {
        let tab = || {
            vec![Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        self.frame(Vec::new(), &mut body);
        (0..stops).filter_map(|_| self.frame(tab(), &mut body).pop()).collect()
    }
}

/// The analog's filter model, which decides whether its Mode dial is there:
/// under a half it is the ladder, which has no modes.
const FILTER_MODEL: u32 = 30;
const FILTER_MODE: u32 = 33;

/// One of the suite's faces as the sweeps push it, with the sampler's crop
/// open and its envelope spread out, so no handle of it lies on another.
fn a_face(&(path, params, stepped, pedals, ..): &FaceShape) -> FaceLive {
    let mut live = fit::a_worst_case_face(path, params, stepped, pedals);
    // Something for its arrows to step.
    live.preset_rows = ["One", "Two"].map(|name| crate::ports::PresetRow { name: name.to_owned(), ..Default::default() }).into();
    if path == faces_sampler::SAMPLER_PATH {
        for p in &mut live.face.params {
            p.value = match p.id {
                // Attack, decay and release, then the crop's start and end.
                4 | 5 | 7 => 0.6,
                8 => 0.05,
                9 => 0.95,
                _ => p.value,
            };
        }
    }
    live
}

/// The parameters a face of this shape has on its panel at once: all that is
/// pushed, but for the equaliser, whose rows are the chosen band's, the
/// analog, whose numbers have gaps, and the Verb, whose key brings its own
/// dials: this one stands on the plate.
fn on_the_panel(&(path, params, ..): &FaceShape) -> BTreeSet<u32> {
    match path {
        "@tangent-eq" => (0..5).collect(),
        faces_analog::ANALOG_PATH => faces_analog::placed().into_iter().collect(),
        faces_verb::VERB_PATH => {
            let others = [faces_verb::P_DISTANCE, faces_verb::P_ECHO, faces_verb::P_SHAPE, faces_verb::P_EDGE];
            (0..params as u32).filter(|id| !others.contains(id)).collect()
        }
        _ => (0..params as u32).collect(),
    }
}

/// One frame of a face as the app draws it, and what the hand asked.
fn face_frame(desk: &mut Desk, live: &mut FaceLive, on: SeatBay, events: Vec<Event>) -> Option<FaceAction> {
    let mut asked = None;
    desk.frame(events, |ui, st| {
        let ctx = ui.ctx().clone();
        asked = within(&ctx, Window::Face(on), || crate::faces::draw(ui, st, live));
    });
    asked
}

/// What a face drew, after enough quiet frames to settle.
fn drew(desk: &mut Desk, live: &mut FaceLive, on: SeatBay) -> Vec<(Rect, Drawn)> {
    for _ in 0..3 {
        face_frame(desk, live, on, Vec::new());
    }
    drawn(&desk.ctx, Window::Face(on))
}

fn ids(list: &[(Rect, Drawn)]) -> Vec<u32> {
    list.iter().filter_map(|(_, w)| if let Drawn::Param(id) = w { Some(*id) } else { None }).collect()
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
}

/// A click at `at` and then a short drag from it, and everything the face
/// asked meanwhile. A second passes before each, so no two are a double click.
fn press(desk: &mut Desk, live: &mut FaceLive, on: SeatBay, at: Pos2) -> Vec<FaceAction> {
    let to = at + Vec2::new(9.0, -9.0);
    let click = vec![vec![Event::PointerMoved(at)], vec![button(at, true)], vec![button(at, false)]];
    let drag = vec![vec![button(at, true)], vec![Event::PointerMoved(to)], vec![button(to, false)], vec![Event::PointerGone]];
    let mut asked = Vec::new();
    for gesture in [click, drag] {
        desk.time += 1.0;
        asked.extend(gesture.into_iter().filter_map(|events| face_frame(desk, live, on, events)));
    }
    asked
}

/// **Every control of every in-house face is reported, where a press takes
/// it**: at the size the face opens at, each parameter the panel has a place
/// for, the switch that takes the unit out of circuit (the two instruments
/// have none) and the footswitch of each pedal standing on the amp's board.
/// Then each place is pressed from one end to the other, and something there
/// answers, and whatever answers is that control and no other.
///
/// Revert check, performed: with the id not handed down by `faces::row` this
/// fails on the equaliser, whose three sliders are missing from the list.
#[test]
fn every_control_of_a_face_is_reported_where_a_press_takes_it() {
    let mut faults = Vec::new();
    for shape in fit::FACES {
        let path = shape.0;
        let mut desk = Desk::new(shape.4);
        ask(&desk.ctx, true);
        let mut live = a_face(shape);
        let on = bay(1);
        let list = drew(&mut desk, &mut live, on);
        assert_eq!(ids(&list).into_iter().collect::<BTreeSet<_>>(), on_the_panel(shape), "{path}: the parameters");

        let count = |what: fn(&Drawn) -> bool| list.iter().filter(|(_, w)| what(w)).count();
        let bypasses = usize::from(!crate::faces::is_voice_face(path));
        assert_eq!(count(|w| matches!(w, Drawn::Bypass)), bypasses, "{path}: its bypass");
        let standing = if path == faces_amp::AMP_PATH { crate::recorder::AMP_PEDALS - 1 } else { 0 };
        assert_eq!(count(|w| matches!(w, Drawn::PedalBypass(_))), standing, "{path}: its pedals");

        for (at, what) in list {
            // A window of its own, so a number being typed into this control
            // does not land while the next one is pressed.
            let (mut desk, mut live) = (Desk::new(shape.4), a_face(shape));
            drew(&mut desk, &mut live, on);
            let mut asked = Vec::new();
            for along in [0.1, 0.3, 0.5, 0.7, 0.9] {
                let to = Pos2::new(at.left() + at.width() * along, at.center().y);
                asked.extend(press(&mut desk, &mut live, on, to));
            }
            // The words under the amp's microphone are typed into: a click
            // opens them, and what they set is said when a number is given.
            let typed = path == faces_amp::AMP_PATH
                && matches!(what, Drawn::Param(faces_amp::P_MIC_POS | faces_amp::P_MIC_DIST));
            if asked.is_empty() && !typed {
                faults.push(format!("{path}: nothing answers at {what:?}, {at:?}"));
            }
            for a in asked {
                let same = match (what, &a) {
                    (Drawn::Param(id), FaceAction::Set { id: set, .. }) => id == *set,
                    // The corner of an envelope is two numbers, the decay
                    // first.
                    (Drawn::Param(id), FaceAction::SetPair { id_a, .. }) => id == *id_a,
                    (Drawn::Bypass, FaceAction::SetBypass { .. }) => true,
                    (Drawn::Step(by), FaceAction::StepPreset { by: asked }) => by == *asked,
                    (Drawn::PedalBypass(n), FaceAction::PedalGesture { pedal, shift, .. }) => n == *pedal && *shift,
                    _ => false,
                };
                if !same {
                    faults.push(format!("{path}: a press on {what:?} asked {a:?}"));
                }
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// **At the smallest and the largest a face can be, what is reported is what
/// can be seen**: every control the panel has a place for, inside the window,
/// and none of them twice but the sampler's crop, which has a grip on the
/// wave and a number under it.
///
/// Revert check, performed: with the words under the amp's microphone not
/// reported, its place and its distance are missing from the smallest amp.
#[test]
fn a_face_reports_what_can_be_seen_at_every_size() {
    for shape in fit::FACES {
        let path = shape.0;
        for size in [fit::drag_minimum(path), shape.5] {
            let mut desk = Desk::new(size);
            ask(&desk.ctx, true);
            let list = drew(&mut desk, &mut a_face(shape), bay(1));
            let window = Rect::from_min_size(Pos2::ZERO, size);
            assert!(list.iter().all(|(r, _)| r.is_positive() && window.contains_rect(*r)), "{path}: {list:?}");
            let mut once = BTreeSet::new();
            for id in ids(&list) {
                let again = !once.insert(id);
                assert!(!again || (path == faces_sampler::SAMPLER_PATH && matches!(id, 8 | 9)), "{path}: {id} twice");
            }
            assert_eq!(once, on_the_panel(shape), "{path} at {size:?}");
        }
    }
}

/// **Each key of the Verb reports the dials it brings**, and between them the
/// seven keys report every dial there is. MOTION, which stands on the panel of
/// the gated and the reversed ones and does nothing there, takes no controller
/// from them.
///
/// Revert check, performed: with the dead dial reported too, the gate had a
/// MOTION on its list.
#[test]
fn each_key_of_the_verb_reports_its_own_dials() {
    use faces_verb::{P_CHIRP, P_DISTANCE, P_ECHO, P_EDGE, P_KIND, P_MOTION, P_SHAPE};
    let shape = fit::FACES.iter().find(|s| s.0 == faces_verb::VERB_PATH).expect("the Verb");
    let its_own = [P_DISTANCE, P_ECHO, P_CHIRP, P_SHAPE, P_EDGE, P_MOTION];
    let keys: [(&str, &[u32]); 7] = [
        ("Room", &[P_DISTANCE, P_MOTION]),
        ("Hall", &[P_DISTANCE, P_MOTION]),
        ("Dome", &[P_DISTANCE, P_ECHO, P_MOTION]),
        ("Plate", &[P_CHIRP, P_MOTION]),
        ("Spring", &[P_CHIRP, P_MOTION]),
        ("Gated", &[P_SHAPE, P_EDGE]),
        ("Reverse", &[P_SHAPE, P_EDGE]),
    ];
    for (k, (name, own)) in keys.into_iter().enumerate() {
        let mut desk = Desk::new(shape.4);
        ask(&desk.ctx, true);
        let mut live = a_face(shape);
        live.face.params.iter_mut().find(|p| p.id == P_KIND).expect("its keys").value = k as f32 / 6.0;
        let on: BTreeSet<u32> = ids(&drew(&mut desk, &mut live, bay(1))).into_iter().collect();
        let mut want: BTreeSet<u32> = (0..shape.1 as u32).filter(|id| !its_own.contains(id)).collect();
        want.extend(own);
        assert_eq!(on, want, "{name}");
    }
}

/// **The dial that is not there is not reported**: under the ladder the
/// analog's Mode is a hole in the panel, and with the other filter it is a
/// dial again.
///
/// Revert check, performed: report every cell the panel lays out and the
/// ladder's Mode is on the list.
#[test]
fn a_dead_dial_is_not_reported() {
    let shape = fit::FACES.iter().find(|s| s.0 == faces_analog::ANALOG_PATH).expect("the analog");
    for (model, there) in [(0.0, false), (1.0, true)] {
        let mut desk = Desk::new(shape.4);
        ask(&desk.ctx, true);
        let mut live = a_face(shape);
        for p in live.face.params.iter_mut().filter(|p| p.id == FILTER_MODEL) {
            p.value = model;
        }
        let list = ids(&drew(&mut desk, &mut live, bay(1)));
        assert_eq!(list.contains(&FILTER_MODE), there, "with the filter model at {model}");
        assert_eq!(list.len(), faces_analog::placed().len() - usize::from(!there));
    }
}

/// **The equaliser reports the band whose rows it shows**: the third band's
/// five numbers once the third band is chosen.
///
/// Revert check, performed: with the band walker given an id of its own, the
/// list has a sixth number in it.
#[test]
fn the_equaliser_reports_the_band_it_shows() {
    let shape = &fit::FACES[0];
    assert_eq!(shape.0, "@tangent-eq");
    let mut desk = Desk::new(shape.4);
    ask(&desk.ctx, true);
    let mut live = a_face(shape);
    live.band = 2;
    assert_eq!(ids(&drew(&mut desk, &mut live, bay(1))), vec![10, 11, 12, 13, 14]);
}

/// **Nothing is kept until somebody asks, and nothing after they stop.** A
/// face drawn unasked leaves no list; asked, it is there with the next frame;
/// and once nobody watches, the old list is gone and not shown to whoever
/// asks next.
///
/// Revert check, performed: with the flag left out of `report` and `within`
/// the first line finds the whole panel.
#[test]
fn a_face_keeps_no_list_unless_asked() {
    let shape = &fit::FACES[0];
    let mut desk = Desk::new(shape.4);
    let mut live = a_face(shape);
    assert!(drew(&mut desk, &mut live, bay(1)).is_empty(), "a list nobody asked for");
    ask(&desk.ctx, true);
    assert!(drawn(&desk.ctx, Window::Face(bay(1))).is_empty(), "a list before the frame that makes it");
    assert!(!drew(&mut desk, &mut live, bay(1)).is_empty());
    ask(&desk.ctx, true);
    assert!(!drawn(&desk.ctx, Window::Face(bay(1))).is_empty(), "asking again threw the list away");
    ask(&desk.ctx, false);
    assert!(drawn(&desk.ctx, Window::Face(bay(1))).is_empty(), "the list outlived the question");
    ask(&desk.ctx, true);
    assert!(drawn(&desk.ctx, Window::Face(bay(1))).is_empty(), "an old list came back");
}

/// **Two windows drawn in one frame keep a list each.** An equaliser on one
/// track and a compressor on another number their parameters alike, and each
/// is asked about by its own bay.
///
/// Revert check, performed: with one list for all windows, the equaliser's
/// bay answers with the compressor's seven.
#[test]
fn two_faces_at_once_keep_a_list_each() {
    let of = |path: &str| fit::FACES.iter().find(|s| s.0 == path).expect("a face");
    let mut desk = Desk::new(Vec2::new(1200.0, 700.0));
    ask(&desk.ctx, true);
    let (mut eq, mut comp) = (a_face(of("@tangent-eq")), a_face(of("@tangent-comp")));
    for _ in 0..2 {
        desk.frame(Vec::new(), |ui, st| {
            let ctx = ui.ctx().clone();
            ui.columns(2, |sides| {
                within(&ctx, Window::Face(bay(1)), || crate::faces::draw(&mut sides[0], st, &mut eq));
                within(&ctx, Window::Face(bay(2)), || crate::faces::draw(&mut sides[1], st, &mut comp));
            });
        });
    }
    assert_eq!(ids(&drawn(&desk.ctx, Window::Face(bay(1)))), (0..5).collect::<Vec<_>>());
    assert_eq!(ids(&drawn(&desk.ctx, Window::Face(bay(2)))), (0..7).collect::<Vec<_>>());
    assert!(drawn(&desk.ctx, Window::Face(bay(3))).is_empty());
}

/// **A row scrolled away is not on the screen**, and one half under the edge
/// is there as far as it shows. Forty rows in a list a few of them tall.
///
/// Revert check, performed: with `report` keeping the whole rect, all forty
/// are reported.
#[test]
fn a_row_scrolled_away_is_not_reported() {
    let mut desk = Desk::new(Vec2::new(400.0, 300.0));
    ask(&desk.ctx, true);
    let mut list_at = Rect::NOTHING;
    for _ in 0..3 {
        desk.frame(Vec::new(), |ui, st| {
            let ctx = ui.ctx().clone();
            within(&ctx, Window::Keys, || {
                let out = egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                    for id in 0..40 {
                        slider_row(ui, st, Some(id), "KNOB", "50%", 0.5, 0.5);
                    }
                });
                list_at = out.inner_rect;
            });
        });
    }
    let list = drawn(&desk.ctx, Window::Keys);
    assert!((3..12).contains(&list.len()), "{} rows of forty", list.len());
    assert!(list.iter().all(|(r, _)| list_at.expand(4.0).contains_rect(*r)), "{list_at:?}: {list:?}");
    assert_eq!(ids(&list), (0..list.len() as u32).collect::<Vec<_>>());
}

/// **A row of a face says its name and what it reads**, wherever the keyboard
/// comes to on it. The slider had no name at all, the button of a stepped row
/// said its choice and not what it chose, the arrow beside it was said as a
/// quotation mark, and a reading was a number of nothing.
///
/// Revert check, performed: without the rows' own `widget_info` the first
/// stop is "80%", the reading, since a widget that says nothing is not told
/// to a reader when the keyboard comes to it.
#[test]
fn a_row_of_a_face_says_its_name_and_its_reading() {
    let mut desk = Desk::new(Vec2::new(400.0, 300.0));
    let said = desk.walk(7, |ui, st| {
        slider_row(ui, st, Some(0), "Drive", "80%", 0.8, 0.25);
        centred_row(ui, st, Some(1), "Bias", "aligned", 0.5, 0.5);
        // Too long for its button, where it is cut: the whole of it is said.
        stepped_row(ui, st, Some(2), "Shape", "a high shelf that goes on and on and on past any button");
    });
    let told: Vec<(WidgetType, &str)> = said.iter().map(|i| (i.typ, i.label.as_deref().unwrap_or(""))).collect();
    assert_eq!(
        told,
        [
            (WidgetType::Slider, "Drive, 80%"),
            (WidgetType::Button, "type Drive, 80%"),
            (WidgetType::Slider, "Bias, aligned"),
            (WidgetType::Button, "type Bias, aligned"),
            (WidgetType::Button, "Shape, a high shelf that goes on and on and on past any button"),
            (WidgetType::Button, "previous Shape"),
        ]
    );
    assert!((said[0].value.unwrap_or(0.0) - 0.8).abs() < 1.0e-6, "the slider's place: {:?}", said[0].value);
}

/// **What the sampler draws by hand is said too**: the two grips on the wave,
/// the four corners of the envelope over it and the two numbers of the crop,
/// none of which was anything to a reader.
///
/// Revert check, performed: without `stands` none of the eight is among what
/// the walk is told.
#[test]
fn what_the_sampler_draws_by_hand_is_said() {
    let shape = fit::FACES.iter().find(|s| s.0 == faces_sampler::SAMPLER_PATH).expect("the sampler");
    let mut desk = Desk::new(shape.4);
    let mut live = a_face(shape);
    let said = desk.walk(12, |ui, st| {
        crate::faces::draw(ui, st, &mut live);
    });
    let told: Vec<&str> = said.iter().filter_map(|i| i.label.as_deref()).collect();
    for want in [
        "crop start on the wave, 0.050",
        "crop end on the wave, 0.950",
        "attack, high shelf",
        "decay, high shelf",
        "sustain, high shelf",
        "release, high shelf",
        "crop start, 0.050",
        "crop end, 0.950",
    ] {
        assert!(told.contains(&want), "nobody says {want:?}: {told:?}");
    }
}
