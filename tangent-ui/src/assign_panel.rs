//! **The two windows of the controllers** (`docs/design/midi-assign.md`): the
//! small one that says what to do while a person assigns, and the list of
//! everything that is assigned.
//!
//! Pure. Each is given its words and answers what was pressed. What the words
//! are is the app's to say (`app_assign.rs`), and so is what a press does.

use egui::{Align, FontId, Layout, RichText, Ui, Vec2, WidgetInfo, WidgetType};

use crate::control_brain::{way_for, Sort};
use crate::control_name::{Assignment, ControlName, Encoder, Home, Source, Way};
use crate::dialogs::PanelInk;
use crate::fonts;

fn bold(size: f32) -> FontId {
    FontId::new(size, fonts::courier_bold())
}

fn plain(size: f32) -> FontId {
    FontId::new(size, fonts::courier())
}

/// **What a knob or a button is called**, on its control and everywhere else.
/// A pair of controllers is called by its first, which is the number on the
/// box.
pub(crate) fn source_words(source: Source) -> String {
    match source {
        Source::Cc(n) | Source::Cc14(n) => format!("CC {n}"),
        Source::Note(n) => format!("Note {n}"),
        Source::Bend => "Bend".to_owned(),
    }
}

/// "CC 21, Knobs 8, channel 1": the channel as a controller's own display has
/// it, from 1.
pub(crate) fn knob_words(source: Source, device: &str, channel: u8) -> String {
    format!("{}, {device}, channel {}", source_words(source), u16::from(channel) + 1)
}

/// **How it behaves**, in a word. A button "presses" what it toggles or does;
/// what "follows" it is on for as long as the button is down.
pub(crate) fn way_words(way: Way) -> &'static str {
    match way {
        Way::Pickup => "pickup",
        Way::Jump => "jump",
        Way::Relative(_) => "endless",
        Way::Press => "press",
        Way::Follow => "follow",
    }
}

/// What the ways mean, for whoever rests the hand on one.
fn way_says(way: Way) -> &'static str {
    match way {
        Way::Pickup => "The knob takes hold when it reaches where the control stands.",
        Way::Jump => "The control goes to the knob at the first turn.",
        Way::Relative(_) => "A knob without ends, which sends steps up and down.",
        Way::Press => "Each press switches it over, or does it.",
        Way::Follow => "On while the button is down. For a button that stays down by itself.",
    }
}

/// **Why nothing came of a press**: the pedals play, and the numbers that are
/// commands between devices are no knob's own.
pub(crate) fn barred_words(n: u8) -> String {
    let what = match n {
        64 => "CC 64 is the sustain pedal, which goes on playing",
        66 => "CC 66 is the sostenuto pedal, which goes on playing",
        67 => "CC 67 is the soft pedal, which goes on playing",
        _ => return format!("CC {n} is a command between devices and takes no control. Turn another knob, or press another button."),
    };
    format!("{what} and takes no control. Turn a knob, or press another button.")
}

/// How an endless knob says one step back, by the number it sends for it.
fn encoder_words(e: Encoder) -> &'static str {
    match e {
        Encoder::Twos => "127",
        Encoder::Sign => "65",
        Encoder::Offset => "63",
    }
}

/// The ways a control of this sort can be moved by this source, the one it has
/// among them.
fn ways(sort: Sort, a: &Assignment) -> Vec<Way> {
    let turns = !matches!(a.source, Source::Note(_));
    let mut all: Vec<Way> = match sort {
        Sort::Level if turns => vec![Way::Pickup, Way::Jump],
        Sort::Level => vec![Way::Follow],
        Sort::Switch => vec![Way::Press, Way::Follow],
        Sort::Action => vec![Way::Press],
    };
    // Only a plain controller says steps.
    if sort != Sort::Action && matches!(a.source, Source::Cc(_)) {
        let now = if let Way::Relative(e) = a.way { e } else { Encoder::Twos };
        all.extend(way_for(Way::Relative(now), sort));
    }
    if !all.contains(&a.way) {
        all.push(a.way);
    }
    all
}

/// A word that is chosen or not, among a few beside it. A button either way:
/// without its edge, one that is not chosen is a word like those around it.
fn chip(ui: &mut Ui, on: bool, word: &str, of: &str, says: &str) -> bool {
    let r = ui.add(egui::Button::new(RichText::new(word).font(plain(10.5))).selected(on));
    r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, format!("{of}, {word}")));
    r.on_hover_text(says).clicked()
}

/// A button named for a screen reader by what it is about as well: a window of
/// Removes is a window of buttons with one name.
fn button(ui: &mut Ui, word: &str, about: &str) -> bool {
    let r = ui.button(RichText::new(word).font(bold(10.0)));
    let name = if about.is_empty() { word.to_owned() } else { format!("{word}, {about}") };
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
    r.clicked()
}

// ── the small window ────────────────────────────────────────────────────────

/// What the small window says.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Status {
    /// The control that is picked, or what is waited for.
    pub head: String,
    /// What to do now.
    pub say: String,
    /// Why no knob will be heard, when none will.
    pub trouble: Option<String>,
    /// What the picked control has: each with its Remove.
    pub knobs: Vec<Assignment>,
    /// The knob that was just assigned is on other controls as well.
    pub elsewhere: Option<String>,
    /// How to reach what is not lit, when there is something.
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StatusDo {
    Remove(Assignment),
    /// The knob comes off every other control.
    OnlyHere,
    /// It stays on all of them.
    Both,
    List,
    Done,
}

/// The body of the small window, and the least of it that is of any use.
pub(crate) const STATUS_SIZE: Vec2 = Vec2::new(400.0, 176.0);
pub(crate) const STATUS_SMALL: Vec2 = Vec2::new(340.0, 128.0);

pub(crate) fn status_body(ui: &mut Ui, ink: &PanelInk, s: &Status) -> Option<StatusDo> {
    let mut out = None;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        // The foot first, from below: what leaves the mode is there however
        // much there is to say above it.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                if button(ui, "MIDI Assignments...", "") {
                    out = Some(StatusDo::List);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Done", "stop assigning MIDI") {
                        out = Some(StatusDo::Done);
                    }
                });
            });
            // And so are the answers to what is asked.
            if s.elsewhere.is_some() {
                ui.horizontal(|ui| {
                    if button(ui, "Only here", "") {
                        out = Some(StatusDo::OnlyHere);
                    }
                    if button(ui, "Keep both", "") {
                        out = Some(StatusDo::Both);
                    }
                });
            }
            ui.add_space(2.0);
            let room = ui.available_rect_before_wrap();
            let mut top = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut top, |ui| {
                ui.label(RichText::new(&s.head).font(bold(13.0)).color(ink.text));
                // The question first: the least window has room for one of
                // the two without scrolling, and its answers are in the foot.
                if let Some(where_) = &s.elsewhere {
                    ui.label(RichText::new(where_).font(bold(10.5)).color(ink.text));
                }
                ui.label(RichText::new(&s.say).font(plain(10.5)).color(ink.text));
                if let Some(trouble) = &s.trouble {
                    ui.label(RichText::new(trouble).font(bold(10.5)).color(ink.text));
                }
                for a in &s.knobs {
                    ui.horizontal(|ui| {
                        let words = knob_words(a.source, &a.device, a.channel);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Remove", &words) {
                                out = Some(StatusDo::Remove(a.clone()));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(RichText::new(&words).font(bold(10.5)).color(ink.text)).truncate());
                            });
                        });
                    });
                }
                if !s.hint.is_empty() {
                    ui.label(RichText::new(&s.hint).font(plain(9.5)).color(ink.faint));
                }
            });
        });
    });
    out
}

// ── the list ────────────────────────────────────────────────────────────────

/// One line of the list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub home: Home,
    /// The control, in words.
    pub what: String,
    /// Why it does nothing now.
    pub rests: Option<String>,
    /// Its device is not plugged in.
    pub unplugged: bool,
    pub is: LineIs,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LineIs {
    Known(Assignment, Sort),
    /// One this build cannot read, by its place among those of its list.
    Unread(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ListDo {
    Remove(Assignment),
    RemoveUnread(Home, usize),
    /// The same knob on the same control, behaving in another way.
    Change(Assignment),
    /// Begin to assign, from the window that has nothing in it.
    Assign,
    /// Pick one that is nowhere on the screen, and begin to assign.
    Pick(ControlName),
}

/// The body of the list's window, and the smallest it can be made.
pub(crate) const LIST_SIZE: Vec2 = Vec2::new(620.0, 420.0);
pub(crate) const LIST_MIN: Vec2 = Vec2::new(420.0, 220.0);

/// **The ends of a range while a hand drags one of them.** A drag is one undo
/// step and not one a point, so the list keeps the value until it is let go.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Draft(Assignment);

pub(crate) fn list_body(
    ui: &mut Ui,
    ink: &PanelInk,
    lines: &[Line],
    unseen: &[(ControlName, String)],
    assigning: bool,
    draft: &mut Option<Draft>,
) -> Option<ListDo> {
    let mut out = None;
    egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if lines.is_empty() {
                ui.label(RichText::new("Nothing is assigned.").font(bold(12.0)).color(ink.text));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Assign MIDI lights every control a knob or a button can be put on. Click one, then \
                         turn the knob or press the button.",
                    )
                    .font(plain(11.0))
                    .color(ink.text),
                );
                ui.add_space(8.0);
                if !assigning && button(ui, "Assign MIDI", "") {
                    out = Some(ListDo::Assign);
                }
            }
            for (home, title) in
                [(Home::App, "IN EVERY PROJECT"), (Home::Project, "IN THIS PROJECT")]
            {
                let mut first = true;
                for (i, line) in lines.iter().enumerate().filter(|(_, l)| l.home == home) {
                    if std::mem::take(&mut first) {
                        ui.add_space(if i == 0 { 0.0 } else { 10.0 });
                        ui.label(RichText::new(title).font(bold(10.0)).color(ink.faint));
                    }
                    ui.push_id(i, |ui| one_line(ui, ink, line, draft, &mut out));
                }
            }
            nowhere_else(ui, ink, unseen, &mut out);
            if !lines.is_empty() {
                the_ways(ui, ink);
            }
        });
    });
    out
}

/// **What no click on the screen can pick**, each with a button that does.
fn nowhere_else(ui: &mut Ui, ink: &PanelInk, unseen: &[(ControlName, String)], out: &mut Option<ListDo>) {
    ui.add_space(12.0);
    ui.label(RichText::new("NOT ON THE SCREEN, SO PICKED HERE").font(bold(10.0)).color(ink.faint));
    ui.horizontal_wrapped(|ui| {
        for (c, what) in unseen {
            // By what it assigns, so that it is not taken for the thing itself.
            if button(ui, &format!("Assign {}", what.to_lowercase()), "") {
                *out = Some(ListDo::Pick(*c));
            }
        }
    });
}

/// **What the words on the lines mean**, for whoever does not rest the hand on
/// one, or has no hand to rest there.
fn the_ways(ui: &mut Ui, ink: &PanelInk) {
    use crate::control_name::Way as W;
    ui.add_space(12.0);
    ui.label(RichText::new("HOW A KNOB OR A BUTTON WORKS").font(bold(10.0)).color(ink.faint));
    for way in [W::Pickup, W::Jump, W::Relative(Encoder::Twos), W::Press, W::Follow] {
        let words = format!("{}: {}", way_words(way), way_says(way));
        ui.label(RichText::new(words).font(plain(10.0)).color(ink.text));
    }
}

fn one_line(ui: &mut Ui, ink: &PanelInk, line: &Line, draft: &mut Option<Draft>, out: &mut Option<ListDo>) {
    let rule = ui.available_rect_before_wrap();
    ui.painter().hline(rule.x_range(), rule.top(), egui::Stroke::new(1.0_f32, ink.edge.gamma_multiply(0.5)));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button(ui, "Remove", &line.what) {
                *out = Some(match &line.is {
                    LineIs::Known(a, _) => ListDo::Remove(a.clone()),
                    LineIs::Unread(n) => ListDo::RemoveUnread(line.home, *n),
                });
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(&line.what).font(bold(12.0)).color(ink.text)).truncate());
            });
        });
    });
    if let LineIs::Known(a, sort) = &line.is {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut words = knob_words(a.source, &a.device, a.channel);
            if line.unplugged {
                words.push_str(" (not connected)");
            }
            let words = RichText::new(words).font(plain(10.5));
            ui.label(words.color(if line.unplugged { ink.faint } else { ink.text }));
            ui.add_space(6.0);
            for way in ways(*sort, a) {
                let same = std::mem::discriminant(&way) == std::mem::discriminant(&a.way);
                if chip(ui, same, way_words(way), &line.what, way_says(way)) && !same {
                    *out = Some(ListDo::Change(Assignment { way, ..a.clone() }));
                }
            }
            if let Way::Relative(now) = a.way {
                ui.label(RichText::new("a step back is").font(plain(10.0)).color(ink.faint));
                for e in [Encoder::Twos, Encoder::Sign, Encoder::Offset] {
                    let says = "The number this knob sends for one step back. The wrong one runs away.";
                    if chip(ui, e == now, encoder_words(e), &line.what, says) && e != now {
                        *out = Some(ListDo::Change(Assignment { way: Way::Relative(e), ..a.clone() }));
                    }
                }
            }
            if *sort == Sort::Level {
                range(ui, ink, line, a, draft, out);
            }
        });
    }
    if let Some(why) = &line.rests {
        ui.label(RichText::new(why).font(plain(10.0)).color(ink.faint));
    }
    ui.add_space(5.0);
}

/// From where to where the knob takes its control, in hundredths of the
/// control's travel. A `from` above `to` turns it round.
fn range(ui: &mut Ui, ink: &PanelInk, line: &Line, a: &Assignment, draft: &mut Option<Draft>, out: &mut Option<ListDo>) {
    let held = draft.as_ref().map(|d| &d.0).filter(|d| d.same_pair(a)).cloned();
    let mut now = held.unwrap_or_else(|| a.clone());
    let mut done = false;
    let mut end = |ui: &mut Ui, v: &mut f32, word: &str| {
        ui.label(RichText::new(word).font(plain(10.0)).color(ink.faint));
        let mut percent = (*v * 100.0).round();
        let r = ui.add(egui::DragValue::new(&mut percent).range(0.0..=100.0).suffix("%").fixed_decimals(0));
        r.widget_info(|| {
            WidgetInfo::slider(true, f64::from(percent), format!("{}, {word} {percent} percent", line.what))
        });
        if r.changed() {
            *v = (percent / 100.0).clamp(0.0, 1.0);
        }
        // Dragged until it is let go, typed until it is left; an arrow key is
        // a step by itself.
        done |= r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus());
    };
    end(ui, &mut now.from, "from");
    end(ui, &mut now.to, "to");
    let moved = now.from != a.from || now.to != a.to;
    if done {
        *draft = None;
        if moved {
            *out = Some(ListDo::Change(now));
        }
    } else if moved {
        *draft = Some(Draft(now));
    }
}

#[cfg(test)]
#[path = "assign_panel_tests.rs"]
mod tests;
