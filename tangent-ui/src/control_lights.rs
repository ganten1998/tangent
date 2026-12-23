//! **What a person sees and presses while they assign a controller**
//! (`docs/design/midi-assign.md`): the lit controls, the words on them, and
//! the press that picks one and reaches nothing else.
//!
//! # A press that picks
//!
//! Half of this app reads the pointer straight off the input: the keys of the
//! piano, the faders, the pads, a plugin's curve. A layer over them stops an
//! egui widget and none of those. So the press is taken out of the input
//! before anybody reads it: [`Lights`] is an egui plugin, which is given every
//! window's raw input before its pass begins. No surface has to know that a
//! person is assigning, and a surface that is added later cannot forget.
//!
//! **A window says each pass what a press on it means** in the next one
//! ([`shut`], [`open`]): the parts that are shut, with the controls that are lit
//! there, and the parts that go on working (the bar of a window, a menu, the
//! small window that says what to do). A window that says nothing is free. So
//! a question that comes up in a window that was shut works at once, and
//! nothing has to be opened again when the mode ends.
//!
//! # The key that begins and ends it
//!
//! Every window is heard for it ([`hear_the_chord`]), since the one that has
//! the keyboard keeps it from the others, and what was heard is one flag the
//! app takes once a frame. Where several windows share one keyboard each of
//! them hears the press, and it is still one press.
//!
//! # What is drawn
//!
//! The controls are left as they are and the rest is dimmed a little, so what
//! is lit is lit by being itself. Over a control only what says something is
//! drawn: a hair round it, the word of the knob that has it, the ring of the
//! one that is picked, the mark of a knob that waits.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, FontId, Id, Key, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, ViewportId};

use crate::control_name::ControlName;
use crate::desk_id::{SeatBay, TrackId};
use crate::fonts;
use crate::recorder_panel::{luminance, INK_DARK, INK_LIGHT};
use crate::shell::Chrome;

/// A lit control and where it is, in the points of its window.
pub(crate) type Spot = (Rect, ControlName);

/// What a person did while assigning, for the app to answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Did {
    /// Pressed a lit control.
    Pick(ControlName),
    /// Pressed something that is not lit.
    Nothing,
    /// Asked for the main menu here, in the main window's points.
    Menu(Pos2),
    /// Escape.
    Leave,
}

/// **What the app says once a frame**, for whoever draws a window: a window's
/// body does not know the app.
#[derive(Clone)]
pub(crate) struct Sheet {
    /// A person is assigning. When not, only [`Self::waits`] is drawn.
    pub on: bool,
    pub picked: Option<ControlName>,
    /// The control the keyboard is on.
    pub focus: Option<ControlName>,
    /// The words on the controls that have a knob.
    pub words: Vec<(ControlName, String)>,
    /// The knobs that wait for their control.
    pub waits: Vec<Wait>,
    /// The track the Keys window shows.
    pub keys: Option<TrackId>,
    /// And the bay that instrument stands in.
    pub keys_bay: Option<SeatBay>,
    pub look: Look,
}

/// **A knob that has not taken hold yet**: where it stands and where its
/// control does, both 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Wait {
    pub on: ControlName,
    pub knob: f32,
    pub control: f32,
}

/// The colours, all from the theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
    /// What a word is written on, with and round: a window's own bar, which
    /// is legible on every theme.
    pub tag: Chrome,
    /// The theme's own colour for what is live.
    pub accent: Color32,
}

/// One part of a window.
struct Part {
    at: Rect,
    /// Higher parts lie over lower ones; among equals the later one does.
    level: u8,
    what: Means,
}

enum Means {
    /// A press here picks what is under it and goes no further.
    Shut(Vec<Spot>),
    /// A press here means what it always does. `escape`: so does that key,
    /// which puts away what lies here before it ends the mode.
    Open { escape: bool },
}

/// The levels of [`Part`].
pub(crate) const CANVAS: u8 = 0;
pub(crate) const WINDOW: u8 = 1;
pub(crate) const OVER: u8 = 2;

/// See the module.
#[derive(Default)]
pub(crate) struct Lights {
    sheet: Option<Arc<Sheet>>,
    /// What each window said in its last pass. Taken by the next one.
    parts: HashMap<ViewportId, Vec<Part>>,
    did: Vec<(ViewportId, Did)>,
    /// The buttons whose press was taken: their release goes the same way,
    /// also when the mode has ended between the two.
    buttons: Vec<egui::PointerButton>,
    /// The same of keys. A held key repeats, and the Escape that ended the
    /// mode must not go on to close a window.
    keys: Vec<Key>,
}

impl Lights {
    fn on(&self) -> bool {
        self.sheet.as_ref().is_some_and(|s| s.on)
    }

    /// Whether this event may go on to the window.
    fn passes(&mut self, window: ViewportId, parts: &[Part], event: &egui::Event) -> bool {
        // Nothing was said, or nobody is assigning: only what is owed to a
        // press that was taken before is still taken.
        let live = self.on() && !parts.is_empty();
        match event {
            egui::Event::PointerButton { button, pressed: false, .. } => {
                let taken = self.buttons.iter().position(|b| b == button);
                if let Some(at) = taken {
                    self.buttons.swap_remove(at);
                }
                taken.is_none()
            }
            egui::Event::PointerButton { pos, button, pressed: true, .. } if live => {
                let Some(Means::Shut(spots)) = parts.iter().rev().find(|p| p.at.contains(*pos)).map(|p| &p.what)
                else {
                    return true;
                };
                let did = match button {
                    egui::PointerButton::Primary => at(spots, *pos).map_or(Did::Nothing, Did::Pick),
                    egui::PointerButton::Secondary => Did::Menu(*pos),
                    _ => Did::Nothing,
                };
                self.did.push((window, did));
                self.buttons.push(*button);
                false
            }
            egui::Event::Key { key, pressed: false, .. } => {
                let taken = self.keys.iter().position(|k| k == key);
                if let Some(at) = taken {
                    self.keys.swap_remove(at);
                }
                taken.is_none()
            }
            egui::Event::Key { key, repeat: true, .. } if self.keys.contains(key) => false,
            egui::Event::Key { key, pressed: true, modifiers, .. } if live && !modifiers.any() => {
                let own = parts.iter().any(|p| matches!(p.what, Means::Open { escape: true }));
                let focus = self.sheet.as_ref().and_then(|s| s.focus);
                let did = match (key, focus) {
                    (Key::Escape, _) if !own => Did::Leave,
                    // The keys that press what has the focus, taken here
                    // because Space is the transport's and Enter an editor's.
                    (Key::Enter | Key::Space, Some(c)) => Did::Pick(c),
                    _ => return true,
                };
                self.did.push((window, did));
                self.keys.push(*key);
                false
            }
            _ => true,
        }
    }
}

impl egui::Plugin for Lights {
    fn debug_name(&self) -> &'static str {
        "tangent control lights"
    }

    fn input_hook(&mut self, input: &mut egui::RawInput) {
        let window = input.viewport_id;
        let mut parts = self.parts.remove(&window).unwrap_or_default();
        parts.sort_by_key(|p| p.level);
        input.events.retain(|e| self.passes(window, &parts, e));
    }
}

/// The lit control at `p`. The later of two that overlap lies on top.
fn at(spots: &[Spot], p: Pos2) -> Option<ControlName> {
    spots.iter().rev().find(|(r, _)| r.contains(p)).map(|(_, c)| *c)
}

// ── What the app says and asks ──────────────────────────────────────────────

/// **What this frame's windows draw and take**, or `None`: nothing at all.
/// Until the first sheet this module is not in the context.
pub(crate) fn say(ctx: &egui::Context, sheet: Option<Sheet>) {
    if sheet.is_some() && ctx.plugin_opt::<Lights>().is_none() {
        ctx.add_plugin(Lights::default());
    }
    ctx.with_plugin::<Lights, _>(|l| {
        if !sheet.as_ref().is_some_and(|s| s.on) {
            l.parts.clear();
            l.did.clear();
        }
        l.sheet = sheet.map(Arc::new);
    });
}

/// What was done since this was last asked, and in which window.
pub(crate) fn done(ctx: &egui::Context) -> Vec<(ViewportId, Did)> {
    ctx.with_plugin::<Lights, _>(|l| std::mem::take(&mut l.did)).unwrap_or_default()
}

/// Whether a person is assigning, for whoever draws a window.
pub(crate) fn on(ctx: &egui::Context) -> bool {
    ctx.with_plugin::<Lights, _>(|l| l.on()).unwrap_or(false)
}

fn sheet(ctx: &egui::Context) -> Option<Arc<Sheet>> {
    ctx.with_plugin::<Lights, _>(|l| l.sheet.clone()).flatten()
}

fn lay(ctx: &egui::Context, part: Part) {
    let window = ctx.viewport_id();
    ctx.with_plugin::<Lights, _>(|l| {
        if l.on() {
            l.parts.entry(window).or_default().push(part);
        }
    });
}

/// **A press in `at` goes on as always.** `escape`: what is here puts itself
/// away on that key.
pub(crate) fn open(ctx: &egui::Context, at: Rect, level: u8, escape: bool) {
    lay(ctx, Part { at, level, what: Means::Open { escape } });
}

/// **A press in `at` picks**: one of `spots`, or nothing.
pub(crate) fn shut(ctx: &egui::Context, at: Rect, level: u8, spots: Vec<Spot>) {
    lay(ctx, Part { at, level, what: Means::Shut(spots) });
}

/// Where the press of Ctrl/Cmd+Shift+A waits for the app.
fn chord_id() -> Id {
    Id::new("tangent assign chord")
}

/// **The key that begins to assign, pressed in this window**, whichever it is:
/// the bar of every window with one asks, and every panel in a window of its
/// own. The main window reads it with its other chords and says so with
/// [`the_chord_was_pressed`].
///
/// Not while a field is typed into. A widget that has the focus otherwise is
/// no reason: with a screen reader something always has it.
pub(crate) fn hear_the_chord(ctx: &egui::Context) {
    let typing = ctx.memory(|m| m.focused()).is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
    let pressed = |e: &egui::Event| {
        matches!(e, egui::Event::Key { key: Key::A, pressed: true, repeat: false, modifiers, .. }
            if (modifiers.ctrl || modifiers.command) && modifiers.shift && !modifiers.alt)
    };
    if !typing && ctx.input(|i| i.events.iter().any(pressed)) {
        the_chord_was_pressed(ctx);
    }
}

/// See [`hear_the_chord`].
pub(crate) fn the_chord_was_pressed(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(chord_id(), true));
    ctx.request_repaint_of(ViewportId::ROOT);
}

/// Whether it was pressed anywhere since this was last asked.
pub(crate) fn take_the_chord(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(chord_id())).unwrap_or(false)
}

// ── Drawing ─────────────────────────────────────────────────────────────────

/// **A whole window or canvas**: lit, dimmed, and shut. Outside the mode it is
/// the marks of the knobs that wait and nothing else.
///
/// Called last in the window's pass, so that nothing of the window's own is
/// drawn over it.
pub(crate) fn over(ui: &egui::Ui, whole: Rect, level: u8, spots: Vec<Spot>) {
    picture(ui, whole, &spots);
    shut(ui.ctx(), whole, level, spots);
}

/// **A panel in a window of its own**, whose top strip is the bar it is
/// carried and closed by: the strip goes on working, or the window could not
/// be moved out of the way of what is to be picked. `not` are the buttons on
/// it that are no part of a bar. `grip` says that it is sized by its corner,
/// where a window that is not has more of its panel.
pub(crate) fn under_its_strip(ui: &egui::Ui, strip: Rect, not: &[Rect], grip: bool, spots: Vec<Spot>) {
    let whole = ui.max_rect();
    over(ui, whole.with_min_y(strip.bottom()), WINDOW, spots);
    if on(ui.ctx()) {
        for r in not.iter().filter(|r| r.is_positive()) {
            over(ui, *r, WINDOW, Vec::new());
        }
        if grip {
            open(ui.ctx(), crate::detached::grip_rect(whole), WINDOW, false);
        }
    }
}

/// The picture of it alone: a press here goes on as always.
pub(crate) fn picture(ui: &egui::Ui, whole: Rect, spots: &[Spot]) {
    if let Some(sheet) = sheet(ui.ctx()) {
        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| whole.contains(*p) && ui.clip_rect().contains(*p));
        draw(ui.painter(), whole, spots, hover, &sheet);
    }
}

/// The track the Keys window shows, and the bay of its Keys, as the app said.
pub(crate) fn keys_shown(ctx: &egui::Context) -> (Option<TrackId>, Option<SeatBay>) {
    sheet(ctx).map_or((None, None), |s| (s.keys, s.keys_bay))
}

/// How much of the ground is taken from what is not lit. On a light theme a
/// little darkness goes a long way: the same amount as on a dark one turned
/// the sheet music grey.
pub(crate) fn veil(look: &Look) -> Color32 {
    let light = luminance(look.tag.bar) > 0.18;
    Color32::from_black_alpha(if light { 60 } else { 104 })
}

fn draw(painter: &Painter, whole: Rect, spots: &[Spot], hover: Option<Pos2>, sheet: &Sheet) {
    let look = &sheet.look;
    if sheet.on {
        let holes: Vec<Rect> = spots.iter().map(|(r, _)| *r).collect();
        painter.add(shade(whole, &holes, veil(look)));
        for (r, _) in spots {
            hair(painter, *r);
        }
        let under = hover.and_then(|p| at(spots, p));
        // One control can be in a window twice, and is lit in both places.
        for (r, c) in spots {
            if sheet.picked == Some(*c) || sheet.focus == Some(*c) {
                crate::a11y::draw_focus_ring(painter, *r, look.accent);
            } else if under == Some(*c) {
                painter.rect_stroke(r.expand(1.0), 2.0, Stroke::new(1.0_f32, INK_LIGHT), StrokeKind::Middle);
                painter.rect_stroke(r.expand(2.0), 2.0, Stroke::new(1.0_f32, INK_DARK), StrokeKind::Middle);
            }
        }
        for (at, word) in tags(painter, whole, spots, &sheet.words) {
            tag(painter, at, &word, look);
        }
    }
    for w in &sheet.waits {
        for (r, _) in spots.iter().filter(|(_, c)| *c == w.on) {
            waiting(painter, *r, w, look);
        }
    }
}

/// **The hair round a control that can be assigned**: a light line inside a
/// dark one, both thin and half there. One of the two shows on any ground.
pub(crate) fn hair_lines() -> [Color32; 2] {
    [INK_LIGHT.gamma_multiply(0.55), INK_DARK.gamma_multiply(0.55)]
}

fn hair(painter: &Painter, r: Rect) {
    for (line, by) in hair_lines().into_iter().zip([0.5, 1.5]) {
        painter.rect_stroke(r.expand(by), 2.0, Stroke::new(1.0_f32, line), StrokeKind::Middle);
    }
}

/// **`whole` in one colour but for the holes.**
///
/// One mesh of rectangles that share their edges exactly. Drawn one by one
/// each would be softened at its rim, and two soft rims beside each other are
/// a line across the window.
fn shade(whole: Rect, holes: &[Rect], colour: Color32) -> Shape {
    let holes: Vec<Rect> = holes.iter().map(|r| r.intersect(whole)).filter(Rect::is_positive).collect();
    let mut rows: Vec<f32> = holes.iter().flat_map(|r| [r.top(), r.bottom()]).collect();
    rows.extend([whole.top(), whole.bottom()]);
    rows.sort_by(f32::total_cmp);
    rows.dedup();
    let mut mesh = Mesh::default();
    for row in rows.windows(2) {
        let [top, bottom] = *row else { continue };
        let mid = (top + bottom) * 0.5;
        let mut across: Vec<(f32, f32)> =
            holes.iter().filter(|r| r.top() < mid && mid < r.bottom()).map(|r| (r.left(), r.right())).collect();
        across.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut x = whole.left();
        for (left, right) in across.into_iter().chain([(whole.right(), whole.right())]) {
            if left > x {
                mesh.add_colored_rect(Rect::from_min_max(Pos2::new(x, top), Pos2::new(left, bottom)), colour);
            }
            x = x.max(right);
        }
    }
    Shape::mesh(mesh)
}

/// The size a word on a control is written at.
const TAG_PT: f32 = 8.5;

fn tag_font() -> FontId {
    FontId::new(TAG_PT, fonts::courier_bold())
}

/// **What a word must not lie on**: every text the window has drawn, and the
/// buttons and boxes that are not lit, and a panel or a strip that the control
/// is not on, where the word would be read as one of its own. They are read
/// from the window's own picture, since no panel keeps a list of its labels.
#[derive(Default)]
struct Drawings {
    texts: Vec<Rect>,
    boxes: Vec<Rect>,
    grounds: Vec<Rect>,
}

impl Drawings {
    fn of(painter: &Painter, whole: Rect) -> Self {
        fn walk(shape: &Shape, clip: Rect, out: &mut Drawings) {
            match shape {
                Shape::Vec(all) => all.iter().for_each(|s| walk(s, clip, out)),
                // An empty text says that it is everywhere.
                Shape::Text(t) if !t.galley.text().trim().is_empty() => {
                    out.texts.push(t.visual_bounding_rect().intersect(clip));
                }
                // The size of a button. A panel's ground is larger, and a
                // tick of a scale smaller.
                Shape::Rect(r) if (8.0..=140.0).contains(&r.rect.width()) && (8.0..=40.0).contains(&r.rect.height()) => {
                    out.boxes.push(r.rect.intersect(clip));
                }
                Shape::Rect(r) if r.rect.width() > 40.0 && r.rect.height() > 40.0 && r.fill.is_opaque() => {
                    out.grounds.push(r.rect.intersect(clip));
                }
                _ => {}
            }
        }
        let mut out = Drawings::default();
        painter.ctx().graphics(|g| {
            for s in g.get(painter.layer_id()).into_iter().flat_map(|list| list.all_entries()) {
                walk(&s.shape, s.clip_rect.intersect(whole), &mut out);
            }
        });
        out.texts.retain(Rect::is_positive);
        out.boxes.retain(Rect::is_positive);
        out.grounds.retain(Rect::is_positive);
        out
    }
}

/// How much of `t` lies under these.
fn covered<'a>(t: Rect, by: impl Iterator<Item = &'a Rect>) -> f32 {
    let t = t.shrink(0.5);
    by.map(|r| r.intersect(t)).filter(Rect::is_positive).map(|r| r.area()).sum()
}

/// A word without what goes before its number, for a control as small as a
/// header's knobs. The small window has the whole of it.
fn short(word: &str) -> String {
    let (name, more) = word.strip_suffix(" +").map_or((word, ""), |w| (w, "+"));
    let least = match name.split_once(' ') {
        Some(("CC", n)) => n.to_owned(),
        Some((_, n)) => format!("n{n}"),
        None => name.chars().take(1).collect(),
    };
    least + more
}

/// **Where the words go**, and how much of each is written. The first of these
/// where the word lies on no text, on no other control, on no panel that the
/// control is not on and on no other word:
///
/// * on the control, where it is large enough to be read under it;
/// * beside it;
/// * on the control, shortened. Of one that small a word covers most, and
///   says what it is.
///
/// Where all of them are taken it is the one that covers least.
fn tags(painter: &Painter, whole: Rect, spots: &[Spot], words: &[(ControlName, String)]) -> Vec<(Rect, String)> {
    let mut placed: Vec<(Rect, String)> = Vec::new();
    if words.is_empty() {
        return placed;
    }
    let drawn = Drawings::of(painter, whole);
    for (i, (r, c)) in spots.iter().enumerate() {
        let Some((_, word)) = words.iter().find(|(w, _)| w == c) else {
            continue;
        };
        let room = |word: &str| painter.layout_no_wrap(word.to_owned(), tag_font(), INK_DARK).size() + Vec2::new(6.0, 2.0);
        let within = |centre: Pos2, size: Vec2| {
            let (half, room) = (size * 0.5, whole.shrink(1.0));
            Rect::from_center_size(
                Pos2::new(
                    centre.x.clamp(room.left() + half.x, (room.right() - half.x).max(room.left() + half.x)),
                    centre.y.clamp(room.top() + half.y, (room.bottom() - half.y).max(room.top() + half.y)),
                ),
                size,
            )
        };
        let (wide, row) = (r.width() > r.height(), r.width() > r.height() * 3.0);
        // In the middle of its foot; in the corner of one that is wide, where
        // a knob may be anywhere but there; and at the head of a row, whose
        // names end at its slider and leave that free. Then wherever else.
        let on_it = |size: Vec2| {
            let (left, right) = (r.left() + size.x * 0.5 + 2.0, r.right() - size.x * 0.5 - 2.0);
            let (head, foot) = (r.top() + size.y * 0.5 + 1.0, r.bottom() - size.y * 0.5 - 1.0);
            let mid = r.center();
            let mut at = vec![Pos2::new(mid.x, foot), Pos2::new(right, foot), Pos2::new(left, foot)];
            at.extend([Pos2::new(mid.x, head), Pos2::new(right, head), Pos2::new(left, head)]);
            if row {
                at.insert(0, Pos2::new(left + 1.0, mid.y));
            } else if wide {
                at.swap(0, 1);
            }
            at.into_iter().map(|p| within(p, size)).collect::<Vec<_>>()
        };
        let size = room(word);
        let gap = 2.0 + size.y * 0.5;
        let mut near = [
            Pos2::new(r.center().x, r.bottom() + gap),
            Pos2::new(r.center().x, r.top() - gap),
            Pos2::new(r.right() + 3.0 + size.x * 0.5, r.center().y),
            Pos2::new(r.left() - 3.0 - size.x * 0.5, r.center().y),
        ];
        // Past the end of a row first: what stands under a row is about it.
        if row {
            near.rotate_left(2);
        }
        let roomy = r.height() > size.y * 2.4 && r.width() >= size.x * if wide { 2.0 } else { 1.0 };
        let less = short(word);
        let mut places: Vec<(Rect, &str)> = Vec::new();
        if roomy {
            places.extend(on_it(size).into_iter().map(|t| (t, word.as_str())));
        }
        places.extend(near.map(|p| (within(p, size), word.as_str())));
        // The middle last: the knob is there.
        let small = room(&less);
        places.extend(on_it(small).into_iter().chain([within(r.center(), small)]).map(|t| (t, less.as_str())));
        let cost = |t: Rect| {
            let others = spots.iter().enumerate().filter(|(j, (o, _))| *j != i && o != r).map(|(_, (o, _))| o);
            // A box round the control or on it is the control's own.
            let boxes = drawn.boxes.iter().filter(|b| !b.intersects(r.shrink(1.0)));
            let grounds = drawn.grounds.iter().filter(|g| !g.contains(r.center()));
            covered(t, placed.iter().map(|(o, _)| o)) * 4.0
                + covered(t, drawn.texts.iter()) * 2.0
                + covered(t, others) * 2.0
                + covered(t, boxes)
                // Little beside the rest: on a neighbour's bare ground a word
                // can still be read, and on a label neither of the two can.
                + covered(t, grounds) * 0.1
        };
        let mut best: Option<(f32, Rect, &str)> = None;
        for (t, word) in places {
            let cost = cost(t);
            if best.is_none_or(|(least, ..)| cost < least) {
                best = Some((cost, t, word));
            }
            if cost <= 0.0 {
                break;
            }
        }
        if let Some((_, t, word)) = best {
            placed.push((t, word.to_owned()));
        }
    }
    placed
}

/// A word on its own small ground, so that what it lies on does not matter.
fn tag(painter: &Painter, at: Rect, word: &str, look: &Look) {
    painter.rect_filled(at, 2.0, look.tag.bar);
    painter.rect_stroke(at, 2.0, Stroke::new(1.0_f32, look.tag.edge), StrokeKind::Inside);
    painter.text(at.center(), Align2::CENTER_CENTER, word, tag_font(), look.tag.ink);
}

/// **Where a knob stands that has not reached its control yet**: a bead for
/// the knob and a line for the control, on a track beside a fader and under
/// anything else. They come together as it is turned, and then it has hold.
fn waiting(painter: &Painter, r: Rect, w: &Wait, look: &Look) {
    let upright = r.height() > r.width() * 1.6;
    let (from, to) = if upright {
        (r.left_bottom() + Vec2::new(-4.0, 0.0), r.left_top() + Vec2::new(-4.0, 0.0))
    } else {
        (r.left_bottom() + Vec2::new(0.0, 4.0), r.right_bottom() + Vec2::new(0.0, 4.0))
    };
    let on = |v: f32| from + (to - from) * v.clamp(0.0, 1.0);
    painter.line_segment([from, to], Stroke::new(4.0_f32, INK_DARK));
    painter.line_segment([from, to], Stroke::new(2.0_f32, INK_LIGHT.gamma_multiply(0.55)));
    let half = if upright { Vec2::new(4.0, 0.0) } else { Vec2::new(0.0, 4.0) };
    let line = on(w.control);
    painter.line_segment([line - half, line + half], Stroke::new(3.0_f32, INK_DARK));
    painter.line_segment([line - half, line + half], Stroke::new(1.5_f32, INK_LIGHT));
    painter.circle(on(w.knob), 3.5, look.accent, Stroke::new(1.0_f32, INK_DARK));
    painter.circle_stroke(on(w.knob), 4.5, Stroke::new(1.0_f32, INK_LIGHT));
}

/// **What is left of a control that something lies over**: the largest piece
/// beside it, or `None` when that is less than half and there is nothing worth
/// lighting.
pub(crate) fn uncovered(r: Rect, by: Rect) -> Option<Rect> {
    if !r.intersects(by) {
        return Some(r);
    }
    let area = |r: &Rect| if r.is_positive() { r.area() } else { 0.0 };
    let pieces = [
        Rect::from_min_max(r.min, Pos2::new(by.left().min(r.right()), r.bottom())),
        Rect::from_min_max(Pos2::new(by.right().max(r.left()), r.top()), r.max),
        Rect::from_min_max(r.min, Pos2::new(r.right(), by.top().min(r.bottom()))),
        Rect::from_min_max(Pos2::new(r.left(), by.bottom().max(r.top())), r.max),
    ];
    let most = pieces.into_iter().max_by(|a, b| area(a).total_cmp(&area(b)))?;
    (area(&most) * 2.0 >= r.area()).then_some(most)
}

/// The id of the node a screen reader has for a control. By its name and by
/// which of its places this is, never by where it stands.
pub(crate) fn node_id(c: ControlName, nth: usize) -> Id {
    Id::new(("assign", c, nth))
}

#[cfg(test)]
#[path = "control_lights_tests.rs"]
mod tests;
