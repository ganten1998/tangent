//! The two windows' bodies by themselves: a range dragged, a behaviour chosen,
//! and all that is said at the smallest size.

use super::*;
use crate::face::fit;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

fn an_assignment(source: Source, target: &str, way: Way) -> Assignment {
    let target: ControlName = target.parse().expect("a control");
    Assignment::new("Knobs 8", 0, source, target, way)
}

/// One of the two windows, drawn a frame at a time.
struct Body {
    ctx: egui::Context,
    size: Vec2,
    time: f64,
    out: Vec<egui::epaint::ClippedShape>,
}

impl Body {
    fn new(size: Vec2) -> Self {
        Body { ctx: fit::a_ctx(fonts::FontChoice::Courier), size, time: 0.0, out: Vec::new() }
    }

    fn frame<T>(&mut self, events: Vec<Event>, mut body: impl FnMut(&mut Ui, &PanelInk) -> T) -> T {
        self.time += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut said = None;
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let ink = crate::dialogs::dress_panel(ui, egui::Color32::from_rgb(0xE3, 0xD9, 0xBD));
                said = Some(body(ui, &ink));
            });
        });
        self.out = out.shapes;
        said.expect("it was drawn")
    }

    fn at(&self, word: &str) -> Pos2 {
        fn walk(s: &egui::Shape, word: &str) -> Option<Pos2> {
            match s {
                egui::Shape::Text(t) if t.galley.text() == word => Some(t.pos + t.galley.size() * 0.5),
                egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, word)),
                _ => None,
            }
        }
        self.out.iter().find_map(|s| walk(&s.shape, word)).unwrap_or_else(|| panic!("no {word:?}"))
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn a_line(a: Assignment, sort: Sort) -> Line {
    Line { home: Home::Project, what: "Bass, volume".to_owned(), rests: None, unplugged: false, is: LineIs::Known(a, sort) }
}

/// **A range is dragged in one step**: nothing is asked while the hand is on
/// it, the number under the hand follows, and the end of the drag asks once.
///
/// Bites: with `done` true on every change, it asked while the hand was on it.
#[test]
fn a_range_is_changed_once_when_it_is_let_go() {
    let a = an_assignment(Source::Cc(21), "t500:gain", Way::Pickup);
    let lines = [a_line(a.clone(), Sort::Level)];
    let mut b = Body::new(LIST_SIZE);
    let mut draft = None;
    let mut asked = Vec::new();
    let mut go = |b: &mut Body, events: Vec<Event>| {
        asked.extend(b.frame(events, |ui, ink| list_body(ui, ink, &lines, &[], false, &mut draft)));
        (asked.len(), draft.clone())
    };
    go(&mut b, Vec::new());
    go(&mut b, Vec::new());
    let mut p = b.at("0%");
    go(&mut b, vec![Event::PointerMoved(p), button(p, true)]);
    for _ in 0..12 {
        p.x += 4.0;
        let (n, _) = go(&mut b, vec![Event::PointerMoved(p)]);
        assert_eq!(n, 0, "it asked while the hand was on it");
    }
    let (_, held) = go(&mut b, Vec::new());
    assert!(held.is_some_and(|d| d.0.from > 0.05), "the number does not follow the hand");
    let (n, left) = go(&mut b, vec![button(p, false)]);
    assert_eq!((n, left), (1, None));
    let Some(ListDo::Change(new)) = asked.pop() else { panic!("no change") };
    assert!(new.same_pair(&a) && new.from > 0.05 && new.to == 1.0, "{new:?}");
}

/// **The behaviours offered are those that this control can have**: a level is
/// not pressed, a button does not turn, and only a plain controller says steps.
///
/// Bites: with the steps offered for an action, Play could be given to a knob
/// without ends, which never says that it was pressed.
#[test]
fn only_what_can_work_is_offered() {
    let offered = |source, target: &str, way, sort| -> Vec<&'static str> {
        ways(sort, &an_assignment(source, target, way)).into_iter().map(way_words).collect()
    };
    assert_eq!(offered(Source::Cc(1), "t500:gain", Way::Pickup, Sort::Level), ["pickup", "jump", "endless"]);
    assert_eq!(offered(Source::Bend, "t500:gain", Way::Pickup, Sort::Level), ["pickup", "jump"]);
    assert_eq!(offered(Source::Note(36), "t500:mute", Way::Press, Sort::Switch), ["press", "follow"]);
    assert_eq!(offered(Source::Cc(1), "t500:mute", Way::Press, Sort::Switch), ["press", "follow", "endless"]);
    assert_eq!(offered(Source::Cc(1), "do:play", Way::Press, Sort::Action), ["press"]);
}

/// **A behaviour is chosen with one press**, and the assignment keeps the rest.
///
/// Bites: with the chip asked for the way it has, the press asked nothing.
#[test]
fn a_behaviour_is_chosen_with_a_press() {
    let a = Assignment { from: 0.25, ..an_assignment(Source::Cc(21), "t500:gain", Way::Pickup) };
    let lines = [a_line(a.clone(), Sort::Level)];
    let mut b = Body::new(LIST_SIZE);
    let mut draft = None;
    let mut asked = None;
    b.frame(Vec::new(), |ui, ink| list_body(ui, ink, &lines, &[], false, &mut draft));
    b.frame(Vec::new(), |ui, ink| list_body(ui, ink, &lines, &[], false, &mut draft));
    let p = b.at("jump");
    for events in [vec![Event::PointerMoved(p)], vec![button(p, true)], vec![button(p, false)]] {
        asked = asked.or(b.frame(events, |ui, ink| list_body(ui, ink, &lines, &[], false, &mut draft)));
    }
    assert_eq!(asked, Some(ListDo::Change(Assignment { way: Way::Jump, ..a })));
}

/// **The words on a line are explained in the list itself**, not only to a
/// hand that rests on one.
///
/// Bites: without `the_ways` nothing said what a pickup is.
#[test]
fn the_list_says_what_its_words_mean() {
    let lines = [a_line(an_assignment(Source::Cc(21), "t500:gain", Way::Pickup), Sort::Level)];
    let mut b = Body::new(Vec2::new(700.0, 900.0));
    for _ in 0..2 {
        b.frame(Vec::new(), |ui, ink| list_body(ui, ink, &lines, &[], false, &mut None));
    }
    for way in [Way::Pickup, Way::Jump, Way::Relative(Encoder::Twos), Way::Press, Way::Follow] {
        b.at(&format!("{}: {}", way_words(way), way_says(way)));
    }
}

/// **The way out is there however much is said**: at the least size, with
/// everything the small window can say at once, Done and the list are whole
/// inside it.
///
/// So are the two answers when a knob is on something else as well.
///
/// Bites, each undone alone: with the foot laid out last there was no Done to
/// be seen; with the question and its answers after the knobs, where
/// they were, they lay under the foot of the least window.
#[test]
fn the_way_out_is_always_in_the_small_window() {
    let knobs = (0..6).map(|n| an_assignment(Source::Cc(n), "t500:gain", Way::Pickup)).collect();
    let s = Status {
        head: "Tangent Amp on a track with a very long name indeed, treble".to_owned(),
        say: "CC 21 moves it now (pickup). Click the next one, or press Escape.".to_owned(),
        knobs,
        elsewhere: Some("CC 21 is also on Bass, volume and on Piano, pan and on Drums, send.".to_owned()),
        trouble: None,
        hint: "A plugin from another maker shows no lights: touch a knob in its window to pick it.".to_owned(),
    };
    for size in [STATUS_SIZE, STATUS_SMALL] {
        let mut b = Body::new(size);
        b.frame(Vec::new(), |ui, ink| status_body(ui, ink, &s));
        b.frame(Vec::new(), |ui, ink| status_body(ui, ink, &s));
        for word in ["Done", "MIDI Assignments...", "Only here", "Keep both"] {
            let p = b.at(word);
            assert!(Rect::from_min_size(Pos2::ZERO, size).shrink(8.0).contains(p), "{size:?}: {word} at {p:?}");
        }
        let asks = b.at(s.elsewhere.as_deref().expect("a question")).y;
        for word in ["Only here", "Keep both"] {
            assert!(asks < b.at(word).y, "{size:?}: the question is not to be seen");
            assert!(b.at(word).y < b.at("Done").y - 14.0, "{size:?}: {word} lies under the foot");
        }
        let p = b.at("Done");
        let mut asked = None;
        for events in [vec![Event::PointerMoved(p)], vec![button(p, true)], vec![button(p, false)]] {
            asked = asked.or(b.frame(events, |ui, ink| status_body(ui, ink, &s)));
        }
        assert_eq!(asked, Some(StatusDo::Done));
    }
}
