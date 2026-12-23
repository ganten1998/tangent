//! Tangent Verb's face: seven keys, the tail they make, and the dials.
//!
//! **Three things from the top down, in the order a hand asks for them.** The
//! rail of keys is the question everybody has first, what kind of space: the
//! places, then the metal, then the two that bend time. The glass under it is
//! the answer drawn: the tail, along the seconds it lasts. The dials under
//! that are two rows, what a hand turns first and what it turns after.
//!
//! **A dial a category has no use for is not drawn, and nothing else moves.**
//! TIME, TONE and MIX stand in the large row for all seven, and the
//! category's own one or two always stand to the right of the groove, the
//! first of them always in the first place. The small row is the same seven
//! dials whatever key is down, in the order the sound goes: into the reverb,
//! through its tail, out of it. Only MOTION has nothing to do in the two that
//! end by themselves, and is drawn dead there.
//!
//! **The picture is the kernel's.** The host works the tail out with the
//! kernel's own maps and pushes it (`BuiltinFace::curve_db`, the road the
//! EQ's response has); [`Picture`] reads that list and this file draws it.
//! What the panel has to know by itself is where its two handles stand and how
//! a gate shuts, so the laws of TIME, PRE-DELAY and EDGE are restated here with
//! the categories' names and noons. This crate cannot see the engine's, and
//! `units/verb_face.rs` there holds every restated number to the kernel.
//!
//! **What the glass shows and what it does not.** Across is time on a square
//! root, a fixed span for each category, so that TIME is seen to move the
//! tail and not the scale. The bottom is where the tail has fallen 60 dB,
//! which is what TIME says, so the foot of the tail always stands at the
//! seconds the dial reads. The top is the level of a dry sound let through
//! whole, or a little over a gate that leans past it, so MIX lowers the tail as
//! it lowers the sound. WIDTH, DRIVE and
//! MOTION are not drawn, because a picture that pretended to show them would
//! be wrong. It is no meter: it stands still while nobody turns anything, and
//! an open window asks for no frames.
//!
//! **What gives way, and in what order**: the glass, down to
//! [`GLASS_LEAST`]; then the drawings on the keys and the captions; then the
//! size of the dials. No dial is ever dropped. The bypass row and the preset
//! strip arrive from `faces::draw`, as they do for every face, and are paid
//! for before any of it.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

use crate::control_report::{report, Drawn};
use crate::face::{self, lcd_glass, lcd_ink, lcd_text, FaceStyle, LcdTier};
use crate::faces::{FaceAction, FaceLive};
use crate::fonts;
use crate::ports::BuiltinFaceParam;

/// The Verb's sentinel path; the engine's `builtin_fx::VERB_PATH`.
pub const VERB_PATH: &str = "@tangent-verb";

/// The parameter ids, in the engine's order: dense, each its row's index,
/// append-only for ever. Restated; see the module header.
pub const P_KIND: u32 = 0;
pub const P_TIME: u32 = 1;
pub const P_SIZE: u32 = 2;
pub const P_PREDELAY: u32 = 3;
pub const P_TONE: u32 = 4;
pub const P_BASS: u32 = 5;
pub const P_LOW_CUT: u32 = 6;
pub const P_DISTANCE: u32 = 7;
pub const P_ECHO: u32 = 8;
pub const P_CHIRP: u32 = 9;
pub const P_SHAPE: u32 = 10;
pub const P_EDGE: u32 = 11;
pub const P_DRIVE: u32 = 12;
pub const P_MOTION: u32 = 13;
pub const P_WIDTH: u32 = 14;
pub const P_MIX: u32 = 15;

/// One past the highest id the panel places: what a dense harness numbers its
/// parameters up to (`face::fit::FACES`).
pub const ID_CEILING: usize = 16;

/// The ids with positions, for the shared sweeps: the category alone.
pub const STEPPED: &[u32] = &[P_KIND];

// ── the kernel's own words and maps, restated ───────────────────────────────

/// The categories, in the order of the category's steps: step `i` stands at
/// `i / 6`.
pub const KIND_LABELS: [&str; 7] = ["Room", "Hall", "Dome", "Plate", "Spring", "Gated", "Reverse"];
const PLATE: usize = 3;
const SPRING: usize = 4;
/// From here on a category has no tail to die away: it stands open and shuts,
/// or it swells and breaks.
const GATED: usize = 5;
const REVERSE: usize = 6;

/// TIME at noon, seconds, category by category.
pub const TIME_NOON: [f32; 7] = [0.7, 2.0, 5.0, 2.0, 2.0, 0.25, 0.5];

/// Columns of each of the picture's three lines.
pub const PICTURE_COLUMNS: usize = 96;
/// How many seconds the glass spans, category by category.
pub const PICTURE_SPAN: [f32; 7] = [3.0, 8.5, 21.0, 8.5, 8.5, 1.7, 2.7];

/// The category a position of dial 0 stands for.
pub fn kind_of(v: f32) -> usize {
    face::step_of(v, KIND_LABELS.len() as i32)
}

/// TIME, seconds.
pub fn time_s(kind: usize, v: f32) -> f32 {
    TIME_NOON[kind] * 16f32.powf(v - 0.5)
}

/// Where TIME has to stand to last `s` seconds.
pub fn time_at(kind: usize, s: f32) -> f32 {
    (0.5 + (s.max(1.0e-6) / TIME_NOON[kind]).log(16.0)).clamp(0.0, 1.0)
}

/// PRE-DELAY, seconds.
pub fn predelay_s(v: f32) -> f32 {
    0.2 * v * v
}

/// EDGE: how long a gate takes to shut and a swell to break, seconds.
pub fn edge_s(v: f32) -> f32 {
    0.002 * 250f32.powf(v)
}

/// Where PRE-DELAY has to stand to wait `s` seconds.
pub fn predelay_at(s: f32) -> f32 {
    (s.max(0.0) / 0.2).sqrt().min(1.0)
}

// ── what a category is to the panel ─────────────────────────────────────────

struct Place {
    /// What the key says to a hand resting on it.
    tip: &'static str,
    /// The dials that are this category's own, first place first.
    own: &'static [u32],
    /// The seconds printed under its glass.
    seconds: &'static [(f32, &'static str)],
}

/// Seconds under the glass of the three that last from half a second to
/// eight.
const LONG: &[(f32, &str)] = &[
    (0.02, "20 ms"),
    (0.2, "200 ms"),
    (1.0, "1 s"),
    (2.0, "2 s"),
    (4.0, "4 s"),
    (8.0, "8 s"),
];

const PLACES: [Place; 7] = [
    Place {
        tip: "a room in a house: short, close and plain",
        own: &[P_DISTANCE],
        seconds: &[(0.01, "10 ms"), (0.1, "100 ms"), (0.3, "300 ms"), (0.7, "700 ms"), (1.5, "1.5 s")],
    },
    Place { tip: "a concert hall: wide, long, the walls far off", own: &[P_DISTANCE], seconds: LONG },
    Place {
        tip: "a stone dome: very long and dark, and the sound walks round the wall and comes back",
        own: &[P_DISTANCE, P_ECHO],
        seconds: &[(0.1, "100 ms"), (1.0, "1 s"), (5.0, "5 s"), (10.0, "10 s"), (20.0, "20 s")],
    },
    Place { tip: "a hanging steel sheet: thick from the first moment, and bright", own: &[P_CHIRP], seconds: LONG },
    Place { tip: "coils of wire in a box: it drips and it twangs", own: &[P_CHIRP], seconds: LONG },
    Place {
        tip: "a big room that is shut off: full while it is open, then gone",
        own: &[P_SHAPE, P_EDGE],
        seconds: &[(0.01, "10 ms"), (0.05, "50 ms"), (0.1, "100 ms"), (0.25, "250 ms"), (0.5, "500 ms"), (1.0, "1 s")],
    },
    Place {
        tip: "a swell that ends in a break. It starts with the note: to lead into a word, put a copy of it TIME earlier with MIX at 100%",
        own: &[P_SHAPE, P_EDGE],
        seconds: &[(0.01, "10 ms"), (0.1, "100 ms"), (0.25, "250 ms"), (0.5, "500 ms"), (1.0, "1 s"), (2.0, "2 s")],
    },
];

/// The large dials that stand in every category.
const LARGE: [u32; 3] = [P_TIME, P_TONE, P_MIX];

/// The small row: its three groups in the order the sound goes, and the word
/// over each.
const SMALL: [(&str, &[u32]); 3] = [
    ("GOING IN", &[P_PREDELAY, P_LOW_CUT, P_DRIVE]),
    ("THE TAIL", &[P_SIZE, P_BASS, P_MOTION]),
    ("OUT", &[P_WIDTH]),
];

/// What a dial does, for a hand that rests on it, where the word over it does
/// not say it by itself or says something else in another category.
fn tip_of(id: u32, kind: usize) -> &'static str {
    match (id, kind) {
        (P_TIME, GATED) => "how long it stands open",
        (P_TIME, REVERSE) => "how long the swell takes",
        (P_TIME, _) => "how long the tail takes to die away",
        (P_TONE, GATED) => "where the top is cut, lower as the gate runs",
        (P_TONE, REVERSE) => "where the top is cut, opening as the swell comes",
        (P_TONE, _) => "how bright the tail is: above this pitch it dies away more than twice as fast",
        (P_MIX, _) => "how much reverb beside the dry sound; pulled down, what already rings still rings out",
        (P_DISTANCE, _) => "from beside the player to the far wall: fewer first echoes, more tail",
        (P_ECHO, _) => "how plainly the sound comes round the wall again",
        (P_CHIRP, _) => "how far the pitches come apart on their way",
        (P_SHAPE, REVERSE) => "how far it rises",
        (P_SHAPE, _) => "which way it leans while it is open",
        (P_EDGE, REVERSE) => "how long the break takes",
        (P_EDGE, _) => "how long it takes to shut",
        (P_PREDELAY, _) => "how long before the reverb starts",
        (P_LOW_CUT, _) => "keeps low notes out of the reverb",
        (P_DRIVE, _) => "how hard the reverb is pushed: thicker and rougher, but no louder",
        (P_SIZE, SPRING) => "how long the wire is: one trip from end to end",
        (P_SIZE, PLATE) => "how big the sheet is",
        (P_SIZE, GATED | REVERSE) => "how big the space is: small is grainy, large is smooth",
        (P_SIZE, _) => "how far the walls are",
        (P_BASS, GATED | REVERSE) => "more or less of the bottom",
        (P_BASS, _) => "how much longer the low notes last",
        (P_MOTION, _) => "a slow drift in the tail, still at 0",
        _ => "how far apart the two ears are: at 0 both hear the same",
    }
}

/// What the dead MOTION says instead of a reading, and why.
const STILL: &str = "still";
const STILL_WHY: &str = "nothing to drift here: this one ends by itself";

// ── the room, and who gives it up ───────────────────────────────────────────

/// The body's height at the window's floor, as it opens on a laptop, and at
/// its ceiling: between the first two the drawings and captions come in,
/// between the last two the dials grow.
const AT_FLOOR: f32 = 313.0;
const AT_OPEN: f32 = 453.0;
const AT_CEILING: f32 = 577.0;

/// The least the glass is a picture at.
const GLASS_LEAST: f32 = 70.0;
/// The keys, and how tall the rail has to be before their drawings fit over
/// their words.
const KEYS_H: f32 = 34.0;
const KEYS_GROW: f32 = 14.0;
const KEYS_DRAWN: f32 = 44.0;
/// The two rows of dials, and how much of the two growths each takes.
const LARGE_H: f32 = 96.0;
const LARGE_GROWS: [f32; 2] = [19.0, 19.0];
const SMALL_H: f32 = 76.0;
const SMALL_GROWS: [f32; 2] = [12.0, 14.0];
/// How much of the room between its two words each kind of dial takes: the
/// category's own are a size under the three that are always there, and the
/// small row's a size under those.
const LARGE_SHARE: f32 = 0.92;
const OWN_SHARE: f32 = 0.72;
const SMALL_SHARE: f32 = 0.88;
/// The captions over the small row.
const CAPTION_H: f32 = 14.0;
/// The air between two rows.
const GAP: f32 = 8.0;
const GAP_FULL: f32 = 10.0;
/// The least the panel is drawn at, whatever window it is in.
const BODY_LEAST: f32 = KEYS_H + GLASS_LEAST + LARGE_H + SMALL_H + 3.0 * GAP;

/// The rail's margin round the keys, and the more there is after the last of
/// the places and after the last of the metal.
const RAIL: f32 = 3.0;
const KEY_GAP: f32 = 8.0;
/// The gap a groove stands in, between two groups of the small row.
const GROOVE: f32 = 12.0;

/// The rects the panel is drawn in, from the body it was given.
#[derive(Clone, Copy, Debug)]
struct Layout {
    keys: Rect,
    glass: Rect,
    large: Rect,
    /// The line over the small row, no height at all when there is no room.
    captions: Rect,
    small: Rect,
}

impl Layout {
    fn new(body: Rect) -> Self {
        let b = body.height();
        let u = ((b - AT_FLOOR) / (AT_OPEN - AT_FLOOR)).clamp(0.0, 1.0);
        let t = ((b - AT_OPEN) / (AT_CEILING - AT_OPEN)).clamp(0.0, 1.0);
        let roomy = u >= 0.5;
        let gap = if roomy { GAP_FULL } else { GAP };
        let keys = KEYS_H + KEYS_GROW * u;
        let large = LARGE_H + LARGE_GROWS[0] * u + LARGE_GROWS[1] * t;
        let small = SMALL_H + SMALL_GROWS[0] * u + SMALL_GROWS[1] * t;
        let captions = if roomy { CAPTION_H } else { 0.0 };
        let glass = (b - keys - large - small - captions - 3.0 * gap).max(0.0);
        let mut y = body.top();
        let mut row = |h: f32, air: f32| {
            let r = Rect::from_min_size(Pos2::new(body.left(), y), Vec2::new(body.width(), h));
            y += h + air;
            r
        };
        Self {
            keys: row(keys, gap),
            glass: row(glass, gap),
            large: row(large, gap),
            captions: row(captions, 0.0),
            small: row(small, 0.0),
        }
    }

    /// Where key `k` stands on the rail.
    fn key(&self, k: usize) -> Rect {
        let rail = self.keys.shrink(RAIL);
        let w = (rail.width() - 2.0 * KEY_GAP) / KIND_LABELS.len() as f32;
        let gaps = usize::from(k > 2) + usize::from(k > SPRING);
        let x = rail.left() + k as f32 * w + gaps as f32 * KEY_GAP;
        Rect::from_min_size(Pos2::new(x, rail.top()), Vec2::new(w, rail.height()))
    }

    /// Where dial `i` of the three every category has stands in the large row.
    fn large(&self, i: usize) -> Rect {
        let w = self.large.width() * 0.22;
        Rect::from_min_size(self.large.min + Vec2::new(i as f32 * w, 0.0), Vec2::new(w, self.large.height()))
    }

    /// The groove between those and the category's own.
    fn groove(&self) -> f32 {
        self.large.left() + self.large.width() * 0.68
    }

    /// Where the category's own dial `i` stands: its first in the first place,
    /// whether or not there is a second.
    fn own(&self, i: usize) -> Rect {
        let w = self.large.width() * 0.15;
        let x = self.large.left() + self.large.width() * 0.70 + i as f32 * w;
        Rect::from_min_size(Pos2::new(x, self.large.top()), Vec2::new(w, self.large.height()))
    }

    /// The small row's cells, group by group.
    fn small(&self) -> [Vec<(u32, Rect)>; 3] {
        let n: usize = SMALL.iter().map(|(_, ids)| ids.len()).sum();
        let w = (self.small.width() - 2.0 * GROOVE) / n as f32;
        let mut x = self.small.left();
        SMALL.map(|(_, ids)| {
            let cells = ids
                .iter()
                .map(|&id| {
                    let cell = Rect::from_min_size(Pos2::new(x, self.small.top()), Vec2::new(w, self.small.height()));
                    x += w;
                    (id, cell)
                })
                .collect();
            x += GROOVE;
            cells
        })
    }
}

// ── the panel ───────────────────────────────────────────────────────────────

/// The pushed parameter `id`, if the host has pushed it.
fn param(live: &FaceLive, id: u32) -> Option<&BuiltinFaceParam> {
    live.face.params.iter().find(|p| p.id == id)
}

/// The category the panel is showing. A face with none pushed is a Room, as a
/// fresh bay is.
fn kind(live: &FaceLive) -> usize {
    param(live, P_KIND).map_or(0, |p| kind_of(p.value))
}

/// The room the panel has: everything the window holds past the bypass row
/// and the preset strip, which `faces::draw` puts under every face.
fn body_height(ui: &egui::Ui) -> f32 {
    let feet = crate::faces::bypass_foot_height(ui) + crate::faces::preset_foot_height(ui);
    let foot = ui.spacing().item_spacing.y + feet;
    (ui.available_height() - foot).max(BODY_LEAST)
}

/// The panel. At most one ask per frame, the face contract.
pub fn draw_verb(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    let (body, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), body_height(ui)), Sense::hover());
    let lay = Layout::new(body);
    let painter = ui.painter_at(body.expand(1.0));
    let kind = kind(live);
    let mut out = None;
    face::keep(&mut out, keys(ui, &painter, st, live, &lay));
    face::keep(&mut out, glass(ui, st, live, kind, lay.glass));

    let rule = Stroke::new(1.0_f32, face::lerp(st.s.bg, st.s.ink, 0.28));
    let groove = |x: f32, top: f32, bottom: f32| {
        painter.line_segment([Pos2::new(x, top), Pos2::new(x, bottom)], rule);
    };
    groove(lay.groove(), lay.large.top() + 4.0, lay.large.bottom() - 4.0);
    for (i, id) in LARGE.into_iter().enumerate() {
        face::keep(&mut out, turn(ui, &painter, st, live, kind, id, lay.large(i), LARGE_SHARE, face::NAME_PT));
    }
    for (i, &id) in PLACES[kind].own.iter().enumerate() {
        face::keep(&mut out, turn(ui, &painter, st, live, kind, id, lay.own(i), OWN_SHARE, face::NAME_PT));
    }

    let groups = lay.small();
    // One size for every word of the row: the largest every name fits at.
    let pt = groups
        .iter()
        .flatten()
        .filter_map(|(id, cell)| param(live, *id).map(|p| (p, cell)))
        .map(|(p, cell)| {
            let name = p.name.to_uppercase();
            face::fitted_pt(&painter, cell.width() - 4.0, &name, face::NAME_PT, fonts::courier_bold())
        })
        .fold(face::NAME_PT, f32::min);
    for (k, ((word, _), cells)) in SMALL.iter().zip(&groups).enumerate() {
        let Some(first) = cells.first().map(|(_, r)| *r) else { continue };
        if k > 0 {
            groove(first.left() - GROOVE * 0.5, lay.captions.top() + 2.0, lay.small.bottom() - 4.0);
        }
        if lay.captions.height() > 0.0 {
            let at = Pos2::new(first.left() + 2.0, lay.captions.top());
            painter.text(at, Align2::LEFT_TOP, *word, FontId::new(9.0, fonts::courier_bold()), st.s.faint);
        }
        for &(id, cell) in cells {
            face::keep(&mut out, turn(ui, &painter, st, live, kind, id, cell, SMALL_SHARE, pt));
        }
    }
    out
}

/// Whether a dial does nothing in this category: a tail that ends by itself
/// has nothing to drift.
fn is_dead(id: u32, kind: usize) -> bool {
    id == P_MOTION && kind >= GATED
}

/// One dial, drawn where the layout put it. A control the push does not carry
/// draws nothing.
#[allow(clippy::too_many_arguments)]
fn turn(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    live: &FaceLive,
    kind: usize,
    id: u32,
    cell: Rect,
    share: f32,
    pt: f32,
) -> Option<FaceAction> {
    let p = param(live, id)?;
    let name = p.name.to_uppercase();
    let at = ui.id().with(("verb", id));
    let dead = is_dead(id, kind);
    if dead {
        // Nothing to turn, so nothing to land on with Tab. It is still said,
        // and it still says why.
        let resp = ui.interact(cell, at, Sense::hover());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{name}, {STILL}: {STILL_WHY}"))
        });
        resp.on_hover_text(STILL_WHY);
    } else {
        report(ui, Drawn::Param(id), cell);
    }
    let d = face::Dial {
        share,
        pt,
        typed: true,
        dead,
        tip: Some(tip_of(id, kind)),
        ..face::Dial::new(at, &name, if dead { STILL } else { &p.reading }, p.value, p.default)
    };
    face::dial(ui, painter, st, cell, &d).map(|ask| crate::faces::ask_to_action(id, ask))
}

// ── the keys ────────────────────────────────────────────────────────────────

/// The drawing over a key's word, points across and down.
const MARK: Vec2 = Vec2::new(22.0, 14.0);

/// What each category is, in a line or two: in a box `0..=1` across and
/// `-1..=1` up, the pedals' own hand (`faces_amp::marks_of`).
fn mark_of(kind: usize) -> Vec<Vec<(f32, f32)>> {
    use std::f32::consts::{PI, TAU};
    let trace = |n: usize, f: &dyn Fn(f32) -> (f32, f32)| -> Vec<(f32, f32)> {
        (0..=n).map(|k| f(k as f32 / n as f32)).collect()
    };
    match kind {
        // A room seen from its door: the front, the back wall and the four
        // edges between them.
        0 => {
            let (a, b) = (0.09, 0.32);
            let (c, d) = (1.0 - a, 1.0 - b);
            vec![
                vec![(a, -0.95), (a, 0.95), (c, 0.95), (c, -0.95), (a, -0.95)],
                vec![(b, -0.35), (b, 0.40), (d, 0.40), (d, -0.35), (b, -0.35)],
                vec![(a, -0.95), (b, -0.35)],
                vec![(a, 0.95), (b, 0.40)],
                vec![(c, 0.95), (d, 0.40)],
                vec![(c, -0.95), (d, -0.35)],
            ]
        }
        // A hall cut down its length: the floor before the stage, and the
        // seats going up in steps behind it.
        1 => {
            let mut hall = vec![(0.52, -0.85), (0.0, -0.85), (0.0, 0.85), (1.0, 0.85)];
            for k in (0..3).rev() {
                let (x, y) = (0.52 + 0.16 * k as f32, -0.55 + 0.30 * k as f32);
                hall.extend([(x + 0.16, y), (x, y)]);
            }
            hall.push((0.52, -0.85));
            vec![hall]
        }
        2 => vec![
            trace(20, &|x| (0.5 - 0.40 * (PI * x).cos(), -0.75 + 1.6 * (PI * x).sin())),
            vec![(0.0, -0.75), (1.0, -0.75)],
        ],
        // A sheet hung by two hooks from its frame.
        PLATE => vec![
            vec![(0.0, 0.95), (1.0, 0.95)],
            vec![(0.25, 0.95), (0.25, 0.45)],
            vec![(0.75, 0.95), (0.75, 0.45)],
            vec![(0.08, 0.45), (0.92, 0.45), (0.92, -0.9), (0.08, -0.9), (0.08, 0.45)],
        ],
        SPRING => vec![trace(60, &|x| (x, 0.8 * (TAU * 5.0 * x).sin()))],
        // Open, and then shut.
        GATED => vec![vec![(0.0, -0.85), (0.14, -0.85), (0.14, 0.8), (0.66, 0.8), (0.66, -0.85), (1.0, -0.85)]],
        // A swell, and its break.
        _ => {
            let mut rise = trace(20, &|x| (0.78 * x, -0.85 + 1.75 * x.powi(3)));
            rise.extend([(0.78, -0.85), (1.0, -0.85)]);
            vec![rise]
        }
    }
}

/// **The rail: seven keys, one down.** Each is pressed like the kit's chooser
/// (`face::segments`): a click takes it, an alt-click goes home. For the
/// keyboard the rail is ONE stop and the arrows walk it, as a row of radio
/// buttons is everywhere: the key that is down is the one Tab lands on, and
/// an arrow takes the focus with the choice. The other six are still there
/// for a screen reader to find and press.
fn keys(ui: &mut egui::Ui, painter: &Painter, st: &FaceStyle, live: &FaceLive, lay: &Layout) -> Option<FaceAction> {
    let p = param(live, P_KIND)?;
    let n = KIND_LABELS.len();
    let at = kind_of(p.value);
    let base = ui.id().with(("verb", "key"));
    // The whole rail: a controller goes along it, and a key is a place on it.
    report(ui, Drawn::Param(P_KIND), lay.keys);
    painter.rect_filled(lay.keys, 4.0, st.s.well);
    painter.rect_stroke(lay.keys, 4.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);

    // What the keys ask, before a key is drawn, so the one the arrow walks to
    // takes the focus in the frame it is asked for.
    let mut to = None;
    let focused = (0..n).find(|&k| ui.memory(|m| m.has_focus(base.with(k))));
    if let Some(resp) = focused.and_then(|k| ui.ctx().read_response(base.with(k))) {
        use crate::a11y::Gesture as G;
        to = match face::focused_gesture(ui, &resp) {
            Some(G::Increase { .. }) => Some((at + 1).min(n - 1)),
            Some(G::Decrease { .. }) => Some(at.saturating_sub(1)),
            Some(G::Least) => Some(0),
            Some(G::Most) => Some(n - 1),
            // Space and Enter arrive as a click, below.
            Some(G::Activate) | None => None,
        };
        if let Some(k) = to {
            ui.memory_mut(|m| m.request_focus(base.with(k)));
        }
    }

    let words = KIND_LABELS.map(str::to_uppercase);
    let word_w = lay.key(0).width() - 4.0;
    let pt = words
        .iter()
        .map(|w| face::fitted_pt(painter, word_w, w, face::NAME_PT, fonts::courier_bold()))
        .fold(face::NAME_PT, f32::min);
    let drawn = lay.keys.height() >= KEYS_DRAWN;
    let word_h = pt + 2.0;
    for (k, word) in words.iter().enumerate() {
        let cell = lay.key(k);
        let down = k == at;
        if down {
            painter.rect_filled(cell, 3.0, st.s.raised);
            painter.rect_stroke(cell, 3.0, Stroke::new(1.0_f32, st.s.edge), StrokeKind::Inside);
        }
        // The rail is not the panel: the quiet ink is held to the ground it is
        // on.
        let quiet = face::quiet_ink(st, st.s.well);
        let ink = if down { st.s.ink } else { quiet };
        let mut y = cell.center().y;
        if drawn {
            // The drawing and the word stand together in the middle of the
            // key.
            let air = 3.0;
            let top = cell.center().y - (MARK.y + air + word_h) * 0.5;
            let c = Pos2::new(cell.center().x, top + MARK.y * 0.5);
            for line in mark_of(k) {
                let pts = line.iter().map(|&(x, v)| c + Vec2::new((x - 0.5) * MARK.x, -v * MARK.y * 0.5)).collect();
                painter.add(Shape::line(pts, Stroke::new(1.2_f32, ink)));
            }
            y = top + MARK.y + air + word_h * 0.5;
        }
        let spot = Pos2::new(cell.center().x, y);
        face::fitted_word(painter, spot, Align2::CENTER_CENTER, word_w, word, pt, fonts::courier_bold(), ink);

        let id = base.with(k);
        // The key that is down takes the focus, and one that has it keeps it
        // until the host's answer has arrived.
        let stop = down || ui.memory(|m| m.has_focus(id));
        let sense = if stop { Sense::click() } else { Sense::CLICK };
        let hit = Rect::from_x_y_ranges(cell.x_range(), lay.keys.y_range());
        let resp = ui.interact(hit, id, sense);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                true,
                down,
                format!("{} {}", p.name, KIND_LABELS[k]),
            )
        });
        face::focus_ring(painter, st, &resp, cell.expand(2.0));
        if face::alt_home_gesture(&resp) {
            to = Some(kind_of(p.default));
        } else if resp.clicked() {
            to = Some(k);
        }
        resp.on_hover_text(PLACES[k].tip);
    }
    let to = to.filter(|&k| k != at)?;
    Some(FaceAction::Set { id: P_KIND, value: to as f32 / (n - 1) as f32 })
}

// ── the picture ─────────────────────────────────────────────────────────────

/// What a column reads before PRE-DELAY is over.
const BEFORE: f32 = -60.0;

/// **The tail as the host worked it out**, read out of the list it is pushed
/// in: the span, the wet's and the dry's level, the wait for the first of it,
/// three lines of [`PICTURE_COLUMNS`] and the strokes, three numbers each.
/// `None` for a list that is anything else, and the glass is drawn empty.
#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    /// How many seconds the glass spans.
    pub span: f32,
    /// The levels MIX gives the wet and the dry, dB, -60 at the least.
    pub wet: f32,
    pub dry: f32,
    /// How long after PRE-DELAY the first of it is heard, seconds: the way to
    /// the nearest wall, or down the spring.
    pub wait: f32,
    /// The middle, 4 kHz and 125 Hz, dB, column by column.
    pub mid: &'a [f32],
    pub high: &'a [f32],
    pub low: &'a [f32],
    /// Single arrivals: the foot's time, the level, the head's time.
    pub strokes: &'a [f32],
}

impl<'a> Picture<'a> {
    pub fn read(list: &'a [f32]) -> Option<Self> {
        const N: usize = PICTURE_COLUMNS;
        const FIRST: usize = 4;
        const HEAD: usize = FIRST + 3 * N;
        let whole = list.len() >= HEAD && (list.len() - HEAD) % 3 == 0;
        if !whole || list[0] <= 0.0 || !list.iter().all(|v| v.is_finite()) {
            return None;
        }
        Some(Self {
            span: list[0],
            wet: list[1],
            dry: list[2],
            wait: list[3].max(0.0),
            mid: &list[FIRST..FIRST + N],
            high: &list[FIRST + N..FIRST + 2 * N],
            low: &list[FIRST + 2 * N..HEAD],
            strokes: &list[HEAD..],
        })
    }

    /// The seconds column `i` stands at.
    pub fn column_s(&self, i: usize) -> f32 {
        self.span * ((i as f32 + 0.5) / PICTURE_COLUMNS as f32).powi(2)
    }

    /// The first two columns of a line that has begun by `from`, and the
    /// straight line through them.
    fn begins(&self, line: &[f32], from: f32) -> Option<(usize, impl Fn(f32) -> f32)> {
        let at = |i: usize| (self.column_s(i), line[i]);
        let first = (0..PICTURE_COLUMNS - 1).find(|&i| at(i).0 >= from && line[i] != BEFORE)?;
        let (a, b) = (at(first), at(first + 1));
        Some((first, move |s: f32| through(a, b, s)))
    }

    /// One of the three lines as points of seconds and dB, from the moment the
    /// first of it is heard, `from`, to where it falls through `floor`, or to
    /// the end of the glass.
    ///
    /// A tail that dies away is the columns, carried back to the moment it
    /// starts, which falls between two of them. One that `shuts`, at a time
    /// and over an edge in seconds, is a straight line in time and then the
    /// kernel's squared cosine, and is drawn as those two: an edge of 18 ms is
    /// two columns wide, and two columns are a kink and not a curve. The line
    /// is read off the first two columns alone, because the dial is a push
    /// ahead of the picture while a hand is on it, and the columns round the
    /// corner are then the old corner's. One that rises has risen by the
    /// corner, and from there on it only shuts.
    fn outline(&self, line: &[f32], from: f32, shuts: Option<(f32, f32)>, floor: f32) -> Vec<(f32, f32)> {
        let n = PICTURE_COLUMNS;
        let at = |i: usize| (self.column_s(i), line[i]);
        let Some((first, straight)) = self.begins(line, from) else {
            return Vec::new();
        };
        let rises = straight(from + 1.0) > straight(from);
        let mut pts = Vec::with_capacity(n + SHUT_POINTS + 3);
        pts.push((from, straight(from)));
        let mut falls = 1;
        match shuts {
            Some((corner, edge)) => {
                pts.extend((first..n).map(|i| at(i).0).take_while(|s| *s < corner).map(|s| (s, straight(s))));
                pts.push((corner, straight(corner)));
                falls = pts.len();
                pts.extend((1..=SHUT_POINTS).map(|k| {
                    // Closer together towards the end, where it is steepest.
                    let shut = 1.0 - (1.0 - k as f32 / SHUT_POINTS as f32).powi(2);
                    let gain = (std::f32::consts::FRAC_PI_2 * shut).cos().max(1.0e-6);
                    let s = corner + edge * shut;
                    (s, straight(if rises { corner } else { s }) + 40.0 * gain.log10())
                }));
            }
            None => pts.extend((first..n).map(at)),
        }
        // To the edge of the glass, and down to the floor, and no further
        // either way: where it crosses the floor is the foot.
        if let [.., a, b] = pts[..] {
            if b.0 < self.span && b.0 > a.0 {
                pts.push((self.span, through(a, b, self.span)));
            }
        }
        if let Some(i) = (1..pts.len()).find(|&i| pts[i].0 > self.span) {
            let at_edge = (self.span, through(pts[i - 1], pts[i], self.span));
            pts.truncate(i);
            pts.push(at_edge);
        }
        if let Some(i) = (falls..pts.len()).find(|&i| pts[i].1 <= floor) {
            let (a, b) = (pts[i - 1], pts[i]);
            let foot = if a.1 > floor { a.0 + (b.0 - a.0) * (a.1 - floor) / (a.1 - b.1) } else { a.0 };
            pts.truncate(i);
            pts.push((foot, floor));
        }
        pts
    }
}

/// The straight line through two points, at `s`.
fn through(a: (f32, f32), b: (f32, f32), s: f32) -> f32 {
    a.1 + (b.1 - a.1) * (s - a.0) / (b.0 - a.0)
}

/// How many points the shutting of a gate is drawn with.
const SHUT_POINTS: usize = 48;

/// Where seconds and dB stand on the glass.
#[derive(Clone, Copy, Debug)]
struct Scale {
    plot: Rect,
    span: f32,
    /// The dB at the bottom, and at the top: 0, a dry sound let through whole,
    /// or higher where a gate leans over it.
    floor: f32,
    top: f32,
}

/// The line over the plot that says what the picture comes to, and the line of
/// seconds under it. Each has its own room: a ring stands on the bottom of the
/// plot at every category's own time, which is a time that is printed under
/// it, and a long gate at full MIX runs to the right-hand corner at the top.
const SAID_H: f32 = 18.0;
const SAID_PT: f32 = 11.0;
const SECONDS_H: f32 = 19.0;
const SECONDS_PT: f32 = 9.0;

impl Scale {
    fn new(glass: Rect, span: f32, (floor, top): (f32, f32)) -> Self {
        let plot = Rect::from_min_max(glass.min + Vec2::new(11.0, SAID_H), glass.max - Vec2::new(11.0, SECONDS_H));
        Self { plot, span, floor, top }
    }

    fn x(&self, s: f32) -> f32 {
        self.plot.left() + self.plot.width() * (s / self.span).clamp(0.0, 1.0).sqrt()
    }

    /// The seconds at `x`, past the ends too: a hand may be there.
    fn seconds(&self, x: f32) -> f32 {
        self.span * ((x - self.plot.left()) / self.plot.width().max(1.0)).max(0.0).powi(2)
    }

    fn y(&self, db: f32) -> f32 {
        self.plot.top() + self.plot.height() * ((self.top - db) / (self.top - self.floor)).clamp(0.0, 1.0)
    }

    fn at(&self, p: (f32, f32)) -> Pos2 {
        Pos2::new(self.x(p.0), self.y(p.1))
    }
}

/// The tail itself, once a picture has been read: its lines, the level at the
/// bottom of the glass, and where the two handles stand.
struct Tail {
    /// The bottom, and the stretches of it that are above the middle.
    low: Vec<(f32, f32)>,
    past: Vec<Vec<(f32, f32)>>,
    mid: Vec<(f32, f32)>,
    high: Vec<(f32, f32)>,
    /// The dB at the bottom of the glass and at the top.
    scale: (f32, f32),
    start: (f32, f32),
    end: (f32, f32),
}

impl Tail {
    /// `None` when MIX lets nothing of it through. `edge` is how long a gate
    /// takes to shut, seconds.
    fn new(pic: &Picture<'_>, kind: usize, time: f32, pre: f32, edge: f32) -> Option<Self> {
        if pic.wet <= -60.0 {
            return None;
        }
        let (from, end) = (pre + pic.wait, pre + time);
        let shuts = (kind >= GATED).then_some((end, edge));
        // The bottom is 60 dB under where the tail starts to fall, which is
        // what TIME measures: the end of PRE-DELAY, though the first of it is
        // heard a wall or a wire later. Where there is no tail to die away it
        // is 60 dB under the level the gate or the swell is built round.
        let (_, falls) = pic.begins(pic.mid, from)?;
        let level = if shuts.is_some() { pic.wet - 4.0 } else { falls(pre) };
        let floor = level - 60.0;
        let [low, mid, high] = [pic.low, pic.mid, pic.high].map(|l| pic.outline(l, from, shuts, floor));
        let start = (from, falls(from));
        let past = outside(&low, &mid, floor);
        // A gate that leans can end over the dry sound, and is not cut off
        // flat where it does; nor does its corner's ring stand on the words
        // over the plot.
        let highest = low.iter().chain(&mid).map(|p| p.1).fold(f32::MIN, f32::max);
        let corner = mid.iter().find(|p| p.0 == end).map_or(floor, |p| p.1);
        let top = (highest + 4.0).max(corner + 9.0).max(0.0);
        let end = (end, if shuts.is_some() { corner } else { floor });
        Some(Self { low, past, mid, high, scale: (floor, top), start, end })
    }
}

/// Two lines this close are one, dB.
const APART_DB: f32 = 0.05;

/// Where one line stands above another: the stretches of it, each from where
/// they part to where they meet again.
fn outside(line: &[(f32, f32)], under: &[(f32, f32)], floor: f32) -> Vec<Vec<(f32, f32)>> {
    let level = |s: f32| {
        let pair = under.windows(2).find(|w| w[0].0 <= s && s <= w[1].0 && w[1].0 > w[0].0);
        pair.map_or(floor, |w| through(w[0], w[1], s))
    };
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    // The point before this one, and how far above the other line it is.
    let mut last: Option<((f32, f32), f32)> = None;
    for &p in line {
        let over = p.1 - level(p.0);
        let was = last.replace((p, over));
        let cross = was.map(|(a, before)| {
            let way = (before / (before - over)).clamp(0.0, 1.0);
            (a.0 + (p.0 - a.0) * way, a.1 + (p.1 - a.1) * way)
        });
        let open = was.is_some_and(|(_, before)| before > APART_DB);
        if over > APART_DB && !open {
            out.push(cross.into_iter().collect());
        }
        if let (true, Some(run)) = (over > APART_DB || open, out.last_mut()) {
            run.extend(if over > APART_DB { Some(p) } else { cross });
        }
    }
    out
}

/// How far each part of the tail stands off the glass, 0 the glass and 1 its
/// digits: one hue, told apart by strength. What lasts at the bottom is the
/// faintest, the middle is the body, the top is the strongest; on a dark glass
/// that is the lightest and on a light one the darkest.
fn shades(st: &FaceStyle) -> [Color32; 3] {
    let ink = lcd_ink(st, LcdTier::Primary);
    [0.13, 0.27, 0.49].map(|t| face::lerp(st.lcd_face, ink, t))
}

/// What the glass says to a hand resting on it.
const GLASS_TIP: &str = "the tail as the dials make it: time across, loudness up, and at the left the dry sound. \
     The line is the middle of the sound, the strongest shade its treble, and what shows faintly past the line \
     its bass. Drag the two rings";

/// **The glass.** See the module header for what is drawn and what is not.
fn glass(ui: &mut egui::Ui, st: &FaceStyle, live: &FaceLive, kind: usize, r: Rect) -> Option<FaceAction> {
    let painter = ui.painter_at(r);
    lcd_glass(&painter, r, st);
    let dial = |id: u32| param(live, id);
    let said = match (dial(P_TIME), dial(P_PREDELAY)) {
        // Nothing to wait for is not worth saying.
        (Some(t), Some(p)) if p.value > 0.0 => format!("{} after {}", t.reading, p.reading),
        (Some(t), _) => t.reading.clone(),
        _ => String::new(),
    };
    let resp = ui.interact(r, ui.id().with(("verb", "glass")), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("the tail, {said}")));
    resp.on_hover_text(GLASS_TIP);

    let time = time_s(kind, dial(P_TIME).map_or(0.5, |p| p.value));
    let pre = predelay_s(dial(P_PREDELAY).map_or(0.0, |p| p.value));
    let edge = edge_s(dial(P_EDGE).map_or(0.0, |p| p.value));
    let pic = Picture::read(&live.face.curve_db);
    let tail = pic.as_ref().and_then(|p| Tail::new(p, kind, time, pre, edge));
    let span = pic.map_or(PICTURE_SPAN[kind], |p| p.span);
    let sc = Scale::new(r, span, tail.as_ref().map_or((-60.0, 0.0), |t| t.scale));
    if !sc.plot.is_positive() {
        return None;
    }
    let base = sc.plot.bottom();

    // The seconds, and the line they are read along.
    let quiet = Stroke::new(1.0_f32, lcd_ink(st, LcdTier::Label));
    painter.line_segment([sc.plot.left_bottom() - Vec2::new(DRY_AHEAD, 0.0), sc.plot.right_bottom()], quiet);
    let font = FontId::new(SECONDS_PT, fonts::courier());
    let mut free = r.left() + 3.0;
    for &(s, word) in PLACES[kind].seconds {
        let x = sc.x(s);
        let w = painter.layout_no_wrap(word.to_owned(), font.clone(), Color32::WHITE).size().x;
        let left = (x - w * 0.5).min(r.right() - 4.0 - w);
        // One that would touch its neighbour is left out.
        if left < free {
            continue;
        }
        free = left + w + 5.0;
        painter.line_segment([Pos2::new(x, base), Pos2::new(x, base + 3.0)], quiet);
        let at = Pos2::new(left, r.bottom() - 2.0);
        lcd_text(&painter, at, Align2::LEFT_BOTTOM, word, SECONDS_PT, LcdTier::Secondary, st);
    }

    let ink = lcd_ink(st, LcdTier::Primary);
    if let Some(t) = &tail {
        let [low, mid, high] = shades(st);
        fill(&painter, &sc, &t.low, low);
        fill(&painter, &sc, &t.mid, mid);
        fill(&painter, &sc, &t.high, high);
        let line = |pts: &[(f32, f32)], s: Stroke| {
            painter.add(Shape::line(pts.iter().map(|p| sc.at(*p)).collect(), s));
        };
        // The bottom has a line of its own where it stands past the middle;
        // inside it that would be a curve that belongs to nothing.
        for past in &t.past {
            line(past, Stroke::new(1.0_f32, lcd_ink(st, LcdTier::Label)));
        }
        let mut whole = vec![(t.start.0, sc.floor)];
        whole.extend(&t.mid);
        line(&whole, Stroke::new(1.4_f32, ink));
    }
    if let Some(p) = &pic {
        if p.dry > -60.0 {
            // A little ahead of the first moment: the ring and the reverb that
            // starts there do not stand on it.
            let x = sc.plot.left() - DRY_AHEAD;
            painter.line_segment([Pos2::new(x, sc.y(p.dry)), Pos2::new(x, base)], Stroke::new(2.0_f32, ink));
        }
        if tail.is_some() {
            arrivals(&painter, st, &sc, p.strokes);
        }
    }

    // What the picture comes to, over it in the corner.
    let size = face::fit_mono(sc.plot, &said, SAID_PT);
    let at = Pos2::new(sc.plot.right(), r.top() + 3.0);
    lcd_text(&painter, at, Align2::RIGHT_TOP, &said, size, LcdTier::Primary, st);

    let t = tail.as_ref()?;
    let mut out = None;
    if let Some(p) = dial(P_PREDELAY) {
        let wait = t.start.0 - pre;
        let to = |s: f32| predelay_at(s - wait);
        face::keep(&mut out, ring(ui, &painter, st, &sc, r, sc.at(t.start), p, &to, "drag to set PRE-DELAY"));
    }
    if let Some(p) = dial(P_TIME) {
        let to = |s: f32| time_at(kind, s - pre);
        face::keep(&mut out, ring(ui, &painter, st, &sc, r, sc.at(t.end), p, &to, "drag to set TIME"));
    }
    out
}

/// How far left of the first moment the dry sound's stroke stands, points: a
/// ring with a hand on it, and a hair.
const DRY_AHEAD: f32 = 8.0;

/// The ground between a line and the foot of the glass.
fn fill(painter: &Painter, sc: &Scale, pts: &[(f32, f32)], shade: Color32) {
    let mut mesh = egui::Mesh::default();
    for (i, p) in pts.iter().enumerate() {
        let at = sc.at(*p);
        mesh.colored_vertex(at, shade);
        mesh.colored_vertex(Pos2::new(at.x, sc.plot.bottom()), shade);
        if i > 0 {
            let k = i as u32 * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// **The arrivals that can be told one from another**: a room's first walls,
/// a dome's returns, each trip of a spring. A line from its foot to its head,
/// leaning where its low notes and its high ones come apart on the way.
///
/// Drawn over the tail with a little glass either side, so a stroke is seen on
/// every shade it crosses. Two that stand closer than a line can be told from
/// the next are one: the louder.
fn arrivals(painter: &Painter, st: &FaceStyle, sc: &Scale, strokes: &[f32]) {
    let apart = 3.0;
    let mut all: Vec<[f32; 3]> = strokes.chunks_exact(3).map(|s| [s[0], s[1], s[2]]).collect();
    all.sort_by(|a, b| b[1].total_cmp(&a[1]));
    let mut kept: Vec<[Pos2; 2]> = Vec::with_capacity(all.len());
    for [foot, level, head] in all {
        let line = [sc.at((foot, sc.floor)), sc.at((head, level))];
        let clear = |k: &[Pos2; 2]| (k[0].x - line[0].x).abs() >= apart && (k[1].x - line[1].x).abs() >= apart;
        if level > sc.floor && foot.max(head) < sc.span && kept.iter().all(clear) {
            kept.push(line);
        }
    }
    for line in &kept {
        painter.line_segment(*line, Stroke::new(2.2_f32, st.lcd_face));
    }
    for line in &kept {
        painter.line_segment(*line, Stroke::new(1.2_f32, lcd_ink(st, LcdTier::Primary)));
    }
}

/// How near a hand has to be to take a ring, points either way.
const RING_GRAB: f32 = 10.0;

/// **One of the glass's two rings**, dragged along the seconds: the EQ's
/// handle, on a picture of time.
///
/// It is a second way to turn a dial that is on the panel, so Tab passes it by
/// and a screen reader is told of the dial alone. Past the end of the dial's
/// travel the ring stops and the hand goes on, and they meet again where they
/// parted, which is the microphone's rule (`faces_amp`).
#[allow(clippy::too_many_arguments)]
fn ring(
    ui: &mut egui::Ui,
    painter: &Painter,
    st: &FaceStyle,
    sc: &Scale,
    glass: Rect,
    at: Pos2,
    p: &BuiltinFaceParam,
    to: &dyn Fn(f32) -> f32,
    tip: &str,
) -> Option<FaceAction> {
    let id = ui.id().with(("verb", "ring", p.id));
    let hit = Rect::from_center_size(at, Vec2::splat(2.0 * RING_GRAB)).intersect(glass);
    let resp = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
    let hot = resp.hovered() || resp.dragged();
    let rad = if hot { 6.0 } else { 5.0 };
    painter.circle_filled(at, rad, st.lcd_face);
    painter.circle_stroke(at, rad, Stroke::new(1.5_f32, lcd_ink(st, LcdTier::Primary)));
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text(format!("{tip}; shift for fine; double-click or alt-click to reset"));
    if face::home_gesture(&resp) {
        return Some(FaceAction::Set { id: p.id, value: p.default });
    }
    let key = id.with("held");
    if resp.dragged_by(egui::PointerButton::Primary) {
        // The first frame of a drag owes the whole way from the press.
        let by = if resp.drag_started() {
            ui.input(|i| i.pointer.latest_pos().zip(i.pointer.press_origin()).map_or(0.0, |(a, b)| a.x - b.x))
        } else {
            resp.drag_delta().x
        };
        let rate = if ui.input(|i| i.modifiers.shift) { face::FINE_RATIO } else { 1.0 };
        let held = if resp.drag_started() { None } else { ui.data(|m| m.get_temp::<f32>(key)) };
        let x = held.unwrap_or(at.x) + by * rate;
        ui.data_mut(|m| m.insert_temp(key, x));
        let value = to(sc.seconds(x));
        return ((value - p.value).abs() > 1.0e-6).then_some(FaceAction::Set { id: p.id, value });
    }
    if resp.drag_stopped() {
        ui.data_mut(|m| m.remove::<f32>(key));
    }
    None
}

#[cfg(test)]
#[path = "faces_verb_fixture.rs"]
pub(crate) mod fixture;

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    /// What dial `id` reads in this category, in the engine's own words.
    pub fn reading(kind: usize, id: u32, v: f32) -> String {
        match id {
            P_KIND => KIND_LABELS[kind].to_owned(),
            P_TIME => face::fmt_ms(1_000.0 * time_s(kind, v)),
            P_SIZE if kind == SPRING => face::fmt_ms(fixture::size(kind, v) as f32),
            P_SIZE => {
                let m = fixture::size(kind, v);
                if m < 10.0 { format!("{m:.1} m") } else { format!("{m:.0} m") }
            }
            P_PREDELAY => face::fmt_ms(1_000.0 * predelay_s(v)),
            P_TONE => face::fmt_hz(fixture::tone(kind, v) as f32),
            P_BASS if kind >= GATED => face::fmt_db(12.0 * (v - 0.5)),
            P_BASS => format!("{:.2}x", 4f32.powf(v - 0.5)),
            P_LOW_CUT if v <= 0.0 => "off".to_owned(),
            P_LOW_CUT => face::fmt_hz(20.0 * 40f32.powf(v)),
            P_SHAPE => face::fmt_db(fixture::shape(kind.max(GATED), v) as f32),
            P_EDGE => face::fmt_ms(2.0 * 250f32.powf(v)),
            P_MIX => {
                let (dry, wet) = fixture::mix(v);
                face::fmt_pct((wet / (wet + dry)) as f32)
            }
            _ => face::fmt_pct(v),
        }
    }

    /// The sixteen positions a face carries.
    pub fn values(live: &FaceLive) -> [f32; ID_CEILING] {
        std::array::from_fn(|i| param(live, i as u32).map_or(0.0, |p| p.value))
    }

    /// What the host does after every ask: the readings and the picture,
    /// worked out again from the dials.
    pub fn push(live: &mut FaceLive) {
        let v = values(live);
        let kind = kind_of(v[0]);
        for p in &mut live.face.params {
            p.reading = reading(kind, p.id, p.value);
        }
        live.face.curve_db = fixture::picture(&v);
    }

    pub fn set(live: &mut FaceLive, id: u32, value: f32) {
        if let Some(p) = live.face.params.iter_mut().find(|p| p.id == id) {
            p.value = value;
        }
        push(live);
    }

    /// A Verb at rest, turned to this category.
    pub fn a_verb(kind: usize) -> FaceLive {
        let mut live = FaceLive {
            face: crate::ports::BuiltinFace {
                path: VERB_PATH.to_owned(),
                params: fixture::TABLE
                    .iter()
                    .zip(0u32..)
                    .map(|(&(symbol, name, rest), id)| BuiltinFaceParam {
                        id,
                        symbol: symbol.to_owned(),
                        name: name.to_owned(),
                        reading: String::new(),
                        default: rest,
                        value: rest,
                        steps: if id == P_KIND { 7 } else { 0 },
                        units: String::new(),
                        choices: Vec::new(),
                    })
                    .collect(),
                ..Default::default()
            },
            ..Default::default()
        };
        set(&mut live, P_KIND, kind as f32 / 6.0);
        live
    }

    /// The widest every dial ever reads, all at once, which no setting is.
    pub fn a_wide_verb(kind: usize) -> FaceLive {
        let mut live = a_verb(kind);
        for p in &mut live.face.params {
            p.reading = (0..=100)
                .map(|i| reading(kind, p.id, i as f32 / 100.0))
                .max_by_key(String::len)
                .unwrap_or_default();
        }
        live
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::face::fit;
    use crate::faces_amp::tests_support::style_of;

    /// The window at its floor, as it opens on a 14-inch laptop, and at its
    /// ceiling (`dialogs::FACE_SIZES`).
    const WINDOWS: [Vec2; 3] = [Vec2::new(480.0, 440.0), Vec2::new(640.0, 580.0), Vec2::new(768.0, 704.0)];
    const OPEN: Vec2 = WINDOWS[1];

    fn about() -> &'static str {
        crate::faces::suite_unit(VERB_PATH).map_or("", |(_, a)| a)
    }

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

    /// The tail as the panel draws it from what has been pushed.
    fn tail_of(live: &FaceLive) -> Tail {
        let v = values(live);
        let kind = kind_of(v[0]);
        let pic = Picture::read(&live.face.curve_db).expect("a picture");
        Tail::new(&pic, kind, time_s(kind, v[1]), predelay_s(v[3]), edge_s(v[11])).expect("a tail")
    }

    /// A Verb with these dials turned.
    fn turned(kind: usize, dials: &[(u32, f32)]) -> FaceLive {
        let mut live = a_verb(kind);
        for &(id, v) in dials {
            set(&mut live, id, v);
        }
        live
    }

    /// The level of a drawn line at `s` seconds.
    fn level_at(line: &[(f32, f32)], s: f32) -> Option<f32> {
        let w = line.windows(2).find(|w| w[0].0 <= s && s <= w[1].0 && w[1].0 > w[0].0)?;
        Some(w[0].1 + (w[1].1 - w[0].1) * (s - w[0].0) / (w[1].0 - w[0].0))
    }

    /// The glass alone, `w` by `h`, and everything painted on it.
    fn on_the_glass(ctx: &egui::Context, st: &FaceStyle, live: &FaceLive, w: f32, h: f32) -> Vec<Shape> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h + 40.0)));
        let kind = kind_of(values(live)[0]);
        let out = ctx.run(egui::RawInput { screen_rect, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let _ = glass(ui, st, live, kind, Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)));
            });
        });
        out.shapes.into_iter().map(|s| s.shape).collect()
    }

    /// What a screen reader is given for one control: where it is, whether it
    /// can be landed on, and what is said.
    #[derive(Clone, Debug)]
    struct Said {
        rect: Rect,
        stop: bool,
        typ: egui::WidgetType,
        down: Option<bool>,
        label: String,
    }

    /// One panel and one hand on it: a context that keeps its memory from
    /// frame to frame, and a host that answers every ask.
    struct Hand {
        ctx: egui::Context,
        live: FaceLive,
        st: FaceStyle,
        t: f64,
        asks: Vec<(u32, f32)>,
        /// What a screen reader was given to say, since the last key.
        spoken: Vec<String>,
        out: Option<egui::FullOutput>,
    }

    impl Hand {
        fn on(live: FaceLive) -> Self {
            let ctx = fit::a_ctx(fonts::FontChoice::default());
            // The one road egui leaves open, without AccessKit compiled in, to
            // what each widget says of itself.
            ctx.all_styles_mut(|s| s.debug.show_interactive_widgets = true);
            let st = style_of(&crate::settings::Settings::default());
            let mut h = Self { ctx, live, st, t: 0.0, asks: Vec::new(), spoken: Vec::new(), out: None };
            h.frame(vec![], egui::Modifiers::NONE);
            h.frame(vec![], egui::Modifiers::NONE);
            h.asks.clear();
            h
        }

        fn frame(&mut self, events: Vec<egui::Event>, modifiers: egui::Modifiers) {
            self.t += 0.02;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, OPEN)),
                time: Some(self.t),
                modifiers,
                events,
                ..Default::default()
            };
            let mut ask = None;
            let (st, live) = (self.st, &mut self.live);
            let out = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    fit::dress(ui.style_mut(), &st.s);
                    face::keep(&mut ask, draw_verb(ui, &st, live));
                });
            });
            self.spoken.extend(out.platform_output.events.iter().filter_map(|e| match e {
                egui::output::OutputEvent::FocusGained(info) => info.label.clone(),
                _ => None,
            }));
            self.out = Some(out);
            if let Some(FaceAction::Set { id, value }) = ask {
                set(&mut self.live, id, value);
                self.asks.push((id, value));
            }
        }

        fn button(&mut self, at: Pos2, pressed: bool, m: egui::Modifiers) {
            let button = egui::PointerButton::Primary;
            let press = egui::Event::PointerButton { pos: at, button, pressed, modifiers: m };
            self.frame(vec![egui::Event::PointerMoved(at), press], m);
        }

        fn click(&mut self, at: Pos2, m: egui::Modifiers) -> Vec<(u32, f32)> {
            self.asks.clear();
            self.frame(vec![egui::Event::PointerMoved(at)], m);
            self.button(at, true, m);
            self.button(at, false, m);
            self.frame(vec![], m);
            // Long enough that the next click is not the second of a pair.
            self.t += 1.0;
            std::mem::take(&mut self.asks)
        }

        /// Press at the first point, travel through the rest, let go at the
        /// last: every ask made on the way.
        fn drag(&mut self, path: &[Pos2], m: egui::Modifiers) -> Vec<(u32, f32)> {
            self.asks.clear();
            self.frame(vec![egui::Event::PointerMoved(path[0])], m);
            self.button(path[0], true, m);
            for &p in &path[1..] {
                self.frame(vec![egui::Event::PointerMoved(p)], m);
            }
            self.button(path[path.len() - 1], false, m);
            self.frame(vec![], m);
            self.t += 1.0;
            std::mem::take(&mut self.asks)
        }

        fn key(&mut self, key: egui::Key) -> Vec<(u32, f32)> {
            self.asks.clear();
            self.spoken.clear();
            let m = egui::Modifiers::NONE;
            let e = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m };
            self.frame(vec![e(true)], m);
            self.frame(vec![e(false)], m);
            std::mem::take(&mut self.asks)
        }

        /// Everything the panel says of itself, control by control.
        fn said(&mut self) -> Vec<Said> {
            self.frame(vec![], egui::Modifiers::NONE);
            self.ctx.viewport(|v| {
                let passes = [&v.this_pass, &v.prev_pass];
                let pass = passes.into_iter().find(|p| p.widgets.layers().next().is_some());
                let Some(pass) = pass else { return Vec::new() };
                pass.widgets
                    .layers()
                    .flat_map(|(_, rects)| rects.iter())
                    .filter_map(|w| {
                        let info = pass.widgets.info(w.id)?;
                        Some(Said {
                            rect: w.rect,
                            stop: w.sense.is_focusable(),
                            typ: info.typ,
                            down: info.selected,
                            label: info.label.clone().unwrap_or_default(),
                        })
                    })
                    .collect()
            })
        }

        /// Every stop Tab makes, in order, once round.
        fn round(&mut self) -> Vec<String> {
            let mut all: Vec<String> = Vec::new();
            for _ in 0..60 {
                self.key(egui::Key::Tab);
                let Some(word) = self.spoken.first().cloned() else { continue };
                if all.first() == Some(&word) {
                    break;
                }
                all.push(word);
            }
            all
        }

        fn body(&self) -> Rect {
            let mut body = Rect::NOTHING;
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, OPEN));
            let input = egui::RawInput { screen_rect, time: Some(self.t), ..Default::default() };
            let ctx = fit::a_ctx(fonts::FontChoice::default());
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    fit::dress(ui.style_mut(), &self.st.s);
                    let size = Vec2::new(ui.available_width(), body_height(ui));
                    body = Rect::from_min_size(ui.available_rect_before_wrap().min, size);
                });
            });
            body
        }

        fn layout(&self) -> Layout {
            Layout::new(self.body())
        }

        fn value(&self, id: u32) -> f32 {
            param(&self.live, id).map_or(f32::NAN, |p| p.value)
        }

        /// The glass's scale and its two rings, as the panel stands.
        fn rings(&self) -> (Scale, Pos2, Pos2) {
            let pic = Picture::read(&self.live.face.curve_db).expect("a picture");
            let tail = tail_of(&self.live);
            let sc = Scale::new(self.layout().glass, pic.span, tail.scale);
            (sc, sc.at(tail.start), sc.at(tail.end))
        }
    }

    /// **The whole of it is in the window**, at its floor, as it opens and at
    /// its ceiling, in every category and on all three fonts, with every dial
    /// at the widest it reads and the bypass row and the preset strip under
    /// it.
    ///
    /// Revert check, performed: leave the bypass row out of `body_height` and
    /// all sixty-three run off the bottom.
    #[test]
    fn the_panel_fits_the_windows_it_is_given() {
        let st = style_of(&crate::settings::Settings::default());
        let mut bad = Vec::new();
        for font in fit::FONTS {
            let ctx = fit::a_ctx(font);
            for window in WINDOWS {
                for (kind, name) in KIND_LABELS.iter().enumerate() {
                    let mut live = a_wide_verb(kind);
                    let mut over = (0.0, 0.0);
                    // The second frame is the one a person sees: egui has
                    // measured what it was going to by then.
                    for _ in 0..2 {
                        over = fit::escape(&ctx, window, about(), &st.s, &mut |ui| {
                            let _ = crate::faces::draw(ui, &st, &mut live);
                        });
                    }
                    if over.0 > fit::SLACK || over.1 > fit::SLACK {
                        bad.push(format!("{name}, {}, {window:?}: {over:?}", font.key()));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} of them:\n{}", bad.len(), bad.join("\n"));
    }

    /// **What gives way does so in the order the contract gives, and no dial
    /// is ever dropped.** The rows never overlap and never leave the body at
    /// any height from the least; the glass is never under its least; and at
    /// the three heights a window is likeliest to have the rows are the ones
    /// `docs/design/verb.md` lists. Whatever the height, every category has
    /// all of its eleven or twelve dials, each in the panel and none on
    /// another.
    ///
    /// Revert check, performed: never grow the rows and at 453 the glass takes
    /// 223 where the drawings, the captions and the dials should have had 65
    /// of it.
    #[test]
    fn what_gives_way_does_so_in_order_and_no_dial_is_dropped() {
        let at = |b: f32| Layout::new(Rect::from_min_size(Pos2::new(12.0, 30.0), Vec2::new(456.0, b)));
        let rows = |l: &Layout| [l.keys, l.glass, l.large, l.captions, l.small].map(|r| r.height().round());
        assert_eq!(rows(&at(313.0)), [34.0, 83.0, 96.0, 0.0, 76.0]);
        assert_eq!(rows(&at(453.0)), [48.0, 158.0, 115.0, 14.0, 88.0]);
        assert_eq!(rows(&at(577.0)), [48.0, 249.0, 134.0, 14.0, 102.0]);
        for b in (BODY_LEAST as i32)..=700 {
            let l = at(b as f32);
            let body = Rect::from_min_size(Pos2::new(12.0, 30.0), Vec2::new(456.0, b as f32)).expand(0.01);
            let all = [l.keys, l.glass, l.large, l.captions, l.small];
            assert!(l.glass.height() >= GLASS_LEAST - 0.01, "{b}: the glass is {:?}", l.glass.height());
            assert!(all.windows(2).all(|w| w[0].bottom() <= w[1].top() + 0.01), "{b}: {all:?}");
            assert!(all.iter().all(|r| body.contains_rect(*r)), "{b}: {all:?}");
            for (kind, place) in PLACES.iter().enumerate() {
                let mut ids: Vec<u32> = LARGE.to_vec();
                let mut cells: Vec<Rect> = (0..3).map(|i| l.large(i)).collect();
                ids.extend(place.own);
                cells.extend((0..place.own.len()).map(|i| l.own(i)));
                for (id, cell) in l.small().into_iter().flatten() {
                    ids.push(id);
                    cells.push(cell);
                }
                assert_eq!(ids.len(), 10 + place.own.len(), "{}", KIND_LABELS[kind]);
                for (i, a) in cells.iter().enumerate() {
                    assert!(body.contains_rect(*a), "{b}: dial {} is at {a:?}", ids[i]);
                    let apart = cells[..i].iter().all(|c| !c.shrink(0.01).intersects(*a));
                    assert!(apart, "{b}: dial {} is on another", ids[i]);
                }
            }
        }
        // Every id has its place in some category, and the category itself is
        // the rail.
        let mut seen: Vec<u32> = LARGE.to_vec();
        seen.push(P_KIND);
        seen.extend(PLACES.iter().flat_map(|p| p.own));
        seen.extend(SMALL.iter().flat_map(|(_, ids)| ids.iter()));
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen, (0..ID_CEILING as u32).collect::<Vec<_>>());
    }

    /// **Every word can be read on the ground it lands on**, on every theme,
    /// light and dark, in all seven categories and on all three fonts: a word
    /// on the panel or the rail clears the app's floor for a quiet word, the
    /// key that is down the one for a printed word, and a word on the glass
    /// the floor its tier is held to.
    ///
    /// Revert check, performed: print the seconds in the panel's quiet ink and
    /// eighty of them are lost, Celadon's at 1.63:1; paint the keys that are up
    /// in the panel's own colour and 2,688 are, at 1.18:1.
    #[test]
    fn every_word_reads_on_every_theme() {
        use crate::recorder_panel::contrast_ratio;
        let mut bad = Vec::new();
        let mut words = 0;
        for font in fit::FONTS {
            let ctx = fit::a_ctx(font);
            for (dress, st) in every_dress() {
                for (kind, name) in KIND_LABELS.iter().enumerate() {
                    let mut live = a_verb(kind);
                    let all = fit::ink_on_its_surface(&ctx, OPEN, about(), &st.s, &mut |ui| {
                        let _ = draw_verb(ui, &st, &mut live);
                    });
                    words += all.len();
                    for (ink, ground, word) in all {
                        let floor = if ground == st.lcd_face {
                            2.0
                        } else if word == name.to_uppercase() || word == about() {
                            4.5
                        } else {
                            3.0
                        };
                        let c = contrast_ratio(ink, ground);
                        if c < floor - 0.005 {
                            bad.push(format!("{dress}, {name}: {word:?} is {c:.2}:1"));
                        }
                    }
                }
            }
        }
        // Seven keys, three captions, a name and a reading for each of the
        // eleven dials at the least, the corner and the line that says what
        // the unit is.
        assert!(words > 3 * 64 * 7 * 34, "only {words} words were looked at");
        bad.sort_unstable();
        bad.dedup();
        assert!(bad.is_empty(), "{} of them:\n{}", bad.len(), bad[..bad.len().min(20)].join("\n"));
    }

    /// **The three parts of the tail can be told apart, and from the glass,
    /// on every theme.** They are one hue at three strengths, so this is a
    /// matter of lightness alone, and it holds for an eye that sees no hue.
    /// The line round the middle is the glass's own ink, which every theme
    /// holds at 3:1 or better.
    ///
    /// And the glass's hover text says which is which: the treble the
    /// strongest, the bass the faintest, on a dark glass and on a light one.
    ///
    /// Revert check, performed: fill the top at 0.30 and it is lost in the
    /// middle on the first theme there is.
    #[test]
    fn the_parts_of_the_tail_can_be_told_apart() {
        use crate::recorder_panel::contrast_ratio;
        let mut least = [f32::MAX; 4];
        for (dress, st) in every_dress() {
            let [low, mid, high] = shades(&st);
            let ink = lcd_ink(&st, LcdTier::Primary);
            let steps = [(st.lcd_face, low), (low, mid), (mid, high), (st.lcd_face, ink)];
            for (k, (a, b)) in steps.into_iter().enumerate() {
                let c = contrast_ratio(a, b);
                least[k] = least[k].min(c);
                assert!(c >= [1.12, 1.15, 1.25, 3.0][k], "{dress}: step {k} is {c:.2}:1");
            }
            let [low, mid, high] = [low, mid, high].map(|s| contrast_ratio(st.lcd_face, s));
            assert!(low < mid && mid < high, "{dress}: {low:.2}, {mid:.2} and {high:.2} off the glass");
        }
        assert!(GLASS_TIP.contains("strongest shade its treble") && GLASS_TIP.contains("faintly past the line its bass"));
        println!("the least step from one part to the next: {least:.2?}");
    }

    /// **The keys**: a click takes one, the value it asks for is the step's
    /// own, and an alt-click goes home to the Room.
    ///
    /// Revert check, performed: share the travel among seven instead of six
    /// and the Hall's key asks for 0.143.
    #[test]
    fn a_key_takes_its_category_and_an_alt_click_goes_home() {
        let mut hand = Hand::on(a_verb(0));
        let none = egui::Modifiers::NONE;
        for k in [1, 2, 3, 4, 5, 6, 0] {
            let at = hand.layout().key(k).center();
            let asks = hand.click(at, none);
            assert_eq!(asks.len(), 1, "{}: {asks:?}", KIND_LABELS[k]);
            assert_eq!(asks[0].0, P_KIND);
            assert!((asks[0].1 - k as f32 / 6.0).abs() < 1.0e-6, "{}: {asks:?}", KIND_LABELS[k]);
            // The key that is down already has nothing to ask.
            assert!(hand.click(at, none).is_empty());
        }
        let at = hand.layout().key(SPRING).center();
        hand.click(at, none);
        assert_eq!(hand.click(at, egui::Modifiers::ALT), [(P_KIND, 0.0)]);
    }

    /// **The rail is one stop, and the arrows walk it**, taking the focus with
    /// the choice and saying each key as they land on it. They stop at the
    /// ends; Home and End go there.
    ///
    /// Revert check, performed: give all seven keys the focus and Tab makes
    /// seven stops on the way to TIME.
    #[test]
    fn the_rail_is_one_stop_and_the_arrows_walk_it() {
        use egui::Key;
        let mut hand = Hand::on(a_verb(PLATE));
        hand.key(Key::Tab);
        assert_eq!(hand.spoken, ["Category Plate"]);
        for (key, to) in [
            (Key::ArrowRight, 4),
            (Key::ArrowDown, 3),
            (Key::ArrowLeft, 2),
            (Key::ArrowUp, 3),
            (Key::End, 6),
            (Key::Home, 0),
        ] {
            let asks = hand.key(key);
            assert_eq!(asks.len(), 1, "{key:?}: {asks:?}");
            assert_eq!(kind_of(asks[0].1), to, "{key:?}");
            assert_eq!(hand.spoken, [format!("Category {}", KIND_LABELS[to])], "{key:?}");
        }
        assert!(hand.key(Key::ArrowLeft).is_empty(), "it went round the end");
        hand.key(Key::Tab);
        assert!(hand.spoken[0].starts_with("TIME"), "{:?}", hand.spoken);
    }

    /// **Tab lands on every dial the category has, once, and the arrows turn
    /// it**, in the order they stand in. A reading that can be typed into is a
    /// stop of its own after its dial, as it is on every panel with one. The
    /// dead MOTION is not a stop, and is said all the same, with the reason.
    ///
    /// Revert check, performed: draw MOTION alive in a gate and Tab lands on
    /// a dial that does nothing.
    #[test]
    fn the_keyboard_reaches_and_turns_every_dial() {
        for (kind, place) in PLACES.iter().enumerate() {
            let mut hand = Hand::on(a_verb(kind));
            let mut ids: Vec<u32> = LARGE.to_vec();
            ids.extend(place.own);
            ids.extend(SMALL.iter().flat_map(|(_, ids)| ids.iter()).filter(|&&id| !(kind >= GATED && id == P_MOTION)));
            let names: Vec<String> = ids.iter().map(|&id| fixture::TABLE[id as usize].1.to_uppercase()).collect();
            let round = hand.round();
            let dials: Vec<&String> = names.iter().filter(|n| round.iter().any(|r| r.starts_with(&format!("{n}, ")))).collect();
            assert_eq!(dials.len(), names.len(), "{}: {round:?}", KIND_LABELS[kind]);
            assert!(!round.iter().any(|r| kind >= GATED && r.contains("MOTION")), "{round:?}");
            assert_eq!(round.iter().filter(|r| r.starts_with("Category")).count(), 1, "{round:?}");

            // Round again, and turn each one as it is landed on.
            let mut turned = Vec::new();
            for _ in 0..60 {
                hand.key(egui::Key::Tab);
                let Some(word) = hand.spoken.first().cloned() else { continue };
                let Some(i) = names.iter().position(|n| word.starts_with(&format!("{n}, "))) else { continue };
                if turned.contains(&ids[i]) {
                    break;
                }
                let was = hand.value(ids[i]);
                for key in [egui::Key::ArrowUp, egui::Key::ArrowDown] {
                    let asks = hand.key(key);
                    // One that rests at its bottom has nowhere to go down to
                    // but where it came from, and one at its top none up.
                    assert!(asks.iter().all(|a| a.0 == ids[i]), "{word}: {asks:?}");
                    assert!(!asks.is_empty(), "{word} did not turn with {key:?}");
                }
                assert!((hand.value(ids[i]) - was).abs() < 1.0e-5, "{word} did not come back");
                turned.push(ids[i]);
            }
            assert_eq!(turned, ids, "{}", KIND_LABELS[kind]);
        }
    }

    /// **All of it is said to a screen reader**: seven keys and which is down,
    /// every dial with its reading, the tail in words, and why MOTION is dead
    /// where it is.
    ///
    /// Revert check, performed: draw MOTION alive in a gate and nothing says
    /// why it does not answer.
    #[test]
    fn a_screen_reader_is_told_all_of_it() {
        for kind in 0..KIND_LABELS.len() {
            let mut hand = Hand::on(a_verb(kind));
            let said = hand.said();
            let keys: Vec<&Said> = said.iter().filter(|s| s.typ == egui::WidgetType::RadioButton).collect();
            assert_eq!(keys.len(), 7);
            for (k, key) in keys.iter().enumerate() {
                assert_eq!(key.label, format!("Category {}", KIND_LABELS[k]));
                assert_eq!((key.down, key.stop), (Some(k == kind), k == kind), "{}", key.label);
                assert!(key.rect.contains(hand.layout().key(k).center()));
            }
            let has = |start: &str| said.iter().any(|s| s.label.starts_with(start));
            assert!(has("the tail, ") && !has("the tail, after"), "{said:?}");
            for id in LARGE.iter().chain(PLACES[kind].own) {
                let name = fixture::TABLE[*id as usize].1.to_uppercase();
                assert!(has(&format!("{name}, {}", reading(kind, *id, hand.value(*id)))), "{name}: {said:?}");
            }
            let still: Vec<&Said> = said.iter().filter(|s| s.label.starts_with("MOTION, still")).collect();
            assert_eq!(still.len(), usize::from(kind >= GATED), "{said:?}");
            assert!(still.iter().all(|s| !s.stop && s.label.contains(STILL_WHY)));
        }
    }

    /// **The foot of the tail stands at the seconds TIME reads**, past
    /// PRE-DELAY, in every category and however little of it MIX lets
    /// through; and what the ring stands on is the line itself.
    ///
    /// Revert check, performed: fix the bottom of the glass at 60 dB under the
    /// dry sound, and at rest the foot of a Room's tail stands at 0.52 s where
    /// TIME and PRE-DELAY come to 0.71.
    #[test]
    fn the_foot_of_the_tail_stands_at_the_time_it_reads() {
        for kind in 0..KIND_LABELS.len() {
            for (time, pre, mix, distance) in
                [(0.5, 0.2, 0.25, 0.4), (0.5, 0.0, 0.5, 0.0), (0.9, 0.6, 0.1, 1.0), (0.2, 0.9, 1.0, 0.4)]
            {
                let live = turned(kind, &[(P_TIME, time), (P_PREDELAY, pre), (P_MIX, mix), (P_DISTANCE, distance)]);
                let (t, p) = (time_s(kind, time), predelay_s(pre));
                let tail = tail_of(&live);
                let wait = Picture::read(&live.face.curve_db).expect("a picture").wait;
                assert_eq!(wait > 0.0, kind < PLATE || kind == SPRING, "{}", KIND_LABELS[kind]);
                assert_eq!(tail.start.0, p + wait);
                assert_eq!(tail.end.0, p + t);
                let foot = if kind >= GATED {
                    // The corner is on the line, which shuts from there on.
                    let at = tail.mid.iter().position(|q| *q == tail.end).expect("a corner");
                    assert!(tail.mid[at + 1..].windows(2).all(|w| w[1].1 <= w[0].1), "{:?}", tail.mid);
                    continue;
                } else {
                    tail.mid.last().expect("a line")
                };
                // Half a percent of the time is a third of a point of a wide
                // glass.
                let off = (foot.0 - (p + t)) / t;
                assert!(foot.0 >= PICTURE_SPAN[kind] || off.abs() < 0.005, "{}: {foot:?} for {}", KIND_LABELS[kind], p + t);
            }
        }
    }

    /// **The tail starts where it is first heard**, which is the first wall's
    /// distance or one trip of the wire after PRE-DELAY, and nothing is
    /// painted before it but the dry sound; and with no PRE-DELAY at all
    /// neither the ring nor the tail stands on the dry sound's stroke.
    ///
    /// Revert check, performed: start it at PRE-DELAY and a Room is painted
    /// from the left edge, 14 points before it is heard; put the dry stroke at
    /// the first moment and the ring of a Plate is on it.
    #[test]
    fn the_tail_starts_where_it_is_heard_and_clear_of_the_dry_sound() {
        let st = style_of(&crate::settings::Settings::default());
        let ctx = fit::a_ctx(fit::FONTS[0]);
        for (w, h) in [(456.0, 83.0), (616.0, 158.0)] {
            for (kind, name) in KIND_LABELS.iter().enumerate() {
                for pre in [0.0, 0.7] {
                    let live = turned(kind, &[(P_PREDELAY, pre)]);
                    let glass = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
                    let pic = Picture::read(&live.face.curve_db).expect("a picture");
                    let first = predelay_s(pre) + pic.wait;
                    let begins = pic.mid.iter().position(|db| *db != BEFORE).expect("a line");
                    assert!(pic.column_s(begins) >= first && (begins == 0 || pic.column_s(begins - 1) < first), "{name}");
                    let x = Scale::new(glass, pic.span, (-60.0, 0.0)).x(first);
                    let shapes = on_the_glass(&ctx, &st, &live, w, h);
                    let by = shapes.iter().find_map(|s| match s {
                        Shape::LineSegment { points, stroke } if stroke.width == 2.0 => Some(points[0].x + 1.0),
                        _ => None,
                    });
                    let dry = by.expect("the dry sound");
                    let left = |is: fn(&Shape) -> bool| {
                        shapes.iter().filter(|s| is(s)).map(|s| s.visual_bounding_rect().left()).fold(f32::MAX, f32::min)
                    };
                    let (ring, fill) = (left(|s| matches!(s, Shape::Circle(_))), left(|s| matches!(s, Shape::Mesh(_))));
                    assert!((fill - x).abs() < 0.6, "{name}: painted from {fill}, heard from {x}");
                    assert!(ring >= dry && fill >= dry, "{name}: the ring from {ring}, the tail from {fill}, the dry sound to {dry}");
                }
            }
        }
    }

    /// **The bottom has a line of its own where it can be seen for one**: past
    /// the middle. With BASS under its middle it dies away inside the tail,
    /// and a curve there is one that nobody can name.
    ///
    /// Revert check, performed: draw the whole of it whatever it does and a
    /// Room with BASS at 0.2 has a second curve in it.
    #[test]
    fn the_bottom_is_drawn_only_past_the_middle() {
        for (kind, name) in KIND_LABELS.iter().enumerate() {
            for bass in [0.0, 0.2] {
                let tail = tail_of(&turned(kind, &[(P_BASS, bass)]));
                assert!(tail.past.is_empty(), "{name}, BASS {bass}: {:?}", tail.past);
            }
            let tail = tail_of(&turned(kind, &[(P_BASS, 0.8)]));
            let runs: Vec<_> = tail.past.iter().flatten().collect();
            assert!(runs.len() > 10, "{name}: {:?}", tail.past);
            for (s, db) in runs {
                let mid = level_at(&tail.mid, *s).unwrap_or(tail.scale.0);
                assert!(*db >= mid - APART_DB, "{name}: {db} at {s} s, inside the middle's {mid}");
            }
        }
    }

    /// **The two rings turn two dials**: the one at the start PRE-DELAY, the
    /// one at the foot, or a gate's corner, TIME, so that the ring is under the
    /// hand that drags it. Past the end of the dial's travel it stops, and is
    /// met again where it was left; shift is a quarter of the way
    /// (`face::FINE_RATIO`); a double click goes home.
    ///
    /// Revert check, performed: count from the ring instead of from the hand
    /// and TIME comes back from past its end at 1.0 where it left at 0.42.
    #[test]
    fn the_rings_turn_pre_delay_and_time() {
        let none = egui::Modifiers::NONE;
        for kind in 0..KIND_LABELS.len() {
            let mut hand = Hand::on(a_verb(kind));
            let word = KIND_LABELS[kind];
            let (_, start, foot) = hand.rings();
            let to = foot - Vec2::new(30.0, 0.0);
            let asks = hand.drag(&[foot, foot - Vec2::new(12.0, 3.0), to], none);
            assert!(!asks.is_empty() && asks.iter().all(|a| a.0 == P_TIME), "{word}: {asks:?}");
            let at = hand.rings().2;
            assert!((at.x - to.x).abs() < 0.5, "{word}: the foot is at {at:?} and the hand at {to:?}");

            let to = start + Vec2::new(25.0, 0.0);
            let asks = hand.drag(&[start, start + Vec2::new(8.0, 0.0), to], none);
            assert!(!asks.is_empty() && asks.iter().all(|a| a.0 == P_PREDELAY), "{word}: {asks:?}");
            let at = hand.rings().1;
            assert!((at.x - to.x).abs() < 0.5, "{word}: the start is at {at:?} and the hand at {to:?}");

            // Off the end of the travel and back to where it was taken.
            let foot = hand.rings().2;
            let was = hand.value(P_TIME);
            hand.drag(&[foot, foot - Vec2::new(400.0, 0.0), foot - Vec2::new(500.0, 0.0), foot], none);
            assert!((hand.value(P_TIME) - was).abs() < 1.0e-3, "{word}: {} for {was}", hand.value(P_TIME));

            // Shift goes a quarter as far.
            let (sc, _, foot) = hand.rings();
            hand.drag(&[foot, foot - Vec2::new(40.0, 0.0)], egui::Modifiers::SHIFT);
            let went = foot.x - sc.x(predelay_s(hand.value(P_PREDELAY)) + time_s(kind, hand.value(P_TIME)));
            assert!((went - 40.0 * face::FINE_RATIO).abs() < 0.5, "{word}: {went}");

            // Two quick clicks, and it is home.
            let foot = hand.rings().2;
            hand.frame(vec![egui::Event::PointerMoved(foot)], none);
            hand.asks.clear();
            for pressed in [true, false, true, false] {
                hand.button(foot, pressed, none);
            }
            assert_eq!(hand.asks, [(P_TIME, 0.5)], "{word}");
        }
    }

    /// **A list of any other length is an empty glass**, and so is one with
    /// something in it that is no number: what is drawn is what the kernel
    /// made or nothing. With MIX at 0 there is no tail to draw, and no ring to
    /// take hold of where it would have been.
    ///
    /// Revert check, performed: read a list for its first 291 alone and the
    /// one with a number too many is drawn.
    #[test]
    fn a_list_of_any_other_length_is_an_empty_glass() {
        let whole = a_verb(0).face.curve_db;
        let n = 4 + 3 * PICTURE_COLUMNS;
        assert!(whole.len() > n);
        assert!(Picture::read(&whole).is_some());
        assert!(Picture::read(&whole[..n]).is_some(), "a gate has no strokes");
        let mut longer = whole.clone();
        longer.push(0.0);
        for bad in [&[][..], &[3.0], &whole[..n - 1], &whole[..n + 2], &longer] {
            assert!(Picture::read(bad).is_none(), "one of {}", bad.len());
        }
        for (i, v) in [(0, 0.0), (0, -3.0), (7, f32::NAN), (n, f32::INFINITY)] {
            let mut bad = whole.clone();
            bad[i] = v;
            assert!(Picture::read(&bad).is_none(), "{v} at {i}");
        }
        let drawn = |live: FaceLive| {
            let hand = Hand::on(live);
            let shapes = &hand.out.as_ref().expect("a frame").shapes;
            shapes.iter().filter(|s| matches!(s.shape, Shape::Mesh(_))).count()
        };
        assert_eq!(drawn(a_verb(0)), 3);
        let mut empty = a_verb(0);
        empty.face.curve_db.clear();
        assert_eq!(drawn(empty), 0);
        let mut silent = a_verb(0);
        set(&mut silent, P_MIX, 0.0);
        assert_eq!(drawn(silent), 0);
    }

    /// **The seconds under the glass never touch one another**, at the window's
    /// floor and on the widest font, and there are at least three of them in
    /// every category, so there is always a scale.
    ///
    /// Revert check, performed: print them all, and in a glass 300 points wide
    /// two of the Hall's run into each other.
    #[test]
    fn the_seconds_never_touch() {
        let st = style_of(&crate::settings::Settings::default());
        for font in fit::FONTS {
            let ctx = fit::a_ctx(font);
            for w in [300.0, 456.0, 616.0, 744.0, 1_300.0] {
                for (kind, place) in PLACES.iter().enumerate() {
                    let mut words: Vec<Rect> = on_the_glass(&ctx, &st, &a_verb(kind), w, 160.0)
                        .iter()
                        .filter_map(|s| match s {
                            Shape::Text(t) if place.seconds.iter().any(|(_, word)| *word == t.galley.text()) => {
                                Some(Rect::from_min_size(t.pos, t.galley.rect.size()))
                            }
                            _ => None,
                        })
                        .collect();
                    words.sort_by(|a, b| a.left().total_cmp(&b.left()));
                    assert!(words.len() >= 3, "{w}, {}: {} seconds", KIND_LABELS[kind], words.len());
                    let close = words.windows(2).map(|p| p[1].left() - p[0].right()).fold(f32::MAX, f32::min);
                    assert!(close >= 3.0, "{w}, {}, {}: {close:.1} apart", KIND_LABELS[kind], font.key());
                }
            }
        }
    }

    /// **Nothing stands on a word of the glass.** The TIME ring rests on the
    /// bottom of the plot at the time each category starts from, which is a
    /// time that is printed under it; and a long gate at full MIX runs to the
    /// right-hand corner at the top, where the picture says what it comes to.
    /// Neither ring touches a word, and no tail is painted under one, at the
    /// window's floor and as it opens, on all three fonts.
    ///
    /// Revert check, performed: give the seconds 16 points and the ring stands
    /// on the Room's "700 ms"; let the plot run up behind the reading and a
    /// Room at full MIX is painted under it.
    #[test]
    fn nothing_stands_on_a_word_of_the_glass() {
        let st = style_of(&crate::settings::Settings::default());
        let wet = [(P_MIX, 1.0), (P_SHAPE, 1.0), (P_EDGE, 1.0)];
        let long = [(P_TIME, 1.0), (P_PREDELAY, 0.0)];
        let late = [(P_TIME, 0.9), (P_PREDELAY, 1.0)];
        for font in fit::FONTS {
            let ctx = fit::a_ctx(font);
            for (w, h) in [(456.0, 83.0), (616.0, 158.0)] {
                for (kind, name) in KIND_LABELS.iter().enumerate() {
                    for more in [vec![], [wet.as_slice(), &long].concat(), [wet.as_slice(), &late].concat()] {
                        let shapes = on_the_glass(&ctx, &st, &turned(kind, &more), w, h);
                        let bounds = |is: fn(&Shape) -> bool| -> Vec<Rect> {
                            shapes.iter().filter(|s| is(s)).map(Shape::visual_bounding_rect).collect()
                        };
                        let words = bounds(|s| matches!(s, Shape::Text(_)));
                        let rings = bounds(|s| matches!(s, Shape::Circle(_)));
                        let fills = bounds(|s| matches!(s, Shape::Mesh(_)));
                        assert!(words.len() >= 4 && rings.len() == 4 && fills.len() == 3, "{name}: {shapes:?}");
                        for word in &words {
                            for on in rings.iter().chain(&fills) {
                                assert!(
                                    !word.shrink(0.1).intersects(*on),
                                    "{name}, {}, {w} by {h}, {more:?}: {on:?} is on {word:?}",
                                    font.key()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// **A gate is drawn as the kernel shuts it**: the line goes through every
    /// column the host pushed, before the corner and over the edge, and never
    /// turns by more than a curve does. And one that leans over the dry sound
    /// is drawn as far as it goes.
    ///
    /// Revert check, performed: draw the columns themselves, and an edge of
    /// 18 ms is two bends, of 25 dB and 35; hold the top of the glass at 0 dB
    /// and a gate that comes to 28 is drawn flat. Half as many points are
    /// 1.4 dB out at the end of the longest edge.
    #[test]
    fn a_gate_is_drawn_as_the_kernel_shuts_it() {
        for kind in [GATED, REVERSE] {
            for (edge, shape, mix) in [(0.4, 0.5, 0.25), (1.0, 1.0, 1.0), (0.7, 0.0, 0.6), (0.0, 0.8, 1.0)] {
                let live = turned(kind, &[(P_EDGE, edge), (P_SHAPE, shape), (P_MIX, mix)]);
                let word = format!("{}, {edge}, {shape}, {mix}", KIND_LABELS[kind]);
                let pic = Picture::read(&live.face.curve_db).expect("a picture");
                let tail = tail_of(&live);
                let mut looked = 0;
                for i in 0..PICTURE_COLUMNS {
                    let (s, db) = (pic.column_s(i), pic.mid[i]);
                    if s < tail.start.0 || db < tail.scale.0 + 6.0 {
                        continue;
                    }
                    let drawn = level_at(&tail.mid, s).expect("a line this far");
                    assert!((drawn - db).abs() < 0.5, "{word}: {drawn} at {s} s for {db}");
                    looked += 1;
                }
                assert!(looked > 10, "{word}: only {looked} columns");
                let corner = tail.mid.iter().position(|p| *p == tail.end).expect("a corner");
                let steps: Vec<f32> = tail.mid[corner..].windows(2).map(|w| w[0].1 - w[1].1).collect();
                let high = steps.iter().take(steps.len() / 2).copied().fold(0.0, f32::max);
                assert!(steps.len() > 24 && high < 2.0, "{word}: {steps:?}");
                let top = tail.mid.iter().map(|p| p.1).fold(f32::MIN, f32::max);
                assert!(top <= tail.scale.1, "{word}: {top} dB on a glass that ends at {}", tail.scale.1);
            }
        }
    }

    /// **A swell is drawn no higher after TIME than at it**, however long the
    /// break: that is where the kernel's own is loudest.
    ///
    /// Revert check, performed: let the rise go on under the edge and a swell
    /// of 0.28 s is highest at 0.71 s, 55 dB over its corner.
    #[test]
    fn a_swell_is_drawn_highest_at_time() {
        for (kind, shape) in [(REVERSE, 1.0), (REVERSE, 0.5), (GATED, 1.0)] {
            let tail = tail_of(&turned(kind, &[(P_TIME, 0.3), (P_EDGE, 1.0), (P_SHAPE, shape)]));
            let top = tail.mid.iter().fold((0.0, f32::MIN), |a, p| if p.1 > a.1 { *p } else { a });
            assert!((top.0 - tail.end.0).abs() < 1.0e-6, "{}: {top:?} is over the corner {:?}", KIND_LABELS[kind], tail.end);
        }
    }

    /// **A picture one push behind the dials is still a gate.** The dial a hand
    /// is on moves at once and the kernel's picture follows, so for a frame the
    /// corner stands past the end of the pushed line; what is drawn then goes
    /// on as the gate went and does not dive to where the old one had shut.
    ///
    /// Revert check, performed: carry the line on from the two columns before
    /// the corner, and a TIME turned up by a twentieth draws a gate whose
    /// corner is at -160 dB.
    #[test]
    fn a_picture_a_push_behind_is_still_a_gate() {
        for kind in [GATED, REVERSE] {
            for by in [-0.05, 0.05] {
                let before = tail_of(&a_verb(kind));
                let mut live = a_verb(kind);
                let old = live.face.curve_db.clone();
                set(&mut live, P_TIME, 0.5 + by);
                live.face.curve_db = old;
                let after = tail_of(&live);
                let lean = if kind == GATED { 0.5 } else { 6.0 };
                assert!((after.end.1 - before.end.1).abs() < lean, "{}: {:?}", KIND_LABELS[kind], after.end);
            }
        }
    }

    /// **The words of the small row are one size**, whatever the window: a row
    /// where PRE-DELAY is smaller than BASS reads as a mistake.
    ///
    /// Revert check, performed: let each find its own and at the floor two
    /// sizes stand side by side.
    #[test]
    fn the_words_of_a_row_are_one_size() {
        let st = style_of(&crate::settings::Settings::default());
        for font in fit::FONTS {
            let ctx = fit::a_ctx(font);
            for window in WINDOWS {
                let mut live = a_verb(0);
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, window - Vec2::splat(24.0)));
                let out = ctx.run(egui::RawInput { screen_rect, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        let _ = draw_verb(ui, &st, &mut live);
                    });
                });
                let names: Vec<String> =
                    SMALL.iter().flat_map(|(_, ids)| *ids).map(|&id| fixture::TABLE[id as usize].1.to_uppercase()).collect();
                let mut sizes: Vec<f32> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Text(t) if names.iter().any(|n| n == t.galley.text()) => {
                            t.galley.job.sections.first().map(|s| s.format.font_id.size)
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(sizes.len(), names.len(), "a name was cut: {}, {window:?}", font.key());
                sizes.dedup();
                assert_eq!(sizes.len(), 1, "{}, {window:?}: {sizes:?}", font.key());
            }
        }
    }

    /// **A panel nobody touches asks for no frames**: the tail is a picture
    /// and not a meter, and a window left open all evening costs nothing.
    ///
    /// Revert check, performed: a `request_repaint` in the glass and this
    /// names its line.
    #[test]
    fn a_still_panel_asks_for_no_frames() {
        for kind in 0..KIND_LABELS.len() {
            let mut hand = Hand::on(a_verb(kind));
            for _ in 0..6 {
                hand.frame(vec![], egui::Modifiers::NONE);
            }
            let causes = hand.ctx.repaint_causes();
            assert!(causes.is_empty(), "{} asked for a frame: {causes:?}", KIND_LABELS[kind]);
            let delay = hand.out.as_ref().and_then(|o| o.viewport_output.values().map(|v| v.repaint_delay).min());
            assert_eq!(delay, Some(std::time::Duration::MAX));
        }
    }
}

#[cfg(test)]
mod shot {
    use super::tests_support::*;
    use super::*;
    use crate::face::fit;

    /// **Render the panel to files, so a person can look at it.** Not a test
    /// of anything: an eye. See `faces_sampler::shot` for why this exists and
    /// for the rasteriser it shares.
    ///
    ///     TANGENT_SHOT_DIR=/tmp/verb \
    ///       cargo test -p tangent-ui --lib faces_verb::shot \
    ///       -- --ignored --nocapture
    ///
    /// One picture a category, theme and window. `TANGENT_SHOT_THEMES` is a
    /// list of `name` or `name:dark`, `TANGENT_SHOT_SIZES` one of `480x440`,
    /// `TANGENT_SHOT_KINDS` one of numbers, `TANGENT_SHOT_FONT=<key>` the font,
    /// and `TANGENT_SHOT_SET=time=0.7,mix=1` moves dials by their symbols.
    /// `TANGENT_SHOT_STATE=bypassed` switches it off, `=focus=mix` puts the
    /// focus on a dial, or on the key that is down with `=focus=kind`;
    /// `TANGENT_SHOT_PRESET` is the name the preset menu says, and
    /// `TANGENT_SHOT_TAG` goes on the end of the file's.
    /// The Verb's pedal on the amp's board is drawn once a theme beside them,
    /// switched on and off.
    #[test]
    #[ignore = "writes pictures for a person to look at"]
    fn draw_them() {
        let Ok(dir) = std::env::var("TANGENT_SHOT_DIR") else {
            eprintln!("TANGENT_SHOT_DIR not set");
            return;
        };
        let var = |k: &str, d: &str| std::env::var(format!("TANGENT_SHOT_{k}")).unwrap_or_else(|_| d.to_owned());
        std::fs::create_dir_all(&dir).expect("the folder");
        let font = var("FONT", "");
        let font = fit::FONTS.into_iter().find(|f| f.key() == font).unwrap_or_default();
        let about = crate::faces::suite_unit(VERB_PATH).map_or("", |(_, a)| a);
        for theme in var("THEMES", "Default,Default:dark").split(',') {
            let (name, dark) = theme.split_once(':').map_or((theme, false), |(n, d)| (n, d == "dark"));
            let mut dress = crate::settings::Settings::default();
            match crate::theme::factory().into_iter().find(|t| t.name == name) {
                Some(t) => t.apply(&mut dress),
                None => eprintln!("no theme called {name}"),
            }
            dress.dark_mode = dark;
            let st = crate::faces_amp::tests_support::style_of(&dress);
            let shade = if dark { "dark" } else { "light" };
            let mut amp = crate::faces_amp::tests_support::an_amp(crate::faces_amp::ID_CEILING);
            let mut board = crate::recorder::AMP_DEFAULT_BOARD;
            (board[5], board[6]) = ("@tangent-plate", VERB_PATH);
            crate::faces_amp::tests_support::stand(&mut amp, board);
            let window = Vec2::new(760.0, 560.0);
            for (off, word) in [(false, ""), (true, "-off")] {
                amp.pedals_off[6] = off;
                let (w, h, rgba) = fit::shoot(&fit::a_ctx(font), window, "", &st.s, &mut |ui| {
                    let _ = crate::faces::draw(ui, &st, &mut amp);
                });
                let file = format!("{}-{shade}-pedal{word}.png", name.to_lowercase());
                fit::write_png(&std::path::Path::new(&dir).join(file), &rgba, w, h);
            }
            for size in var("SIZES", "480x440,640x580,768x704").split(',') {
                let (w, h) = size.split_once('x').expect("a width and a height");
                let window = Vec2::new(w.parse().expect("a width"), h.parse().expect("a height"));
                for kind in var("KINDS", "0,1,2,3,4,5,6").split(',').filter_map(|k| k.parse::<usize>().ok()) {
                    let ctx = fit::a_ctx(font);
                    let mut live = a_verb(kind);
                    for (symbol, v) in var("SET", "").split(',').filter_map(|kv| kv.split_once('=')) {
                        let id = fixture::TABLE.iter().position(|t| t.0 == symbol).expect("a symbol");
                        set(&mut live, id as u32, v.parse().expect("a value"));
                    }
                    let state = var("STATE", "");
                    live.bypassed = state == "bypassed";
                    live.preset_on = var("PRESET", "");
                    let focus = state.strip_prefix("focus=");
                    let focus = focus.map(|f| fixture::TABLE.iter().position(|t| t.0 == f).expect("a symbol") as u32);
                    let (w, h, rgba) = fit::shoot(&ctx, window, about, &st.s, &mut |ui| {
                        match focus {
                            Some(P_KIND) => ui.memory_mut(|m| m.request_focus(ui.id().with(("verb", "key")).with(kind))),
                            Some(id) => ui.memory_mut(|m| m.request_focus(ui.id().with(("verb", id)))),
                            None => {}
                        }
                        let _ = crate::faces::draw(ui, &st, &mut live);
                    });
                    let word = KIND_LABELS[kind].to_lowercase();
                    let file = format!("{}-{shade}-{size}-{kind}-{word}{}.png", name.to_lowercase(), var("TAG", ""));
                    fit::write_png(&std::path::Path::new(&dir).join(file), &rgba, w, h);
                }
            }
        }
    }
}
