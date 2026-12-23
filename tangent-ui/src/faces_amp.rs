//! The amp's face: a combo standing over its pedals, drawn in the app's own
//! hand.
//!
//! **Three things from the top down, in the order the hand meets them.** The
//! control panel is one strip of the kit's dials and rockers with the pilot
//! lamp at its far end; the grille under it is the picture that makes the
//! panel an amp, a quiet cloth with one speaker or two showing through it and
//! the microphone standing on it; and the floor is the pedalboard, seven
//! pedals in the order the signal runs, joined by the cable that comes in at
//! the left and goes up into the amp at the right.
//!
//! **It is flat, and it is nobody's.** Ink on the surface, the theme's own
//! colours, the kit's captions. No script, no plate, no borrowed knob: the
//! circuit is named referentially in docs and never on the panel (the IR-pack
//! legal brief is the naming rule this follows). The dials, the lamps, the
//! footswitches and the microphone are un-themed, as the kit's dial is,
//! because they are objects standing on the panel and are the same object on
//! every one. Everything printed is measured against the ground it lands on.
//!
//! **The table is the engine's, and any prefix of it is a whole panel.** The
//! ids are restated here because this crate cannot see the engine's table
//! ([`P_BRIGHT`] to [`P_OUTPUT`], appended in that order and never moved). A
//! control the push does not carry is not drawn and leaves no hole: the strip
//! shares its width among the controls that are there, a group with nothing
//! in it takes its divider with it, and a face with no cabinet to choose says
//! what the cloth says when the cabinet is off.
//!
//! **Dragging the microphone is the mic control.** Across the cone is where
//! it points ([`P_MIC_POS`]), and away from the cloth is how far off it
//! stands ([`P_MIC_DIST`]), which is drawn as the mic coming down off the
//! cone, growing smaller and throwing its shadow further. The two are one
//! gesture, so they leave as one `FaceAction::SetPair`; a double-click or an
//! alt-click puts both back. The mic is an ordinary focus stop too: the
//! arrows move it, and it says its caption, which is the same line printed in
//! the corner of the cloth. Both halves of that line open as fields.
//!
//! **A pedal is a box, a lamp and a footswitch.** The footswitch takes the
//! pedal out of circuit and puts it back, the lamp says which, and the box
//! opens the pedal's own window STACKED over this one: the picker if the seat
//! is empty, the suite unit's face if it is one of ours, the plugin's native
//! editor if it is a bundle. Alt empties the seat and Shift bypasses it
//! wherever on the box they land, exactly as they do on a rack's bay, because
//! one function (`App::bay_gesture`) decides all of it and the footswitch is
//! only that function's Shift under a name. The modifiers are read from THIS
//! window's own input rather than from the desk's latched pair; see
//! `FaceAction::PedalGesture` for why that is not a detail. A pedal dragged
//! along the board changes places with the one it is dropped on, through the
//! road a rack's bays trade by (`FaceAction::MovePedal`).
//!
//! **A seat has three states and three looks.** Empty is an outline with a
//! plus, the cable hanging on past it to the next pedal there is. In circuit is the pedal in its own
//! colour with its lamp lit. BYPASSED is the same pedal gone quiet, its
//! colour most of the way to the floor it stands on and its lamp out. The
//! name is never struck through: the desk says bypassed with a quieter ground
//! and a quieter name, and a second mark for the one fact would be a second
//! grammar to learn.
//!
//! **Each of our own units has one hue** ([`hue_of`]), so a hand finds the
//! drive by its colour before it has read the word. It is leaned toward the
//! theme's panel and then held by the same two laws every painted surface in
//! this app answers to: it can be told from the panel, and its name can be
//! read on it. A hosted plugin's pedal is neutral, because its colour would
//! be a claim about somebody else's product.
//!
//! **What gives way, and in what order.** The panel asks what room it has
//! before it spends any. The grille takes everything past what the rest
//! needs, so it is the first thing a shrinking window takes back; then the
//! air between the amp and the floor; then the pedals, down to the row of
//! chips this board used to be. A dial never shrinks, and the preset strip
//! `faces::draw` puts under every face is paid for before any of it.
//!
//! **Whose board this is comes from the bay's TRACK (`pedal_board_of` in the
//! app), not from its rack.** A group wears six bays across two seats, and an
//! amp in the second of them wears the same board as one in the first: one
//! board per channel, run once over the summed group.

use crate::control_report::{report, Drawn};
use crate::face::{self, FaceStyle};
use crate::faces::{FaceAction, FaceLive};
use crate::fonts;
use crate::ports::BuiltinFaceParam;
use crate::recorder::AMP_PEDALS;
use crate::recorder_panel::{distinct_surface, surface_of, Surface};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

/// The amp's sentinel path. The string is the contract with the engine's
/// `builtin_fx::AMP_PATH`, exactly as `SUITE_UNITS` documents for the other
/// four: the two crates cannot share the const across the firewall, so a
/// test on each side pins the spelling.
pub const AMP_PATH: &str = "@tangent-amp";

/// The parameter ids, in the engine's `AMP_FACE_PARAMS` order: dense, each
/// its row's index, append-only forever. Restated; see the module header.
pub const P_BRIGHT: u32 = 0;
pub const P_VOLUME: u32 = 1;
pub const P_TREBLE: u32 = 2;
pub const P_MIDDLE: u32 = 3;
pub const P_BASS: u32 = 4;
/// The panel word is the era's; what it is, is amplitude tremolo.
pub const P_VIBRATO: u32 = 5;
pub const P_SPEED: u32 = 6;
pub const P_INTENSITY: u32 = 7;
pub const P_STEREO: u32 = 8;
pub const P_REVERB: u32 = 9;
/// Off, one twelve, two twelves.
pub const P_CAB: u32 = 10;
/// Where across the cone the mic points: 0 at its centre, 1 at its edge.
pub const P_MIC_POS: u32 = 11;
/// How far off the cloth it stands: 0 against it, 1 at thirty centimetres.
pub const P_MIC_DIST: u32 = 12;
pub const P_OUTPUT: u32 = 13;

/// One past the highest id the panel places: what a dense harness numbers
/// its parameters up to (`face::fit::FACES`).
pub const ID_CEILING: usize = 14;

/// The ids with positions, for the shared sweeps.
pub const STEPPED: &[u32] = &[P_BRIGHT, P_VIBRATO, P_CAB];

/// The cabinet's three positions, as the chooser in the corner engraves them.
const CAB_WORDS: &[&str] = &["OFF", "1x12", "2x12"];

/// What the cloth says with no cabinet behind it.
pub const NO_CAB: &str = "no cabinet: put an impulse after the amp";

// ── the control panel ───────────────────────────────────────────────────────

/// What a control on the strip is drawn as.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Rocker,
    Knob,
}

/// One control: its id, its engraved word, and its share of the strip.
#[derive(Clone, Copy, Debug)]
struct Ctl {
    id: u32,
    name: &'static str,
    kind: Kind,
    /// Width in shares of a plain dial's cell.
    w: f32,
}

const fn knob(id: u32, name: &'static str, w: f32) -> Ctl {
    Ctl { id, name, kind: Kind::Knob, w }
}

const fn rocker(id: u32, name: &'static str, w: f32) -> Ctl {
    Ctl { id, name, kind: Kind::Rocker, w }
}

/// **The strip, left to right in the order the signal meets it**: the
/// channel, the spring, the tremolo, and the level it all leaves at. The lamp
/// stands after them. The volume's cell is half as wide again as its
/// neighbours' and its dial fills it, because it is the control this amp is
/// played with and the one a hand should find without reading.
const GROUPS: [&[Ctl]; 4] = [
    &[
        rocker(P_BRIGHT, "BRIGHT", 1.35),
        knob(P_VOLUME, "VOLUME", 1.5),
        knob(P_TREBLE, "TREBLE", 1.05),
        knob(P_MIDDLE, "MIDDLE", 1.05),
        knob(P_BASS, "BASS", 1.0),
    ],
    &[knob(P_REVERB, "REVERB", 1.1)],
    &[
        rocker(P_VIBRATO, "VIBRATO", 1.5),
        knob(P_SPEED, "SPEED", 1.0),
        knob(P_INTENSITY, "INTENSITY", 1.35),
        knob(P_STEREO, "STEREO", 1.05),
    ],
    &[knob(P_OUTPUT, "OUTPUT", 1.1)],
];
/// The lamp's own share.
const LAMP_W: f32 = 1.2;
/// The gap a divider stands in, between two groups.
const GROUP_GAP: f32 = 9.0;
/// How much of its box a dial fills, and how much the volume does.
const DIAL_FILL: f32 = 0.84;
const VOLUME_FILL: f32 = 1.12;

// ── the room, and who gives it up ───────────────────────────────────────────

/// The control panel's height: what two words and a dial a hand can turn
/// come to, and the little more it takes when a window has it to give.
const STRIP_H: f32 = 92.0;
const STRIP_GROWS: f32 = 18.0;
/// The amp's shell, showing round the strip and the cloth.
const RIM: f32 = 7.0;
/// The cloth: the least it is a picture at, and the height past which the
/// strip and the pedals grow with it.
const GRILLE_LEAST: f32 = 84.0;
const GRILLE_FULL: f32 = 200.0;
/// The air between the amp and the floor, where the cable rises.
const AIR: f32 = 16.0;
const AIR_LEAST: f32 = 6.0;
/// A pedal at its full height, how much more it takes, and the shortest that
/// still holds a lamp, a name and a footswitch one above another.
const PEDAL_H: f32 = 88.0;
const PEDAL_GROWS: f32 = 34.0;
const PEDAL_LEAST: f32 = 58.0;
/// A pedal that cannot stand that tall is a chip, and these are a chip's full
/// height and the shortest it may be squeezed to and still be a target a hand
/// can hit.
const CHIP_H: f32 = 30.0;
const CHIP_MIN_H: f32 = 22.0;
/// The line a seat with no pedalboard gets in the floor's place.
const NOTE_H: f32 = 18.0;

/// The rects the panel is drawn in, worked out from the body it was given.
#[derive(Clone, Copy, Debug)]
struct Layout {
    /// The amp's shell, holding the two under it.
    shell: Rect,
    strip: Rect,
    grille: Rect,
    /// The pedals' band, from the tops of the boxes to the foot of the panel.
    floor: Rect,
}

impl Layout {
    fn new(body: Rect, board: bool) -> Self {
        let least = if board { CHIP_MIN_H } else { NOTE_H };
        // What is left once every part has the least it can be drawn at. The
        // spends below are in the order things are KEPT, which is the order
        // they are given up in read backwards.
        let mut left = body.height() - STRIP_H - RIM * 3.0 - GRILLE_LEAST - AIR_LEAST - least;
        // A window too short even for that takes it out of the picture.
        let mut grille = (GRILLE_LEAST + left.min(0.0)).max(0.0);
        left = left.max(0.0);
        let mut spend = |want: f32| {
            let got = want.min(left);
            left -= got;
            got
        };
        let mut pedal = least;
        if board {
            pedal += spend(PEDAL_H - CHIP_MIN_H);
            // Between a chip and a pedal there is nothing worth drawing: the
            // room a chip cannot use goes to the picture.
            if pedal < PEDAL_LEAST {
                let chip = pedal.min(CHIP_H);
                grille += pedal - chip;
                pedal = chip;
            }
        }
        let air = AIR_LEAST + spend(AIR - AIR_LEAST);
        grille += spend(GRILLE_FULL - GRILLE_LEAST);
        // A window with room to spare is shared: some to the strip and some
        // to the pedals until they have grown all they grow, and the rest to
        // the cloth.
        let taller = (left * 0.15).min(STRIP_GROWS);
        let strip_h = STRIP_H + taller;
        let bigger = if board { (left * 0.3).min(PEDAL_GROWS) } else { 0.0 };
        pedal += bigger;
        grille += left - taller - bigger;

        let shell = Rect::from_min_size(body.min, Vec2::new(body.width(), RIM * 3.0 + strip_h + grille));
        let inner = shell.shrink(RIM);
        let strip = Rect::from_min_size(inner.min, Vec2::new(inner.width(), strip_h));
        let grille = Rect::from_min_max(Pos2::new(inner.left(), strip.bottom() + RIM), inner.max);
        let floor = Rect::from_min_size(
            Pos2::new(body.left(), shell.bottom() + air),
            Vec2::new(body.width(), pedal),
        );
        Self { shell, strip, grille, floor }
    }

    /// Where the board's cable goes into the amp: a jack on the shell's lower
    /// rim, at the right.
    fn jack(&self) -> Pos2 {
        Pos2::new(self.shell.right() - 20.0, self.shell.bottom() - RIM * 0.5)
    }
}

/// The least the panel is drawn at, whatever window it is in: a window
/// shorter than this clips it, as every face's does below its own floor.
const BODY_LEAST: f32 = STRIP_H + RIM * 3.0 + AIR_LEAST + CHIP_MIN_H;

/// The room `face::dial` has for the body of a dial in `cell`, between its
/// two words.
fn dial_room(cell: Rect) -> f32 {
    cell.width().min(cell.height() - face::NAME_H - face::READING_H - 2.0).max(1.0)
}

/// The strip's cells for the controls that were pushed, and the lamp's, and
/// where the dividers stand between the groups that have anything in them.
struct Strip {
    cells: Vec<(Ctl, Rect)>,
    lamp: Rect,
    rules: Vec<f32>,
}

impl Strip {
    fn new(strip: Rect, has: impl Fn(u32) -> bool) -> Self {
        let there: Vec<Vec<Ctl>> = GROUPS
            .iter()
            .map(|g| g.iter().copied().filter(|c| has(c.id)).collect::<Vec<_>>())
            .filter(|g: &Vec<Ctl>| !g.is_empty())
            .collect();
        let shares: f32 = there.iter().flatten().map(|c| c.w).sum::<f32>() + LAMP_W;
        let inner = strip.shrink2(Vec2::new(5.0, 5.0));
        let unit = ((inner.width() - GROUP_GAP * there.len() as f32) / shares).max(1.0);
        let mut x = inner.left();
        let mut cells = Vec::with_capacity(ID_CEILING);
        let mut rules = Vec::with_capacity(there.len());
        let cell = |x: f32, w: f32| Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(w, inner.height()));
        for group in &there {
            for c in group {
                cells.push((*c, cell(x, c.w * unit)));
                x += c.w * unit;
            }
            rules.push(x + GROUP_GAP * 0.5);
            x += GROUP_GAP;
        }
        Self { cells, lamp: cell(x, LAMP_W * unit), rules }
    }

    /// The room the tightest ordinary dial on the strip has, which is the
    /// size all of them are drawn to: a cell is as wide as its word needs,
    /// and a dial that grew with its cell would make INTENSITY look more
    /// important than BASS for having more letters.
    fn dial_box(&self) -> f32 {
        self.cells
            .iter()
            .filter(|(c, _)| c.kind == Kind::Knob && c.id != P_VOLUME)
            .map(|(_, r)| dial_room(*r))
            .fold(f32::MAX, f32::min)
    }

    /// The one size every word on the strip is printed at: the largest that
    /// every name fits its own cell at, so a row of controls reads as a row.
    fn pt(&self, painter: &Painter) -> f32 {
        self.cells
            .iter()
            .map(|(c, r)| {
                let room = match c.kind {
                    Kind::Knob => r.width() - 4.0,
                    Kind::Rocker => r.width() - 14.0,
                };
                face::fitted_pt(painter, room, c.name, face::NAME_PT, fonts::courier_bold())
            })
            .fold(face::NAME_PT, f32::min)
    }
}

// ── the colours ─────────────────────────────────────────────────────────────

/// A lamp lit, its hot middle, and a lamp out. The same three on the pilot
/// and on every pedal, and on every theme.
const LAMP_LIT: Color32 = Color32::from_rgb(0xff, 0x5a, 0x32);
const LAMP_HOT: Color32 = Color32::from_rgb(0xff, 0xdc, 0xa8);
const LAMP_OUT: Color32 = Color32::from_rgb(0x4b, 0x2f, 0x2a);

/// The microphone's body: near the outline's black, and far enough off it
/// that the outline shows.
const MIC_BODY: Color32 = Color32::from_rgb(0x3d, 0x40, 0x46);

/// **One hue for each of our own units**, by its sentinel; `None` for a
/// hosted plugin. The seven the board is seeded with are the seven furthest
/// apart, because they are the seven that stand beside each other.
pub fn hue_of(path: &str) -> Option<Color32> {
    let rgb = |r, g, b| Some(Color32::from_rgb(r, g, b));
    match path {
        "@tangent-comp" => rgb(0x3c, 0x6e, 0xb8),
        "@tangent-wah" => rgb(0x7d, 0x52, 0xa8),
        "@tangent-drive" => rgb(0x3f, 0x92, 0x4c),
        "@tangent-chorus" => rgb(0x2b, 0x9a, 0xa6),
        "@tangent-trem" => rgb(0xd0, 0x95, 0x22),
        "@tangent-echo" => rgb(0xb8, 0x4a, 0x3a),
        "@tangent-plate" => rgb(0xb8, 0x5c, 0x90),
        "@tangent-verb" => rgb(0x7f, 0x9a, 0x1e),
        "@tangent-eq" => rgb(0x55, 0x60, 0xc0),
        "@tangent-imager" => rgb(0x4a, 0xa0, 0xd0),
        "@tangent-tape" => rgb(0x9c, 0x62, 0x38),
        "@tangent-denoise" => rgb(0x6c, 0x8c, 0x5c),
        "@tangent-ir" => rgb(0x8c, 0x7a, 0x3c),
        "@tangent-bitcrush" => rgb(0xd0, 0x4a, 0x6c),
        "@tangent-insert" => rgb(0x5e, 0x74, 0x80),
        "@tangent-phaser" => rgb(0xb8, 0x2e, 0xaa),
        "@tangent-amp" => rgb(0x4c, 0x4c, 0x54),
        "@tangent-melody" => rgb(0x2e, 0x86, 0x6e),
        _ => None,
    }
}

/// How far a hue leans toward the panel it stands on, and how far a bypassed
/// pedal goes.
const LEAN: f32 = 0.20;
const QUIET: f32 = 0.66;

/// A pedal's own surface: its colour through the theme, and the inks that can
/// be read on it.
fn pedal_surface(st: &FaceStyle, hue: Option<Color32>, off: bool) -> Surface {
    let own = match hue {
        Some(h) => face::lerp(h, st.s.bg, LEAN),
        None => face::lerp(st.s.bg, st.s.ink, 0.30),
    };
    let own = if off { face::lerp(own, st.s.bg, QUIET) } else { own };
    surface_of(distinct_surface(own, st.s.bg))
}

/// The cloth: the panel's own ground, a shade toward its ink.
fn cloth(st: &FaceStyle) -> Color32 {
    face::lerp(st.s.bg, st.s.ink, 0.11)
}

/// The cable, and everything it plugs into.
fn cable(st: &FaceStyle) -> Color32 {
    face::lerp(st.s.bg, st.s.ink, 0.78)
}

// ── the panel ───────────────────────────────────────────────────────────────

/// The pushed parameter `id`, if the host has pushed it.
fn param(live: &FaceLive, id: u32) -> Option<&BuiltinFaceParam> {
    live.face.params.iter().find(|p| p.id == id)
}

/// A pedal's label where nothing pushed its path, from the tenant's stored
/// one.
///
/// Sentinels shed their `@tangent-` prefix: the board is all Tangent's own
/// units as it is seeded, and seven boxes saying "tangent-" seven times is a
/// row nobody can scan. A real bundle shows its file stem. Both are cut to
/// what a chip can carry; the full name lives on the hover.
pub fn pedal_label(path: &str) -> String {
    let name = pedal_name(path);
    // Ten characters holds every seeded pedal whole and keeps a long VST3
    // name from stretching its chip; the ellipsis says there is more.
    if name.chars().count() > 10 {
        let cut: String = name.chars().take(9).collect();
        format!("{cut}…")
    } else {
        name
    }
}

/// A tenant's whole name: the sentinel without its prefix, or the bundle's
/// file stem.
fn pedal_name(path: &str) -> String {
    path.strip_prefix("@tangent-").map(str::to_owned).unwrap_or_else(|| {
        std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_owned())
    })
}

/// The panel. At most one ask per frame, the face contract.
pub fn draw_amp(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    // **The room the panel may spend, asked before it spends anything**: the
    // window less the preset strip `faces::draw` appends under every face.
    let foot = crate::faces::preset_foot_height(ui);
    let avail = ui.available_size();
    let (body, _) =
        ui.allocate_exact_size(Vec2::new(avail.x, (avail.y - foot).max(BODY_LEAST)), Sense::hover());
    let lay = Layout::new(body, live.pedals.is_some());
    let painter = ui.painter_at(body);
    let mut out = None;

    // The shell first, and the cable behind the pedals and in front of the
    // shell's rim, where its jack is.
    painter.rect_filled(lay.shell, 7.0, st.s.raised);
    painter.rect_stroke(lay.shell, 7.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);
    face::keep(&mut out, control_strip(ui, &painter, st, live, lay.strip));
    face::keep(&mut out, grille(ui, &painter, st, live, lay.grille));
    face::keep(&mut out, board(ui, &painter, st, live, &lay));
    out
}

/// The strip across the top: every pushed control in its group, and the lamp.
fn control_strip(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    live: &FaceLive,
    at: Rect,
) -> Option<FaceAction> {
    let mut out = None;
    painter.rect_filled(at, 4.0, st.s.bg);
    painter.rect_stroke(at, 4.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);
    let strip = Strip::new(at, |id| param(live, id).is_some());
    let rule = Stroke::new(1.0_f32, face::lerp(st.s.bg, st.s.ink, 0.28));
    for &x in &strip.rules {
        painter.line_segment([Pos2::new(x, at.top() + 9.0), Pos2::new(x, at.bottom() - 9.0)], rule);
    }
    let pt = strip.pt(painter);
    let least = strip.dial_box();
    for &(c, cell) in &strip.cells {
        let Some(p) = param(live, c.id) else { continue };
        report(ui, Drawn::Param(c.id), cell);
        let id = ui.id().with(("amp", c.id));
        let asked = match c.kind {
            Kind::Rocker => {
                face::rocker(ui, painter, st, id, c.name, cell, p.value, p.default, pt).map(face::SliderAsk::Value)
            }
            Kind::Knob => {
                let share = if c.id == P_VOLUME { VOLUME_FILL } else { DIAL_FILL * least / dial_room(cell) };
                let d = face::Dial {
                    share,
                    pt,
                    typed: true,
                    ..face::Dial::new(id, c.name, &p.reading, p.value, p.default)
                };
                face::dial(ui, painter, st, cell, &d)
            }
        };
        face::keep(&mut out, asked.map(|ask| crate::faces::ask_to_action(c.id, ask)));
    }
    face::keep(&mut out, pilot(ui, painter, st, live, strip.lamp, pt));
    out
}

/// A jewel in its bezel, lit with a still glow or out. The glow is `ground`
/// warmed by degrees rather than a light laid over it, so it is the same
/// quiet halo on a pale panel as on a dark one.
fn lamp(painter: &Painter, at: Pos2, r: f32, lit: bool, ground: Color32) {
    if lit {
        for k in 0..6 {
            let t = k as f32 / 5.0;
            painter.circle_filled(at, r * (2.3 - 1.1 * t), face::lerp(ground, LAMP_LIT, 0.05 + 0.27 * t * t));
        }
    }
    painter.circle_filled(at, r, face::OUTLINE);
    painter.circle_filled(at, r * 0.72, if lit { LAMP_LIT } else { LAMP_OUT });
    if lit {
        painter.circle_filled(at - Vec2::splat(r * 0.14), r * 0.34, LAMP_HOT);
    }
}

/// What pressing the pilot does, and what has become of the pedals: they are
/// the track's, so another amp in circuit there keeps them.
fn pilot_says(live: &FaceLive) -> &'static str {
    match (live.bypassed, live.pedals.is_some()) {
        (true, true) if live.amps_in == 0 => "the amp is out of circuit, and its pedals with it - press to put them back",
        (true, true) => "the amp is out of circuit; its pedals play on for the track's other amp - press to put it back",
        (true, false) => "the amp is out of circuit - press to put it back",
        (false, true) if live.amps_in < 2 => "take the amp and its pedals out of circuit without unloading them",
        (false, true) => "take the amp out of circuit without unloading it; its pedals stay for the track's other amp",
        (false, false) => "take the amp out of circuit without unloading it",
    }
}

/// **The pilot lamp is the bypass**: lit while the amp is in circuit, dark
/// when it is not, and pressing it is the switch. The flag is the mixer's
/// (`FaceAction::SetBypass`), so this is a second door onto one switch. The
/// pedals go with it (`TangentApp::out_of_circuit`), each switch as it was.
fn pilot(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    live: &FaceLive,
    cell: Rect,
    pt: f32,
) -> Option<FaceAction> {
    let bypassed = live.bypassed;
    let resp = ui.interact(cell, ui.id().with(("amp", "pilot")), Sense::click());
    report(ui, Drawn::Bypass, cell);
    face::fitted_word(
        painter,
        Pos2::new(cell.center().x, cell.top() + 1.0),
        Align2::CENTER_TOP,
        cell.width() - 4.0,
        "AMP",
        pt,
        fonts::courier_bold(),
        st.s.faint,
    );
    face::fitted_word(
        painter,
        Pos2::new(cell.center().x, cell.bottom() - 1.0),
        Align2::CENTER_BOTTOM,
        cell.width() - 4.0,
        if bypassed { "bypassed" } else { "on" },
        pt,
        fonts::courier(),
        if bypassed { st.s.ink } else { st.s.faint },
    );
    let r = (cell.height() * 0.115).min(cell.width() * 0.2).max(4.0);
    lamp(painter, cell.center(), r, !bypassed, st.s.bg);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, !bypassed, "amp in circuit"));
    face::focus_ring(painter, st, &resp, cell);
    resp.clone().on_hover_text(pilot_says(live));
    resp.clicked().then_some(FaceAction::SetBypass { on: !bypassed })
}

// ── the grille ──────────────────────────────────────────────────────────────

/// Points between two threads of the weave.
const THREAD: f32 = 5.0;

/// The cloth's threads: two families of fine diagonals, each cut to the cloth
/// by arithmetic rather than by a clip, so nothing is ever painted outside it.
fn weave(painter: &Painter, at: Rect, thread: Color32) {
    let (w, h) = (at.width(), at.height());
    let mut threads = Vec::with_capacity(((w + h) / THREAD) as usize * 2 + 2);
    let mut c = THREAD * 0.5;
    while c < w + h {
        // Falling left: x + y = c. Falling right is its mirror.
        let (x0, x1) = ((c - h).max(0.0), c.min(w));
        let (a, b) = (Vec2::new(x0, c - x0), Vec2::new(x1, c - x1));
        threads.push(Shape::line_segment([at.min + a, at.min + b], Stroke::new(1.0_f32, thread)));
        let m = |v: Vec2| Pos2::new(at.right() - v.x, at.top() + v.y);
        threads.push(Shape::line_segment([m(a), m(b)], Stroke::new(1.0_f32, thread)));
        c += THREAD;
    }
    painter.extend(threads);
}

/// The speakers behind the cloth, for a cabinet position: where each cone's
/// centre is and how big they are. The mic is on the first.
fn cones(at: Rect, cab: usize) -> (Vec<Pos2>, f32) {
    let r = (at.height() * 0.5 - 7.0).min(at.width() * 0.25 - 14.0).max(0.0);
    let c = at.center();
    match cab {
        1 => (vec![c], r),
        2 => {
            let off = (r + 16.0).max(at.width() * 0.2);
            (vec![c - Vec2::new(off, 0.0), c + Vec2::new(off, 0.0)], r)
        }
        _ => (Vec::new(), r),
    }
}

/// One speaker, seen through the cloth: the frame, the roll round the cone,
/// the cone with a ridge in it, and the cap.
fn speaker(painter: &Painter, st: &FaceStyle, at: Pos2, r: f32) {
    let shade = |t: f32| face::lerp(st.s.bg, st.s.ink, t);
    painter.circle_filled(at, r, shade(0.17));
    painter.circle_filled(at, r * 0.93, shade(0.235));
    painter.circle_filled(at, r * 0.82, shade(0.19));
    painter.circle_stroke(at, r * 0.60, Stroke::new(1.0_f32, shade(0.24)));
    painter.circle_filled(at, r * 0.30, shade(0.25));
}

/// Where the mic stands: where its head is drawn, and how big it is.
struct Mic {
    head: Pos2,
    scale: f32,
    /// Points of travel for the whole of each parameter.
    across: f32,
    down: f32,
}

impl Mic {
    fn new(cone: Pos2, r: f32, pos: f32, dist: f32) -> Self {
        let (across, down) = (r * 0.88, r * 0.42);
        let aim = cone + Vec2::new(across * pos, 0.0);
        let base = (r / 92.0).clamp(0.55, 1.25);
        Self { head: aim + Vec2::new(0.0, down * dist), scale: base * (1.0 - 0.34 * dist), across, down }
    }

    /// A point `along` the body from its nose and `out` to one side of it.
    /// The mic leans in from the lower right, out of the cone's way.
    fn at(&self, along: f32, out: f32) -> Pos2 {
        let axis = Vec2::new(0.52, 0.854);
        self.head + (axis * along + Vec2::new(-axis.y, axis.x) * out) * self.scale
    }

    /// The whole silhouette, which is what the shadow is cast by.
    fn outline(&self) -> Vec<Pos2> {
        let mut pts = self.nose(11.0);
        pts.extend([self.at(16.0, -11.0), self.at(78.0, -5.0), self.at(78.0, 5.0), self.at(16.0, 11.0)]);
        pts
    }

    /// The round end of the head, one side to the other.
    fn nose(&self, r: f32) -> Vec<Pos2> {
        (0..=12)
            .map(|k| {
                let a = std::f32::consts::PI * (k as f32 / 12.0);
                self.at(r - a.sin() * r - 4.0, a.cos() * r)
            })
            .collect()
    }

    fn hit(&self) -> Rect {
        Rect::from_points(&self.outline()).expand(5.0)
    }
}

/// Where across the cone the mic is, in a hand's words.
fn mic_words(pos: f32) -> &'static str {
    match pos {
        p if p < 0.06 => "dead centre",
        p if p < 0.45 => "just off centre",
        p if p < 0.75 => "halfway out",
        p if p < 0.95 => "near the edge",
        _ => "at the edge",
    }
}

/// The grille: the cloth, what stands behind it and what stands on it.
fn grille(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    live: &FaceLive,
    at: Rect,
) -> Option<FaceAction> {
    if at.height() < 8.0 {
        return None;
    }
    let mut out = None;
    let ground = cloth(st);
    painter.rect_filled(at, 4.0, ground);
    let cab = param(live, P_CAB);
    let position = cab.map_or(0, |p| face::step_of(p.value, CAB_WORDS.len() as i32));
    let (centres, r) = cones(at, position);
    for &c in &centres {
        speaker(painter, st, c, r);
    }
    let [red, green, blue, _] = st.s.ink.to_array();
    weave(painter, at.shrink(1.0), Color32::from_rgba_unmultiplied(red, green, blue, 22));
    painter.rect_stroke(at, 4.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);

    // The two corners are plates laid on the cloth, so what they say is read
    // on a plain ground and not on the weave.
    let plate = |r: Rect| painter.rect_filled(r, 3.0, st.s.bg);
    let row_h = 20.0_f32.min(at.height() - 6.0);
    if let Some(p) = cab {
        let w = (at.width() * 0.19).clamp(96.0, 150.0).min(at.width() - 12.0);
        let row = Rect::from_min_size(at.right_bottom() - Vec2::new(w + 6.0, row_h + 6.0), Vec2::new(w, row_h));
        plate(row);
        report(ui, Drawn::Param(P_CAB), row);
        let id = ui.id().with(("amp", P_CAB));
        let asked = face::segments(ui, painter, st, id, "cabinet", row, p.value, p.default, CAB_WORDS);
        face::keep(&mut out, asked.map(|value| FaceAction::Set { id: P_CAB, value }));
    }
    let font = FontId::new(10.0, fonts::courier());
    if centres.is_empty() {
        let room = at.width() - 24.0;
        let said = crate::drumpad_panel::cut_text(painter, room, NO_CAB, &font);
        let galley = painter.layout_no_wrap(said, font, st.s.faint);
        let r = Rect::from_center_size(at.center(), galley.size() + Vec2::new(16.0, 8.0));
        plate(r);
        painter.galley(r.center() - galley.size() * 0.5, galley, st.s.faint);
        return out;
    }
    if let (Some(pos), Some(dist)) = (param(live, P_MIC_POS), param(live, P_MIC_DIST)) {
        face::keep(&mut out, microphone(ui, painter, st, centres[0], r, at, pos, dist));
        // The caption, both halves of it a field: the place it points at and
        // how far off it stands.
        let left = at.left_bottom() + Vec2::new(6.0, -6.0 - row_h);
        let width = |t: &str| painter.layout_no_wrap(t.to_owned(), font.clone(), Color32::WHITE).size().x;
        let place = format!("{},", mic_words(pos.value));
        let (a, b) = (width(&place), width(&dist.reading));
        let gap = width(" ");
        let row = Rect::from_min_size(left, Vec2::new(a + gap + b + 14.0, row_h));
        // Cut off rather than run under the chooser: the mic itself says all
        // of this, and a narrow window keeps the picture.
        if row.right() < at.right() - 12.0 {
            plate(row);
            let half = |x: f32, w: f32| Rect::from_min_size(Pos2::new(x, row.top()), Vec2::new(w, row_h));
            for (id, r, text, reading) in [
                (P_MIC_POS, half(row.left() + 7.0, a), place.as_str(), pos.reading.as_str()),
                (P_MIC_DIST, half(row.left() + 7.0 + a + gap, b), dist.reading.as_str(), dist.reading.as_str()),
            ] {
                // The mic itself is both numbers at once, so it is here, on
                // the words, that each of the two is found.
                report(ui, Drawn::Param(id), r);
                let key = ui.id().with(("amp-mic", id));
                let name = if id == P_MIC_POS { "mic place" } else { "mic distance" };
                let typed = face::reading_at(ui, key, r, name, reading, || {
                    painter.text(r.left_center(), Align2::LEFT_CENTER, text, font.clone(), st.s.ink);
                });
                face::keep(&mut out, typed.map(|text| FaceAction::Type { id, text }));
            }
        }
    }
    out
}

/// **The microphone, and the drag that places it.** See the module header.
///
/// The gesture keeps where the hand has carried the mic, unclamped, for as
/// long as the button is down: past the edge of the cone the mic stops and
/// the hand goes on, and on the way back the two meet where they parted.
#[allow(clippy::too_many_arguments)]
fn microphone(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    cone: Pos2,
    r: f32,
    cloth: Rect,
    pos: &BuiltinFaceParam,
    dist: &BuiltinFaceParam,
) -> Option<FaceAction> {
    let (p, d) = (pos.value.clamp(0.0, 1.0), dist.value.clamp(0.0, 1.0));
    let mic = Mic::new(cone, r, p, d);
    let id = ui.id().with(("amp", "mic"));
    let resp = ui.interact(mic.hit().intersect(cloth), id, Sense::click_and_drag());

    // The shadow, further off and thinner the further the mic is.
    let off = Vec2::new(5.0 + 20.0 * d, 6.0 + 15.0 * d) * (r / 92.0).clamp(0.55, 1.25);
    let shade = |a: f32| Color32::from_black_alpha((a * (1.0 - 0.45 * d)) as u8);
    let cast = |grow: f32| -> Vec<Pos2> {
        let pts = mic.outline();
        let mid = Rect::from_points(&pts).center();
        pts.iter().map(|&q| (mid + (q - mid) * grow + off).clamp(cloth.min, cloth.max)).collect()
    };
    painter.add(Shape::convex_polygon(cast(1.0 + 0.10 * d), shade(34.0), Stroke::NONE));
    painter.add(Shape::convex_polygon(cast(1.0), shade(46.0), Stroke::NONE));

    // The cable falls away to the foot of the cloth.
    let tail = mic.at(80.0, 0.0);
    let end = Pos2::new((tail.x + 26.0 * mic.scale).min(cloth.right() - 2.0), cloth.bottom() - 1.0);
    if tail.y < end.y {
        let c1 = mic.at(104.0, 0.0);
        curve(painter, [tail, c1.min(cloth.max), Pos2::new(end.x, end.y - 6.0), end], 2.4 * mic.scale, cable(st));
    }
    // The body, the collar and the head, drawn from the back forward.
    let line = Stroke::new(1.2_f32, face::OUTLINE);
    let quad = |a: f32, wa: f32, b: f32, wb: f32| vec![mic.at(a, -wa), mic.at(b, -wb), mic.at(b, wb), mic.at(a, wa)];
    painter.add(Shape::convex_polygon(quad(68.0, 4.6, 80.0, 4.0), face::CAP, line));
    painter.add(Shape::convex_polygon(quad(18.0, 8.6, 70.0, 5.6), MIC_BODY, line));
    let mut head = mic.nose(11.0);
    head.extend([mic.at(15.0, -11.0), mic.at(20.0, -8.6), mic.at(20.0, 8.6), mic.at(15.0, 11.0)]);
    painter.add(Shape::convex_polygon(head, face::CAP, line));
    let fine = Stroke::new(0.8_f32, Color32::from_rgb(0x7e, 0x80, 0x85));
    for k in [0.0_f32, 5.0, 10.0] {
        // As wide as the round of the head is there, less its outline.
        let half = (11.0_f32.powi(2) - (7.0 - k).max(0.0).powi(2)).sqrt() - 1.0;
        painter.line_segment([mic.at(k, -half), mic.at(k, half)], fine);
    }
    painter.line_segment([mic.at(15.0, -11.0), mic.at(15.0, 11.0)], line);

    let said = || format!("microphone, {}, {}", mic_words(p), dist.reading);
    resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(p), said()));
    face::focus_ring(painter, st, &resp, mic.hit().expand(4.0).intersect(cloth));
    let keys = arrows(ui, &resp);
    let resp = resp.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text(
        "drag across the cone to move the mic, down to back it away; shift for fine; double-click or alt-click to reset",
    );
    if face::home_gesture(&resp) {
        return Some(FaceAction::SetPair {
            id_a: P_MIC_POS,
            value_a: pos.default,
            id_b: P_MIC_DIST,
            value_b: dist.default,
        });
    }
    let key = id.with("held");
    if resp.dragged_by(egui::PointerButton::Primary) {
        // The first frame of a drag owes the whole way from the press: the
        // few points a hand travels before a press is a drag are travel too,
        // and without them the mic trails the pointer for the whole gesture.
        let by = if resp.drag_started() {
            ui.input(|i| i.pointer.latest_pos().zip(i.pointer.press_origin()).map_or(Vec2::ZERO, |(a, b)| a - b))
        } else {
            resp.drag_delta()
        };
        let rate = if ui.input(|i| i.modifiers.shift) { face::FINE_RATIO } else { 1.0 };
        let held = if resp.drag_started() { None } else { ui.data(|m| m.get_temp::<Vec2>(key)) };
        let to = held.unwrap_or(Vec2::new(p, d))
            + Vec2::new(by.x / mic.across.max(1.0), by.y / mic.down.max(1.0)) * rate;
        ui.data_mut(|m| m.insert_temp(key, to));
        let (np, nd) = (to.x.clamp(0.0, 1.0), to.y.clamp(0.0, 1.0));
        if (np - p).abs() > 1.0e-6 || (nd - d).abs() > 1.0e-6 {
            return Some(FaceAction::SetPair { id_a: P_MIC_POS, value_a: np, id_b: P_MIC_DIST, value_b: nd });
        }
        return None;
    }
    if resp.drag_stopped() {
        ui.data_mut(|m| m.remove::<Vec2>(key));
    }
    let (across, down) = keys?;
    let (id, value) = if across != 0.0 { (P_MIC_POS, p + across) } else { (P_MIC_DIST, d + down) };
    Some(FaceAction::Set { id, value: value.clamp(0.0, 1.0) })
}

/// The arrows as the mic reads them, each axis its own number: right is
/// toward the edge of the cone and down is away from the cloth, the way the
/// drag goes. Shift is the fine step, as on every focused control.
fn arrows(ui: &egui::Ui, resp: &egui::Response) -> Option<(f32, f32)> {
    use egui::Key;
    face::focused_gesture(ui, resp)?;
    ui.input(|i| {
        let step = if i.modifiers.shift { crate::a11y::FINE_STEP } else { crate::a11y::STEP };
        let by = |k: Key| f32::from(u8::from(i.key_pressed(k))) * step;
        let v = (by(Key::ArrowRight) - by(Key::ArrowLeft), by(Key::ArrowDown) - by(Key::ArrowUp));
        (v != (0.0, 0.0)).then_some(v)
    })
}

/// A cubic through four points, painted as a line.
fn curve(painter: &Painter, p: [Pos2; 4], width: f32, ink: Color32) {
    let pts: Vec<Pos2> = (0..=18)
        .map(|k| {
            let t = k as f32 / 18.0;
            let u = 1.0 - t;
            let v = p[0].to_vec2() * (u * u * u)
                + p[1].to_vec2() * (3.0 * u * u * t)
                + p[2].to_vec2() * (3.0 * u * t * t)
                + p[3].to_vec2() * (t * t * t);
            v.to_pos2()
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(width, ink)));
}

// ── the floor ───────────────────────────────────────────────────────────────

/// The seven seats across the floor. The cable needs a lead at either end and
/// a gap to hang in between each two; a pedal takes the rest, up to the width
/// past which a box stops looking like one, and the gaps take what is over.
fn seats(floor: Rect) -> [Rect; AMP_PEDALS] {
    const LEAD_IN: f32 = 14.0;
    const LEAD_OUT: f32 = 34.0;
    let n = AMP_PEDALS as f32;
    let room = (floor.width() - LEAD_IN - LEAD_OUT).max(n);
    let gap = (room * 0.022).clamp(2.0, 18.0);
    let w = ((room - gap * (n - 1.0)) / n).min(floor.height().max(PEDAL_H) * 0.84);
    let gap = (room - w * n) / (n - 1.0);
    std::array::from_fn(|i| {
        Rect::from_min_size(
            Pos2::new(floor.left() + LEAD_IN + i as f32 * (w + gap), floor.top()),
            Vec2::new(w, floor.height()),
        )
    })
}

/// What stands in a seat this frame.
struct Tenant {
    /// The stored path, which the box's colour and its mark are looked up by.
    path: String,
    /// The name on the box, and the whole of it for the hover.
    word: String,
    whole: String,
    empty: bool,
    off: bool,
    /// Its own switch is on and no amp behind it is, so it is not heard either.
    waits: bool,
}

impl Tenant {
    fn of(live: &FaceLive, seat: usize) -> Self {
        let label = live.pedals.as_ref().map_or("", |p| p[seat].as_str());
        let path = live.pedal_paths[seat].as_str();
        let own = path.starts_with('@');
        let whole = if path.is_empty() { label.to_owned() } else { pedal_name(path) };
        Self {
            // Our own units are engraved, in the strip's capitals; a hosted
            // plugin keeps the case its maker gave it.
            word: if own { whole.to_uppercase() } else { whole.clone() },
            whole,
            path: path.to_owned(),
            empty: label.is_empty(),
            off: !label.is_empty() && live.pedals_off[seat],
            waits: !label.is_empty() && !live.pedals_off[seat] && live.bypassed && live.amps_in == 0,
        }
    }
}

/// The floor: the cable, then the seven seats on it, or the line that says
/// why there are none.
fn board(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    live: &FaceLive,
    lay: &Layout,
) -> Option<FaceAction> {
    let jack = lay.jack();
    let wire = cable(st);
    let plug = |at: Pos2, size: Vec2| painter.rect_filled(Rect::from_center_size(at, size), 1.0, wire);
    // Up into the amp, from wherever the floor's cable ends.
    let foot = Pos2::new(jack.x, lay.shell.bottom() + 5.0);
    let socket = || {
        painter.circle_filled(jack, 3.0, face::OUTLINE);
        plug(Pos2::new(jack.x, lay.shell.bottom() + 1.5), Vec2::new(5.0, 9.0));
    };
    let rise = |from: Pos2| {
        curve(
            painter,
            [
                from,
                Pos2::new(jack.x - 2.0, from.y + 7.0),
                Pos2::new(jack.x, from.y - 4.0),
                foot,
            ],
            2.4,
            wire,
        );
        socket();
    };
    if live.pedals.is_none() {
        // The amp is on the master, on a bus, or in a drum pad's own rack: no
        // board there, and the panel says so rather than drawing seven seats
        // that go nowhere. The cable goes straight in.
        let font = FontId::new(9.0, fonts::courier_bold());
        let said = crate::drumpad_panel::cut_text(
            painter,
            (lay.floor.width() - 60.0).max(0.0),
            "PEDALS - on tracks and groups only",
            &font,
        );
        let r = painter.text(lay.floor.left_center(), Align2::LEFT_CENTER, said, font, st.s.faint);
        let from = Pos2::new(r.right() + 10.0, lay.floor.center().y);
        curve(painter, [from, Pos2::new(jack.x - 60.0, from.y), Pos2::new(jack.x, from.y), foot], 2.4, wire);
        socket();
        return None;
    }

    let chips = lay.floor.height() < PEDAL_LEAST;
    let seats = seats(lay.floor);
    let tenants: [Tenant; AMP_PEDALS] = std::array::from_fn(|i| Tenant::of(live, i));
    let y = lay.floor.top() + if chips { lay.floor.height() * 0.5 } else { lay.floor.height() * 0.42 };

    // **The hands first, so the picture is of what they are doing**: a pedal
    // being carried leaves its seat, and the seat it would land on lights.
    let mut out = None;
    let mut carried: Option<(usize, Rect, Option<usize>)> = None;
    let mut resps = Vec::with_capacity(AMP_PEDALS);
    for (i, (t, seat)) in tenants.iter().zip(seats).enumerate() {
        let sense = if t.empty { Sense::click() } else { Sense::click_and_drag() };
        let resp = ui.interact(seat, ui.id().with(("amp-pedal", i)), sense);
        let foot = (!chips && !t.empty)
            .then(|| ui.interact(footswitch_at(seat), ui.id().with(("amp-foot", i)), Sense::click()));
        if let Some(foot) = &foot {
            report(ui, Drawn::PedalBypass(i), foot.rect);
        }
        // The left button only: the right one is reaching for the menu, and
        // a menu press that slipped a few points must not move a pedal.
        let dropped = resp.drag_stopped_by(egui::PointerButton::Primary);
        if resp.dragged_by(egui::PointerButton::Primary) || dropped {
            let (from, now) = ui.input(|p| (p.pointer.press_origin(), p.pointer.latest_pos()));
            if let Some(now) = now {
                let over = landing(&seats, lay.floor, now).filter(|&to| to != i);
                if dropped {
                    face::keep(&mut out, over.map(|to| FaceAction::MovePedal { from: i, to }));
                } else {
                    let dx = now.x - from.unwrap_or(now).x;
                    let x = (seat.left() + dx).clamp(lay.floor.left(), lay.floor.right() - seat.width());
                    let at = Rect::from_min_size(Pos2::new(x, seat.top() - 4.0), seat.size());
                    carried = Some((i, at, over));
                }
            }
        }
        resps.push((resp, foot));
    }

    // The cable: in from the left, from each box to the next one there is,
    // and up into the amp. Past a seat with nothing in it the one lead hangs
    // the longer, which is what a player does with a gap on a board.
    let mut from = Pos2::new(lay.floor.left(), y);
    let deepest = lay.floor.height() * 0.42;
    let sag = |a: Pos2, b: Pos2| {
        let across = b.x - a.x;
        let drop = (across * 0.36 + 2.0).min(deepest);
        let lean = (across * 0.3).min(26.0);
        curve(painter, [a, a + Vec2::new(lean, drop), b + Vec2::new(-lean, drop), b], 2.4, wire);
    };
    for i in 0..AMP_PEDALS {
        let gone = carried.as_ref().is_some_and(|(c, ..)| *c == i);
        if !tenants[i].empty && !gone {
            sag(from, Pos2::new(seats[i].left(), y));
            from = Pos2::new(seats[i].right(), y);
        }
    }
    let last = Pos2::new(seats[AMP_PEDALS - 1].right(), y);
    if from.x < last.x - 1.0 {
        sag(from, last);
    }
    rise(last);

    for (i, (t, (resp, foot))) in tenants.iter().zip(resps).enumerate() {
        let gone = carried.as_ref().is_some_and(|(c, ..)| *c == i);
        let lit = carried.as_ref().is_some_and(|(.., over)| *over == Some(i));
        if t.empty || gone {
            empty_seat(painter, st, seats[i], !gone, resp.hovered() || lit);
        } else {
            if !chips {
                plug(Pos2::new(seats[i].left() - 1.0, y), Vec2::new(5.0, 7.0));
                plug(Pos2::new(seats[i].right() + 1.0, y), Vec2::new(5.0, 7.0));
            }
            pedal(painter, st, t, seats[i], chips, resp.hovered() || lit);
        }
        face::keep(&mut out, pedal_asks(ui, painter, st, t, i, seats[i], resp, foot));
    }
    if let Some((i, at, _)) = carried {
        pedal(painter, st, &tenants[i], at, chips, true);
    }
    out
}

/// The seat a carried pedal would land on with the pointer at `at`: the
/// nearest across, and none once the hand has left the floor.
fn landing(seats: &[Rect; AMP_PEDALS], floor: Rect, at: Pos2) -> Option<usize> {
    if !floor.expand(28.0).contains(at) {
        return None;
    }
    let far = |r: &Rect| (r.center().x - at.x).abs();
    (0..AMP_PEDALS).min_by(|&a, &b| far(&seats[a]).total_cmp(&far(&seats[b])))
}

/// The footswitch's own target: the foot of the box, all the way across, so
/// it is as easy to hit as it looks.
fn footswitch_at(seat: Rect) -> Rect {
    Rect::from_min_max(Pos2::new(seat.left(), seat.bottom() - seat.height() * 0.36), seat.max)
}

/// An empty seat: an outline and a plus, the cable hanging on past it.
fn empty_seat(painter: &Painter, st: &FaceStyle, at: Rect, plus: bool, lit: bool) {
    let edge = if lit { st.s.ink } else { face::lerp(st.s.bg, st.s.ink, 0.36) };
    painter.rect_stroke(at.shrink(0.5), 5.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    if plus {
        let font = FontId::new(14.0_f32.min(at.height() * 0.6), fonts::courier_bold());
        // Over the cable on a pedal's seat, and on a plate of its own on a
        // chip's, which has no room to be over anything.
        let chip = at.height() < PEDAL_LEAST;
        let c = Pos2::new(at.center().x, at.top() + at.height() * if chip { 0.5 } else { 0.36 });
        painter.rect_filled(Rect::from_center_size(c, Vec2::splat(font.size)), 2.0, st.s.bg);
        painter.text(c, Align2::CENTER_CENTER, "+", font, if lit { st.s.ink } else { st.s.faint });
    }
}

/// `text` broken at its spaces into at most `lines` lines `width` across,
/// the last cut with an ellipsis if there is more to say than room for it.
fn broken(painter: &Painter, text: &str, width: f32, font: &FontId, lines: usize) -> Vec<String> {
    let fits = |s: &str| painter.layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x <= width;
    let mut out: Vec<String> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() && out.len() + 1 < lines && !fits(rest) {
        // As many whole words as the line holds; a word longer than a line
        // is left for the cut below.
        let Some(at) = rest.match_indices(' ').map(|(i, _)| i).take_while(|&i| fits(&rest[..i])).last() else {
            break;
        };
        out.push(rest[..at].to_owned());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        out.push(crate::drumpad_panel::cut_text(painter, width, rest, font));
    }
    out
}

/// How tall a pedal's mark is on a pedal at its full height.
const MARK_H: f32 = 13.0;

/// **What the pedal does to a wave, in a line or two**, for the seven the
/// board is seeded with, the phaser and the Verb: the knee of a compressor,
/// the wah's one peak, a wave with its tops cut off, a wave and its late
/// double, a wave breathing, a strike and its repeats, a strike dying away,
/// two notches moving along a line, with a trace of where they were, and a
/// tail closing in on both sides. In a box `0..=1` across and `-1..=1` up.
/// Empty for everything else, which has its name and is not in need of a
/// drawing.
fn marks_of(path: &str) -> Vec<Vec<(f32, f32)>> {
    use std::f32::consts::{PI, TAU};
    let trace = |n: usize, f: &dyn Fn(f32) -> f32| -> Vec<(f32, f32)> {
        (0..=n).map(|k| k as f32 / n as f32).map(|x| (x, f(x))).collect()
    };
    match path {
        "@tangent-comp" => vec![vec![(0.05, -1.0), (0.5, 0.45), (0.95, 0.8)]],
        "@tangent-wah" => vec![trace(28, &|x| 1.9 / (1.0 + ((x - 0.52) * 9.0).powi(2)) - 0.95)],
        "@tangent-drive" => vec![trace(40, &|x| (1.9 * (TAU * 2.0 * x).sin()).clamp(-0.8, 0.8))],
        "@tangent-chorus" => {
            vec![trace(32, &|x| 0.8 * (TAU * 1.5 * x).sin()), trace(32, &|x| 0.8 * (TAU * 1.5 * x - 1.1).sin())]
        }
        "@tangent-phaser" => {
            let notches = |deep: f32, by: f32| {
                trace(64, &move |x| {
                    let dip = |at: f32| 1.0 / (1.0 + ((x - at - by) * 22.0).powi(2));
                    0.7 - deep * (dip(0.30) + dip(0.74)).min(1.0)
                })
            };
            vec![notches(0.7, -0.14), notches(1.7, 0.0)]
        }
        "@tangent-trem" => {
            vec![trace(72, &|x| (0.18 + 0.82 * (PI * 2.0 * x).sin().abs()) * (TAU * 9.0 * x).sin())]
        }
        "@tangent-echo" => (0..5)
            .map(|k| k as f32)
            .map(|k| (0.08 + 0.21 * k, 0.72_f32.powf(k)))
            .map(|(x, v)| vec![(x, -v), (x, v)])
            .collect(),
        "@tangent-plate" => vec![trace(22, &|x| {
            let side = if (x * 22.0).round() as i32 % 2 == 0 { 1.0 } else { -1.0 };
            side * (-2.6 * x).exp()
        })],
        // The tail on both sides of its middle, where the plate has a string.
        "@tangent-verb" => {
            vec![trace(24, &|x| 0.9 * (-2.2 * x).exp()), trace(24, &|x| -0.9 * (-2.2 * x).exp())]
        }
        _ => Vec::new(),
    }
}

/// **A pedal's lamp**: lit, dark, or an ember for one that is on behind an
/// amp that is out. The box is as quiet as a bypassed one, because neither is
/// heard; the ember says which of them come back with the amp.
fn pedal_lamp(painter: &Painter, t: &Tenant, at: Pos2, r: f32, ground: Color32) {
    lamp(painter, at, r, !t.off && !t.waits, ground);
    if t.waits {
        painter.circle_filled(at, r * 0.40, face::lerp(LAMP_OUT, LAMP_LIT, 0.70));
    }
}

/// One pedal, or the chip it is when the floor cannot hold a pedal.
fn pedal(painter: &Painter, st: &FaceStyle, t: &Tenant, at: Rect, chip: bool, lit: bool) {
    let quiet = t.off || t.waits;
    let s = pedal_surface(st, hue_of(&t.path), quiet);
    let edge = if lit { st.s.ink } else { face::lerp(s.bg, st.s.ink, if quiet { 0.35 } else { 0.55 }) };
    painter.rect_filled(at, 5.0, s.bg);
    painter.rect_stroke(at, 5.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    let ink = if quiet { s.faint } else { s.ink };
    if chip {
        pedal_lamp(painter, t, Pos2::new(at.left() + 9.0, at.center().y), 3.4, s.bg);
        let font = FontId::new(9.0, fonts::courier_bold());
        let said = crate::drumpad_panel::cut_text(painter, (at.width() - 20.0).max(0.0), &t.word, &font);
        painter.text(Pos2::new(at.left() + 16.0, at.center().y), Align2::LEFT_CENTER, said, font, ink);
        return;
    }
    let foot = footswitch_at(at);
    // Everything on the box grows with the box, so a big window has big
    // pedals and not the same ones with more paint round them.
    let k = (at.height() / PEDAL_H).clamp(0.85, 1.3);
    pedal_lamp(painter, t, Pos2::new(at.center().x, at.top() + 11.0 * k), 4.2 * k, s.bg);
    let room = at.width() - 8.0;
    let size = face::fitted_pt(painter, room, &t.word, face::NAME_PT * k.max(1.0), fonts::courier_bold()).max(9.0);
    let font = FontId::new(size, fonts::courier_bold());
    let mid = Rect::from_min_max(Pos2::new(at.left(), at.top() + 20.0 * k), Pos2::new(at.right(), foot.top()));
    let line_h = painter.layout_no_wrap("Xg".to_owned(), font.clone(), Color32::WHITE).size().y;
    let lines = broken(painter, &t.word, room, &font, ((mid.height() / line_h) as usize).clamp(1, 2));
    // The mark under the name, where there is one and the box has the room.
    let mark_h = MARK_H * k;
    let mark = (lines.len() == 1 && mid.height() >= line_h + mark_h + 3.0).then(|| marks_of(&t.path));
    let marked = mark.as_ref().is_some_and(|m| !m.is_empty());
    let mut y = mid.center().y - line_h * (lines.len() as f32 - 1.0) * 0.5;
    if marked {
        y -= (mark_h + 3.0) * 0.5;
        let half = Vec2::new((at.width() * 0.26).min(17.0 * k), mark_h * 0.5);
        let c = Pos2::new(at.center().x, y + line_h * 0.5 + 3.0 + half.y);
        for stroke in mark.unwrap_or_default() {
            let pts = stroke.iter().map(|&(x, v)| c + Vec2::new((x * 2.0 - 1.0) * half.x, -v * half.y)).collect();
            painter.add(Shape::line(pts, Stroke::new(1.3_f32, s.faint)));
        }
    }
    for l in lines {
        painter.text(Pos2::new(at.center().x, y), Align2::CENTER_CENTER, l, font.clone(), ink);
        y += line_h;
    }
    // The footswitch: a turned button on the box, the dial's metal.
    let c = foot.center() + Vec2::new(0.0, -1.0);
    let r = (foot.height() * 0.32).min(10.0 * k);
    painter.circle_filled(c, r, face::OUTLINE);
    painter.circle_filled(c, r * 0.80, face::CAP);
    painter.circle_stroke(c, r * 0.52, Stroke::new(1.0_f32, Color32::from_rgb(0x7e, 0x80, 0x85)));
}

/// What a hand asked of one seat: the footswitch, the box, or the menu on the
/// right button.
#[allow(clippy::too_many_arguments)]
fn pedal_asks(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    t: &Tenant,
    pedal: usize,
    seat: Rect,
    resp: egui::Response,
    foot: Option<egui::Response>,
) -> Option<FaceAction> {
    let mut out = None;
    let n = pedal + 1;
    let stands = if t.off {
        "bypassed"
    } else if t.waits {
        "on, but the amp is bypassed"
    } else {
        "on"
    };
    resp.widget_info(|| {
        let said = if t.empty { format!("pedal {n}, empty") } else { format!("pedal {n}, {}, {stands}", t.whole) };
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, said)
    });
    face::focus_ring(painter, st, &resp, seat.expand(2.0));
    let resp = resp.on_hover_text(if t.empty {
        format!("pedal {n}: choose an effect")
    } else if t.off {
        format!(
            "pedal {n}: {} - BYPASSED. click to open; the footswitch or a shift-click puts it back in circuit; \
             alt-click removes it; drag to move it",
            t.whole
        )
    } else if t.waits {
        format!(
            "pedal {n}: {} - on, but NOT HEARD while the amp is bypassed. click to open; the footswitch or a \
             shift-click bypasses it; alt-click removes it; drag to move it",
            t.whole
        )
    } else {
        format!(
            "pedal {n}: {} - click to open; the footswitch or a shift-click bypasses it; \
             alt-click removes it; drag to move it",
            t.whole
        )
    });
    // **Read from THIS window's input, not from the desk's.** The app latches
    // `alt_down`/`shift_down` once a frame off the main window's context, and
    // on the desktop this panel is a window of its own with a keyboard of its
    // own, so a pedal that leaned on the latched pair would answer about
    // whatever the desk happened to be holding, which is nothing, because the
    // hand is over here. See `FaceAction::PedalGesture`.
    let m = ui.input(|i| i.modifiers);
    if resp.clicked() {
        out = Some(FaceAction::PedalGesture { pedal, alt: m.alt, shift: m.shift });
    }
    let mut both = resp;
    if let Some(foot) = foot {
        foot.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, !t.off, format!("{} footswitch", t.whole))
        });
        face::focus_ring(painter, st, &foot, footswitch_at(seat).expand(2.0));
        // The footswitch IS the bay's Shift: the same ask, so the same road
        // and the same single moment. Alt still empties the seat, because a
        // hand holding the eraser is holding it wherever on the box it lands.
        if foot.clicked() {
            out = Some(FaceAction::PedalGesture { pedal, alt: m.alt, shift: true });
        }
        let foot = foot.on_hover_text(if t.off {
            format!("put {} back in circuit", t.whole)
        } else {
            format!("take {} out of circuit", t.whole)
        });
        both = both.union(foot);
    }
    // **The bay's own verbs, on the right button.** The owner: "right click
    // Delete and Replace buttons on the pedals please, just like fx inserts
    // have." A pedal seat IS an ordinary insert bay, so the rows are the
    // mixer's own words for the same three asks. An empty seat gets no menu:
    // there is nothing to act on and a plain click already opens the picker.
    if !t.empty {
        both.context_menu(|ui| {
            for (word, ask) in [
                (
                    if t.off { "Unbypass FX" } else { "Bypass FX" },
                    FaceAction::PedalGesture { pedal, alt: false, shift: true },
                ),
                ("Delete FX", FaceAction::PedalGesture { pedal, alt: true, shift: false }),
                ("Replace FX", FaceAction::OpenPedal { pedal }),
            ] {
                if ui.button(word).clicked() {
                    out = Some(ask);
                    ui.close_kind(egui::UiKind::Menu);
                }
            }
        });
    }
    out
}

/// What this file's tests and its shot both dress the panel with.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    /// The style a real window wears for these settings: the face the app
    /// hands `dialogs::show`.
    pub fn style_of(set: &crate::settings::Settings) -> FaceStyle {
        let p = crate::recorder_panel::palette(set);
        FaceStyle::new(crate::recorder_panel::panel_face(set), p.lcd, p.lcd_face)
    }

    /// The first `n` rows of the whole table, as the contract gives them,
    /// reading what the panel reads at rest.
    pub fn an_amp(n: usize) -> FaceLive {
        let table: [(&str, &str, &str, f32); ID_CEILING] = [
            ("bright", "Bright", "off", 0.0),
            ("volume", "Volume", "70%", 0.7),
            ("treble", "Treble", "50%", 0.5),
            ("middle", "Middle", "50%", 0.5),
            ("bass", "Bass", "50%", 0.5),
            ("vib_on", "Vibrato", "off", 0.0),
            ("vib_speed", "Speed", "4.7 Hz", 0.35),
            ("vib_depth", "Intensity", "0%", 0.0),
            ("vib_stereo", "Stereo", "0%", 0.0),
            ("reverb", "Reverb", "22%", 0.22),
            ("cab", "Cabinet", "2x12", 1.0),
            ("mic_pos", "Mic", "35%", 0.35),
            ("mic_dist", "Distance", "5 cm", 0.15),
            ("output", "Output", "+0.0 dB", 0.5),
        ];
        let mut live = FaceLive {
            face: crate::ports::BuiltinFace {
                path: AMP_PATH.to_owned(),
                params: table
                    .iter()
                    .take(n)
                    .zip(0u32..)
                    .map(|(&(symbol, name, reading, value), id)| BuiltinFaceParam {
                        id,
                        symbol: symbol.to_owned(),
                        name: name.to_owned(),
                        reading: reading.to_owned(),
                        default: value,
                        value,
                        steps: match id {
                            P_CAB => 3,
                            _ if STEPPED.contains(&id) => 2,
                            _ => 0,
                        },
                        units: String::new(),
                        choices: Vec::new(),
                    })
                    .collect(),
                ..Default::default()
            },
            ..Default::default()
        };
        stand(&mut live, crate::recorder::AMP_DEFAULT_BOARD);
        live.pedals_off = [true; AMP_PEDALS];
        live
    }

    /// Put these seven paths on the board, as the app pushes them.
    pub fn stand(live: &mut FaceLive, paths: [&str; AMP_PEDALS]) {
        live.pedals = Some(paths.map(|p| if p.is_empty() { String::new() } else { pedal_label(p) }));
        live.pedal_paths = paths.map(str::to_owned);
        live.pedals_off = [false; AMP_PEDALS];
    }

    pub fn set_value(live: &mut FaceLive, id: u32, value: f32) {
        if let Some(p) = live.face.params.iter_mut().find(|p| p.id == id) {
            p.value = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;

    /// The chip labels: sentinels shed the house prefix, bundles keep their
    /// stem, and nothing overflows a chip.
    #[test]
    fn pedal_chips_wear_short_honest_names() {
        assert_eq!(pedal_label("@tangent-comp"), "comp");
        assert_eq!(pedal_label("@tangent-wah"), "wah");
        assert_eq!(pedal_label("/x/plugs/Pro-Q 4.vst3"), "Pro-Q 4");
        let long = pedal_label("/x/FabFilter Saturn 2 Deluxe.vst3");
        assert!(long.chars().count() <= 10, "{long}");
        assert!(long.ends_with('…'), "{long}");
    }

    /// One chip's whole appearance, off the painted frame: the ink its word
    /// was laid out in, the last opaque rectangle painted under that word,
    /// and whether the word is struck through.
    ///
    /// **Read off the galley's own sections, not off `fallback_color`.**
    /// `TextShape::fallback_color` is what egui uses when a section declines
    /// to say — and every word this panel paints says, through
    /// `RichText::color` — so a test that read the fallback would be
    /// comparing one constant with itself and passing for ever. The
    /// strikethrough is in the same place, on the section's own
    /// `TextFormat`, because that is where `RichText::strikethrough` puts
    /// it.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct ChipLook {
        ink: Color32,
        ground: Color32,
        struck: bool,
        /// Where the word was painted, so a test can ask about the LAYOUT
        /// and not only the colours. See
        /// `the_pedalboard_is_one_row_however_narrow_the_window_is`.
        at: Rect,
    }

    /// Every word one frame of the amp painted, with the look above.
    fn chip_looks(live: &mut FaceLive, st: &FaceStyle, w: f32) -> Vec<(String, ChipLook)> {
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::FontChoice::default(), None);
        fonts::apply_text_styles(&ctx);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(w, 900.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        face::fit::dress(ui.style_mut(), &st.s);
                        let _ = draw_amp(ui, st, live);
                    });
            },
        );
        let mut surfaces: Vec<(Rect, Color32)> = Vec::new();
        let mut words: Vec<(String, ChipLook)> = Vec::new();
        fn walk(
            shape: &Shape,
            surfaces: &mut Vec<(Rect, Color32)>,
            words: &mut Vec<(String, ChipLook)>,
        ) {
            match shape {
                Shape::Vec(v) => {
                    for s in v {
                        walk(s, surfaces, words);
                    }
                }
                Shape::Rect(r) => {
                    if r.fill.a() == 255 && r.rect.is_positive() && r.rect.max.is_finite() {
                        surfaces.push((r.rect, r.fill));
                    }
                }
                Shape::Text(t) => {
                    let box_ = Rect::from_min_size(t.pos, t.galley.rect.size());
                    // Paint order decides the ground: the LAST opaque
                    // rectangle that contains the word is the surface it
                    // landed on, whatever the drawing code believed.
                    let ground = surfaces
                        .iter()
                        .rev()
                        .find(|(r, _)| r.contains_rect(box_))
                        .map_or(Color32::TRANSPARENT, |&(_, c)| c);
                    let section = t.galley.job.sections.first();
                    let ink = section
                        .map(|s| s.format.color)
                        .filter(|c| *c != Color32::PLACEHOLDER)
                        .unwrap_or(t.fallback_color);
                    let struck = section.is_some_and(|s| s.format.strikethrough.width > 0.0);
                    words.push((
                        t.galley.text().to_owned(),
                        ChipLook { ink, ground, struck, at: box_ },
                    ));
                }
                _ => {}
            }
        }
        for cs in &out.shapes {
            walk(&cs.shape, &mut surfaces, &mut words);
        }
        words
    }

    /// **Seven chips, one row, at every width — and the same row at every
    /// width, which is the half a static picture cannot fail.**
    ///
    /// The board used to fall back to `horizontal_wrapped`, so a narrow amp
    /// window put six chips on one line and the seventh underneath. Worse
    /// than the layout was the BOUNDARY: dragging the window across the
    /// width where the wrap decided differently flipped between the two
    /// pictures every frame. The owner: "Window starts with 6 pedals then
    /// another row below with 1 pedal. Resizing to any size will flash
    /// quickly between 6 on 1 and the proper 7 in a row. I need all 7 in a
    /// row without formatting glitches."
    ///
    /// So this walks the width down through the region the wrap used to
    /// happen in, one point at a time, and asks the same question at every
    /// stop. A test at one width would pass on the wrapping code simply by
    /// picking a wide enough number — the fault was never that no width
    /// worked, it was that the answer CHANGED with the width.
    ///
    /// Revert-check performed: put `horizontal_wrapped` back and this goes
    /// red, naming the first width that took a second line.
    #[test]
    fn the_pedalboard_is_one_row_however_narrow_the_window_is() {
        let set = crate::settings::Settings::default();
        let p = crate::recorder_panel::palette(&set);
        let st = FaceStyle::new(p.bg, p.lcd, p.lcd_face);
        let names = [
            "comp", "wah", "drive", "chorus", "trem", "echo", "verb",
        ];
        for width in (150..=620).step_by(5).map(|w| w as f32) {
            let mut live = FaceLive {
                face: crate::ports::BuiltinFace {
                    path: AMP_PATH.to_owned(),
                    ..Default::default()
                },
                pedals: Some(std::array::from_fn(|i| names[i].to_owned())),
                ..Default::default()
            };
            let words = chip_looks(&mut live, &st, width);
            // The chips are whatever survived the cut of each name, so they
            // are found by prefix rather than by the whole word — at 150
            // points every one of them is an initial and an ellipsis.
            let rows: Vec<f32> = names
                .iter()
                .filter_map(|n| {
                    words
                        .iter()
                        .find(|(w, _)| {
                            !w.is_empty()
                                && n.starts_with(
                                    w.trim_end_matches('\u{2026}').trim_end_matches("..."),
                                )
                        })
                        .map(|(_, l)| l.at.center().y)
                })
                .collect();
            assert_eq!(
                rows.len(),
                7,
                "at {width} points the board painted {} chips, not seven",
                rows.len()
            );
            let top = rows.iter().copied().fold(f32::MAX, f32::min);
            let bottom = rows.iter().copied().fold(f32::MIN, f32::max);
            assert!(
                bottom - top < 4.0,
                "at {width} points the pedalboard took more than one line - \
                 the chips' rows span {:.1} points, so a window dragged \
                 through this width flips between two pictures",
                bottom - top
            );
        }
    }

    /// **A bypassed pedal chip does not look like a live one — or like an
    /// empty one.**
    ///
    /// The seeded board ships switched OFF, which the owner asked for
    /// ("which should be off by default for beta testing"), and shipping it
    /// off is only honest if it can be SEEN: seven chips wearing seven names
    /// and making no sound is a worse fault than the loudness it avoids.
    /// A chip had exactly two looks, empty and filled, so there was nothing
    /// for the third state to be drawn as — and the shift-click that toggles
    /// it (`App::bay_gesture`, the same door a rack bay's gesture comes
    /// through) had worked all along with nothing on screen answering.
    ///
    /// Measured on the painted frame rather than on the flag: the ink is
    /// read out of the galley's own section, because
    /// `TextShape::fallback_color` is not the colour a `RichText` was
    /// coloured with, and the ground is the last opaque rectangle painted
    /// under the word, because that is the only way to ask what a word
    /// actually landed on.
    ///
    /// A bypassed chip differs from a live one in GROUND and in INK, which
    /// is the pair `mixer_panel` already uses for a bypassed bay — a
    /// recessed light and a name pulled toward its ground. It is deliberately
    /// NOT struck through: the owner ruled that out ("Do not cross out the
    /// names... Just do what the tracks do with their bypassed inserts"), so
    /// the absence of the mark is now part of what this pins, and putting it
    /// back turns the first assert red rather than going unnoticed.
    ///
    /// The third claim is the one a single-signal design would fail: a
    /// bypassed chip has to differ from an EMPTY one too, and with the
    /// strikethrough gone the ground is what carries that.
    #[test]
    fn a_bypassed_pedal_chip_does_not_look_like_a_live_one() {
        let set = crate::settings::Settings::default();
        let p = crate::recorder_panel::palette(&set);
        let st = FaceStyle::new(p.bg, p.lcd, p.lcd_face);
        let mut live = FaceLive {
            face: crate::ports::BuiltinFace {
                path: AMP_PATH.to_owned(),
                ..Default::default()
            },
            // Six tenants and one empty seat, so all three looks are in the
            // one frame and can be compared against each other rather than
            // against a colour spelled here.
            pedals: Some([
                "comp".to_owned(),
                "wah".to_owned(),
                "drive".to_owned(),
                "chorus".to_owned(),
                "trem".to_owned(),
                "echo".to_owned(),
                String::new(),
            ]),
            pedals_off: [false, true, false, false, false, false, false],
            ..Default::default()
        };
        let words = chip_looks(&mut live, &st, 700.0);
        let look = |word: &str| {
            words
                .iter()
                .find(|(s, _)| s == word)
                .unwrap_or_else(|| {
                    panic!(
                        "nothing on the board says {word:?}; it says {:?}",
                        words.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>()
                    )
                })
                .1
        };
        let live_chip = look("comp");
        let off_chip = look("wah");
        let empty_chip = look("+");
        assert!(
            !live_chip.struck && !empty_chip.struck && !off_chip.struck,
            "a chip is struck through - the desk says bypassed with a recessed \
             ground and a quiet name, and nowhere with a line through the \
             word: live {live_chip:?}, \
             empty {empty_chip:?}"
        );

        assert_ne!(
            off_chip.ground, live_chip.ground,
            "a bypassed chip stands on the same surface as a live one"
        );
        assert_ne!(
            off_chip.ink, live_chip.ink,
            "a bypassed chip wears the same ink as a live one"
        );
        assert_ne!(
            off_chip.ground, empty_chip.ground,
            "a bypassed chip is indistinguishable from an EMPTY seat, which is \
             a different answer: one has a pedal in it"
        );
        // And the ink a bypassed chip does wear is legible on the surface it
        // landed on — `quiet_ink` climbs until it is, and this is the frame
        // saying it climbed against the right surface.
        let got = crate::recorder_panel::contrast_ratio(off_chip.ink, off_chip.ground);
        assert!(
            got >= 3.0,
            "a bypassed chip's word is {got:.2}:1 on what it landed on, which \
             is under the quiet floor"
        );
    }

    /// **The pedalboard fits the panel, at every width the panel can be.**
    ///
    /// The owner's report was "menus that are cut off in them (cut off on
    /// the right side): Imager, Amp", and this is the amp's half of it.
    /// `cells_across` divided the row honestly all along; what nobody
    /// noticed is that `add_sized` only ASKS. egui sizes a button from its
    /// own galley plus the theme's padding and takes the larger of that and
    /// the size it was handed, so seven ten-character labels claimed about
    /// four hundred and eighty points however narrow the window was, and the
    /// last chips were quietly clipped away. The word is cut to the room
    /// now, so the row's width follows the panel's.
    ///
    /// The widths swept start at the narrowest a dialog can be dragged to —
    /// the 320-point floor, less the plugin margin either side.
    #[test]
    fn the_pedalboard_fits_the_panel_at_every_width() {
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::FontChoice::default(), None);
        fonts::apply_text_styles(&ctx);
        let set = crate::settings::Settings::default();
        let p = crate::recorder_panel::palette(&set);
        let st = FaceStyle::new(p.bg, p.lcd, p.lcd_face);
        let mut bad: Vec<String> = Vec::new();
        for w in [296.0f32, 316.0, 400.0, 516.0, 700.0, 1200.0] {
            let mut live = FaceLive {
                face: crate::ports::BuiltinFace {
                    path: AMP_PATH.to_owned(),
                    params: (0..ID_CEILING as u32)
                        .map(|i| BuiltinFaceParam {
                            id: i,
                            symbol: format!("p{i}"),
                            name: format!("KNOB {i}"),
                            units: "%".to_owned(),
                            default: 0.5,
                            reading: "50%".to_owned(),
                            choices: vec!["off".to_owned(), "on".to_owned()],
                            steps: 0,
                            value: 0.5,
                        })
                        .collect(),
                    ..Default::default()
                },
                // The longest a chip can ever wear: `pedal_label` cuts at
                // ten characters, so this is the worst case by construction.
                pedals: Some(std::array::from_fn(|_| "compresso\u{2026}".to_owned())),
                ..Default::default()
            };
            let screen =
                Rect::from_min_size(Pos2::ZERO, Vec2::new(w, 900.0));
            let mut took = f32::MIN;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            took = ui
                                .scope(|ui| {
                                    let _ = draw_amp(ui, &st, &mut live);
                                })
                                .response
                                .rect
                                .right();
                        });
                },
            );
            // The allocation is one question and what got PAINTED is the
            // other: egui clips the second kind away, which is exactly why
            // this shipped unseen.
            let mut painted = f32::MIN;
            for cs in &out.shapes {
                let b = cs.shape.visual_bounding_rect();
                if b.is_positive() && b.right().is_finite() {
                    painted = painted.max(b.right());
                }
            }
            // A point of slack for the fractional widths egui justifies to;
            // the fault this pins ran to a hundred and sixty.
            if took > w + 1.0 {
                bad.push(format!("at {w}: took {took:.1}"));
            }
            if painted > w + 1.0 {
                bad.push(format!("at {w}: painted to {painted:.1}"));
            }
        }
        assert!(bad.is_empty(), "the amp overflows:\n  {}", bad.join("\n  "));
    }

    /// The face's path const matches the suite table row that routes to it —
    /// one spelling, asserted where both live.
    #[test]
    fn the_amp_path_is_the_suite_tables_spelling() {
        assert!(
            crate::faces::SUITE_UNITS.iter().any(|(p, ..)| *p == AMP_PATH),
            "the amp is not in SUITE_UNITS, so no face would ever open"
        );
    }

    /// **The amp is whole at its OWN window, on every font, with a board and
    /// without one.**
    ///
    /// The owner named this panel: "menus that are cut off in them (cut off
    /// on the right side): Imager, Amp". There is no scroll area under a face
    /// on the desktop path, so a panel larger than its window is drawn and
    /// unreachable. The panel is a picture now and gives its height way to
    /// the window it is in, and this is still the question: at the floor
    /// `dialogs::FACE_SIZES` lets a hand drag it to, at the size it opens at
    /// on a laptop and at its ceiling, nothing lies outside it.
    ///
    /// Both seats are swept because they are different panels: a bay on a
    /// channel strip gets seven pedals, and one on the master, a bus or a
    /// folder's extra rack gets a line of text saying why it does not.
    #[test]
    fn the_amp_is_whole_at_its_own_window_on_every_font() {
        let set = crate::settings::Settings::default();
        let p = crate::recorder_panel::palette(&set);
        let st = FaceStyle::new(p.bg, p.lcd, p.lcd_face);
        let about = crate::faces::suite_unit(AMP_PATH).map_or("", |(_, a)| a);
        let mut bad: Vec<String> = Vec::new();
        for font in face::fit::FONTS {
            let ctx = face::fit::a_ctx(font);
            for board in [true, false] {
                for (edge, window) in [
                    ("squeezed to", Vec2::new(600.0, 440.0)),
                    ("opens at", Vec2::new(760.0, 560.0)),
                    ("grown to", Vec2::new(960.0, 704.0)),
                ] {
                    let mut live = face::fit::a_worst_case_face(AMP_PATH, ID_CEILING, STEPPED, board);
                    let (right, bottom) =
                        face::fit::escape(&ctx, window, about, &st.s, &mut |ui| {
                            // Through `faces::draw` rather than `draw_amp`,
                            // because the strip it appends under every face
                            // is the thing this panel must leave room for —
                            // and the amp alone, measured alone, would pass
                            // while the window still clipped the save row.
                            let _ = crate::faces::draw(ui, &st, &mut live);
                        });
                    let seat = if board { "on a channel" } else { "off a channel" };
                    if right > face::fit::SLACK {
                        bad.push(format!(
                            "{} {seat} {edge} {}x{}: {right:.1} off the right",
                            font.key(),
                            window.x,
                            window.y
                        ));
                    }
                    if bottom > face::fit::SLACK {
                        bad.push(format!(
                            "{} {seat} {edge} {}x{}: {bottom:.1} off the bottom",
                            font.key(),
                            window.x,
                            window.y
                        ));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "the amp is drawn outside its own window:\n  {}",
            bad.join("\n  ")
        );
    }

    /// **A dial never gives up its height so the picture can keep its own.**
    ///
    /// The order the panel gives things up in is the whole design: the
    /// grille's height, then the air under the amp, then the pedals down to a
    /// row of chips, and never the control panel, because a dial that shrinks
    /// with the window is a dial nobody can set. So every height from the
    /// ceiling down is asked, and at each one a thing may only be short of
    /// its own figure if everything before it in that order has already gone.
    #[test]
    fn a_squeezed_amp_gives_up_its_air_and_never_its_rows() {
        let mut last: Option<Layout> = None;
        for h in (200..=720).rev().map(|h| h as f32) {
            let body = Rect::from_min_size(Pos2::ZERO, Vec2::new(576.0, h));
            let lay = Layout::new(body, true);
            let air = lay.floor.top() - lay.shell.bottom();
            let pedal = lay.floor.height();
            assert!(lay.strip.height() >= STRIP_H, "at {h}: the control panel shrank to {}", lay.strip.height());
            assert!(pedal >= CHIP_MIN_H, "at {h}: a pedal is {pedal} points, too short to hit");
            assert!(lay.floor.bottom() <= h + 0.5 || h < BODY_LEAST, "at {h}: the floor ends at {}", lay.floor.bottom());
            if air < AIR - 0.01 {
                assert!(
                    lay.grille.height() <= GRILLE_LEAST + PEDAL_LEAST - CHIP_H + 0.01,
                    "at {h}: the air went before the grille did ({} points of cloth left)",
                    lay.grille.height()
                );
            }
            if pedal < PEDAL_H - 0.01 {
                assert!(air <= AIR_LEAST + 0.01, "at {h}: the pedals shrank with {air} points of air left");
            }
            if let Some(l) = last {
                assert!(lay.strip.height() <= l.strip.height() + 0.01, "at {h}: the strip grew in a shorter window");
                assert!(pedal <= l.floor.height() + 0.01, "at {h}: the pedals grew in a shorter window");
            }
            last = Some(lay);
        }
        // And at the smallest window a hand can drag to, a pedal is still a
        // pedal: the chips are for a window drawn inside another, which has
        // no floor of its own.
        let foot = 34.0;
        let least = Rect::from_min_size(Pos2::ZERO, Vec2::new(576.0, 440.0 - 26.0 - 24.0 - 20.0 - foot));
        assert!(Layout::new(least, true).floor.height() >= PEDAL_LEAST);
    }

    /// One amp and one hand on it: a context that keeps its memory from frame
    /// to frame, the live state the app would push, and every ask that came
    /// back.
    struct Hand {
        ctx: egui::Context,
        live: FaceLive,
        st: FaceStyle,
        t: f64,
        asks: Vec<FaceAction>,
        /// What a screen reader was given to say, since the last key.
        said: Vec<String>,
        /// The button it presses with.
        with: egui::PointerButton,
        out: Option<egui::FullOutput>,
    }

    const WINDOW: Vec2 = Vec2::new(736.0, 520.0);

    impl Hand {
        fn on(live: FaceLive) -> Self {
            let st = style_of(&crate::settings::Settings::default());
            let ctx = face::fit::a_ctx(fonts::FontChoice::default());
            let mut h = Self { ctx, live, st, t: 0.0, asks: Vec::new(), said: Vec::new(), with: egui::PointerButton::Primary, out: None };
            h.frame(vec![], egui::Modifiers::NONE);
            h.frame(vec![], egui::Modifiers::NONE);
            h.asks.clear();
            h
        }

        /// One frame, the panel's edits applied as the app mirrors them.
        fn frame(&mut self, events: Vec<egui::Event>, modifiers: egui::Modifiers) {
            self.t += 0.02;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
                time: Some(self.t),
                modifiers,
                events,
                ..Default::default()
            };
            let mut ask = None;
            let (st, live) = (self.st, &mut self.live);
            let out = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    face::fit::dress(ui.style_mut(), &st.s);
                    face::keep(&mut ask, draw_amp(ui, &st, live));
                });
            });
            self.said.extend(out.platform_output.events.iter().filter_map(|e| match e {
                egui::output::OutputEvent::FocusGained(info) => info.label.clone(),
                _ => None,
            }));
            self.out = Some(out);
            if let Some(a) = ask {
                match &a {
                    FaceAction::Set { id, value } => set_value(&mut self.live, *id, *value),
                    FaceAction::SetPair { id_a, value_a, id_b, value_b } => {
                        set_value(&mut self.live, *id_a, *value_a);
                        set_value(&mut self.live, *id_b, *value_b);
                    }
                    _ => {}
                }
                self.asks.push(a);
            }
        }

        fn button(&mut self, at: Pos2, pressed: bool, m: egui::Modifiers) {
            let press = egui::Event::PointerButton { pos: at, button: self.with, pressed, modifiers: m };
            self.frame(vec![egui::Event::PointerMoved(at), press], m);
        }

        fn click(&mut self, at: Pos2, m: egui::Modifiers) -> Vec<FaceAction> {
            self.asks.clear();
            self.frame(vec![egui::Event::PointerMoved(at)], m);
            self.button(at, true, m);
            self.button(at, false, m);
            self.frame(vec![], m);
            std::mem::take(&mut self.asks)
        }

        /// Press at the first point, travel through the rest, let go at the
        /// last: every ask made on the way.
        fn drag(&mut self, path: &[Pos2]) -> Vec<FaceAction> {
            let none = egui::Modifiers::NONE;
            self.asks.clear();
            self.frame(vec![egui::Event::PointerMoved(path[0])], none);
            self.button(path[0], true, none);
            for &p in &path[1..] {
                self.frame(vec![egui::Event::PointerMoved(p)], none);
            }
            self.button(path[path.len() - 1], false, none);
            self.frame(vec![], none);
            std::mem::take(&mut self.asks)
        }

        fn key(&mut self, key: egui::Key, m: egui::Modifiers) -> Vec<FaceAction> {
            self.asks.clear();
            self.said.clear();
            let e = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m };
            self.frame(vec![e(true)], m);
            self.frame(vec![e(false)], m);
            std::mem::take(&mut self.asks)
        }

        fn layout(&self) -> Layout {
            let mut lay = None;
            let _ = self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
                    time: Some(self.t),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        face::fit::dress(ui.style_mut(), &self.st.s);
                        let foot = crate::faces::preset_foot_height(ui);
                        let room = ui.available_rect_before_wrap();
                        let body = Rect::from_min_max(room.min, room.max - Vec2::new(0.0, foot));
                        lay = Some(Layout::new(body, self.live.pedals.is_some()));
                    });
                },
            );
            lay.expect("the layout ran")
        }

        fn mic(&self) -> Mic {
            let lay = self.layout();
            let v = |id| param(&self.live, id).map_or(0.0, |p| p.value);
            let (c, r) = cones(lay.grille, face::step_of(v(P_CAB), 3));
            Mic::new(c[0], r, v(P_MIC_POS), v(P_MIC_DIST))
        }

        /// The focus walked with Tab until the named thing speaks up, and
        /// everything it said on the way.
        fn tab_to(&mut self, what: &str) -> Option<String> {
            for _ in 0..80 {
                self.key(egui::Key::Tab, egui::Modifiers::NONE);
                if let Some(said) = self.said.iter().find(|s| s.contains(what)) {
                    return Some(said.clone());
                }
            }
            None
        }
    }

    /// **The panel draws any prefix of the engine's table without a hole.**
    ///
    /// The engine appends its new controls in steps and a face can meet an
    /// older host, so what is pushed is any first part of the table. A
    /// control that was not pushed is not on the strip, and the strip shares
    /// its width among the ones that are: no empty cell, and no divider
    /// standing beside a group with nothing in it.
    ///
    /// Revert check, performed: lay the strip out from `GROUPS` whole and the
    /// shortest prefix fails with a cell kept for every control it was not
    /// given.
    #[test]
    fn any_prefix_of_the_table_is_a_whole_panel() {
        let every: Vec<Ctl> = GROUPS.iter().flat_map(|g| g.iter().copied()).collect();
        for n in 0..=ID_CEILING {
            let live = an_amp(n);
            let at = Rect::from_min_size(Pos2::ZERO, Vec2::new(722.0, STRIP_H));
            let strip = Strip::new(at, |id| param(&live, id).is_some());
            // A cell for each control that is there and for no other, and the
            // cells side by side from one end of the strip to the other.
            assert_eq!(
                strip.cells.iter().map(|(c, _)| c.id).collect::<Vec<_>>(),
                every.iter().map(|c| c.id).filter(|id| (*id as usize) < n).collect::<Vec<_>>(),
                "with {n} pushed the strip has cells for these"
            );
            let mut x = at.left() + 5.0;
            for (c, r) in strip.cells.iter().map(|(c, r)| (c.name, *r)).chain([("lamp", strip.lamp)]) {
                let gap = r.left() - x;
                assert!(
                    gap.abs() < 0.05 || (gap - GROUP_GAP).abs() < 0.05,
                    "with {n} pushed there is a hole of {gap:.1} points before {c}"
                );
                x = r.right();
            }
            assert!((x - (at.right() - 5.0)).abs() < 0.1, "with {n} pushed the strip ends at {x}");
            let mut hand = Hand::on(live);
            hand.frame(vec![], egui::Modifiers::NONE);
            let words = words_of(&hand);
            for c in &every {
                assert_eq!(
                    words.iter().filter(|(w, _)| w == c.name).count(),
                    usize::from((c.id as usize) < n),
                    "with {n} pushed, {} is on the panel the wrong number of times",
                    c.name
                );
            }
            // No cabinet to choose is a cloth with no cabinet behind it.
            assert_eq!(words.iter().any(|(w, _)| w == NO_CAB), n <= P_CAB as usize, "with {n} pushed");
        }
    }

    /// **The ids on the panel are the engine's.** This crate cannot see the
    /// engine's table, so the table is read as text: every row the engine
    /// pushes is the control this panel draws under that id, by symbol and by
    /// name, whether it has appended the last of them yet or not.
    ///
    /// Revert check, performed: trade the ids of the treble and the bass and
    /// both are named.
    #[test]
    fn the_panels_ids_are_the_engines() {
        let source = include_str!("../../tangent/src/builtin_fx.rs");
        let table = source.split("const AMP_FACE_PARAMS: &[ParamSpec] = &[").nth(1).expect("the engine's amp table");
        let table = table.split("\n];").next().expect("its end");
        let ours = an_amp(ID_CEILING);
        let mut bad = Vec::new();
        let mut rows = 0;
        for (i, row) in table.split("ParamSpec {").skip(1).enumerate() {
            rows += 1;
            let word = |key: &str| row.split(key).nth(1).and_then(|r| r.split('"').next()).unwrap_or("nothing");
            let (symbol, name) = (word("symbol: \""), word("name: \""));
            let Some(p) = ours.face.params.get(i) else {
                bad.push(format!("{i} {symbol} is not on the panel"));
                continue;
            };
            // What the panel engraves over it, where it engraves the name.
            let engraved = GROUPS.iter().flat_map(|g| g.iter()).find(|c| c.id as usize == i).map(|c| c.name);
            if (p.symbol.as_str(), p.name.as_str()) != (symbol, name)
                || engraved.is_some_and(|e| e != name.to_uppercase())
            {
                bad.push(format!("{i} is {symbol} {name:?} to the engine and {engraved:?} here"));
            }
        }
        assert!(rows >= 9, "the engine's table was not found: {rows} rows");
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Every shape in `s`, the ones inside a group too.
    fn each_shape(s: &Shape, f: &mut impl FnMut(&Shape)) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| each_shape(s, f)),
            s => f(s),
        }
    }

    /// Every word the last frame painted, and where.
    fn words_of(hand: &Hand) -> Vec<(String, Rect)> {
        fn walk(s: &Shape, into: &mut Vec<(String, Rect)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, into)),
                Shape::Text(t) => {
                    into.push((t.galley.text().to_owned(), Rect::from_min_size(t.pos, t.galley.rect.size())));
                }
                _ => {}
            }
        }
        let mut words = Vec::new();
        for cs in &hand.out.as_ref().expect("a frame ran").shapes {
            walk(&cs.shape, &mut words);
        }
        words
    }

    /// **Dragging the mic writes both of its numbers in one ask, and never
    /// one of them alone.** Two asks for one gesture would be two ledger
    /// moves a frame apart, and a diagonal would come out as a staircase.
    ///
    /// Revert check, performed: return a `Set` for the larger of the two
    /// moves and this fails on the first frame of the drag.
    #[test]
    fn dragging_the_mic_is_one_gesture_that_writes_both_numbers() {
        let mut hand = Hand::on(an_amp(ID_CEILING));
        let mic = hand.mic();
        let from = mic.hit().center();
        // Half the cone across and half the travel down, in ten steps.
        let to = from + Vec2::new(mic.across * 0.5, mic.down * 0.5);
        let path: Vec<Pos2> = (0..=10).map(|k| from + (to - from) * (k as f32 / 10.0)).collect();
        let asks = hand.drag(&path);
        assert!(asks.len() > 3, "the drag asked for nothing: {asks:?}");
        for a in &asks {
            assert!(
                matches!(a, FaceAction::SetPair { id_a: P_MIC_POS, id_b: P_MIC_DIST, .. }),
                "a mic drag asked for {a:?}"
            );
        }
        let v = |h: &Hand, id| param(&h.live, id).map_or(-1.0, |p| p.value);
        assert!((v(&hand, P_MIC_POS) - 0.85).abs() < 0.02, "the mic is at {}", v(&hand, P_MIC_POS));
        assert!((v(&hand, P_MIC_DIST) - 0.65).abs() < 0.02, "the mic is {} off", v(&hand, P_MIC_DIST));

        // Double-click: both go home, again as one.
        let at = hand.mic().hit().center();
        hand.click(at, egui::Modifiers::NONE);
        let asks = hand.click(at, egui::Modifiers::NONE);
        assert_eq!(
            asks,
            vec![FaceAction::SetPair { id_a: P_MIC_POS, value_a: 0.35, id_b: P_MIC_DIST, value_b: 0.15 }]
        );
    }

    /// **Past the end of its travel the mic stops and the hand goes on, and
    /// they meet again where they parted.** Counting from the clamped value
    /// instead leaves the mic somewhere the pointer is not, for the rest of
    /// the drag, and it is never under the hand again.
    ///
    /// Revert check, performed: start each frame from the pushed value and
    /// the mic comes back short by the whole overshoot.
    #[test]
    fn a_mic_dragged_past_the_edge_comes_back_under_the_hand() {
        let mut hand = Hand::on(an_amp(ID_CEILING));
        let mic = hand.mic();
        let from = mic.hit().center();
        let far = from + Vec2::new(mic.across * 1.4, 0.0);
        let back = from + Vec2::new(mic.across * 0.2, 0.0);
        let mut path: Vec<Pos2> = (0..=8).map(|k| from + (far - from) * (k as f32 / 8.0)).collect();
        path.extend((1..=8).map(|k| far + (back - far) * (k as f32 / 8.0)));
        hand.drag(&path);
        let pos = param(&hand.live, P_MIC_POS).map_or(-1.0, |p| p.value);
        assert!((pos - 0.55).abs() < 0.02, "the hand is at 0.55 and the mic is at {pos}");
    }

    /// **The mic answers the keyboard, and says where it is.** It is the one
    /// control on the panel whose picture is its reading, so a hand on Tab
    /// and a screen reader have to be told in words what the drawing shows.
    ///
    /// Revert check, performed: drop the mic's `widget_info` and the focus
    /// never lands on anything called a microphone. Interact with a dial a
    /// second time after its reading and the walk never leaves the volume.
    #[test]
    fn the_mic_is_moved_by_the_arrows_and_says_its_caption() {
        use egui::{Key, Modifiers};
        let mut hand = Hand::on(an_amp(ID_CEILING));
        let said = hand.tab_to("microphone").expect("the focus never reached the microphone");
        assert_eq!(said, "microphone, just off centre, 5 cm");
        let v = |h: &Hand, id| param(&h.live, id).map_or(-1.0, |p| p.value);
        for (key, id, up) in [
            (Key::ArrowRight, P_MIC_POS, true),
            (Key::ArrowLeft, P_MIC_POS, false),
            (Key::ArrowDown, P_MIC_DIST, true),
            (Key::ArrowUp, P_MIC_DIST, false),
        ] {
            let was = v(&hand, id);
            let asks = hand.key(key, Modifiers::NONE);
            assert!(
                matches!(asks.as_slice(), [FaceAction::Set { id: i, value }] if *i == id && (*value > was) == up),
                "{key:?} from {was} asked for {asks:?}"
            );
        }
        let was = v(&hand, P_MIC_POS);
        hand.key(Key::ArrowRight, Modifiers::SHIFT);
        let by = v(&hand, P_MIC_POS) - was;
        assert!((by - crate::a11y::FINE_STEP).abs() < 1.0e-4, "shift moved it by {by}");
    }

    /// **The footswitch is the bay's Shift, and the box is its door.**
    ///
    /// Both leave by `PedalGesture`, which `App::bay_gesture` answers, so the
    /// footswitch cannot come to mean something a shift-click on the same
    /// pedal does not, and Alt empties the seat wherever on the box it lands.
    ///
    /// Revert check, performed: take the footswitch's own target away and the
    /// first ask comes back with `shift: false`, which opens the pedal.
    #[test]
    fn the_footswitch_bypasses_and_the_box_opens() {
        use egui::Modifiers;
        let mut hand = Hand::on(an_amp(ID_CEILING));
        let seats = seats(hand.layout().floor);
        let ask = |alt, shift| vec![FaceAction::PedalGesture { pedal: 2, alt, shift }];
        let foot = footswitch_at(seats[2]).center();
        let box_ = seats[2].center_top() + Vec2::new(0.0, 14.0);
        assert_eq!(hand.click(foot, Modifiers::NONE), ask(false, true));
        assert_eq!(hand.click(foot, Modifiers::SHIFT), ask(false, true));
        assert_eq!(hand.click(foot, Modifiers::ALT), ask(true, true));
        assert_eq!(hand.click(box_, Modifiers::NONE), ask(false, false));
        assert_eq!(hand.click(box_, Modifiers::SHIFT), ask(false, true));
        assert_eq!(hand.click(box_, Modifiers::ALT), ask(true, false));
        // An empty seat is all door: there is nothing to switch.
        let mut paths = crate::recorder::AMP_DEFAULT_BOARD;
        paths[2] = "";
        stand(&mut hand.live, paths);
        assert_eq!(hand.click(foot, Modifiers::NONE), ask(false, false));
    }

    /// **The pilot lamp is the bypass**: pressing it asks for the state it is
    /// not in, by value and not as a flip.
    #[test]
    fn the_pilot_lamp_is_the_bypass() {
        for off in [false, true] {
            let mut live = an_amp(ID_CEILING);
            live.bypassed = off;
            let mut hand = Hand::on(live);
            let strip = hand.layout().strip;
            let lamp = Strip::new(strip, |_| true).lamp.center();
            assert_eq!(hand.click(lamp, egui::Modifiers::NONE), vec![FaceAction::SetBypass { on: !off }]);
            let word = if off { "bypassed" } else { "on" };
            assert!(words_of(&hand).iter().any(|(w, _)| w == word), "the lamp does not say {word:?}");
        }
    }

    /// **A board behind a bypassed amp looks out of circuit, and says which
    /// pedals are waiting**: every box as quiet as a bypassed one, because
    /// none is heard, and an ember in the lamp of the ones that come back
    /// with the amp. The one that is off has no ember, and a reader is told
    /// the same.
    ///
    /// Revert check, performed: with `waits` never set the comp keeps its
    /// lit ground behind a dark amp.
    #[test]
    fn a_board_behind_a_bypassed_amp_is_quiet_and_says_which_pedals_wait() {
        let st = style_of(&crate::settings::Settings::default());
        let look = |amp_off: bool, word: &str| {
            let mut live = an_amp(ID_CEILING);
            live.pedals_off = [false, true, false, false, false, false, false];
            live.bypassed = amp_off;
            let words = chip_looks(&mut live, &st, 700.0);
            words.into_iter().find(|(s, _)| s == word).unwrap_or_else(|| panic!("no {word:?} on the board")).1
        };
        let word = |n: usize| pedal_name(crate::recorder::AMP_DEFAULT_BOARD[n]).to_uppercase();
        let (first, second) = (word(0), word(1));
        let (lit, waits) = (look(false, &first), look(true, &first));
        assert_ne!(waits.ground, lit.ground, "a pedal nobody hears stands lit behind a bypassed amp");
        assert_ne!(waits.ink, lit.ink);
        assert_eq!(look(true, &second), look(false, &second), "a bypassed pedal changed with the amp");
        let got = crate::recorder_panel::contrast_ratio(waits.ink, waits.ground);
        assert!(got >= 3.0, "a waiting pedal's word is {got:.2}:1 on its box");

        // The lamps, by the colour in the middle of each.
        let ember = face::lerp(LAMP_OUT, LAMP_LIT, 0.70);
        let embers = |amp_off: bool, off: [bool; AMP_PEDALS]| {
            let mut live = an_amp(ID_CEILING);
            (live.bypassed, live.pedals_off) = (amp_off, off);
            let hand = Hand::on(live);
            let floor = hand.layout().floor;
            let out = hand.out.as_ref().expect("a frame ran");
            let mut lamps = 0;
            for cs in &out.shapes {
                each_shape(&cs.shape, &mut |s| {
                    if let Shape::Circle(c) = s {
                        lamps += usize::from(c.fill == ember && floor.contains(c.center));
                    }
                });
            }
            lamps
        };
        let mixed = [false, true, false, false, true, false, false];
        assert_eq!((embers(true, mixed), embers(false, mixed)), (5, 0), "the embers are not the pedals that wait");

        let mut live = an_amp(ID_CEILING);
        (live.bypassed, live.pedals_off) = (true, mixed);
        let mut hand = Hand::on(live);
        let said = hand.tab_to("pedal 1,").expect("the focus never reached the first pedal");
        assert!(said.ends_with("on, but the amp is bypassed"), "{said}");
        let said = hand.tab_to("pedal 2,").expect("the focus never reached the second pedal");
        assert!(said.ends_with(", bypassed"), "{said}");

        // **Another amp on the track keeps the board in**: this one's window
        // says what is heard, and what its lamp would do to it.
        let mut live = an_amp(ID_CEILING);
        (live.bypassed, live.amps_in, live.pedals_off) = (true, 1, [false; AMP_PEDALS]);
        assert!(pilot_says(&live).contains("the track's other amp"));
        let mut hand = Hand::on(live);
        let said = hand.tab_to("pedal 1,").expect("the focus never reached the first pedal");
        assert!(said.ends_with(", on"), "{said}");
        let mut live = an_amp(ID_CEILING);
        (live.bypassed, live.pedals) = (false, None);
        assert!(!pilot_says(&live).contains("pedals"), "an amp with no board speaks of its pedals");
    }

    /// **A pedal dragged along the board asks to change places with the one
    /// it was let go over**, and a drag that ends where it began, or off the
    /// floor, asks for nothing: letting go somewhere that is not a seat is
    /// how a hand changes its mind.
    #[test]
    fn a_pedal_dragged_to_another_seat_asks_to_move() {
        let mut hand = Hand::on(an_amp(ID_CEILING));
        let seats = seats(hand.layout().floor);
        let grip = |i: usize| seats[i].center_top() + Vec2::new(0.0, 14.0);
        let carry = |to: Pos2| -> Vec<Pos2> {
            (0..=8).map(|k| grip(1) + (to - grip(1)) * (k as f32 / 8.0)).collect()
        };
        assert_eq!(hand.drag(&carry(grip(4))), vec![FaceAction::MovePedal { from: 1, to: 4 }]);
        assert_eq!(hand.drag(&carry(grip(1) + Vec2::new(20.0, 6.0))), vec![]);
        assert_eq!(hand.drag(&carry(Pos2::new(grip(4).x, 120.0))), vec![]);
        // And the right button is the menu's, however far it slips.
        hand.with = egui::PointerButton::Secondary;
        assert_eq!(hand.drag(&carry(grip(4))), vec![], "the right button moved a pedal");
    }

    /// The longest names a hosted pedal can bring, and the two shapes they
    /// come in: words to break at, and none.
    const LONG: [&str; 2] = ["/x/Vintage Tape Echo Deluxe Anniversary II.vst3", "/x/Supercalifragilistic.vst3"];

    /// **What is printed on a pedal stays on the pedal**, at every width a
    /// window can be, on every font, tall or a chip, and what is printed on
    /// the cloth stays on the cloth.
    ///
    /// Revert check, performed: print the whole name instead of the broken
    /// one and the first window reports it over both edges of its box.
    #[test]
    fn no_word_overflows_the_pedal_it_is_printed_on() {
        let st = style_of(&crate::settings::Settings::default());
        let mut bad = Vec::new();
        for font in face::fit::FONTS {
            let ctx = face::fit::a_ctx(font);
            for (w, h) in [(576.0, 340.0), (576.0, 200.0), (736.0, 460.0), (936.0, 620.0), (320.0, 500.0)] {
                for off in [false, true] {
                    let mut live = an_amp(ID_CEILING);
                    let mut board = crate::recorder::AMP_DEFAULT_BOARD;
                    (board[1], board[5]) = (LONG[0], LONG[1]);
                    stand(&mut live, board);
                    live.pedals_off = [off; AMP_PEDALS];
                    set_value(&mut live, P_MIC_POS, 0.2);
                    let mut lay = None;
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
                        ..Default::default()
                    };
                    let mut run = || {
                        ctx.run(input.clone(), |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                                face::fit::dress(ui.style_mut(), &st.s);
                                let foot = crate::faces::preset_foot_height(ui);
                                let body = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, (h - foot).max(BODY_LEAST)));
                                lay = Some(Layout::new(body, true));
                                let _ = draw_amp(ui, &st, &mut live);
                            });
                        })
                    };
                    let _ = run();
                    let out = run();
                    let lay = lay.expect("it ran");
                    let seats = seats(lay.floor);
                    let mut on_board = 0;
                    for cs in &out.shapes {
                        let Shape::Text(t) = &cs.shape else { continue };
                        let r = Rect::from_min_size(t.pos, t.galley.rect.size());
                        let home = seats
                            .iter()
                            .copied()
                            .chain([lay.strip, lay.grille])
                            .find(|s| s.contains(r.center()));
                        on_board += usize::from(seats.iter().any(|s| s.contains(r.center())));
                        if !home.is_some_and(|s| s.expand(0.6).contains_rect(r)) {
                            bad.push(format!(
                                "{} {w}x{h}: {:?} at {r:?} is not inside {home:?}",
                                font.key(),
                                t.galley.text()
                            ));
                        }
                    }
                    assert!(on_board >= AMP_PEDALS, "{} {w}x{h}: only {on_board} words on the board", font.key());
                }
            }
        }
        assert!(bad.is_empty(), "words off their boxes:\n  {}", bad.join("\n  "));
    }

    /// Every surface the app ships and both of each one's lights: the dress
    /// the pedals are measured in.
    fn every_dress() -> Vec<(String, FaceStyle)> {
        let mut out = Vec::new();
        for t in crate::theme::factory() {
            for dark in [false, true] {
                let mut set = crate::settings::Settings::default();
                t.apply(&mut set);
                set.dark_mode = dark;
                out.push((format!("{} {}", t.name, if dark { "dark" } else { "light" }), style_of(&set)));
            }
        }
        out
    }

    /// **A pedal's colour is a colour on every theme, and its name can be
    /// read on it.** One hue for each of our own units, taken through the
    /// theme: so on every theme, light and dark, each box can be told from
    /// the panel it stands on, in circuit and bypassed; its name clears the
    /// app's floor for a printed word and a bypassed name the floor for a
    /// quiet one; and no two of the seven the board is seeded with come out
    /// the same colour, which is what the hues are for.
    ///
    /// Revert check, performed: paint the raw hue and leave the panel's own
    /// ink on it, and most of the pairs of theme and pedal are named.
    #[test]
    fn a_pedal_reads_on_every_theme() {
        use crate::recorder_panel::contrast_ratio;
        let mut bad = Vec::new();
        for (dress, st) in every_dress() {
            let mut live: Vec<(&str, Color32)> = Vec::new();
            for path in crate::faces::SUITE_UNITS.iter().map(|u| u.0).chain(["/x/Hosted.vst3"]) {
                for off in [false, true] {
                    let s = pedal_surface(&st, hue_of(path), off);
                    let ink = if off { s.faint } else { s.ink };
                    let (want, got) = (if off { 3.0 } else { 4.5 }, contrast_ratio(ink, s.bg));
                    if got < want {
                        bad.push(format!("{dress}: {path} off={off} is {got:.2}:1 under its name"));
                    }
                    let apart = contrast_ratio(s.bg, st.s.bg);
                    if apart < 1.08 {
                        bad.push(format!("{dress}: {path} off={off} is {apart:.2}:1 off the panel"));
                    }
                    if !off && crate::recorder::AMP_DEFAULT_BOARD.contains(&path) {
                        live.push((path, s.bg));
                    }
                }
            }
            for (i, a) in live.iter().enumerate() {
                for b in &live[i + 1..] {
                    let d: i32 = (0..3).map(|k| (i32::from(a.1[k]) - i32::from(b.1[k])).abs()).sum();
                    if d < 40 {
                        bad.push(format!("{dress}: {} and {} are one colour ({d} apart)", a.0, b.0));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n  "));
    }

    /// **Every one of our own units has a hue**, so a unit that joins the
    /// suite cannot stand on the board looking like somebody else's plugin.
    #[test]
    fn every_unit_of_ours_has_its_own_hue() {
        let mut seen: Vec<(Color32, &str)> = Vec::new();
        for (path, ..) in crate::faces::SUITE_UNITS {
            let hue = hue_of(path).unwrap_or_else(|| panic!("{path} has no hue"));
            if let Some((_, other)) = seen.iter().find(|(c, _)| *c == hue) {
                panic!("{path} wears {other}'s hue");
            }
            seen.push((hue, path));
        }
        assert_eq!(hue_of("/x/Hosted.vst3"), None);
    }

    /// **A still panel asks for no frames.** The lamps glow, the cable hangs
    /// and the mic throws a shadow, and every one of them is a picture and
    /// not an animation: a face left open all evening costs nothing.
    ///
    /// Revert check, performed: a `request_repaint` in the lamp's glow and
    /// this names its line.
    #[test]
    fn a_still_amp_asks_for_no_frames() {
        let mut live = an_amp(ID_CEILING);
        live.pedals_off = [false; AMP_PEDALS];
        let mut hand = Hand::on(live);
        for _ in 0..6 {
            hand.frame(vec![], egui::Modifiers::NONE);
        }
        let causes = hand.ctx.repaint_causes();
        assert!(causes.is_empty(), "a still amp asked for a frame: {causes:?}");
        let delay = hand.out.as_ref().and_then(|o| o.viewport_output.values().map(|v| v.repaint_delay).min());
        assert_eq!(delay, Some(std::time::Duration::MAX));
    }
}

#[cfg(test)]
mod shot {
    use super::tests_support::*;
    use super::*;
    use crate::face::fit;

    /// **Render the panel to a file, so a person can look at it.** Not a test
    /// of anything: an eye. See `faces_sampler::shot` for why this exists and
    /// for the rasteriser it shares.
    ///
    ///     TANGENT_SHOT=/tmp/amp.png \
    ///       cargo test -p tangent-ui --lib faces_amp::shot \
    ///       -- --ignored --nocapture
    ///
    /// `TANGENT_SHOT_THEME=<name>`, `TANGENT_SHOT_DARK=1` and
    /// `TANGENT_SHOT_FONT=<key>` pick the dress; `TANGENT_SHOT_W` and `_H` the
    /// window. `TANGENT_SHOT_CAB=off|1|2` the cabinet, `TANGENT_SHOT_MIC=x,y`
    /// where the mic stands, `TANGENT_SHOT_BYPASS=1` the amp out of circuit,
    /// `TANGENT_SHOT_IDS=<n>` how much of the engine's table has been pushed,
    /// and `TANGENT_SHOT_BOARD=seeded|on|mixed|none` what is on the floor.
    #[test]
    #[ignore = "writes a picture for a person to look at"]
    fn draw_it() {
        let Ok(out) = std::env::var("TANGENT_SHOT") else {
            eprintln!("TANGENT_SHOT not set");
            return;
        };
        let var = |k: &str| std::env::var(format!("TANGENT_SHOT_{k}")).ok();
        let num = |k: &str, d: f32| var(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
        let mut set = crate::settings::Settings::default();
        if let Some(name) = var("THEME") {
            match crate::theme::factory().into_iter().find(|t| t.name == name) {
                Some(t) => t.apply(&mut set),
                None => eprintln!("no theme called {name}"),
            }
        }
        set.dark_mode = var("DARK").is_some();
        let st = style_of(&set);
        let font = var("FONT")
            .and_then(|k| fit::FONTS.into_iter().find(|f| f.key() == k))
            .unwrap_or_default();
        let ctx = fit::a_ctx(font);
        let window = Vec2::new(num("W", 760.0), num("H", 560.0));
        let mut live = an_amp(num("IDS", ID_CEILING as f32) as usize);
        live.bypassed = var("BYPASS").is_some();
        let cab = match var("CAB").as_deref() {
            Some("off") => 0.0,
            Some("1") => 0.5,
            _ => 1.0,
        };
        set_value(&mut live, P_CAB, cab);
        if let Some((x, y)) = var("MIC").and_then(|m| {
            let (x, y) = m.split_once(',')?;
            Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
        }) {
            set_value(&mut live, P_MIC_POS, x);
            set_value(&mut live, P_MIC_DIST, y);
            if let Some(p) = live.face.params.iter_mut().find(|p| p.id == P_MIC_DIST) {
                p.reading = format!("{:.0} cm", y * 30.0);
            }
        }
        match var("BOARD").as_deref() {
            Some("none") => live.pedals = None,
            Some("on") => live.pedals_off = [false; AMP_PEDALS],
            Some("mixed") => {
                stand(&mut live, [
                    "@tangent-comp",
                    "/x/Vintage Tape Echo Deluxe II.vst3",
                    "@tangent-drive",
                    "@tangent-phaser",
                    "@tangent-bitcrush",
                    "",
                    crate::faces_verb::VERB_PATH,
                ]);
                live.pedals_off = [false, false, true, false, false, false, true];
            }
            _ => {}
        }
        let about = crate::faces::suite_unit(AMP_PATH).map_or("", |(_, a)| a);
        let (w, h, rgba) = fit::shoot(&ctx, window, about, &st.s, &mut |ui| {
            let _ = crate::faces::draw(ui, &st, &mut live);
        });
        fit::write_png(std::path::Path::new(&out), &rgba, w, h);
        println!("wrote {out} ({w}x{h}, {} mode)", if set.dark_mode { "dark" } else { "light" });
    }
}
