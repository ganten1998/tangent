//! Tangent Phaser's face: the comb it is, over the dials that make it.
//!
//! The glass draws how loud every frequency comes out against the dry sound.
//! The two quiet lines are the comb at the bottom of its sweep and at the top,
//! which is what DEPTH, FEEDBACK, STAGES and MIX make of it; the bright one is
//! where the sweep stands. With STEREO up the right side has a line of its
//! own, that far behind the left.
//!
//! It moves with the unit and not with a clock of its own: the unit says where
//! its sweep is while a sound goes through it (`FaceLive::gr_db`, the comp's
//! cell), and says nothing when it sleeps. So a phaser with nothing in it is a
//! still picture that asks for no frames, standing where the sound left it.
//!
//! The arithmetic is the band's, restated here because this crate cannot see
//! the engine's (the firewall `faces::SUITE_UNITS` documents), and
//! `builtin_fx`'s `the_phasers_picture_is_what_it_does` holds the two copies
//! together by measuring the real chain. One thing is left off it: the unit
//! gives back the loudness its settings take, evenly at every frequency, and a
//! line that went up and down with that would say less about the comb.

use egui::{Align2, Painter, Pos2, Rect, Sense, Stroke, Vec2};

use crate::control_report::{report, Drawn};
use crate::face::{self, lcd_glass, lcd_ink, lcd_text, FaceStyle, LcdTier};
use crate::faces::{ask_to_action, FaceAction, FaceLive};
use crate::fonts;

/// The phaser's sentinel path; the engine's `builtin_fx::PHASER_PATH`.
pub const PHASER_PATH: &str = "@tangent-phaser";

/// The parameter ids, in the engine's table order.
const P_RATE: u32 = 0;
const P_DEPTH: u32 = 1;
const P_FEEDBACK: u32 = 2;
const P_STAGES: u32 = 3;
const P_STEREO: u32 = 4;
const P_MIX: u32 = 5;

// ── the comb ────────────────────────────────────────────────────────────────

/// The corner of the all-passes at the bottom of the sweep and at the top with
/// DEPTH all the way up, in hertz; `effects::PHASER_FLOOR_HZ` and `_TOP_HZ`.
pub const CORNER_HZ: (f32, f32) = (154.0, 2_000.0);
/// How far off its corner each stage is; `effects::PHASER_STAGE_TRIM`.
pub const TRIM: [f32; 8] = [1.000, 0.972, 0.981, 1.024, 0.994, 1.013, 0.978, 1.006];
/// How much comes round again with FEEDBACK all the way up, at 2, 4, 6 and 8
/// stages; `units::phaser::LOOP`.
pub const LOOP: [f32; 4] = [0.60, 0.80, 0.80, 0.80];
/// The rate the comb is drawn at until the host has said the engine's own
/// (`BuiltinFace::curve_db`, one number for this unit).
///
/// It is not a detail of the last octave: the loop comes round a frame late,
/// and a frame at 96 kHz is half of one here. With FEEDBACK up a comb drawn
/// for this rate stood 7.6 dB off at 4.2 kHz in a 96 kHz session, and up to
/// a semitone and a half off in where its top notch was.
pub const DRAW_RATE: f32 = 48_000.0;

/// How far up its travel the sweep is, `turn` turns into it: the band's
/// softened triangle, `effects::phaser_wave`.
pub fn wave(turn: f32) -> f32 {
    let t = turn - turn.floor();
    let tri = if t < 0.5 { t * 2.0 } else { 2.0 - t * 2.0 };
    tri * 0.85 + (0.5 - 0.5 * (std::f32::consts::TAU * t).cos()) * 0.15
}

/// The corner of the all-passes there; `effects::phaser_corner_hz`.
pub fn corner_hz(depth: f32, turn: f32) -> f32 {
    CORNER_HZ.0 + (CORNER_HZ.1 - CORNER_HZ.0) * depth.clamp(0.0, 1.0).max(0.05) * wave(turn)
}

/// What shapes the comb, off the dials: STAGES as a place among its four.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comb {
    pub depth: f32,
    pub feedback: f32,
    pub stages: usize,
    pub mix: f32,
    /// The engine's sample rate.
    pub rate: f32,
}

type Complex = (f32, f32);

fn times(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn over(a: Complex, b: Complex) -> Complex {
    let n = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / n, (a.1 * b.0 - a.0 * b.1) / n)
}

impl Comb {
    /// How much of `hz` comes out with the sweep at `turn`, in dB against the
    /// dry sound and before the loudness the unit gives back: the first
    /// all-pass, the rest of them with their loop round them a sample late,
    /// and the pedal's equal blend.
    pub fn db(&self, turn: f32, hz: f32) -> f32 {
        let d = (std::f32::consts::PI * corner_hz(self.depth, turn) / self.rate).tan();
        let w = std::f32::consts::TAU * hz / self.rate;
        let late: Complex = (w.cos(), -w.sin());
        let stage = |trim: f32| {
            let a = (d * trim - 1.0) / (d * trim + 1.0);
            over((a + late.0, late.1), (1.0 + a * late.0, a * late.1))
        };
        let k = self.stages.min(LOOP.len() - 1);
        let rest = TRIM[1..2 * (k + 1)].iter().fold((1.0, 0.0), |all, t| times(all, stage(*t)));
        let round = times(rest, late);
        let back = self.feedback.clamp(0.0, 1.0) * LOOP[k];
        let moved = over(times(stage(TRIM[0]), rest), (1.0 - back * round.0, -back * round.1));
        let wet = 0.5 * self.mix.clamp(0.0, 1.0);
        let out = (1.0 - wet + wet * moved.0, wet * moved.1);
        10.0 * (out.0 * out.0 + out.1 * out.1).max(1.0e-9).log10()
    }
}

/// Where the two sides of the sweep stand. `said` is what the unit last said:
/// one and its turn. Before it has said anything the picture is a moment of
/// the sweep that shows what STEREO does, the two sides as far to either side
/// of the middle as they ever are.
fn sides(said: f32, stereo: f32) -> (f32, f32) {
    let behind = 0.5 * stereo.clamp(0.0, 1.0);
    let left = if (1.0..=2.0).contains(&said) { said - 1.0 } else { 0.25 + 0.5 * behind };
    (left, left - behind)
}

// ── the glass ───────────────────────────────────────────────────────────────

/// What the glass spans: a low guitar's fundamental to the last of its fizz,
/// and from as loud as a loop at its top makes a peak to where a notch is
/// silence.
const GLASS_HZ: (f32, f32) = (50.0, 12_000.0);
const GLASS_DB: (f32, f32) = (-27.0, 12.0);

fn value(live: &FaceLive, id: u32) -> Option<f32> {
    live.face.params.iter().find(|p| p.id == id).map(|p| p.value)
}

/// The dials the glass draws, as they stand.
fn comb_of(live: &FaceLive) -> Comb {
    Comb {
        depth: value(live, P_DEPTH).unwrap_or(0.0),
        feedback: value(live, P_FEEDBACK).unwrap_or(0.0),
        stages: face::step_of(value(live, P_STAGES).unwrap_or(0.0), LOOP.len() as i32),
        mix: value(live, P_MIX).unwrap_or(1.0),
        rate: live.face.curve_db.first().copied().filter(|r| *r >= 8_000.0).unwrap_or(DRAW_RATE),
    }
}

fn paint_glass(painter: &Painter, r: Rect, st: &FaceStyle, live: &FaceLive) {
    lcd_glass(painter, r, st);
    let inner = r.shrink2(Vec2::new(5.0, 4.0));
    if inner.width() < 40.0 || inner.height() < 24.0 {
        return;
    }
    let pt = 9.0;
    let words = pt + 3.0;
    let plot = Rect::from_min_max(inner.min, Pos2::new(inner.right(), inner.bottom() - words));
    let span = (GLASS_HZ.1 / GLASS_HZ.0).ln();
    let x_at = |hz: f32| plot.left() + plot.width() * (hz / GLASS_HZ.0).ln() / span;
    let y_at = |db: f32| {
        let up = (db.clamp(GLASS_DB.0, GLASS_DB.1) - GLASS_DB.0) / (GLASS_DB.1 - GLASS_DB.0);
        plot.bottom() - plot.height() * up
    };
    let tier = |t| lcd_ink(st, t);
    let grid = Stroke::new(1.0_f32, tier(LcdTier::Label).gamma_multiply(0.30));
    for (hz, word) in [(100.0, "100"), (1_000.0, "1k"), (10_000.0, "10k")] {
        let x = x_at(hz);
        painter.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], grid);
        lcd_text(painter, Pos2::new(x, inner.bottom()), Align2::CENTER_BOTTOM, word, pt, LcdTier::Label, st);
    }
    // The dry sound, before the loudness the unit gives back.
    painter.line_segment([Pos2::new(plot.left(), y_at(0.0)), Pos2::new(plot.right(), y_at(0.0))], grid);

    let comb = comb_of(live);
    let points = plot.width().ceil().max(2.0) as usize;
    let line = |turn: f32, stroke: Stroke| {
        let trace: Vec<Pos2> = (0..=points)
            .map(|i| {
                let along = i as f32 / points as f32;
                let hz = GLASS_HZ.0 * (span * along).exp();
                Pos2::new(plot.left() + plot.width() * along, y_at(comb.db(turn, hz)))
            })
            .collect();
        painter.add(egui::Shape::line(trace, stroke));
    };
    let ends = Stroke::new(1.0_f32, tier(LcdTier::Label).gamma_multiply(0.6));
    line(0.0, ends);
    line(0.5, ends);
    let stereo = value(live, P_STEREO).unwrap_or(0.0);
    let (left, right) = sides(live.gr_db, stereo);
    if stereo > 0.0 {
        line(right, Stroke::new(1.5_f32, tier(LcdTier::Secondary)));
        let at = plot.min + Vec2::new(2.0, 0.0);
        lcd_text(painter, at, Align2::LEFT_TOP, "L", pt, LcdTier::Primary, st);
        lcd_text(painter, at + Vec2::new(10.0, 0.0), Align2::LEFT_TOP, "R", pt, LcdTier::Secondary, st);
    }
    line(left, Stroke::new(2.0_f32, tier(LcdTier::Primary)));
}

// ── the panel ───────────────────────────────────────────────────────────────

/// The dials, left to right, and what each says when a hand rests on it.
const DIALS: [(u32, &str, &str); 5] = [
    (P_RATE, "RATE", "how fast the notches travel"),
    (P_DEPTH, "DEPTH", "how far up they go: the reading is where the sweep turns back"),
    (P_FEEDBACK, "FEEDBACK", "how much goes round again: sharper notches, with peaks between them"),
    (P_STEREO, "STEREO", "how far the right side runs behind the left: at the top one is up while the other is down"),
    (P_MIX, "MIX", "how much of the pedal is heard: the top is equal parts, where a notch is deepest"),
];
const STAGE_WORDS: [&str; 4] = ["2", "4", "6", "8"];

/// The row of dials and the row of stages at the size the window opens at,
/// and how much of what a taller window has over that goes to the dials.
const DIALS_H: f32 = 88.0;
const DIALS_SHARE: f32 = 0.30;
const DIALS_MOST: f32 = 132.0;
const STAGES_H: f32 = 22.0;
const GAP: f32 = 6.0;
/// The glass gives way before a control does, and this is as far as it goes.
const GLASS_LEAST: f32 = 40.0;
/// The glass at the size the window opens at.
const GLASS_H: f32 = 120.0;

/// How tall the glass and the dials stand in `h`.
fn heights(h: f32) -> (f32, f32) {
    let rest = h - STAGES_H - 2.0 * GAP;
    let dials = (DIALS_H + DIALS_SHARE * (rest - DIALS_H - GLASS_H).max(0.0)).min(DIALS_MOST);
    ((rest - dials).max(GLASS_LEAST), dials)
}

/// The room for the panel's own part of the window: less the switch and the
/// strip `faces::draw` puts under every face, and a row for any control the
/// engine has grown that has no place here yet.
fn body_height(ui: &egui::Ui, live: &FaceLive) -> f32 {
    let gap = ui.spacing().item_spacing.y;
    let row = face::ROW_H.max(ui.text_style_height(&egui::TextStyle::Body)) + gap;
    let rows = live.face.params.iter().filter(|p| !placed(p.id)).count() as f32 * row;
    let foot = crate::faces::bypass_foot_height(ui) + crate::faces::preset_foot_height(ui) + gap;
    let least = GLASS_LEAST + DIALS_H + STAGES_H + 2.0 * GAP;
    (ui.available_height() - foot - rows).max(least)
}

fn placed(id: u32) -> bool {
    id == P_STAGES || DIALS.iter().any(|(d, ..)| *d == id)
}

/// The whole face above the footer: the glass, the stages, the dials.
pub fn draw_phaser(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    let size = Vec2::new(ui.available_width(), body_height(ui, live));
    let (body, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(body);
    let (glass, dials) = heights(body.height());
    let glass = Rect::from_min_size(body.min, Vec2::new(body.width(), glass));
    paint_glass(&painter, glass, st, live);
    let mut out = None;
    let row = Rect::from_min_size(Pos2::new(body.left(), glass.bottom() + GAP), Vec2::new(body.width(), STAGES_H));
    face::keep(&mut out, stages_row(ui, &painter, st, live, row));
    let row = Rect::from_min_size(Pos2::new(body.left(), row.bottom() + GAP), Vec2::new(body.width(), dials));
    face::keep(&mut out, dial_row(ui, &painter, st, live, row));
    // A control that lands before its place on the panel is still a control.
    let more: Vec<(u32, bool)> =
        live.face.params.iter().filter(|p| !placed(p.id)).map(|p| (p.id, p.steps >= 2)).collect();
    for (id, stepped) in more {
        face::keep(
            &mut out,
            if stepped {
                crate::faces::step_row(ui, st, &live.face, id, None)
            } else {
                crate::faces::row(ui, st, &live.face, id)
            },
        );
    }
    out
}

fn stages_row(ui: &mut egui::Ui, painter: &Painter, st: &FaceStyle, live: &FaceLive, row: Rect) -> Option<FaceAction> {
    let p = live.face.params.iter().find(|p| p.id == P_STAGES)?;
    report(ui, Drawn::Param(P_STAGES), row);
    // The name over the first dial's width, so it lines up with the names
    // under it, and the choice over the rest.
    let name = Rect::from_min_size(row.min, Vec2::new(row.width() / DIALS.len() as f32, row.height()));
    face::fitted_word(
        painter,
        name.center(),
        Align2::CENTER_CENTER,
        name.width() - 4.0,
        "STAGES",
        face::NAME_PT,
        fonts::courier_bold(),
        st.s.faint,
    );
    let at = Rect::from_min_max(Pos2::new(name.right(), row.top()), row.max);
    let id = ui.id().with(("phaser", P_STAGES));
    face::segments(ui, painter, st, id, "stages", at, p.value, p.default, &STAGE_WORDS)
        .map(|v| ask_to_action(P_STAGES, face::SliderAsk::Value(v)))
}

fn dial_row(ui: &mut egui::Ui, painter: &Painter, st: &FaceStyle, live: &FaceLive, row: Rect) -> Option<FaceAction> {
    let w = row.width() / DIALS.len() as f32;
    // One size for the row, by the longest name in it.
    let pt = DIALS.iter().fold(face::NAME_PT, |pt, (_, name, _)| {
        face::fitted_pt(painter, w - 4.0, name, pt, fonts::courier_bold())
    });
    let mut out = None;
    for (k, &(id, name, tip)) in DIALS.iter().enumerate() {
        let Some(p) = live.face.params.iter().find(|p| p.id == id) else { continue };
        let cell = Rect::from_min_size(Pos2::new(row.left() + k as f32 * w, row.top()), Vec2::new(w, row.height()));
        report(ui, Drawn::Param(id), cell);
        let d = face::Dial {
            pt,
            typed: true,
            tip: Some(tip),
            ..face::Dial::new(ui.id().with(("phaser", id)), name, &p.reading, p.value, p.default)
        };
        face::keep(&mut out, face::dial(ui, painter, st, cell, &d).map(|ask| ask_to_action(id, ask)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::fit;

    const FRESH: [f32; 6] = [0.34, 0.45, 0.30, 1.0 / 3.0, 0.0, 1.0];

    /// The face with its dials at `values`, reading what the engine prints.
    fn a_phaser(values: [f32; 6], said: f32) -> FaceLive {
        let mut live = fit::a_worst_case_face(PHASER_PATH, 6, &[P_STAGES], false);
        let hz = |v: f32| face::fmt_hz(v);
        let pct = |v: f32| format!("{:.0}%", v * 100.0);
        for (p, v) in live.face.params.iter_mut().zip(values) {
            p.value = v;
            p.default = FRESH[p.id as usize];
            p.reading = match p.id {
                P_RATE => format!("{:.2} Hz", 0.05 * 160.0f32.powf(v)),
                P_DEPTH => hz(corner_hz(v, 0.5)),
                P_STAGES => STAGE_WORDS[face::step_of(v, 4)].to_owned(),
                _ => pct(v),
            };
        }
        live.gr_db = said;
        live
    }

    fn style(theme: &str, dark: bool) -> FaceStyle {
        let mut set = crate::settings::Settings::default();
        if let Some(t) = crate::theme::factory().into_iter().find(|t| t.name == theme) {
            t.apply(&mut set);
        }
        // The panel's ground is the effects' own, as the window has it.
        let light = set.fx_strip_color.to_color32();
        let ground = match set.dark_role("fx_strip").filter(|_| dark) {
            Some(c) => c.to_color32(),
            None if dark => crate::mixer_panel::shade_face(light, 0.88),
            None => light,
        };
        let p = crate::recorder_panel::palette(&set);
        FaceStyle::new(ground, p.lcd, p.lcd_face)
    }

    /// The lines on the glass, as the places they go through.
    fn lines(live: &mut FaceLive) -> Vec<Vec<Pos2>> {
        let ctx = fit::a_ctx(fonts::FontChoice::default());
        let st = style("", false);
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = draw_phaser(ui, &st, live);
            });
        });
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Path(p) if p.points.len() > 40 => Some(p.points),
                _ => None,
            })
            .collect()
    }

    /// **The comb has a notch for every pair of stages, they travel upwards
    /// together, and with nothing of the pedal in it there is no comb.**
    ///
    /// Undone (a pair of stages too many), it counts one more.
    #[test]
    fn the_comb_has_a_notch_for_every_pair_of_stages() {
        let notches = |comb: Comb, turn: f32| -> Vec<f32> {
            let hz: Vec<f32> = (0..2_000).map(|i| 20.0 * 1_000.0f32.powf(i as f32 / 2_000.0)).collect();
            let db: Vec<f32> = hz.iter().map(|h| comb.db(turn, *h)).collect();
            (1..hz.len() - 1).filter(|&i| db[i] < db[i - 1] && db[i] <= db[i + 1] && db[i] < -12.0).map(|i| hz[i]).collect()
        };
        for stages in 0..4 {
            let comb = Comb { depth: 0.6, feedback: 0.3, stages, mix: 1.0, rate: DRAW_RATE };
            let (low, high) = (notches(comb, 0.0), notches(comb, 0.5));
            assert_eq!([low.len(), high.len()], [stages + 1; 2], "{comb:?}: {low:?}, {high:?}");
            assert!(low.iter().zip(&high).all(|(l, h)| h > l), "{comb:?} did not travel");
            let dry = Comb { mix: 0.0, ..comb };
            assert!((0..100).all(|i| dry.db(0.3, 100.0 * i as f32 + 20.0).abs() < 1.0e-4));
        }
    }

    /// **The picture follows the unit and nothing else**: still while the unit
    /// says nothing new, somewhere else when it does, and no frame of its own
    /// asked for in either case.
    ///
    /// Undone (the sweep taken from the window's clock), the second frame is
    /// another picture.
    #[test]
    fn a_phaser_with_nothing_in_it_is_a_still_picture() {
        let still = lines(&mut a_phaser(FRESH, 0.0));
        assert_eq!(still.len(), 3, "two ends of the sweep and where it is");
        let ctx = fit::a_ctx(fonts::FontChoice::default());
        let st = style("", false);
        for said in [0.0, 1.3] {
            let mut live = a_phaser(FRESH, said);
            let mut seen = Vec::new();
            for frame in 0..6 {
                let input = egui::RawInput { time: Some(f64::from(frame) * 0.5), ..Default::default() };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = draw_phaser(ui, &st, &mut live);
                    });
                });
                let delay = out.viewport_output.values().map(|v| v.repaint_delay).min();
                if frame > 2 {
                    assert_eq!(delay, Some(std::time::Duration::MAX), "{:?}", ctx.repaint_causes());
                    seen.push(format!("{:?}", out.shapes));
                }
            }
            assert!(seen.windows(2).all(|w| w[0] == w[1]), "it moved by itself");
        }
        assert_ne!(lines(&mut a_phaser(FRESH, 1.3))[2], lines(&mut a_phaser(FRESH, 1.45))[2]);
        // The right side has a line when it has a place of its own.
        let wide = [0.34, 0.45, 0.30, 1.0 / 3.0, 1.0, 1.0];
        assert_eq!(lines(&mut a_phaser(wide, 1.3)).len(), 4);
        assert_eq!(sides(1.5, 1.0), (0.5, 0.0));
    }

    /// **The comb is the one of the rate the engine runs at**, which the host
    /// pushes with the face; a face that has not been told draws it at 48 kHz.
    ///
    /// Undone (drawn at 48 kHz whatever it is told), the two are one picture.
    #[test]
    fn the_comb_is_drawn_at_the_engines_own_rate() {
        let up = [0.34, 0.86, 0.94, 2.0 / 3.0, 0.0, 1.0];
        let at = |told: &[f32]| {
            let mut live = a_phaser(up, 1.3);
            live.face.curve_db = told.to_vec();
            (comb_of(&live).rate, lines(&mut live))
        };
        let (told, untold) = (at(&[48_000.0]), at(&[]));
        assert!(told.0 == DRAW_RATE && told == untold && at(&[0.0; 4]) == untold);
        let (rate, drawn) = at(&[96_000.0]);
        assert_eq!(rate, 96_000.0);
        assert!(drawn != told.1, "96 kHz is drawn as 48");
    }

    /// **The face paints inside the room it is given, on every font and at
    /// every size a window can be dragged to**, and its glass is whole at the
    /// size it opens at.
    ///
    /// Undone (no room left for the switch and the presets), it is 44 points
    /// off the bottom.
    #[test]
    fn the_phaser_paints_within_its_bounds() {
        let st = style("", false);
        let about = crate::faces::suite_unit(PHASER_PATH).map(|(_, a)| a).expect("a suite unit");
        for font in fit::FONTS {
            let ctx = fit::a_ctx(font);
            for w in [320.0f32, 400.0, 520.0, 640.0, 900.0] {
                for h in [360.0f32, 440.0, 576.0, 704.0] {
                    let mut live = fit::a_worst_case_face(PHASER_PATH, 6, &[P_STAGES], false);
                    let (right, bottom) = fit::escape(&ctx, Vec2::new(w, h), about, &st.s, &mut |ui| {
                        let _ = crate::faces::draw(ui, &st, &mut live);
                    });
                    let at = format!("{} at {w}x{h}", font.key());
                    assert!(right <= fit::SLACK, "{at}: {right:.1} off the right");
                    assert!(bottom <= fit::SLACK, "{at}: {bottom:.1} off the bottom");
                }
            }
            let live = a_phaser(FRESH, 0.0);
            let mut got = 0.0;
            let _ = fit::escape(&ctx, Vec2::new(400.0, 400.0), about, &st.s, &mut |ui| {
                got = heights(body_height(ui, &live)).0;
            });
            assert!(got >= 84.0, "on {} the glass opens squeezed to {got}", font.key());
        }
    }

    /// **A control the engine grows later still gets a row**, and a click on a
    /// stage asks for that stage.
    ///
    /// Undone (a control with no place left out), the row is not there.
    #[test]
    fn every_control_can_be_reached() {
        let ctx = fit::a_ctx(fonts::FontChoice::default());
        let st = style("", false);
        let mut live = fit::a_worst_case_face(PHASER_PATH, 7, &[P_STAGES], false);
        // One frame, what it asked for, and where the last stage stands.
        let mut frame = |events: Vec<egui::Event>| {
            let (mut ask, mut at) = (None, Pos2::ZERO);
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0));
            let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    at = Pos2::new(390.0, heights(body_height(ui, &live)).0 + GAP + 0.5 * STAGES_H);
                    ask = draw_phaser(ui, &st, &mut live);
                });
            });
            (ask, at)
        };
        let (_, pos) = frame(Vec::new());
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let hand = [vec![egui::Event::PointerMoved(pos)], vec![button(true)], vec![button(false)]];
        let taken: Vec<FaceAction> = hand.into_iter().filter_map(|events| frame(events).0).collect();
        assert_eq!(taken, [FaceAction::Set { id: P_STAGES, value: 1.0 }]);
        // The seventh, by the name only a row prints.
        let name = live.face.params[6].name.clone();
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = draw_phaser(ui, &st, &mut live);
            });
        });
        let rows = out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == name));
        assert_eq!(rows.count(), 1, "the seventh control has no row");
        assert!(!placed(6) && (0..6).all(placed), "a dial has no place, or a stranger has");
    }

    /// **Draw the panel into a folder, so a person can look at it**: three
    /// sizes, light and dark, at rest and in stereo. Not a test of anything.
    ///
    ///     TANGENT_SHOT=<folder> cargo test -p tangent-ui --lib faces_phaser -- --ignored
    ///
    /// `TANGENT_SHOT_THEME=<name>` dresses it in another theme.
    #[test]
    #[ignore = "writes pictures for a person to look at"]
    fn draw_it() {
        let Ok(folder) = std::env::var("TANGENT_SHOT") else { return };
        let folder = std::path::Path::new(&folder);
        std::fs::create_dir_all(folder).expect("a folder to draw in");
        let about = crate::faces::suite_unit(PHASER_PATH).map_or("", |(_, a)| a);
        let wide = [0.22, 0.75, 0.72, 1.0, 1.0, 1.0];
        for (dark, dress) in [(false, "light"), (true, "dark")] {
            let theme = std::env::var("TANGENT_SHOT_THEME").unwrap_or_default();
            let st = style(&theme, dark);
            for (w, h) in [(400.0, 400.0), (520.0, 520.0), (640.0, 640.0)] {
                for (what, values, said) in [("fresh", FRESH, 0.0), ("wide", wide, 1.34)] {
                    let mut live = a_phaser(values, said);
                    live.preset_rows.clear();
                    let ctx = fit::a_ctx(fonts::FontChoice::default());
                    let (pw, ph, rgba) = fit::shoot(&ctx, Vec2::new(w, h), about, &st.s, &mut |ui| {
                        let _ = crate::faces::draw(ui, &st, &mut live);
                    });
                    let name = format!("phaser {what} {w:.0}x{h:.0} {dress} {theme}").trim_end().to_owned() + ".png";
                    fit::write_png(&folder.join(name), &rgba, pw, ph);
                }
            }
        }
    }
}
