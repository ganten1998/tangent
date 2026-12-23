//! **The preset menu**: the pair of arrows that step through what is saved,
//! the closed menu between them, and the list it opens.
//!
//! It is handed rows and says what a hand asked of them. It does not know the
//! app, the unit whose presets these are, or what a file holds: the strip that
//! wears it (`faces::preset_bar_on`) turns the answer into its own action.
//!
//! The arrows are a part of their own ([`arrows`]), because panels that have
//! no such menu step through things as well: the FM instrument its bank, the
//! drum pad its kits.

use crate::control_report::{report, Drawn};
use crate::ports::PresetRow;
use crate::preset::YOURS;
use crate::preset_way::{Way, REST};
use crate::recorder_panel::Surface;
use egui::{Align2, Color32, FontId, Id, Key, Popup, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Vec2};
use std::ops::Range;
use std::sync::Arc;

/// How wide one arrow is. Narrower than a word's button and as tall as the
/// row, which is a target a hand finds at the edge of the menu it steps.
pub(crate) const ARROW_W: f32 = 20.0;

/// What a pair of arrows steps, as far as it has to say so.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Steps<'a> {
    /// What one of them is called: "preset", "patch", "kit", "impulse".
    pub what: &'a str,
    /// One more line under the words on hover, or nothing.
    pub note: &'a str,
    /// The one it stands on, or nothing: what a screen reader is told when a
    /// step has landed.
    pub on: &'a str,
    /// Whether there is anything to step.
    pub can: bool,
}

/// **The pair of arrows by itself**: two buttons that touch, in one outline,
/// `height` tall and twice [`ARROW_W`] wide. Answers -1 or 1 on the frame one
/// of them is pressed, and nothing while there is nothing to step.
///
/// The colours are the surface's, so a panel need not have dressed its `Ui`
/// first.
pub(crate) fn arrows(ui: &mut egui::Ui, s: &Surface, height: f32, steps: &Steps<'_>) -> Option<i32> {
    arrows_round(ui, s, height, 0.0, steps, |_, _| {})
}

/// [`arrows`] with something between them, `between` points wide: `middle` is
/// handed the rect and draws what it likes there. All three stand in one
/// outline with a line between each, so they read as one control.
pub(crate) fn arrows_round(
    ui: &mut egui::Ui,
    s: &Surface,
    height: f32,
    between: f32,
    steps: &Steps<'_>,
    middle: impl FnOnce(&mut egui::Ui, Rect),
) -> Option<i32> {
    let (_, whole) = ui.allocate_space(Vec2::new(ARROW_W * 2.0 + between, height));
    let back = Rect::from_min_max(whole.min, egui::pos2(whole.left() + ARROW_W, whole.bottom()));
    let on = Rect::from_min_max(egui::pos2(whole.right() - ARROW_W, whole.top()), whole.max);
    let was = arrow_at(ui, s, back, -1, steps);
    if between > 0.0 {
        middle(ui, Rect::from_min_max(back.right_top(), on.left_bottom()));
    }
    let is = arrow_at(ui, s, on, 1, steps);
    // The outline last, over all three grounds, so it is one line all round
    // whatever the pointer has lit.
    let line = Stroke::new(1.0_f32, s.edge);
    let painter = ui.painter();
    painter.rect_stroke(whole, 0.0, line, StrokeKind::Inside);
    let between_at = |x: f32| {
        let r = Rect::from_min_max(egui::pos2(x, whole.top()), egui::pos2(x + 1.0, whole.bottom()));
        painter.rect_filled(r, 0.0, s.edge);
    };
    between_at(back.right() - 1.0);
    if between > 0.0 {
        between_at(on.left());
    }
    if was {
        Some(-1)
    } else {
        is.then_some(1)
    }
}

/// **One arrow in a rect of the caller's**, `by` -1 for the one before and 1
/// for the one after: its ground, its triangle, its words, and whether it was
/// pressed. It paints no outline, which belongs to the pair.
pub(crate) fn arrow_at(ui: &mut egui::Ui, s: &Surface, rect: Rect, by: i32, steps: &Steps<'_>) -> bool {
    let id = ui.id().with(("step", steps.what, by));
    // A child, so that an arrow with nothing to step goes as faint as egui's
    // own buttons do and leaves what is beside it alone.
    let mut own = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if steps.can {
        // With nothing to step there is nothing to put a controller on.
        report(ui, Drawn::Step(by), rect);
    } else {
        own.disable();
    }
    let hit = own.interact(rect, id, Sense::click());
    let down = hit.is_pointer_button_down_on();
    let ground = if down {
        s.well
    } else if hit.hovered() || hit.has_focus() {
        s.hover
    } else {
        s.raised
    };
    own.painter().rect_filled(rect, 0.0, ground);
    // A pressed arrow gives by half a point the way it points: enough to be
    // felt under the hand, not enough to be seen as a jump.
    let give = if down { by as f32 * 0.5 } else { 0.0 };
    paint_arrow(own.painter(), rect.translate(Vec2::new(give, 0.0)), by, s.ink);
    let says = format!("{} {}", if by < 0 { "previous" } else { "next" }, steps.what);
    // The one it stands on is the arrow's VALUE. A reader says a focused
    // control's value again when it changes, so a step is heard as the name
    // it landed on, without leaving the arrow.
    hit.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, steps.can, &says);
        info.current_text_value = (!steps.on.is_empty()).then(|| steps.on.to_owned());
        info
    });
    let pressed = hit.clicked();
    let words = |ui: &mut egui::Ui| {
        ui.label(&says);
        if !steps.note.is_empty() {
            ui.label(steps.note);
        }
    };
    hit.on_hover_ui(words).on_disabled_hover_ui(words);
    pressed
}

/// The arrow's triangle alone, in the middle of `rect`: for a panel that
/// paints its own grounds and asks where it was hit itself. A shape and not a
/// glyph, so it is the same in all three fonts.
pub(crate) fn paint_arrow(painter: &egui::Painter, rect: Rect, by: i32, ink: Color32) {
    let (c, side) = (rect.center(), if by < 0 { -1.0 } else { 1.0 });
    let at = |x: f32, y: f32| egui::pos2(c.x + x * side, c.y + y);
    painter.add(Shape::convex_polygon(
        vec![at(3.0, 0.0), at(-2.5, 4.5), at(-2.5, -4.5)],
        ink,
        Stroke::NONE,
    ));
}

// ── the menu ────────────────────────────────────────────────────────────

/// What a hand asked of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// One on, 1, or one back, -1: an arrow, or the keyboard's own arrows.
    Step(i32),
    /// Load the file at this path.
    Load(String),
    /// Delete the file at this path, once whoever wears the menu has asked.
    Delete(String),
}

/// What the menu is handed, every frame.
pub(crate) struct Menu<'a> {
    /// What is saved, in the menu's own order: the one a fresh unit opens on
    /// first if there is one, then category by category, then the ones with
    /// none.
    pub rows: &'a [PresetRow],
    /// Which of the rows the panel stands on.
    pub on: Option<usize>,
    /// What the closed menu says, in full: a screen reader's words.
    pub says: &'a str,
    /// What it prints where that does not fit. Empty: it is cut.
    pub short: &'a str,
    /// **What it prints in its place, and the line under that on hover**, where
    /// the arrows step something that is no preset and the panel is on none:
    /// the impulse that plays. What stands between two arrows is what they
    /// step. A reader hears it from the arrows, and from the menu that there is
    /// no preset.
    pub plays: Option<(&'a str, &'a str)>,
    /// The name of the one a fresh unit opens on, or nothing.
    pub start: &'a str,
    /// Whether the lit row offers a Delete.
    pub delete: bool,
    /// The whole control, arrows and all.
    pub width: f32,
    pub height: f32,
    pub steps: Steps<'a>,
}

/// The air either side of a closed menu's words, and at the right of a row.
const PAD: f32 = 8.0;
/// What a row keeps at its left for the mark of the preset the panel is on.
/// Every row keeps it, so the names stand in one column.
const GUTTER: f32 = 20.0;
/// The two columns' least widths. Together they are 300, which fits the
/// narrowest window a face can be dragged to.
const LEFT_W: f32 = 110.0;
const RIGHT_W: f32 = 190.0;
/// And the most each grows to for its longest word.
const LEFT_MOST: f32 = 150.0;
const RIGHT_MOST: f32 = 250.0;
/// Up to this many presets are one flat list. A person reads eight names
/// sooner than they choose among headings with two each.
const FLAT: usize = 8;
/// The rows a category may have before its column scrolls. The list keeps one
/// height whichever category is lit, so a hundred of one's own would
/// otherwise stand a window tall over four of everything else.
const TALLEST: usize = 14;
/// The room a rule between two parts of the list takes, line and air.
const RULE_H: f32 = 7.0;
/// The air over the first row and under the last.
const LIP: f32 = 4.0;
/// How near the list comes to its window's edge.
const EDGE: f32 = 4.0;

fn bold(size: f32) -> FontId {
    FontId::new(size, crate::fonts::courier_bold())
}

fn wide(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), bold(size), Color32::WHITE).rect.width()
}

/// The room a control `width` wide has for the closed menu's words, and
/// whether it still wears its triangle. The triangle goes before a letter of
/// the name does.
fn closed_room(width: f32) -> (f32, bool) {
    let bare = width - ARROW_W * 2.0 - PAD * 2.0;
    let icon = ICON_W + ICON_GAP;
    if bare - icon >= SHORTEST {
        (bare - icon, true)
    } else {
        (bare.max(0.0), false)
    }
}
/// The closed menu's triangle and the gap before it.
const ICON_W: f32 = 9.0;
const ICON_GAP: f32 = 6.0;
/// The narrowest the closed menu's words are printed beside the triangle.
const SHORTEST: f32 = 60.0;

/// **The least the whole control can be without cutting `word`.**
pub(crate) fn least_width(ui: &egui::Ui, word: &str) -> f32 {
    // Rounded up, so a control handed exactly this is never a hair short.
    (ARROW_W * 2.0 + PAD * 2.0 + ICON_W + ICON_GAP + wide(ui, word, 10.0).max(SHORTEST)).ceil()
}

/// The most it is worth: a preset's longest name, 24 letters, in full.
pub(crate) const MOST_W: f32 = 220.0;

// ── the list ────────────────────────────────────────────────────────────

/// One category as the list shows it: its name and the rows it holds, which
/// stand together because the rows arrive in the menu's order.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    name: String,
    rows: Range<usize>,
}

/// **The rows sorted into the list's two columns**, once, as it opens.
#[derive(Clone, Debug, PartialEq)]
struct Shelf {
    /// How many rows it was made of. Another number is another list, and it
    /// is made again.
    of: usize,
    /// The first row stands by itself above the categories: it is the one a
    /// fresh unit opens on.
    head: bool,
    /// Left to right, top to bottom. None at all is one flat list.
    groups: Vec<Group>,
    left: f32,
    right: f32,
    row_h: f32,
}

/// The categories of `rows`, or nothing where a flat list reads better: few
/// presets, no category with two in it, or only one group to choose from.
fn groups(rows: &[PresetRow], start: &str) -> (bool, Vec<Group>) {
    if rows.len() <= FLAT {
        return (false, Vec::new());
    }
    let head = !start.is_empty() && rows[0].name == start;
    let mut out: Vec<Group> = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(usize::from(head)) {
        let name = if row.category.is_empty() { YOURS } else { &row.category };
        match out.last_mut() {
            Some(g) if g.name == name => g.rows.end = i + 1,
            _ => out.push(Group { name: name.to_owned(), rows: i..i + 1 }),
        }
    }
    let worth = out.len() > 1 && out.iter().any(|g| g.name != YOURS && g.rows.len() > 1);
    if worth { (head, out) } else { (false, Vec::new()) }
}

impl Shelf {
    fn new(ui: &egui::Ui, m: &Menu<'_>) -> Self {
        let (head, groups) = groups(m.rows, m.start);
        let widest = |names: &mut dyn Iterator<Item = &str>| names.map(|n| wide(ui, n, 10.0)).fold(0.0, f32::max);
        let air = GUTTER + PAD + 2.0;
        let names = widest(&mut m.rows.iter().map(|r| r.name.as_str()));
        let delete = if m.delete { delete_width(ui) + PAD } else { 0.0 };
        let mut right = (names + air + delete).ceil().clamp(RIGHT_W, RIGHT_MOST);
        let mut left = 0.0;
        if !groups.is_empty() {
            let cats = widest(&mut groups.iter().map(|g| g.name.as_str()));
            left = (cats + air).ceil().clamp(LEFT_W, LEFT_MOST);
        }
        // Never narrower than the control it opens from, and never wider than
        // the window: the categories give up what they grew by first.
        right = right.max(m.width - left);
        let room = ui.ctx().content_rect().width() - EDGE * 2.0;
        if left + right > room && left > 0.0 {
            left = LEFT_W;
        }
        right = right.min(room - left);
        let text_h = ui.painter().layout_no_wrap("Ag".to_owned(), bold(10.0), Color32::WHITE).rect.height();
        let row_h = (text_h + 8.0).max(ui.spacing().interact_size.y).round();
        Shelf { of: m.rows.len(), head, groups, left, right, row_h }
    }

    fn flat(&self) -> bool {
        self.groups.is_empty()
    }

    /// The same rows as one flat list, for a window too low to stand the
    /// categories in: they do not scroll, and a flat list does.
    fn flattened(&self) -> Self {
        Shelf { head: false, groups: Vec::new(), left: 0.0, right: self.left + self.right, ..self.clone() }
    }

    /// Whether a rule stands over the group at `c`: over the person's own,
    /// which come last and are nobody's category.
    fn ruled(&self, c: usize) -> bool {
        c > 0 && c + 1 == self.groups.len() && self.groups[c].name == YOURS
    }

    /// The group a row is in; the first for the one above them all.
    fn group_of(&self, row: usize) -> usize {
        self.groups.iter().position(|g| g.rows.contains(&row)).unwrap_or(0)
    }

    /// The rows the right column shows with `c` lit.
    fn rows_of(&self, c: usize) -> Range<usize> {
        self.groups.get(c).map_or(0..self.of, |g| g.rows.clone())
    }

    fn head_h(&self) -> f32 {
        if self.head { self.row_h + RULE_H } else { 0.0 }
    }

    fn left_h(&self) -> f32 {
        let rules = (0..self.groups.len()).filter(|&c| self.ruled(c)).count();
        self.groups.len() as f32 * self.row_h + rules as f32 * RULE_H
    }

    /// The list as it would like to be: as tall as its tallest category,
    /// whichever is lit, so that nothing moves under the pointer as the
    /// categories go by.
    fn want(&self) -> Vec2 {
        let tallest = if self.flat() {
            self.of
        } else {
            self.groups.iter().map(|g| g.rows.len()).max().unwrap_or(0).min(TALLEST)
        };
        let body = (tallest as f32 * self.row_h).max(self.left_h());
        Vec2::new(self.left + self.right, LIP * 2.0 + self.head_h() + body)
    }
}

/// What the pointer or the keyboard stands on in the open list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lit {
    Nothing,
    /// A category, by its place on the left.
    Group(usize),
    /// A preset, by its place in the rows.
    Row(usize),
}

/// The open list, kept in egui's memory for as long as it is open.
#[derive(Clone)]
struct Open {
    shelf: Arc<Shelf>,
    /// The category whose presets are on the right.
    group: usize,
    lit: Lit,
    /// Which way the pointer has been going, for the categories it crosses on
    /// its way to a preset.
    way: Way,
    /// When the pointer last moved. egui keeps such a time too, but counts a
    /// pointer as moving for up to a tenth of a second after it has stopped,
    /// which would nearly double [`REST`].
    moved: f64,
    /// The frames for which a wheel's turn is still to be seen: see `columns`.
    rolls: u8,
    /// Bring the lit row into the right column's view this frame.
    reveal: bool,
    /// Whether the list hangs down from its strip this frame.
    hangs: bool,
}

impl Open {
    fn new(ui: &egui::Ui, m: &Menu<'_>) -> Self {
        let shelf = Arc::new(Shelf::new(ui, m));
        Open {
            group: m.on.map_or(0, |i| shelf.group_of(i)),
            lit: m.on.map_or(Lit::Nothing, Lit::Row),
            shelf,
            // From where it opened the list, which is on the closed menu: the
            // way in goes over the categories too.
            way: Way::from(ui.input(|i| i.pointer.hover_pos())),
            moved: 0.0,
            rolls: 0,
            reveal: true,
            hangs: false,
        }
    }

    /// Up or down one, over the presets or over the categories, and round
    /// from either end to the other as the arrows go.
    fn walk(&mut self, by: i32) {
        let shelf = self.shelf.clone();
        let round = |i: Option<usize>, n: usize| -> usize {
            let n = n.max(1) as i32;
            let next = i.map_or(if by > 0 { 0 } else { n - 1 }, |i| i as i32 + by);
            next.rem_euclid(n) as usize
        };
        self.lit = match self.lit {
            // Over the categories the one above them all has its place too.
            Lit::Group(c) if shelf.head && c as i32 + by < 0 => Lit::Row(0),
            Lit::Group(c) if shelf.head && c as i32 + by >= shelf.groups.len() as i32 => Lit::Row(0),
            Lit::Group(c) => Lit::Group(round(Some(c), shelf.groups.len())),
            Lit::Row(i) => Lit::Row(round(Some(i), shelf.of)),
            Lit::Nothing => Lit::Row(round(None, shelf.of)),
        };
        self.follow();
        self.by_hand();
    }

    /// The keyboard has the list: the lit row is brought into view, and a
    /// pointer left resting on a category is not on its way anywhere.
    fn by_hand(&mut self) {
        self.reveal = true;
        self.way = Way::default();
    }

    /// Left to the category, right to its presets.
    fn across(&mut self, by: i32, on: Option<usize>) {
        if self.shelf.flat() {
            return;
        }
        let rows = self.shelf.rows_of(self.group);
        self.lit = match self.lit {
            Lit::Row(_) if by < 0 => Lit::Group(self.group),
            Lit::Group(_) if by > 0 => Lit::Row(on.filter(|i| rows.contains(i)).unwrap_or(rows.start)),
            Lit::Nothing if by < 0 => Lit::Group(self.group),
            Lit::Nothing => Lit::Row(rows.start),
            stays => stays,
        };
        self.by_hand();
    }

    /// The right column shows what is lit.
    fn follow(&mut self) {
        match self.lit {
            Lit::Group(c) => self.group = c,
            Lit::Row(i) if self.shelf.groups.iter().any(|g| g.rows.contains(&i)) => {
                self.group = self.shelf.group_of(i);
            }
            _ => {}
        }
    }

    /// What a reader is told of the lit one.
    fn says<'a>(&'a self, rows: &'a [PresetRow]) -> Option<&'a str> {
        match self.lit {
            Lit::Nothing => None,
            Lit::Group(c) => self.shelf.groups.get(c).map(|g| g.name.as_str()),
            Lit::Row(i) => rows.get(i).map(|r| r.name.as_str()),
        }
    }
}

/// **The preset menu: the arrows, the closed menu between them, and its
/// list.** Answers at most one thing a frame.
pub(crate) fn preset_menu(ui: &mut egui::Ui, s: &Surface, m: &Menu<'_>) -> Option<Asked> {
    let id = ui.make_persistent_id("preset-menu");
    let popup = id.with("list");
    let ctx = ui.ctx().clone();
    let mut asked = None;
    let mut open = Popup::is_id_open(&ctx, popup)
        .then(|| {
            let kept = ctx.data(|d| d.get_temp::<Open>(id));
            kept.filter(|o| o.shelf.of == m.rows.len()).unwrap_or_else(|| Open::new(ui, m))
        });
    let focused = ctx.memory(|mem| mem.has_focus(id));
    if ui.is_enabled() {
        asked = keys(ui, m, open.as_mut(), focused);
    }

    // **The control.** The arrows first and last, the closed menu between.
    let mut closed = None;
    let mut whole = Rect::NOTHING;
    let step = arrows_round(ui, s, m.height, m.width - ARROW_W * 2.0, &m.steps, |ui, rect| {
        whole = rect.expand2(Vec2::new(ARROW_W, 0.0));
        closed = Some(closed_menu(ui, s, rect, id, m, open.as_ref()));
    });
    asked = asked.or(step.map(Asked::Step));
    let hit = closed?;

    // Whatever has the focus egui moves it with the arrow keys, and drops it
    // on Escape. These are this menu's own while it has it.
    ctx.memory_mut(|mem| {
        mem.set_focus_lock_filter(
            id,
            egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: open.is_some() },
        );
    });
    let mut set = None;
    if hit.clicked() && !m.rows.is_empty() {
        set = Some(open.is_none());
    } else if focused && open.is_none() && !m.rows.is_empty() && asked.is_none() {
        // Up or down opens a shut menu, as it does everywhere.
        let any = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        if any(Key::ArrowDown) | any(Key::ArrowUp) {
            set = Some(true);
        }
    }
    // The folder can be emptied from outside with the list open over it.
    let gone = open.is_some() && m.rows.is_empty();
    if gone || matches!(asked, Some(Asked::Load(_) | Asked::Delete(_))) {
        set = Some(false);
    }
    match set {
        Some(true) => {
            open = Some(Open::new(ui, m));
            Popup::open_id(&ctx, popup);
        }
        Some(false) => {
            open = None;
            Popup::close_id(&ctx, popup);
        }
        None => {}
    }
    if let Some(mut now) = open {
        if let Some(did) = list(ui, s, m, popup, whole, &mut now) {
            asked = Some(did);
            Popup::close_id(&ctx, popup);
        }
        ctx.data_mut(|d| d.insert_temp(id, now));
    }
    asked
}

/// The keyboard: with the list open wherever the focus is, because the list is
/// over everything else in its window; with it shut only while the control has
/// the focus.
fn keys(ui: &mut egui::Ui, m: &Menu<'_>, open: Option<&mut Open>, focused: bool) -> Option<Asked> {
    let hit = |k: Key| ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, k)) as i32;
    let Some(open) = open else {
        if !focused || !m.steps.can {
            return None;
        }
        let by = hit(Key::ArrowRight) - hit(Key::ArrowLeft);
        return (by != 0).then(|| Asked::Step(by.signum()));
    };
    let across = hit(Key::ArrowRight) - hit(Key::ArrowLeft);
    if across != 0 {
        open.across(across.signum(), m.on);
    }
    let down = hit(Key::ArrowDown) - hit(Key::ArrowUp);
    for _ in 0..down.abs() {
        open.walk(down.signum());
    }
    // The lit row's Delete, which Tab does not go to: it leaves the list. The
    // question is still asked in front of it.
    if m.delete && hit(Key::Delete) + hit(Key::Backspace) > 0 {
        if let Lit::Row(i) = open.lit {
            return m.rows.get(i).map(|r| Asked::Delete(r.path.clone()));
        }
    }
    // Taken here, before egui reads it as a press on the closed menu, which
    // has the focus and would shut the list. Space too, but only while it has:
    // a list opened with the pointer leaves Space to the transport, so what is
    // being chosen can be heard.
    if hit(Key::Enter) + if focused { hit(Key::Space) } else { 0 } > 0 {
        match open.lit {
            Lit::Row(i) => return m.rows.get(i).map(|r| Asked::Load(r.path.clone())),
            Lit::Group(_) => open.across(1, m.on),
            Lit::Nothing => {}
        }
    }
    None
}

/// The closed menu: the name of the preset the panel is on, cut to its room,
/// and the triangle.
fn closed_menu(ui: &mut egui::Ui, s: &Surface, rect: Rect, id: Id, m: &Menu<'_>, open: Option<&Open>) -> Response {
    let hit = ui.interact(rect, id, Sense::click());
    let lit = open.is_some() || (!m.rows.is_empty() && (hit.hovered() || hit.has_focus()));
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, if lit { s.hover } else { s.raised });
    let (room, icon) = closed_room(m.width);
    let fits = |words: &str| wide(ui, words, 10.0) <= room + 0.01;
    let (says, short) = m.plays.map_or((m.says, m.short), |(what, _)| (what, ""));
    let prints = if fits(says) {
        says.to_owned()
    } else if !short.is_empty() && fits(short) {
        short.to_owned()
    } else {
        crate::drumpad_panel::cut_text(painter, room, says, &bold(10.0))
    };
    let whole = prints == says && m.plays.is_none();
    painter.text(rect.left_center() + Vec2::new(PAD, 0.0), Align2::LEFT_CENTER, prints, bold(10.0), s.ink);
    if icon {
        let c = Pos2::new(rect.right() - PAD - ICON_W * 0.5, rect.center().y);
        // As faint as the arrows beside it when there is nothing to open.
        let ink = if m.rows.is_empty() { s.ink.gamma_multiply(ui.visuals().disabled_alpha()) } else { s.ink };
        painter.add(Shape::convex_polygon(
            vec![c + Vec2::new(-4.5, -2.5), c + Vec2::new(4.5, -2.5), c + Vec2::new(0.0, 3.0)],
            ink,
            Stroke::NONE,
        ));
    }
    // **Said as what it is, and in full**, whatever was cut: "preset" and the
    // one the panel is on, and with the list open the row the keys stand on,
    // which is how a reader follows them down it. A change of it is told as
    // one, so a step is heard too.
    let value = open.and_then(|o| o.says(m.rows)).unwrap_or(m.says).to_owned();
    let mut hit = hit;
    let said = id.with("said");
    let was = ui.data_mut(|d| {
        let was = d.get_temp::<String>(said);
        d.insert_temp(said, value.clone());
        was
    });
    if was.is_some_and(|was| was != value) {
        hit.mark_changed();
    }
    hit.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, hit.enabled(), "preset");
        info.current_text_value = Some(value.clone());
        info
    });
    // Not over its own list, which says it too.
    if whole || open.is_some() {
        return hit;
    }
    hit.on_hover_ui(|ui| {
        ui.label(says);
        if let Some((_, note)) = m.plays {
            ui.label(note);
        }
    })
}

/// Where the list goes: along the control's left edge, on the side of it with
/// more room, inside the window, and never over the control itself. A strip at
/// the foot of its window has its list over it. One in the middle, under the
/// few knobs of a Trem, has it underneath, or the list would hide the knobs,
/// and the window's own bar, with nothing at all below it.
fn place(window: Rect, control: Rect, want: Vec2) -> Rect {
    let above = control.top() - window.top() - EDGE;
    let below = window.bottom() - control.bottom() - EDGE;
    let up = above >= below;
    // A line's width over the control, so the two share one.
    let h = want.y.min(window.height() - 24.0).min(1.0 + if up { above } else { below }).max(0.0).floor();
    let x = control.left().min(window.right() - EDGE - want.x).max(window.left() + EDGE);
    let y = if up { control.top() + 1.0 - h } else { control.bottom() - 1.0 };
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(want.x, h))
}

/// The open list, drawn and answered.
fn list(ui: &egui::Ui, s: &Surface, m: &Menu<'_>, id: Id, control: Rect, open: &mut Open) -> Option<Asked> {
    let ctx = ui.ctx();
    let mut at = place(ctx.content_rect(), control, open.shelf.want());
    if !open.shelf.flat() && at.height() < LIP * 2.0 + open.shelf.head_h() + open.shelf.left_h() {
        open.shelf = Arc::new(open.shelf.flattened());
        at = place(ctx.content_rect(), control, open.shelf.want());
    }
    open.hangs = at.top() > control.top();
    // **The list wears the strip's own style**, the one its window dressed it
    // in. egui builds a popup from the CONTEXT's style, which this app never
    // themes, so without it the scroll bar and everything else egui draws in
    // here would be stock, light or dark as the system is and not as the
    // theme is.
    let dressed = egui::style::StyleModifier::from((**ui.style()).clone());
    let frame = egui::Frame::NONE.fill(s.bg).shadow(egui::Shadow {
        offset: [0, 2],
        blur: 10,
        spread: 0,
        color: Color32::from_black_alpha(70),
    });
    Popup::new(id, ctx.clone(), egui::PopupAnchor::Position(at.min), ui.layer_id())
        .kind(egui::PopupKind::Menu)
        .align(egui::RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .width(at.width())
        .open_memory(None)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .style(dressed)
        .frame(frame)
        .show(|ui| {
            let (_, rect) = ui.allocate_space(at.size());
            columns(ui, s, m, id, rect, open)
        })
        .and_then(|r| r.inner)
}

/// What stands at a row's left.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Nothing,
    /// The preset the panel is on.
    On,
    /// The category that one is in.
    Holds,
}

/// One row of either column: its ground, its mark, and its words cut to
/// `room`. Whether all of them fitted.
fn row(ui: &egui::Ui, s: &Surface, rect: Rect, ground: Option<Color32>, mark: Mark, words: &str, room: f32) -> bool {
    let painter = ui.painter();
    if let Some(ground) = ground {
        painter.rect_filled(rect, 0.0, ground);
    }
    let c = Pos2::new(rect.left() + GUTTER * 0.5 + 0.5, rect.center().y);
    match mark {
        Mark::Nothing => {}
        Mark::On => {
            let line = vec![c + Vec2::new(-3.5, 0.0), c + Vec2::new(-1.0, 3.0), c + Vec2::new(3.5, -3.0)];
            painter.add(Shape::line(line, Stroke::new(1.5_f32, s.ink)));
        }
        Mark::Holds => {
            painter.circle_filled(c, 1.75, s.ink);
        }
    }
    let cut = crate::drumpad_panel::cut_text(painter, room, words, &bold(10.0));
    let whole = cut == words;
    painter.text(rect.left_center() + Vec2::new(GUTTER, 0.0), Align2::LEFT_CENTER, cut, bold(10.0), s.ink);
    whole
}

/// Where a row answers the pointer: all of it but its last line, which it
/// shares with the row below. A pointer on a line two rows share is on one.
fn own(row: Rect) -> Rect {
    Rect::from_min_max(row.min, row.max - Vec2::new(0.0, 0.01))
}

fn delete_width(ui: &egui::Ui) -> f32 {
    (wide(ui, "Delete", 9.0) + 12.0).ceil()
}

/// Both columns, inside the list's rect.
fn columns(ui: &mut egui::Ui, s: &Surface, m: &Menu<'_>, id: Id, rect: Rect, open: &mut Open) -> Option<Asked> {
    let shelf = open.shelf.clone();
    let (h, mut asked) = (shelf.row_h, None);
    let line = Stroke::new(1.0_f32, s.edge);
    let quiet = Stroke::new(1.0_f32, crate::face::lerp(s.bg, s.edge, 0.55));
    // The pointer lights what it moves onto. Resting where the list opened,
    // or where the keyboard has walked away from it, it lights nothing.
    let (moved, at, now) = ui.input(|i| {
        let p = &i.pointer;
        (p.delta() != Vec2::ZERO || p.any_pressed(), p.hover_pos(), i.time)
    });
    if moved {
        open.moved = now;
        if let Some(at) = at {
            open.way.to(at);
        }
    }
    let since = (now - open.moved) as f32;
    let top = rect.top() + LIP;

    // The one a fresh unit opens on, above both columns.
    if shelf.head {
        let r = Rect::from_min_size(Pos2::new(rect.left(), top), Vec2::new(rect.width(), h));
        asked = asked.or(preset(ui, s, m, id, 0, r, rect, open, moved));
        ui.painter().hline(rect.x_range(), r.bottom() + (RULE_H * 0.5).floor() + 0.5, quiet);
    }
    let body = Rect::from_min_max(
        Pos2::new(rect.left(), top + shelf.head_h()),
        Pos2::new(rect.right(), rect.bottom() - LIP),
    );
    let right = Rect::from_min_max(Pos2::new(body.left() + shelf.left, body.top()), body.max);

    if !shelf.flat() {
        let mut y = body.top();
        for (c, g) in shelf.groups.iter().enumerate() {
            if shelf.ruled(c) {
                ui.painter().hline(rect.left() + PAD..=right.left() - PAD, y + (RULE_H * 0.5).floor() + 0.5, quiet);
                y += RULE_H;
            }
            let r = Rect::from_min_size(Pos2::new(body.left(), y), Vec2::new(shelf.left, h));
            y += h;
            let hit = ui.interact(own(r), id.with(("group", c)), Sense::CLICK);
            let over = hit.contains_pointer();
            // A pointer that crosses this one on its way to the presets is held
            // off it until it rests, and then this is the one it means.
            let slant = c != open.group && open.way.is_to(right);
            let rests = c != open.group && open.way.rests(since);
            if hit.clicked() || over && (rests || moved && !slant) {
                open.lit = Lit::Group(c);
                open.group = c;
            } else if over && slant {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32((REST - since).max(0.0)));
            }
            let ground = if open.lit == Lit::Group(c) {
                Some(s.hover)
            } else {
                (open.group == c).then_some(s.raised)
            };
            let holds = m.on.is_some_and(|i| g.rows.contains(&i));
            let mark = if holds { Mark::Holds } else { Mark::Nothing };
            let whole = row(ui, s, r, ground, mark, &g.name, r.width() - GUTTER - PAD);
            hit.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, open.group == c, &g.name)
            });
            if !whole {
                beside(&hit, rect, open.hangs, |ui| {
                    ui.label(&g.name);
                });
            }
        }
    }

    // **A wheel moves the rows and not the pointer**, which is over another
    // preset then. They stand in their new place on the frame after its turn,
    // and egui knows what is under the pointer there one frame later.
    if ui.input(|i| i.smooth_scroll_delta.y != 0.0) {
        open.rolls = 3;
    }
    let moved = moved || open.rolls > 0;
    if open.rolls > 0 {
        open.rolls -= 1;
        ui.ctx().request_repaint();
    }

    // The presets of the lit category, or all of them.
    let rows = shelf.rows_of(open.group);
    // The rows run from edge to edge; the bar stands clear of the outline.
    let scrolled = right.with_max_x(right.right() - 3.0);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(scrolled).id_salt(("rows", open.group)));
    inner.spacing_mut().item_spacing = Vec2::ZERO;
    // A list that goes on says so before a pointer is in it, by the thin bar
    // that otherwise shows only once one is.
    let bar = &mut inner.spacing_mut().scroll;
    bar.dormant_handle_opacity = bar.active_handle_opacity;
    bar.floating_width = 3.0;
    let reveal = std::mem::take(&mut open.reveal);
    // As low as the list is: left alone, one is never lower than 64 points and
    // stands out under a list that is. And at once to the row it is told to
    // show: that is where the list opens, or where a key held down has got to.
    let scroll = egui::ScrollArea::vertical().min_scrolled_height(0.0).animated(false).auto_shrink([false; 2]);
    scroll.id_salt(("rows", open.group)).show(&mut inner, |ui| {
        for i in rows {
            let (_, r) = ui.allocate_space(Vec2::new(scrolled.width(), h));
            let r = r.with_max_x(right.right());
            if reveal && open.lit == Lit::Row(i) {
                ui.scroll_to_rect(r, None);
            }
            asked = asked.take().or(preset(ui, s, m, id, i, r, rect, open, moved));
        }
    });
    // The line between the columns last, over the rows' grounds: with the lit
    // category and the lit preset side by side they are two still.
    if !shelf.flat() {
        let from = if shelf.head { body.top() - (RULE_H * 0.5).floor() } else { rect.top() };
        ui.painter().vline(right.left() + 0.5, from..=rect.bottom(), quiet);
    }
    ui.painter().rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    asked
}

/// One preset's row, and what a hand asked of it.
#[allow(clippy::too_many_arguments)]
fn preset(
    ui: &mut egui::Ui,
    s: &Surface,
    m: &Menu<'_>,
    id: Id,
    i: usize,
    rect: Rect,
    list: Rect,
    open: &mut Open,
    moved: bool,
) -> Option<Asked> {
    let row_ = m.rows.get(i)?;
    let hit = ui.interact(own(rect), id.with(("row", i)), Sense::CLICK);
    if moved && hit.contains_pointer() {
        open.lit = Lit::Row(i);
    }
    let lit = open.lit == Lit::Row(i);
    let on = m.on == Some(i);
    let mut room = rect.width() - GUTTER - PAD;
    let mut asked = None;
    // **The Delete stands on the lit row only**, at its far end: a word on
    // every row is a column of them beside the names. It is an ask and not the
    // act, and whoever wears the menu puts the question in front of it.
    let delete = (m.delete && lit).then(|| {
        let w = delete_width(ui);
        room -= w;
        Rect::from_min_size(Pos2::new(rect.right() - PAD - w, rect.top() + 2.0), Vec2::new(w, rect.height() - 4.0))
    });
    let mark = if on { Mark::On } else { Mark::Nothing };
    let whole = row(ui, s, rect, lit.then_some(s.hover), mark, &row_.name, room);
    let mut on_delete = false;
    if let Some(r) = delete {
        let hit = ui
            .interact(r, id.with(("delete", i)), Sense::CLICK)
            .on_hover_text("asks first, then deletes this preset's file from the Presets folder. The Delete key does the same");
        on_delete = hit.contains_pointer();
        let ground = if hit.is_pointer_button_down_on() { s.well } else { s.raised };
        ui.painter().rect(r, 0.0, ground, Stroke::new(1.0_f32, s.edge), StrokeKind::Inside);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Delete", bold(9.0), s.ink);
        let says = format!("Delete {}", row_.name);
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &says));
        if hit.clicked() {
            asked = Some(Asked::Delete(row_.path.clone()));
        }
    }
    hit.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &row_.name));
    if hit.clicked() && asked.is_none() {
        asked = Some(Asked::Load(row_.path.clone()));
    }
    // **What the preset is, on hover**, when its file says, and the whole of a
    // name that was cut.
    if !on_delete && !(whole && row_.about.is_empty()) {
        beside(&hit, list, open.hangs, |ui| {
            if !whole {
                ui.label(&row_.name);
            }
            if !row_.about.is_empty() {
                ui.label(&row_.about);
            }
        });
    }
    asked
}

/// **Words about a row stand beside the list, as wide as it at most, and not
/// under the row**, which is where the next one to read is: over the list, or
/// under it where it hangs down from its strip. In one place for every row, so
/// they are read like a line above it as the pointer goes down.
fn beside(hit: &Response, list: Rect, hangs: bool, words: impl FnOnce(&mut egui::Ui)) {
    use egui::RectAlign;
    let (first, other) = if hangs {
        (RectAlign::BOTTOM_START, RectAlign::TOP_START)
    } else {
        (RectAlign::TOP_START, RectAlign::BOTTOM_START)
    };
    let others = [other, RectAlign::RIGHT_START, RectAlign::LEFT_START];
    let mut tip = egui::Tooltip::for_enabled(hit);
    tip.popup = tip.popup.anchor(list).align(first).align_alternatives(&others);
    let margin = hit.ctx.style().spacing.menu_margin.sum().x + 2.0;
    tip.show(|ui| {
        ui.set_max_width(list.width() - margin);
        words(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::fit;
    use crate::fonts::FontChoice;
    use crate::recorder_panel::{contrast_ratio, surface_of};

    /// One frame of `body` in a window of `size`, and what it painted.
    fn frame(
        ctx: &egui::Context,
        size: Vec2,
        time: f64,
        events: Vec<egui::Event>,
        body: &mut dyn FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| body(ui));
            },
        )
    }

    fn button(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    fn tap(key: Key) -> Vec<egui::Event> {
        [true, false]
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .to_vec()
    }

    fn bone() -> Surface {
        surface_of(Color32::from_rgb(0xE3, 0xD9, 0xBD))
    }

    fn saved(name: &str, category: &str) -> PresetRow {
        PresetRow {
            name: name.to_owned(),
            path: format!("/p/{name}"),
            about: format!("what {name} is"),
            category: category.to_owned(),
        }
    }

    /// The amp's shelf, near enough: the one it opens on, three categories
    /// and two of somebody's own, in the order the rows arrive in.
    fn a_shelf() -> Vec<PresetRow> {
        [
            ("Front Door", "Clean"),
            ("Morning Downbeat", "Clean"),
            ("Room Twelve", "Clean"),
            ("Ticket Gate", "Clean"),
            ("Gravel Turnout", "Driven"),
            ("Hillside Drive", "Driven"),
            ("Long Shadows", "Driven"),
            ("Standing Room", "Driven"),
            ("Dry Lake", "Ambient"),
            ("Outer Loop", "Ambient"),
            ("Mine", ""),
            ("Sunday", ""),
        ]
        .map(|(name, category)| saved(name, category))
        .to_vec()
    }

    /// A word on screen: where, in what ink, on what ground.
    #[derive(Clone, Debug)]
    struct Word {
        text: String,
        at: Rect,
        ink: Color32,
        ground: Color32,
        clip: Rect,
    }

    /// The menu in a window, and a hand at it.
    struct Hand {
        ctx: egui::Context,
        s: Surface,
        size: Vec2,
        /// Where the control stands from the top.
        top: f32,
        width: f32,
        rows: Vec<PresetRow>,
        on: Option<usize>,
        start: &'static str,
        delete: bool,
        t: f64,
        words: Vec<Word>,
        shapes: Vec<egui::epaint::ClippedShape>,
        heard: Vec<egui::output::OutputEvent>,
    }

    impl Hand {
        fn at(font: FontChoice, s: Surface, size: Vec2) -> Hand {
            let ctx = fit::a_ctx(font);
            ctx.all_styles_mut(|st| {
                st.animation_time = 0.0;
                st.interaction.tooltip_delay = 0.0;
                st.interaction.show_tooltips_only_when_still = false;
            });
            Hand {
                ctx,
                s,
                size,
                top: size.y - 34.0,
                width: 134.0,
                rows: a_shelf(),
                on: None,
                start: "Front Door",
                delete: false,
                t: 0.0,
                words: Vec::new(),
                shapes: Vec::new(),
                heard: Vec::new(),
            }
        }

        fn new() -> Hand {
            Hand::at(FontChoice::default(), bone(), Vec2::new(600.0, 420.0))
        }

        /// A frame `after` seconds on from the last.
        fn after(&mut self, after: f64, events: Vec<egui::Event>) -> Option<Asked> {
            self.t += after;
            let mut asked = None;
            let (s, top) = (self.s, self.top);
            let on = self.on;
            let menu = Menu {
                rows: &self.rows,
                on,
                says: on.map_or("load\u{2026}", |i| &self.rows[i].name),
                short: "",
                plays: None,
                start: self.start,
                delete: self.delete,
                width: self.width,
                height: 22.0,
                steps: Steps {
                    what: "preset",
                    note: "",
                    on: on.map_or("", |i| &self.rows[i].name),
                    can: !self.rows.is_empty(),
                },
            };
            let out = frame(&self.ctx, self.size, self.t, events, &mut |ui| {
                fit::dress(ui.style_mut(), &s);
                ui.painter().rect_filled(ui.max_rect(), 0.0, s.bg);
                ui.add_space(top);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    asked = preset_menu(ui, &s, &menu);
                });
            });
            self.words = words(&out.shapes, s.bg);
            self.shapes = out.shapes;
            self.heard.extend(out.platform_output.events);
            asked
        }

        fn go(&mut self, events: Vec<egui::Event>) -> Option<Asked> {
            self.after(0.02, events)
        }

        fn word(&self, text: &str) -> Option<&Word> {
            // The last of that name: what is painted last lies on top, and a
            // name may be on the closed menu as well.
            self.words.iter().rev().find(|w| w.text == text)
        }

        fn at_word(&self, text: &str) -> Pos2 {
            self.word(text).unwrap_or_else(|| panic!("{text:?} is not there: {:?}", self.texts())).at.center()
        }

        fn texts(&self) -> Vec<&str> {
            self.words.iter().map(|w| w.text.as_str()).collect()
        }

        /// The control: the arrows' outline.
        fn control(&self) -> Rect {
            Rect::from_min_size(Pos2::new(12.0, self.top), Vec2::new(self.width, 22.0))
        }

        fn click(&mut self, at: Pos2) -> Option<Asked> {
            self.go(vec![egui::Event::PointerMoved(at)]);
            let down = self.go(button(at, true));
            let up = self.go(button(at, false));
            self.go(Vec::new());
            self.go(Vec::new());
            down.or(up)
        }

        fn key(&mut self, key: Key) -> Option<Asked> {
            let asked = self.go(tap(key));
            self.go(Vec::new());
            asked
        }

        fn moves(&mut self, to: Pos2) {
            let _ = self.go(vec![egui::Event::PointerMoved(to)]);
        }

        fn open(&mut self) {
            self.go(Vec::new());
            let c = self.control();
            self.click(c.center());
            assert!(self.is_open(), "the list did not open: {:?}", self.texts());
        }

        fn is_open(&self) -> bool {
            Popup::is_any_open(&self.ctx)
        }

        /// The open list's own rect: the last outline painted.
        fn list(&self) -> Rect {
            self.shapes
                .iter()
                .rev()
                .find_map(|cs| match &cs.shape {
                    Shape::Rect(r) if r.fill.a() == 0 && r.rect.height() > 30.0 => Some(r.rect),
                    _ => None,
                })
                .expect("no list on screen")
        }

        /// The names in the right column, or all of a flat list, from the top.
        fn presets(&self) -> Vec<String> {
            let list = self.list();
            let mut out: Vec<(f32, String)> = self
                .words
                .iter()
                .filter(|w| list.contains(w.at.center()) && self.rows.iter().any(|r| r.name == w.text))
                .map(|w| (w.at.top(), w.text.clone()))
                .collect();
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.into_iter().map(|(_, n)| n).collect()
        }
    }

    /// Every word painted, with the ground under it: the last opaque
    /// rectangle painted before it that holds it.
    fn words(shapes: &[egui::epaint::ClippedShape], bg: Color32) -> Vec<Word> {
        let mut grounds: Vec<(Rect, Color32)> = Vec::new();
        let mut out = Vec::new();
        fn walk(shape: &Shape, clip: Rect, bg: Color32, grounds: &mut Vec<(Rect, Color32)>, out: &mut Vec<Word>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, bg, grounds, out)),
                Shape::Rect(r) if r.fill.a() == 255 && r.rect.is_positive() => grounds.push((r.rect, r.fill)),
                Shape::Text(t) => {
                    let at = Rect::from_min_size(t.pos, t.galley.rect.size());
                    out.push(Word {
                        text: t.galley.text().to_owned(),
                        at,
                        ink: t.galley.job.sections.first().map_or(t.fallback_color, |s| s.format.color),
                        ground: under(grounds, at, bg),
                        clip,
                    });
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, cs.clip_rect, bg, &mut grounds, &mut out);
        }
        out
    }

    fn under(grounds: &[(Rect, Color32)], at: Rect, bg: Color32) -> Color32 {
        grounds.iter().rev().find(|(r, _)| r.contains_rect(at)).map_or(bg, |&(_, c)| c)
    }

    const PRESETS: Steps<'static> = Steps { what: "preset", note: "", on: "", can: true };

    /// **The pair says which of the two was pressed, once a press**, and
    /// nothing at all while there is nothing to step.
    ///
    /// Undone (`own.disable()` taken out), an empty list is stepped.
    #[test]
    fn the_arrows_say_which_was_pressed() {
        let s = bone();
        for can in [true, false] {
            let ctx = fit::a_ctx(FontChoice::default());
            let mut t = 0.0;
            let mut press = |x: f32| {
                let mut asked = Vec::new();
                for events in [button(egui::pos2(x, 11.0), true), button(egui::pos2(x, 11.0), false), Vec::new()] {
                    t += 0.1;
                    let steps = Steps { can, ..PRESETS };
                    frame(&ctx, Vec2::new(200.0, 60.0), t, events, &mut |ui| {
                        asked.extend(arrows(ui, &s, 22.0, &steps));
                    });
                }
                asked
            };
            press(150.0);
            let want = |by: i32| if can { vec![by] } else { Vec::new() };
            assert_eq!(press(ARROW_W * 0.5), want(-1), "the left one, can {can}");
            assert_eq!(press(ARROW_W * 1.5), want(1), "the right one, can {can}");
            assert_eq!(press(ARROW_W * 2.5), Vec::<i32>::new(), "beside them, can {can}");
        }
    }

    /// **Which lists have categories, and which are one list**: the rule is
    /// eight presets or fewer, no category with two in it, or only one group
    /// to choose from. The one a fresh unit opens on stands above them all and
    /// in none of them, and the ones with no category come together at the end.
    #[test]
    fn a_short_list_has_no_headings() {
        let names = |rows: &[PresetRow], start: &str| {
            let (head, groups) = groups(rows, start);
            (head, groups.iter().map(|g| (g.name.clone(), g.rows.clone())).collect::<Vec<_>>())
        };
        let rows = a_shelf();
        let g = |n: &str, r: Range<usize>| (n.to_owned(), r);
        assert_eq!(
            names(&rows, "Front Door"),
            (true, vec![g("Clean", 1..4), g("Driven", 4..8), g("Ambient", 8..10), g("Yours", 10..12)])
        );
        // A unit that opens on nothing has nothing above its categories.
        assert_eq!(names(&rows, "").1[0], g("Clean", 0..4));
        assert_eq!(names(&rows[..8], "Front Door"), (false, vec![]), "eight are one list");
        assert_eq!(names(&rows[..9], "Front Door").1.len(), 3, "and nine are not");
        let ones: Vec<PresetRow> = (0..10).map(|i| saved(&format!("p{i}"), &format!("c{i}"))).collect();
        assert_eq!(names(&ones, "").1, vec![], "ten categories of one");
        let own: Vec<PresetRow> = (0..30).map(|i| saved(&format!("p{i}"), "")).collect();
        assert_eq!(names(&own, "").1, vec![], "thirty of one's own and nothing else");
        assert_eq!(names(&[], ""), (false, vec![]));
    }

    /// **The list opens on the category of the preset the panel is on**, with
    /// that one marked and its category too, and a category lights by the
    /// pointer moving onto it or by a press, with nothing else moving: the
    /// list keeps one place and one size whichever is lit.
    #[test]
    fn the_list_opens_where_the_panel_stands_and_keeps_its_size() {
        let mut h = Hand::new();
        // One category longer than the column of them, so the list is as tall
        // as it with any of them lit.
        for i in 0..5 {
            h.rows.insert(8, saved(&format!("Take {}", 5 - i), "Driven"));
        }
        h.on = Some(6);
        h.open();
        assert_eq!(h.presets()[..3], ["Front Door", "Gravel Turnout", "Hillside Drive"]);
        assert_eq!(h.presets().len(), 10, "not all of the longest category is in view");
        let cut = |h: &Hand| h.words.iter().any(|w| !w.clip.expand(1.0).contains_rect(w.at));
        assert!(!cut(&h), "the longest category scrolls in a list with room for it");
        let (was, clean) = (h.list(), h.at_word("Clean"));
        for (group, first) in [("Clean", "Morning Downbeat"), ("Ambient", "Dry Lake"), ("Yours", "Mine")] {
            // Straight there from outside the list, not along it.
            h.moves(Pos2::new(550.0, 20.0));
            let at = h.at_word(group);
            h.moves(at);
            h.go(Vec::new());
            h.go(Vec::new());
            assert_eq!(h.presets()[1], first, "{group} lit");
            assert_eq!(h.list(), was, "the list moved with {group} lit");
            assert_eq!(h.at_word("Clean"), clean);
        }
        // A press is enough where no pointer moves, as on a touch screen.
        let at = h.at_word("Driven");
        h.go(vec![egui::Event::PointerGone]);
        for down in [true, false] {
            h.go(button(at, down)[1..].to_vec());
        }
        h.go(Vec::new());
        assert_eq!(h.presets()[1], "Gravel Turnout");
        assert!(h.is_open(), "a press on a category shut the list");
        // A press on the closed menu shuts it again, and so does one beside it.
        let menu = h.control().center();
        h.click(menu);
        assert!(!h.is_open(), "a press on the menu did not shut its list");
        h.open();
        h.click(Pos2::new(550.0, 20.0));
        assert!(!h.is_open(), "a press beside the list did not shut it");
    }

    /// **A slant from a category to a preset lights nothing on its way.** The
    /// pointer sets out on Clean and crosses Driven and Ambient towards a
    /// preset: Clean stays lit all the way. Moving straight down lights each
    /// one it comes to at once, and a pointer that stops on the way for an
    /// eighth of a second means where it stopped.
    ///
    /// The slant's fifth step is on the very line Clean and Driven share.
    ///
    /// Undone (`slant` taken for false), Driven lights under the slant at step
    /// 5. With egui's own time since the last movement, the pointer has not
    /// rested when it has.
    #[test]
    fn a_slant_to_the_presets_keeps_its_category() {
        let mut h = Hand::new();
        h.on = Some(1);
        h.open();
        let (clean, driven, ambient) = (h.at_word("Clean"), h.at_word("Driven"), h.at_word("Ambient"));
        let shows = |h: &Hand| h.presets()[1].clone();
        let start = Pos2::new(h.list().left() + 30.0, clean.y);

        // The slant, a few points a frame: over Driven and into the column.
        h.moves(start);
        let end = Pos2::new(h.list().left() + 125.0, ambient.y);
        for k in 1..=20 {
            h.moves(start + (end - start) * (k as f32 / 20.0));
            assert_eq!(shows(&h), "Morning Downbeat", "step {k} of the slant lit another");
        }

        // Straight down: at once.
        h.moves(start);
        h.moves(Pos2::new(start.x + 1.0, driven.y));
        h.go(Vec::new());
        assert_eq!(shows(&h), "Gravel Turnout", "straight down did not light the next");

        // A slant that stops on Driven, from Clean again.
        h.moves(Pos2::new(550.0, 20.0));
        h.moves(start);
        h.go(Vec::new());
        assert_eq!(shows(&h), "Morning Downbeat");
        h.moves(Pos2::new(start.x + 30.0, driven.y));
        h.after(0.05, Vec::new());
        assert_eq!(shows(&h), "Morning Downbeat", "it had not rested yet");
        h.after(0.08, Vec::new());
        h.go(Vec::new());
        assert_eq!(shows(&h), "Gravel Turnout", "it rested, and nothing lit");
    }

    /// **The way in from the closed menu lights nothing either.** The list
    /// opens on the category of the preset the panel is on, and a hand that
    /// goes from the name it pressed straight to one of its presets crosses the
    /// categories nearest the menu first: the last ones of a list over it, the
    /// first ones of a list that hangs down. From five places on the name to
    /// every preset of the lit category, at two speeds, in whole points.
    ///
    /// Undone (`slant` taken for false), another category's presets stand there
    /// by the time the pointer is at Gravel Turnout.
    #[test]
    fn the_way_in_from_the_closed_menu_keeps_the_category() {
        for (top, frames) in [(386.0, 12), (386.0, 40), (60.0, 12), (60.0, 40)] {
            for x in [32.0, 45.0, 60.0, 80.0, 100.0] {
                for to in ["Gravel Turnout", "Hillside Drive", "Long Shadows", "Standing Room"] {
                    let mut h = Hand::new();
                    (h.top, h.on) = (top, Some(5));
                    h.go(Vec::new());
                    let from = Pos2::new(12.0 + x, h.control().center().y);
                    h.click(from);
                    assert!(h.is_open());
                    let end = h.at_word(to);
                    for k in 1..=frames {
                        let t = k as f32 / frames as f32;
                        h.moves((from + (end - from) * (t * t * (3.0 - 2.0 * t))).round());
                    }
                    h.go(Vec::new());
                    assert_eq!(h.presets()[1..], ["Gravel Turnout", "Hillside Drive", "Long Shadows", "Standing Room"],
                        "from {x} on a menu at {top} to {to} in {frames} frames");
                    assert_eq!(h.key(Key::Enter), Some(Asked::Load(format!("/p/{to}"))));
                }
            }
        }
    }

    /// **The whole menu from the keyboard.** Shut, left and right step; down
    /// opens it on the preset the panel is on. Open, up and down walk the
    /// presets in the list's order, out of one category into the next and
    /// round the ends; left and right change column; Enter loads what is lit
    /// and Escape loads nothing. The focus is on the control before and after.
    /// And a reader hears every one of them, as the value of the menu that has
    /// the focus.
    #[test]
    fn the_keyboard_walks_the_list() {
        let mut h = Hand::new();
        h.on = Some(3);
        h.go(Vec::new());
        // The left arrow, then the menu.
        h.key(Key::Tab);
        h.key(Key::Tab);
        assert_eq!(h.key(Key::ArrowRight), Some(Asked::Step(1)));
        assert_eq!(h.key(Key::ArrowLeft), Some(Asked::Step(-1)));
        assert_eq!(h.key(Key::ArrowDown), None);
        assert!(h.is_open(), "down did not open it");
        let said = |h: &mut Hand, key: Key| {
            h.heard.clear();
            let asked = h.key(key);
            assert_eq!(asked, None, "{key:?} asked for something");
            h.heard.iter().rev().find_map(|e| match e {
                egui::output::OutputEvent::ValueChanged(i) => i.current_text_value.clone(),
                _ => None,
            })
        };
        // On Ticket Gate, the last of Clean: down goes on into Driven.
        assert_eq!(said(&mut h, Key::ArrowDown).as_deref(), Some("Gravel Turnout"));
        assert_eq!(h.presets()[1], "Gravel Turnout", "the column did not follow");
        assert_eq!(said(&mut h, Key::ArrowLeft).as_deref(), Some("Driven"));
        assert_eq!(said(&mut h, Key::ArrowDown).as_deref(), Some("Ambient"));
        assert_eq!(h.presets()[1], "Dry Lake");
        assert_eq!(said(&mut h, Key::ArrowRight).as_deref(), Some("Dry Lake"));
        for name in ["Outer Loop", "Mine", "Sunday", "Front Door", "Morning Downbeat"] {
            assert_eq!(said(&mut h, Key::ArrowDown).as_deref(), Some(name));
        }
        assert_eq!(said(&mut h, Key::ArrowUp).as_deref(), Some("Front Door"));
        assert_eq!(said(&mut h, Key::ArrowUp).as_deref(), Some("Sunday"));
        assert_eq!(h.key(Key::Enter), Some(Asked::Load("/p/Sunday".to_owned())));
        assert!(!h.is_open(), "Enter left the list open");
        assert_eq!(h.key(Key::ArrowRight), Some(Asked::Step(1)), "the focus went with the list");
        h.key(Key::ArrowUp);
        assert!(h.is_open());
        h.key(Key::Escape);
        assert!(!h.is_open(), "Escape left the list open");
        assert_eq!(h.key(Key::ArrowRight), Some(Asked::Step(1)), "Escape took the focus");
    }

    /// **A wheel lights what it brings under the pointer**, which has not
    /// moved: what is lit is what a click or Enter loads.
    ///
    /// Undone (`rolls` left at 0), "Own 03" stays lit, five rows away.
    #[test]
    fn a_wheel_lights_what_it_brings_under_the_pointer() {
        let mut h = Hand::new();
        h.rows.extend((0..90).map(|i| saved(&format!("Own {i:02}"), "")));
        h.on = Some(11);
        h.open();
        let (at, next) = (h.at_word("Own 03"), h.at_word("Own 04"));
        h.moves(at);
        let delta = Vec2::new(0.0, -5.0 * (next.y - at.y));
        let (unit, modifiers) = (egui::MouseWheelUnit::Point, egui::Modifiers::NONE);
        h.go(vec![egui::Event::MouseWheel { unit, delta, modifiers }]);
        for _ in 0..20 {
            h.go(Vec::new());
        }
        assert!((h.at_word("Own 08").y - at.y).abs() < 2.0, "the list did not scroll by five");
        assert_eq!(h.key(Key::Enter), Some(Asked::Load("/p/Own 08".to_owned())));
    }

    /// A rescan can find the folder emptied from outside while the list is
    /// open over it.
    ///
    /// Undone (`gone` always false), the list stands open with nothing in it.
    #[test]
    fn a_list_with_nothing_left_in_it_shuts() {
        let mut h = Hand::new();
        h.on = Some(0);
        h.open();
        assert!(h.is_open());
        h.rows.clear();
        h.on = None;
        h.go(Vec::new());
        assert!(!h.is_open(), "the list stands open with nothing in it");
    }

    /// **A list opened with the pointer takes no focus**, so Space is still
    /// the transport's and what is being chosen can be heard; the arrow keys
    /// and Enter work in it all the same.
    ///
    /// Undone (the focus asked for as it opens), the window wants the
    /// keyboard and keeps Space.
    #[test]
    fn a_list_opened_with_the_pointer_leaves_space_alone() {
        let mut h = Hand::new();
        h.on = Some(0);
        h.open();
        assert!(!h.ctx.wants_keyboard_input(), "the open list keeps the keyboard");
        assert_eq!(h.key(Key::Space), None);
        assert!(h.is_open(), "Space shut the list");
        assert_eq!(h.key(Key::ArrowDown), None);
        assert_eq!(h.key(Key::Enter), Some(Asked::Load("/p/Morning Downbeat".to_owned())));
        assert!(!h.ctx.wants_keyboard_input());
    }

    /// **A pointer left lying on a category does not fight the keyboard**: the
    /// keys walk away from it and it lights nothing until it moves.
    ///
    /// Undone (`way` kept in `by_hand`), a moment later the pointer has
    /// "rested" and its category is lit again.
    #[test]
    fn a_pointer_left_lying_does_not_fight_the_keys() {
        let mut h = Hand::new();
        h.on = Some(3);
        h.open();
        let at = h.at_word("Clean");
        h.moves(at);
        h.go(Vec::new());
        h.key(Key::ArrowRight);
        h.key(Key::ArrowDown);
        assert_eq!(h.presets()[1], "Gravel Turnout");
        for _ in 0..5 {
            h.after(0.1, Vec::new());
        }
        assert_eq!(h.presets()[1], "Gravel Turnout", "the resting pointer took the list back");
        assert_eq!(h.key(Key::Enter), Some(Asked::Load("/p/Gravel Turnout".to_owned())));
    }

    /// **The keys bring what they light into view**, down a list of a hundred,
    /// up it, and round its ends.
    ///
    /// Undone (`reveal` left false in `by_hand`), "Own 12" is lit below the
    /// list's foot; with the scroll animated, as egui does unless told, it is
    /// for the first frames.
    #[test]
    fn the_keys_bring_the_lit_row_into_view() {
        let mut h = Hand::new();
        h.rows.extend((0..90).map(|i| saved(&format!("Own {i:02}"), "")));
        h.on = Some(11);
        h.open();
        let mut lit = 11usize;
        for (key, times) in [(Key::ArrowDown, 40), (Key::ArrowUp, 45), (Key::ArrowUp, 9)] {
            for _ in 0..times {
                h.key(key);
                lit = (lit + if key == Key::ArrowDown { 1 } else { h.rows.len() - 1 }) % h.rows.len();
                let (name, list) = (h.rows[lit].name.clone(), h.list());
                let seen =
                    h.words.iter().any(|w| w.text == name && w.clip.intersect(list).expand(1.0).contains_rect(w.at));
                assert!(seen, "{name:?} is lit out of view");
            }
        }
        assert_eq!(lit, 99, "the walk did not go round the end");
    }

    /// **The list looks the same whatever egui takes the system for.** egui
    /// builds a popup from the context's own style, light or dark as the
    /// system is, and only the window is dressed in the theme; so the scroll
    /// bar of a long list would be stock.
    ///
    /// And the bar is there before anything is near it, or nothing would say
    /// that the list goes on.
    ///
    /// Undone (the list's `.style` left out), the two pictures differ; with the
    /// bar left dormant as egui has it, there is none until a pointer comes.
    #[test]
    fn a_long_list_wears_its_strip_in_a_dark_system_and_a_light_one() {
        let drawn = [egui::Theme::Dark, egui::Theme::Light].map(|system| {
            let mut h = Hand::new();
            h.ctx.set_theme(system);
            h.rows.extend((0..90).map(|i| saved(&format!("Own {i:02}"), "")));
            h.on = Some(40);
            h.open();
            // With the pointer elsewhere, and then over the bar, which is thin
            // until something is near it.
            let list = h.list();
            [Pos2::new(550.0, 20.0), list.right_bottom() - Vec2::new(4.0, 30.0)].map(|at| {
                for _ in 0..4 {
                    h.moves(at);
                }
                let fills: Vec<(Rect, Color32)> = h
                    .shapes
                    .iter()
                    .filter_map(|cs| match &cs.shape {
                        Shape::Rect(r) if r.fill.a() > 0 => Some((r.rect, r.fill)),
                        _ => None,
                    })
                    .collect();
                let bar = fills.iter().any(|(r, _)| r.width() < 12.0 && r.height() > 10.0 && list.contains_rect(*r));
                assert!(bar, "no scroll bar with the pointer at {at:?}: {fills:?}");
                fills
            })
        });
        assert_eq!(drawn[0], drawn[1]);
    }

    /// **The list is inside its window and off its control, at every size a
    /// face can be dragged to**, wherever the strip stands in it. It is
    /// never taller than the window less 24, and what does not fit scrolls: the
    /// lit preset is in view.
    ///
    /// Undone (`place` holding the height to the window alone), a long list
    /// covers its control; with the scroll area at the 64 points egui keeps it
    /// to, the lowest window's last row is under the list's foot.
    #[test]
    fn the_list_stays_in_the_window_and_off_the_control() {
        let mut bad: Vec<String> = Vec::new();
        for (w, h_) in [(340.0, 480.0), (360.0, 400.0), (400.0, 360.0), (600.0, 440.0), (900.0, 560.0), (320.0, 150.0)] {
            for top in [2.0, 0.4 * h_, h_ - 34.0] {
                for many in [false, true] {
                    let mut h = Hand::at(FontChoice::default(), bone(), Vec2::new(w, h_));
                    h.top = top;
                    if many {
                        h.rows.extend((0..90).map(|i| saved(&format!("Own {i:02}"), "")));
                    }
                    let last = h.rows.len() - 1;
                    h.on = Some(last);
                    h.open();
                    h.go(Vec::new());
                    let at = format!("{w}x{h_}, strip at {top}, {} rows", h.rows.len());
                    let (list, control) = (h.list(), h.control());
                    if !Rect::from_min_size(Pos2::ZERO, h.size).contains_rect(list) {
                        bad.push(format!("{at}: the list is at {list:?}"));
                    }
                    if list.intersects(control.shrink(1.5)) {
                        bad.push(format!("{at}: the list {list:?} is over its control {control:?}"));
                    }
                    if list.height() > h_ - 24.0 {
                        bad.push(format!("{at}: the list is {} tall", list.height()));
                    }
                    let name = &h.rows[last].name;
                    let shown = h
                        .words
                        .iter()
                        .any(|w| w.text == *name && w.clip.intersect(list).expand(1.0).contains_rect(w.at));
                    if !shown {
                        bad.push(format!("{at}: {name:?} is out of view"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "the open list:\n  {}", bad.join("\n  "));
    }

    /// **Every ink in the open menu reads on its own ground**, on every theme
    /// in both modes and in all three fonts: the names, the categories, the
    /// Delete, with a row lit and with a category lit, and the closed menu and
    /// its arrows under the pointer and pressed. Nothing on it is cut off by
    /// what holds it, and an arrow under the pointer does not look like one at
    /// rest. On the colour a plugin's window has, which is not the band's.
    ///
    /// Undone (`surface_of` holding the raised and the lit colour to the ink
    /// alone), a lit arrow is 1.00:1 from one at rest on Stillwater.
    #[test]
    fn every_ink_in_the_menu_reads_on_its_own_ground() {
        let mut bad: Vec<String> = Vec::new();
        for theme in crate::theme::factory() {
            for dark in [false, true] {
                let mut set = crate::settings::Settings::default();
                theme.apply(&mut set);
                set.dark_mode = dark;
                let s = surface_of(crate::recorder_panel::panel_face(&set));
                // The triangles, the marks and every word are the one ink, and
                // these are the grounds they land on.
                for (what, ground) in [("at rest", s.raised), ("lit", s.hover), ("pressed", s.well), ("shut", s.bg)] {
                    let r = contrast_ratio(s.ink, ground);
                    if r < 4.5 {
                        bad.push(format!("{} {dark}: {what} {r:.2}:1", theme.name));
                    }
                }
                // Under the pointer, with the focus, or open: only the ground
                // says so.
                let lit = contrast_ratio(s.hover, s.raised);
                if lit < 1.14 {
                    bad.push(format!("{} {dark}: a lit arrow is {lit:.2}:1 from one at rest", theme.name));
                }
                for font in fit::FONTS {
                    let mut h = Hand::at(font, s, Vec2::new(340.0, 420.0));
                    h.on = Some(5);
                    h.delete = true;
                    h.open();
                    for lit in ["Standing Room", "Clean"] {
                        let at = h.at_word(lit);
                        h.moves(at);
                        h.go(Vec::new());
                        let seen = h.words.iter().filter(|w| h.list().contains(w.at.center())).count();
                        if seen < 8 {
                            bad.push(format!("{} {dark} {}: {seen} words with {lit} lit", theme.name, font.key()));
                        }
                        for w in &h.words {
                            let r = contrast_ratio(w.ink, w.ground);
                            let says = format!("{} {dark} {}: {:?}", theme.name, font.key(), w.text);
                            if r < 4.5 {
                                bad.push(format!("{says} reads {r:.2}:1 on {:?}", w.ground));
                            }
                            if !w.clip.expand(1.0).contains_rect(w.at) {
                                bad.push(format!("{says} is cut off"));
                            }
                        }
                    }
                }
            }
        }
        bad.dedup();
        assert!(bad.is_empty(), "the preset menu:\n  {}", bad.join("\n  "));
    }

    /// **The Delete stands on the lit row and on no other**, and asks for that
    /// row's file; the rest of the row still loads it, and a menu that offers
    /// no delete has none.
    #[test]
    fn the_delete_is_the_lit_rows() {
        let mut h = Hand::new();
        h.on = Some(4);
        h.delete = true;
        h.open();
        let at = h.at_word("Long Shadows");
        h.moves(at);
        h.go(Vec::new());
        let deletes: Vec<Rect> = h.words.iter().filter(|w| w.text == "Delete").map(|w| w.at).collect();
        assert_eq!(deletes.len(), 1, "{:?}", h.texts());
        assert!((deletes[0].center().y - at.y).abs() < 2.0, "the Delete is on another row");
        assert_eq!(h.click(deletes[0].center()), Some(Asked::Delete("/p/Long Shadows".to_owned())));
        assert!(!h.is_open(), "the list stands in front of the question");
        h.open();
        let at = h.at_word("Hillside Drive");
        assert_eq!(h.click(at), Some(Asked::Load("/p/Hillside Drive".to_owned())));
        h.delete = false;
        h.open();
        let at = h.at_word("Long Shadows");
        h.moves(at);
        h.go(Vec::new());
        assert!(h.word("Delete").is_none());
        assert_eq!(h.key(Key::Delete), None, "a menu that offers no delete has a key for one");
    }

    /// **The Delete is reached without a pointer, and by touch.** The Delete
    /// key and Backspace ask for the row the keys have lit; over a category
    /// they ask for nothing. A finger held on a row lights it without loading
    /// it, and leaves the list open with the row's Delete there to tap.
    ///
    /// Undone (the two keys left out of `keys`), the list stands open with
    /// nothing asked.
    #[test]
    fn the_delete_is_reached_by_key_and_by_touch() {
        for key in [Key::Delete, Key::Backspace] {
            let mut h = Hand::new();
            (h.on, h.delete) = (Some(3), true);
            h.go(Vec::new());
            h.key(Key::Tab);
            h.key(Key::Tab);
            h.key(Key::ArrowDown);
            h.key(Key::ArrowLeft);
            assert_eq!(h.key(key), None, "a category was asked to be deleted");
            h.key(Key::ArrowRight);
            h.key(Key::ArrowDown);
            assert_eq!(h.key(key), Some(Asked::Delete("/p/Gravel Turnout".to_owned())));
            assert!(!h.is_open(), "the list stands in front of the question");
        }

        let mut h = Hand::new();
        (h.on, h.delete) = (Some(4), true);
        h.open();
        let touch = |pos: Pos2, phase: egui::TouchPhase| {
            let (device_id, id) = (egui::TouchDeviceId(0), egui::TouchId(1));
            let mut events = vec![egui::Event::Touch { device_id, id, phase, pos, force: None }];
            match phase {
                egui::TouchPhase::Start => events.extend(button(pos, true)),
                egui::TouchPhase::End => {
                    events.extend(button(pos, false));
                    events.push(egui::Event::PointerGone);
                }
                _ => {}
            }
            events
        };
        let at = h.at_word("Long Shadows");
        assert_eq!(h.go(touch(at, egui::TouchPhase::Start)), None);
        for _ in 0..12 {
            assert_eq!(h.after(0.1, Vec::new()), None);
        }
        assert_eq!(h.go(touch(at, egui::TouchPhase::End)), None, "a held row was loaded");
        h.go(Vec::new());
        assert!(h.is_open());
        let delete = h.at_word("Delete");
        assert!((delete.y - at.y).abs() < 2.0, "the Delete is on another row");
        let asked = [egui::TouchPhase::Start, egui::TouchPhase::End].map(|phase| h.go(touch(delete, phase)));
        assert_eq!(asked, [None, Some(Asked::Delete("/p/Long Shadows".to_owned()))]);
    }

    /// **The list opens where there is more room, and the words about a preset
    /// stand at its far end from the strip**: a strip in the middle of its
    /// window has the list hanging down and the words under it, so neither
    /// the knobs over the strip nor the strip itself is covered; one at the
    /// foot has both over it.
    ///
    /// Undone (`place` putting the list over the strip wherever it fits), it
    /// covers the knobs; with `beside` trying over the list first, the words
    /// about a hanging one stand on the strip.
    #[test]
    fn the_list_hangs_down_from_a_strip_with_room_under_it() {
        for (top, hangs) in [(200.0, true), (446.0, false)] {
            let mut h = Hand::at(FontChoice::default(), bone(), Vec2::new(400.0, 480.0));
            (h.top, h.on) = (top, Some(0));
            h.rows.truncate(8);
            h.open();
            let at = h.at_word("Long Shadows");
            for _ in 0..4 {
                h.moves(at);
            }
            let (list, strip) = (h.list(), h.control().shrink(1.5));
            let about = h.word("what Long Shadows is").unwrap_or_else(|| panic!("{:?}", h.texts())).at;
            let order = if hangs { [strip, list, about] } else { [about, list, strip] };
            assert!(order.windows(2).all(|p| p[0].bottom() <= p[1].top()), "strip at {top}: {order:?} from the top");
        }
    }

    /// **What a preset is, on hover, inside a category too**; and of a name
    /// too long for its column, the whole of it.
    #[test]
    fn a_preset_in_a_category_says_what_it_is() {
        let mut h = Hand::new();
        let long = "The one from the second evening, with the window open";
        h.rows[5].name = long.to_owned();
        h.on = Some(4);
        h.open();
        let at = h.at_word("Long Shadows");
        for _ in 0..4 {
            h.moves(at);
        }
        // Over the list, off every row of it.
        let list = h.list();
        let about = h.word("what Long Shadows is").unwrap_or_else(|| panic!("{:?}", h.texts())).at;
        assert!(about.bottom() <= list.top(), "the words {about:?} stand on the list {list:?}");
        let cut = h.words.iter().find(|w| w.text.ends_with('\u{2026}') && long.starts_with(w.text.trim_end_matches('\u{2026}')) && w.at.top() < h.top);
        let at = cut.expect("the long name is not in the list").at.center();
        for _ in 0..4 {
            h.moves(at);
        }
        assert!(h.word(long).is_some(), "a cut name is told nowhere: {:?}", h.texts());
    }

    /// **A reader hears which arrow it is on, and after a step the name it
    /// landed on**, from the arrow and from the menu both.
    #[test]
    fn a_reader_hears_the_step_land() {
        let mut h = Hand::new();
        h.on = Some(1);
        h.go(Vec::new());
        h.key(Key::Tab);
        let labels = |h: &Hand| -> Vec<(Option<String>, Option<String>)> {
            h.heard.iter().map(|e| (e.widget_info().label.clone(), e.widget_info().current_text_value.clone())).collect()
        };
        let pair = |l: &str, v: &str| (Some(l.to_owned()), Some(v.to_owned()));
        assert_eq!(labels(&h), vec![pair("previous preset", "Morning Downbeat")]);
        h.key(Key::Tab);
        h.key(Key::Tab);
        assert_eq!(labels(&h)[1..], [pair("preset", "Morning Downbeat"), pair("next preset", "Morning Downbeat")]);
        // Pressed, and the app lands the next one.
        assert_eq!(h.key(Key::Enter), Some(Asked::Step(1)));
        h.heard.clear();
        h.on = Some(2);
        h.go(Vec::new());
        assert_eq!(labels(&h), vec![pair("preset", "Room Twelve")], "the step was not told");
    }
}
