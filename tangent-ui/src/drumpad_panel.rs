//! The drumpad: sixteen pads in a popup that floats over whatever is open.
//!
//! A pure painter with a layout and a hit test, like every panel — the app
//! owns the kit document and the gestures; this file owns where things are
//! and what a press means. Modelled on the RS5k manager's rack: pads count
//! up from the BOTTOM-LEFT corner the way every drum machine since the MPC
//! has, a loaded pad wears its sample's name and a ghost of its waveform,
//! an empty pad sits visibly flatter, and the pad that just sounded lights
//! from the AUDIO — the engine's own peak — so a hardware strike shows
//! exactly like a mouse one.
//!
//! Samples arrive by dropping: a file from the outside world
//! (`raw.dropped_files`), or an in-app drag carrying [`DraggedMedia`] — the
//! contract the media manager publishes into `egui::DragAndDrop`. The panel
//! only ever draws the hover; the app does the taking.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use crate::fonts;
use crate::preset_menu::{paint_arrow, ARROW_W};
use crate::recorder::{
    DrumPadParams, DRUM_PADS, DRUM_PAD_BASE, DRUM_PAGE, DRUM_PAGES, DRUM_PAGE_ANCHOR,
};

/// What an in-app drag of a media file carries.
///
/// The drumpad is the first TAKER; the media manager is the first GIVER.
/// The giver calls `egui::DragAndDrop::set_payload(ctx, DraggedMedia(path))`
/// when the drag starts; while a payload of this type is in flight the
/// drumpad highlights the pad under the pointer, and the app takes the
/// payload on release. An OS file drag arrives by the other door and lands
/// on the same code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraggedMedia(pub std::path::PathBuf);

/// One row of the media explorer: a folder to walk into, or an audio file
/// a hand can drag onto a pad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaEntry {
    pub name: String,
    pub dir: bool,
}

/// The top strip's height: title, the MIDI chip, the ×. The MIDI editor's
/// own number — the two popups are siblings and should measure alike.
pub const STRIP_H: f32 = 26.0;
/// The inspector strip along the bottom: the selected pad's knobs.
pub const INSPECTOR_H: f32 = 46.0;
/// The gap between pads, and the grid's inset from the panel edge.
const GAP: f32 = 6.0;
/// The grid's sides. [`DRUM_PADS`] is the count; nothing below bakes in a
/// shape beyond "columns × rows fills it".
const COLS: usize = 4;
const ROWS: usize = DRUM_PAGE / COLS;

/// The first MIDI key of page `k`.
pub fn page_base(page: usize) -> usize {
    DRUM_PAGE_ANCHOR + page.min(DRUM_PAGES - 1) * DRUM_PAGE
}

/// C-1-based note name for a key — the pads' own captions, REAPER's read.
pub fn key_name(key: usize) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", N[key % 12], (key / 12) as i32 - 1)
}
/// Vertical drag distance for a knob's full travel, in points. The RS5k
/// manager's own feel.
pub const KNOB_TRAVEL: f32 = 150.0;
/// How many choke groups the cycle offers. 0 is "none"; A–D are 1..=4.
pub const CHOKE_GROUPS: u8 = 4;

// The popup family's dress. The comment here used to say "the MIDI editor's
// exact pair, because two popups in two palettes would read as two apps" —
// and then the MIDI editor stopped being a pair at all: its face is derived
// from the theme through `roll_face`, and the drumpad kept the frozen browns.
// Two popups in two wardrobes, the exact failure the old comment warned
// about, with the roles reversed. The derivation is now SHARED — `face_of`
// calls the editor's `roll_face` rather than copying it — and the ink is
// measured on the face it lands on, never inherited.
//
// The shipped pair below survives only as the UNDRESSED door's wardrobe:
// `draw` keeps rendering exactly what it always did until the app's call
// sites hand a `Dress` to `draw_dressed`.
// Lifted from 0x18120F: the owner called the old shades "too dark to be
// legibly discerned" — the face, the pads and the explorer all sat within
// a few sRGB steps of each other.
const SHIPPED_FACE: Color32 = Color32::from_rgb(0x24, 0x1C, 0x16);
const SHIPPED_INK: Color32 = Color32::from_rgb(0xFF, 0xF4, 0xE0);
/// The app's one red, for CLEAR and for a pad whose file went missing.
/// Fixed in every theme — a record light you had to learn twice would be
/// worse than a themed one — but pushed off the face at draw time where a
/// pale theme's face would swallow it.
const REC_RED: Color32 = Color32::from_rgb(0xE8, 0x3A, 0x4E);
/// The meter green every meter in the app wears. Fixed, guarded, same deal.
const METER_GREEN: Color32 = Color32::from_rgb(0x3D, 0xC0, 0x5A);
/// Tape amber, the capture cassette's colour — here it badges a choke group.
const AMBER: Color32 = Color32::from_rgb(0xC9, 0x8B, 0x3D);

/// The three theme roles the popup dresses from — the same trio the MIDI
/// editor and the arrangement derive their surfaces from, carried as plain
/// data because `tangent-ui` panels take colour as data and never reach for
/// `Settings` themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dress {
    pub fx_strip: (u8, u8, u8),
    pub meter_bg: (u8, u8, u8),
    pub dark: bool,
}

/// The popup's face for a dress: the MIDI editor's own derivation, CALLED
/// rather than copied, so the two sibling popups can never again disagree
/// about what the theme looks like. `roll_face` already runs the dead-zone
/// guard, so the answer is always a surface one of the two inks can carry.
pub fn face_of(d: Dress) -> Color32 {
    crate::midi_editor::roll_face(
        Color32::from_rgb(d.fx_strip.0, d.fx_strip.1, d.fx_strip.2),
        Color32::from_rgb(d.meter_bg.0, d.meter_bg.1, d.meter_bg.2),
        d.dark,
    )
}

/// The ink the face can carry, measured — a property of the surface, never
/// of the theme that suggested it.
pub fn ink_of(face: Color32) -> Color32 {
    if crate::recorder_panel::wants_light_ink(face) {
        crate::recorder_panel::INK_LIGHT
    } else {
        crate::recorder_panel::INK_DARK
    }
}

/// One pad, as the app knows it.
#[derive(Debug, Clone, Copy)]
pub struct PadView<'a> {
    /// The sample's name — the file stem — or empty for an empty pad.
    pub label: &'a str,
    /// Decoded and in the engine: this pad will sound.
    pub loaded: bool,
    /// The document names a file the host could not read. Drawn in red so a
    /// moved folder is a thing you see, not a pad that went quiet.
    pub missing: bool,
    /// A coarse peak envelope of the sample, 0..=1 per bucket. May be empty.
    pub wave: &'a [f32],
    pub params: DrumPadParams,
}

/// Everything the drumpad draws, pushed in.
pub struct DrumpadView<'a> {
    /// The visible PAGE's sixteen, slot-indexed; the app slices the 128.
    pub pads: [PadView<'a>; DRUM_PAGE],
    /// The loudest recent sample per visible pad, 0..≈1.
    pub peaks: [f32; DRUM_PAGE],
    /// Which page the window shows — the bank band's lit cell.
    pub page: usize,
    /// Which of the 128 keys carry a loaded sample, one bit each. The bank
    /// band lights a page's occupied cells from this, so the strip shows at
    /// a glance where in the whole keyboard the kit's work sits.
    pub loaded_keys: u128,
    /// The selected SLOT on this page (selection follows the page).
    pub selected: usize,
    /// The pad the mouse is holding down, for the pressed look.
    pub down: Option<usize>,
    /// Live MIDI notes in the pads' range mirror onto the pads while lit.
    pub midi_on: bool,
    /// The pad under a file drag — OS or in-app — if one is in flight.
    pub drop_hover: Option<usize>,
    /// The selected pad's three bays, by short name. Empty for empty.
    pub fx: [&'a str; 3],
    /// The media explorer: where it stands, and what it lists.
    pub media_dir: &'a str,
    pub media: &'a [MediaEntry],
    /// The first row shown — the wheel's scroll, clamped by the app.
    pub media_scroll: usize,
    /// The highlighted media row — the click's own selection.
    pub media_sel: Option<usize>,
    /// Whether the OPEN folder is the remembered default — the DEF lamp.
    pub def_lit: bool,
    /// A knob value being TYPED: which knob, and the digits so far.
    pub typing: Option<(Param, &'a str)>,
    /// The WIN chip: `None` where a window of its own is not allowed (the
    /// chip is not there at all, because an inert control is worse than an
    /// absent one), else whether the pads are in their window, which lights
    /// it.
    pub window: Option<bool>,
    /// The kit that is on the pads, by its file's name, or nothing: said
    /// after the panel's own.
    pub kit: &'a str,
    /// Whether there is a kit for the arrows to go to.
    pub kits: bool,
    /// The arrow the hand is on, -1 or 1, and whether it is held down.
    pub kit_hand: Option<(i32, bool)>,
}

/// What a press on the drumpad means.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Close,
    /// The MIDI chip: toggle the live-note mirror.
    Midi,
    /// The DEF chip: remember the CURRENT media folder as the default —
    /// where every fresh open of this window lands, across launches.
    Def,
    /// A pad: strike it, and select it for the inspector. The index is the
    /// visible SLOT on the current page; the app maps it to its key.
    Pad(usize),
    /// A cell of the bank band: show that PAGE. Whole pages only — the
    /// band cannot step by rows.
    Bank(usize),
    /// A knob in the inspector — a horizontal drag target, because the
    /// control draws a horizontal travel line.
    Knob(Param),
    /// The choke chip: cycle the selected pad's group –, A, B, C, D.
    Choke,
    /// One of the selected pad's three bays: empty opens the picker,
    /// loaded opens the plugin's window; right-click clears it.
    PadInsert(usize),
    /// The media explorer: up one directory.
    MediaUp,
    /// A row of the media explorer: a folder walks in; a file is a drag
    /// SOURCE, not a press.
    MediaRow(usize),
    /// Clear the selected pad.
    Clear,
    /// **SAVE**: write this lane's kit out as a `.kit` preset.
    SaveKit,
    /// **LOAD**: put a saved preset on this lane.
    LoadKit,
    /// The title strip's empty run: pick the panel up and move it.
    Strip,
    /// **WIN**: move the open pads between the canvas and a window of their
    /// own. Only while [`DrumpadView::window`] says the chip is there.
    Window,
    /// **The arrows beside LOAD**: the saved kit before (-1) or after (1) the
    /// one on the pads.
    StepKit(i32),
}

/// The inspector's draggable values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Param {
    Gain,
    Pan,
    Tune,
}

impl Param {
    /// `(low, high)` of the value the drag moves.
    pub fn range(self) -> (f32, f32) {
        match self {
            Param::Gain => (0.0, 2.0),
            Param::Pan => (-1.0, 1.0),
            Param::Tune => (-12.0, 12.0),
        }
    }

    /// Where the knob rests when double-clicked back to default.
    pub fn default_value(self) -> f32 {
        match self {
            Param::Gain => 1.0,
            Param::Pan | Param::Tune => 0.0,
        }
    }
}

pub struct Layout {
    pub panel: Rect,
    pub strip: Rect,
    pub close: Rect,
    pub midi: Rect,
    pub def: Rect,
    /// The two kit-preset chips, left of DEF. See [`Hit::SaveKit`].
    pub save_kit: Rect,
    pub load_kit: Rect,
    /// The arrows that step the kits, left of LOAD: the one before and the one
    /// after, touching. See [`Hit::StepKit`].
    pub step_kit: [Rect; 2],
    /// The WIN chip, left of the arrows: the last cell of the row, so its
    /// being there or not moves no other chip. See [`Hit::Window`].
    pub win: Rect,
    pub grid: Rect,
    pub pads: [Rect; DRUM_PAGE],
    /// The bank band's cells, one per page, top page first.
    pub banks: [Rect; DRUM_PAGES],
    pub inspector: Rect,
    pub name: Rect,
    pub knob_gain: Rect,
    pub knob_pan: Rect,
    pub knob_tune: Rect,
    pub choke: Rect,
    pub clear: Rect,
    /// The selected pad's three bays, on the inspector's right end.
    pub fx: [Rect; 3],
    /// The media explorer: the pane, its header label, and the UP chip.
    pub media: Rect,
    pub media_head: Rect,
    pub media_up: Rect,
}

impl Layout {
    pub fn new(rect: Rect) -> Self {
        let nothing = Self {
            panel: Rect::NOTHING,
            strip: Rect::NOTHING,
            close: Rect::NOTHING,
            midi: Rect::NOTHING,
            def: Rect::NOTHING,
            save_kit: Rect::NOTHING,
            load_kit: Rect::NOTHING,
            step_kit: [Rect::NOTHING; 2],
            win: Rect::NOTHING,
            grid: Rect::NOTHING,
            pads: [Rect::NOTHING; DRUM_PAGE],
            banks: [Rect::NOTHING; DRUM_PAGES],
            inspector: Rect::NOTHING,
            name: Rect::NOTHING,
            knob_gain: Rect::NOTHING,
            knob_pan: Rect::NOTHING,
            knob_tune: Rect::NOTHING,
            choke: Rect::NOTHING,
            clear: Rect::NOTHING,
            fx: [Rect::NOTHING; 3],
            media: Rect::NOTHING,
            media_head: Rect::NOTHING,
            media_up: Rect::NOTHING,
        };
        if !rect.is_positive() || rect.width() < 120.0 || rect.height() < 120.0 {
            return nothing;
        }
        let strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), STRIP_H));
        // The tools hang on the strip's right, exactly as the editor's do:
        // × at the very edge, then the MIDI chip walking left.
        let pad = 4.0;
        let side = STRIP_H - pad * 2.0;
        let mut x = strip.right() - pad;
        let mut cell = |w: f32| {
            let r = Rect::from_min_max(
                Pos2::new(x - w, strip.top() + pad),
                Pos2::new(x, strip.bottom() - pad),
            );
            x -= w + pad;
            r
        };
        let close = cell(side);
        let midi = cell(side * 2.2);
        let def = cell(side * 2.2);
        // **The kit chips, walking left from DEF.** A kit is a thing you
        // keep, and until now the only copy of one lived inside whichever
        // project it was built in.
        let save_kit = cell(side * 2.2);
        let load_kit = cell(side * 2.2);
        let pair = cell(ARROW_W * 2.0);
        let step_kit = [
            Rect::from_min_max(pair.min, Pos2::new(pair.center().x, pair.bottom())),
            Rect::from_min_max(Pos2::new(pair.center().x, pair.top()), pair.max),
        ];
        // **The window chip, at the row's end.** A state, like MIDI and DEF,
        // and it would read best beside them; but every cell right of it
        // would then walk left by one, and a panel with the chip absent (no
        // windows in fullscreen or for a screen reader) would stand its
        // chips somewhere else from one frame to the next. Last in the row,
        // it is there or it is not and nothing else moves.
        let win = cell(side * 2.2);

        // **The panel is twice the machine now**: pads and inspector on
        // the LEFT half, the media explorer on the right — browse, then
        // drag a file straight onto a pad.
        let split = rect.left() + rect.width() * 0.52;
        let inspector = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - INSPECTOR_H),
            Pos2::new(split, rect.bottom()),
        );
        // **Each page cell is a SQUARE** — the owner's ruling: the band's
        // width follows from stacking eight squares in the height it has.
        let avail_h = (inspector.top() - GAP) - (strip.bottom() + GAP);
        let side = ((avail_h - GAP * (DRUM_PAGES as f32 - 1.0)) / DRUM_PAGES as f32)
            .clamp(16.0, 46.0);
        let band = Rect::from_min_max(
            Pos2::new(rect.left() + GAP, strip.bottom() + GAP),
            Pos2::new(rect.left() + GAP + side, inspector.top() - GAP),
        );
        let grid = Rect::from_min_max(
            Pos2::new(band.right() + GAP, strip.bottom() + GAP),
            Pos2::new(split - GAP, inspector.top() - GAP),
        );
        let media = Rect::from_min_max(
            Pos2::new(split + GAP * 0.5, strip.bottom() + GAP),
            Pos2::new(rect.right() - GAP, rect.bottom() - GAP),
        );
        // The pane's own geometry, asked of the shared explorer rather
        // than restated: two panels place these rects now.
        let ml = MediaLayout::new(media);
        let (media, media_head, media_up) = (ml.pane, ml.head, ml.up);
        if !grid.is_positive() {
            return nothing;
        }
        // Pad 0 sits BOTTOM-LEFT and rows build upward — the drum machine's
        // own reading order, and the note order: up the grid is up in pitch.
        let cw = (grid.width() - GAP * (COLS as f32 - 1.0)) / COLS as f32;
        let ch = (grid.height() - GAP * (ROWS as f32 - 1.0)) / ROWS as f32;
        let pads = std::array::from_fn(|i| {
            let col = i % COLS;
            let row = i / COLS;
            let x0 = grid.left() + col as f32 * (cw + GAP);
            let y0 = grid.bottom() - ch - row as f32 * (ch + GAP);
            Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(cw, ch))
        });

        // The bank band: DRUM_PAGES cells stacked, HIGHEST page on top —
        // up the band is up in pitch, exactly as up the grid is.
        let bh = band.width();
        let banks = std::array::from_fn(|k| {
            let from_top = (DRUM_PAGES - 1 - k) as f32;
            Rect::from_min_size(
                Pos2::new(band.left(), band.top() + from_top * (bh + GAP)),
                Vec2::splat(bh),
            )
        });

        // The inspector, left to right: the name, three knobs, the choke
        // chip, CLEAR — and the kit fader alone on the right end.
        let ins = inspector.shrink2(Vec2::new(GAP, 5.0));
        // The name is gone from the inspector — the pads say their own
        // names — and the three sliders grew into its room, sized so the
        // whole row still FITS: three knobs, five chips, eight gaps.
        let chip_w_probe = (ins.width() * 0.09).clamp(30.0, 52.0);
        let free = (ins.width() - 5.0 * chip_w_probe - 8.0 * GAP).max(90.0);
        let knob_w = (free / 3.0).clamp(36.0, 78.0);
        let chip_w = (ins.width() * 0.09).clamp(30.0, 52.0);
        let mut right = ins.right();
        let mut rcell = |w: f32| {
            let r = Rect::from_min_max(Pos2::new(right - w, ins.top()), Pos2::new(right, ins.bottom()));
            right -= w + GAP;
            r
        };
        // The three bays where the master stood — the DRUMS channel is the
        // master now.
        let fx2 = rcell(chip_w);
        let fx1 = rcell(chip_w);
        let fx0 = rcell(chip_w);
        let clear = rcell(chip_w);
        let choke = rcell(chip_w);
        let knob_tune = rcell(knob_w);
        let knob_pan = rcell(knob_w);
        let knob_gain = rcell(knob_w);
        let name = Rect::NOTHING;

        Self {
            panel: rect,
            strip,
            close,
            midi,
            def,
            save_kit,
            load_kit,
            step_kit,
            win,
            grid,
            pads,
            banks,
            inspector,
            name,
            knob_gain,
            knob_pan,
            knob_tune,
            choke,
            clear,
            fx: [fx0, fx1, fx2],
            media,
            media_head,
            media_up,
        }
    }

    /// The media rows below the header — however many fit; the app scrolls
    /// the WINDOW, so row 0 here is entry `media_scroll` there.
    ///
    /// Delegated to [`MediaLayout::rows`] the day the sampler grew the same
    /// pane. Kept as a method because this panel's callers and its own test
    /// ask it here, and a rename would be churn with no reader.
    pub fn media_rows(&self) -> Vec<Rect> {
        self.media_pane().rows()
    }

    /// The explorer's own layout, for callers that want its hit test.
    pub fn media_pane(&self) -> MediaLayout {
        MediaLayout { pane: self.media, head: self.media_head, up: self.media_up }
    }

    /// Every knob and the value it shows, for the app's drag handler.
    pub fn knob_of(&self, p: Param) -> Rect {
        match p {
            Param::Gain => self.knob_gain,
            Param::Pan => self.knob_pan,
            Param::Tune => self.knob_tune,
        }
    }
}

/// Where the panel stands: `at` is the strip's remembered top-left from a
/// drag, clamped back onto the screen; `None` centres it over the pane.
pub fn place(screen: Rect, at: Option<Pos2>) -> Rect {
    // Twice the width it was: the left half is the machine, the right the
    // media explorer.
    let w = (screen.width() * 0.8).clamp(600.0, 1160.0).min(screen.width());
    // The grid wants square-ish pads on ITS half: strip + inspector + rows.
    let h = (STRIP_H + INSPECTOR_H + w * 0.52 * 0.82).min(screen.height() * 0.92);
    let mut panel = match at {
        Some(p) => Rect::from_min_size(p, Vec2::new(w, h)),
        None => Rect::from_center_size(screen.center(), Vec2::new(w, h)),
    };
    let dx = (screen.left() - panel.left()).max(0.0) - (panel.right() - screen.right()).max(0.0);
    let dy = (screen.top() - panel.top()).max(0.0) - (panel.bottom() - screen.bottom()).max(0.0);
    panel = panel.translate(Vec2::new(dx, dy));
    panel
}

/// Pad `i`'s note, and its name in the editor's own spelling (60 = C4).
pub fn pad_note(i: usize) -> u8 {
    DRUM_PAD_BASE.saturating_add(i as u8)
}

pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(note % 12)],
        i32::from(note / 12) - 1
    )
}

// ── drawing ────────────────────────────────────────────────────────────────

fn font(size: f32) -> FontId {
    FontId::new(size, fonts::courier_bold())
}

/// Fit-to-width sizing without a galley, the recorder's own arithmetic.
const ADV: f32 = 0.62;
const MIN_TEXT: f32 = 5.0;
fn fit_text(r: Rect, text: &str, nominal: f32) -> f32 {
    let n = text.chars().count().max(1) as f32;
    nominal.min(r.width() / (n * ADV)).max(0.0)
}

fn db_word(linear: f32) -> String {
    if linear <= 0.001 {
        "-inf".to_owned()
    } else {
        format!("{:+.1}", 20.0 * linear.log10())
    }
}

fn pan_word(pan: f32) -> String {
    let p = (pan * 50.0).round() as i32;
    match p.cmp(&0) {
        std::cmp::Ordering::Less => format!("L{}", -p),
        std::cmp::Ordering::Equal => "C".to_owned(),
        std::cmp::Ordering::Greater => format!("R{p}"),
    }
}

fn tune_word(tune: f32) -> String {
    format!("{:+.0}st", tune.round())
}

pub fn choke_word(group: u8) -> &'static str {
    match group {
        1 => "A",
        2 => "B",
        3 => "C",
        4 => "D",
        _ => "-",
    }
}

/// One inspector knob to the desk standard: the VALUE on top, the label
/// on the bottom, and a thin travel line between them showing where in
/// its range the value stands.
fn knob(
    painter: &Painter,
    r: Rect,
    label: &str,
    word: &str,
    frac: f32,
    active: bool,
    ink: Color32,
) {
    if !r.is_positive() {
        return;
    }
    let ink = if active { ink } else { ink.gamma_multiply(0.35) };
    painter.text(
        Pos2::new(r.center().x, r.top() + 1.0),
        Align2::CENTER_TOP,
        word,
        font(fit_text(r, word, (r.height() * 0.36).clamp(8.0, 12.0))),
        ink,
    );
    painter.text(
        Pos2::new(r.center().x, r.bottom() + 1.0),
        Align2::CENTER_BOTTOM,
        label,
        font((r.height() * 0.30).clamp(7.0, 10.0)),
        ink.gamma_multiply(0.6),
    );
    let line_y = r.center().y + 2.0;
    painter.line_segment(
        [Pos2::new(r.left(), line_y), Pos2::new(r.right(), line_y)],
        Stroke::new(1.0_f32, ink.gamma_multiply(0.25)),
    );
    let x = r.left() + r.width() * frac.clamp(0.0, 1.0);
    painter.line_segment(
        [Pos2::new(x, line_y - 3.0), Pos2::new(x, line_y + 2.0)],
        Stroke::new(2.0_f32, ink),
    );
}

/// The chip idiom, the editor's exact one. A lit chip's word is written in
/// the FACE colour — the engraved look — which is why the face rides along:
/// the fill is the chip's own ink at strength, so the face always reads on it.
fn chip(painter: &Painter, r: Rect, word: &str, lit: bool, lit_ink: Color32, face: Color32) {
    if !r.is_positive() {
        return;
    }
    if lit {
        painter.rect_filled(r, 3.0, lit_ink.gamma_multiply(0.85));
    }
    painter.rect_stroke(
        r,
        3.0,
        Stroke::new(1.0_f32, lit_ink.gamma_multiply(if lit { 0.9 } else { 0.4 })),
        egui::StrokeKind::Inside,
    );
    let size = fit_text(r.shrink2(Vec2::new(3.0, 0.0)), word, r.height() * 0.55);
    if size >= MIN_TEXT {
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            word,
            font(size),
            if lit { face } else { lit_ink.gamma_multiply(0.7) },
        );
    }
}

/// **The two arrows that step the kits**, in one outline: the menu's own
/// triangles on this panel's chips. The one under the hand is lit, a held one
/// more, and both go faint when there is no kit to step to.
fn draw_kit_arrows(painter: &Painter, l: &Layout, view: &DrumpadView<'_>, ink: Color32) {
    let [back, on] = l.step_kit;
    if !back.is_positive() || !on.is_positive() {
        return;
    }
    for (r, by, corners) in [
        (back, -1, egui::CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }),
        (on, 1, egui::CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }),
    ] {
        let held = view.kit_hand.filter(|(at, _)| *at == by && view.kits).map(|(_, down)| down);
        if let Some(down) = held {
            painter.rect_filled(r, corners, ink.gamma_multiply(if down { 0.35 } else { 0.18 }));
        }
        paint_arrow(painter, r, by, ink.gamma_multiply(if view.kits { 0.8 } else { 0.3 }));
    }
    let line = Stroke::new(1.0_f32, ink.gamma_multiply(0.4));
    painter.rect_stroke(back.union(on), 3.0, line, egui::StrokeKind::Inside);
    painter.vline(on.left(), back.shrink(1.0).y_range(), line);
}

/// The undressed door: the shipped pair, rendered exactly as it always was.
/// The app's call sites still come through here; moving them onto
/// [`draw_dressed`] with the three roles the MIDI editor's view already
/// carries is the app's half of this work, and lives in `app.rs`.
pub fn draw(painter: &Painter, rect: Rect, view: &DrumpadView<'_>) {
    draw_with(painter, rect, view, SHIPPED_FACE, SHIPPED_INK);
}

/// The popup, dressed by the live theme.
pub fn draw_dressed(painter: &Painter, rect: Rect, view: &DrumpadView<'_>, dress: Dress) {
    let face = face_of(dress);
    draw_with(painter, rect, view, face, ink_of(face));
}

fn draw_with(painter: &Painter, rect: Rect, view: &DrumpadView<'_>, face: Color32, ink: Color32) {
    let l = Layout::new(rect);
    if !l.panel.is_positive() {
        return;
    }
    // Which way the face leans decides every wash below: the fixed lights
    // are pushed off the face until they read, and the veils that recess a
    // region thin out on a pale face where a full black wash is a bruise —
    // the editor's own darker-rows rule.
    let light_ink = crate::recorder_panel::wants_light_ink(face);
    let rec_red = crate::recorder_panel::distinct_surface_at(REC_RED, face, 3.0);
    let green = crate::recorder_panel::distinct_surface_at(METER_GREEN, face, 3.0);
    let amber = crate::recorder_panel::distinct_surface_at(AMBER, face, 3.0);
    let recess = Color32::from_black_alpha(if light_ink { 60 } else { 26 });
    // A popup over whatever is open: its own face, a firm border, and a
    // clip so nothing leaks onto the view below.
    let painter = &painter.with_clip_rect(l.panel.expand(1.0));
    painter.rect_filled(l.panel, 4.0, face);
    painter.rect_stroke(
        l.panel,
        4.0,
        Stroke::new(1.5_f32, ink.gamma_multiply(0.5)),
        egui::StrokeKind::Inside,
    );

    // ── the strip ─────────────────────────────────────────────────────────
    painter.rect_filled(l.strip, 4.0, recess);
    painter.text(
        Pos2::new(l.strip.left() + 8.0, l.strip.center().y),
        Align2::LEFT_CENTER,
        "DRUMPAD",
        font(STRIP_H * 0.45),
        ink,
    );
    chip(painter, l.midi, "MIDI", view.midi_on, ink, face);
    // DEF: the current folder IS the remembered one while lit.
    chip(painter, l.def, "DEF", view.def_lit, amber, face);
    // **The kit pair, never lit**: they are actions, not states. MIDI and DEF
    // light because they say what is true; these two do a thing and are done.
    chip(painter, l.save_kit, "SAVE", false, ink, face);
    chip(painter, l.load_kit, "LOAD", false, ink, face);
    draw_kit_arrows(painter, &l, view, ink);
    // **Which kit is on the pads**, after the panel's own name, in the room
    // the chips leave it. Nothing while they are nobody's kit.
    if !view.kit.is_empty() {
        let f = font(STRIP_H * 0.45);
        let title = painter.layout_no_wrap("DRUMPAD".to_owned(), f.clone(), ink).rect.width();
        let from = l.strip.left() + 8.0 + title + 10.0;
        let to = if view.window.is_some() { l.win.left() } else { l.step_kit[0].left() } - 10.0;
        // Room for a letter and the two dots that say it was cut, or nothing.
        if to - from > 24.0 {
            painter.text(
                Pos2::new(from, l.strip.center().y),
                Align2::LEFT_CENTER,
                cut_text(painter, to - from, view.kit, &f),
                f,
                ink.gamma_multiply(0.7),
            );
        }
    }
    // WIN lights while the pads are in their own window, as MIDI and DEF
    // light for what is true; absent where a window is not allowed.
    if let Some(lit) = view.window {
        chip(painter, l.win, "WIN", lit, ink, face);
    }
    if l.close.is_positive() {
        let c = l.close.center();
        let a = l.close.width() * 0.28;
        for s in [-1.0f32, 1.0] {
            painter.line_segment(
                [Pos2::new(c.x - a, c.y - a * s), Pos2::new(c.x + a, c.y + a * s)],
                Stroke::new(1.5_f32, ink.gamma_multiply(0.7)),
            );
        }
    }

    // ── the bank band: one mini-grid per PAGE, the shown one outlined ────
    for (k, cell) in l.banks.iter().copied().enumerate() {
        if !cell.is_positive() {
            continue;
        }
        let inner = cell.shrink(2.0);
        // Sixteen dots, the page in miniature.
        let dw = inner.width() / 4.0;
        let dh = inner.height() / 4.0;
        for d in 0..16usize {
            let (dc, dr) = (d % 4, d / 4);
            let dot = Rect::from_min_size(
                Pos2::new(
                    inner.left() + dc as f32 * dw,
                    inner.bottom() - (dr as f32 + 1.0) * dh,
                ),
                Vec2::new((dw - 1.0).max(1.0), (dh - 1.0).max(1.0)),
            );
            let key = page_base(k) + d;
            // An OCCUPIED pad reads bright; an empty one stays dim; past the
            // keyboard's last key, dimmer still. This is the strip's whole
            // job — showing which 4×4 group holds the kit's loaded pads.
            let occupied = key < DRUM_PADS && view.loaded_keys & (1u128 << key) != 0;
            // The dots are MARKS, so they are drawn in the ink and flip with
            // it — a white dot on a pale face is a dot nobody sees.
            let alpha = if key >= DRUM_PADS {
                0.03
            } else if occupied {
                0.59
            } else {
                0.10
            };
            painter.rect_filled(dot, 1.0, ink.gamma_multiply(alpha));
        }
        if view.page == k {
            painter.rect_stroke(
                cell,
                2.0,
                Stroke::new(1.5_f32, green),
                egui::StrokeKind::Inside,
            );
        }
    }

    // ── the pads ──────────────────────────────────────────────────────────
    let base = page_base(view.page);
    for (i, r) in l.pads.iter().copied().enumerate() {
        if !r.is_positive() {
            continue;
        }
        // Past the keyboard's last key: a dead cell, the last page's
        // neatness padding. Drawn, not skipped — a hole in the grid reads
        // as a bug.
        if base + i >= DRUM_PADS {
            painter.rect_filled(r, 3.0, ink.gamma_multiply(0.03));
            continue;
        }
        let pad = &view.pads[i];
        let down = view.down == Some(i);
        let peak = view.peaks[i].clamp(0.0, 1.0);

        // A loaded pad is a solid key; an empty one is an outline you can
        // see through — the RS5k rack's own honesty about where work is.
        // On the dark faces that is a firm recess against a faint white
        // lift; on a pale face white is invisible and a full black wash is
        // a bruise, so both marks go the SAME way — down — and are told
        // apart by weight, the way ink on paper is.
        if pad.loaded || pad.missing {
            painter.rect_filled(
                r,
                3.0,
                Color32::from_black_alpha(if light_ink { 70 } else { 30 }),
            );
        } else if light_ink {
            painter.rect_filled(r, 3.0, Color32::from_white_alpha(14));
        } else {
            painter.rect_filled(r, 3.0, Color32::from_black_alpha(10));
        }

        // The pad's NOTE NAME, top-left and faint — the reference image's
        // own captions: with eight pages the name is what says where in
        // the keyboard the hand is.
        if r.width() > 30.0 {
            painter.text(
                Pos2::new(r.left() + 4.0, r.top() + 3.0),
                Align2::LEFT_TOP,
                key_name(base + i),
                font((r.height() * 0.16).clamp(7.0, 10.0)),
                ink.gamma_multiply(0.45),
            );
        }

        // The waveform ghost, faint, across the pad's middle.
        if pad.loaded && !pad.wave.is_empty() && r.width() > 24.0 {
            let mid = r.center().y;
            let half = r.height() * 0.28;
            let n = pad.wave.len();
            let step = r.width() / n as f32;
            for (b, v) in pad.wave.iter().enumerate() {
                let x = r.left() + (b as f32 + 0.5) * step;
                let a = (v.clamp(0.0, 1.0)) * half;
                painter.line_segment(
                    [Pos2::new(x, mid - a), Pos2::new(x, mid + a)],
                    Stroke::new(step.max(1.0), ink.gamma_multiply(0.13)),
                );
            }
        }

        // The strike, from the audio: the engine's peak lights the pad.
        // It goes the way the ink goes — on paper a flash of white is
        // nothing, and the mark that reads is the one that darkens.
        let light = if down { 0.16 } else { 0.0 } + peak * 0.30;
        if light > 0.0 {
            let a = (light * 255.0) as u8;
            painter.rect_filled(
                r,
                3.0,
                if light_ink {
                    Color32::from_white_alpha(a)
                } else {
                    Color32::from_black_alpha(a)
                },
            );
        }

        // A file drag standing over this pad.
        if view.drop_hover == Some(i) {
            painter.rect_filled(
                r,
                3.0,
                if light_ink {
                    Color32::from_white_alpha(24)
                } else {
                    Color32::from_black_alpha(18)
                },
            );
            painter.rect_stroke(r, 3.0, Stroke::new(2.0_f32, ink), egui::StrokeKind::Inside);
        } else if view.selected == i {
            painter.rect_stroke(
                r,
                3.0,
                Stroke::new(1.5_f32, ink.gamma_multiply(0.9)),
                egui::StrokeKind::Inside,
            );
        } else {
            painter.rect_stroke(
                r,
                3.0,
                Stroke::new(1.0_f32, Color32::from_black_alpha(140)),
                egui::StrokeKind::Inside,
            );
        }

        // The choke badge, top-right, amber — the RS5k LED, as a letter.
        if pad.params.choke != 0 && r.height() > 30.0 {
            painter.text(
                Pos2::new(r.right() - 4.0, r.top() + 3.0),
                Align2::RIGHT_TOP,
                choke_word(pad.params.choke),
                font((r.height() * 0.16).clamp(7.0, 10.0)),
                amber,
            );
        }

        // The sample's name — or the pad's emptiness, said quietly.
        let label_r = r.shrink2(Vec2::new(4.0, r.height() * 0.30));
        if pad.missing {
            let size = fit_text(label_r, pad.label, (r.height() * 0.22).clamp(8.0, 13.0));
            if size >= MIN_TEXT {
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    pad.label,
                    font(size),
                    rec_red,
                );
            }
        } else if pad.loaded {
            let size = fit_text(label_r, pad.label, (r.height() * 0.22).clamp(8.0, 13.0));
            if size >= MIN_TEXT {
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    pad.label,
                    font(size),
                    ink.gamma_multiply(0.85),
                );
            }
        }

        // The little meter, right edge, growing upward — RS5k's, at 3 px.
        if peak > 0.0 && r.height() > 24.0 {
            let h = (r.height() - 8.0) * peak;
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(r.right() - 5.0, r.bottom() - 4.0 - h),
                    Pos2::new(r.right() - 2.0, r.bottom() - 4.0),
                ),
                0.0,
                green.gamma_multiply(0.85),
            );
        }
    }

    // ── the inspector ─────────────────────────────────────────────────────
    painter.line_segment(
        [
            Pos2::new(l.panel.left() + GAP, l.inspector.top()),
            Pos2::new(l.panel.right() - GAP, l.inspector.top()),
        ],
        Stroke::new(1.0_f32, ink.gamma_multiply(0.2)),
    );
    let sel = &view.pads[view.selected.min(DRUM_PAGE - 1)];
    let has = sel.loaded || sel.missing;
    let frac = |v: f32, p: Param| {
        let (lo, hi) = p.range();
        ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
    };
    // A knob being TYPED shows the digits with a caret in its readout —
    // single click to type, Enter lands it, the slider language everywhere.
    let word_for = |p: Param, own: String| -> String {
        match view.typing {
            Some((tp, digits)) if tp == p => format!("{digits}_"),
            _ => own,
        }
    };
    knob(
        painter,
        l.knob_gain,
        "GAIN",
        &word_for(Param::Gain, db_word(sel.params.gain)),
        frac(sel.params.gain, Param::Gain),
        has,
        ink,
    );
    knob(
        painter,
        l.knob_pan,
        "PAN",
        &word_for(Param::Pan, pan_word(sel.params.pan)),
        frac(sel.params.pan, Param::Pan),
        has,
        ink,
    );
    knob(
        painter,
        l.knob_tune,
        "TUNE",
        &word_for(Param::Tune, tune_word(sel.params.tune)),
        frac(sel.params.tune, Param::Tune),
        has,
        ink,
    );
    chip(
        painter,
        l.choke,
        &format!("CHK {}", choke_word(sel.params.choke)),
        has && sel.params.choke != 0,
        if has { amber } else { amber.gamma_multiply(0.4) },
        face,
    );
    chip(
        painter,
        l.clear,
        "CLEAR",
        false,
        if has { rec_red } else { rec_red.gamma_multiply(0.4) },
        face,
    );
    // The selected pad's three bays — the master left for the DRUMS
    // channel on the desk, which is where bus-wide effects live now.
    for (i, r) in l.fx.iter().enumerate() {
        if !r.is_positive() {
            continue;
        }
        let word = view.fx[i];
        let filled = !word.is_empty();
        chip(
            painter,
            *r,
            if filled { word } else { "+" },
            false,
            if filled { amber } else { ink.gamma_multiply(0.35) },
            face,
        );
    }

    // ── the media explorer ───────────────────────────────────────────────
    // The pane itself is [`draw_media_pane`], shared with the sampler's
    // face; what stays here is the two inks this face wants it drawn in.
    draw_media_pane(
        painter,
        &l.media_pane(),
        &MediaPane {
            dir: view.media_dir,
            entries: view.media,
            scroll: view.media_scroll,
            sel: view.media_sel,
        },
        ink,
        face,
        green,
        light_ink,
    );
}

/// `text`, cut with an ellipsis to fit `width`.
///
/// Shared out of the panel rather than copied: the amp's pedal chips and the
/// IR browser's rows have the same problem this solves, and a second copy of
/// "measure, then walk back a character" is a second thing to get wrong.
pub(crate) fn cut_text(painter: &Painter, width: f32, text: &str, f: &FontId) -> String {
    let measure = |t: &str| {
        painter
            .layout_no_wrap(t.to_owned(), f.clone(), Color32::WHITE)
            .rect
            .width()
    };
    if measure(text) <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if measure(&format!("{out}\u{2026}")) > width {
            out.pop();
            break;
        }
    }
    format!("{out}\u{2026}")
}

/// What a press at `pos` means. Chips beat pads, pads beat the strip, and
/// the strip's empty run answers [`Hit::Strip`] so the panel can be moved.
pub fn hit_test(rect: Rect, view: &DrumpadView<'_>, pos: Pos2) -> Option<Hit> {
    let l = Layout::new(rect);
    if !l.panel.is_positive() || !l.panel.contains(pos) {
        return None;
    }
    for (r, hit) in [
        (l.close, Hit::Close),
        (l.midi, Hit::Midi),
        (l.def, Hit::Def),
        (l.save_kit, Hit::SaveKit),
        (l.load_kit, Hit::LoadKit),
        (l.step_kit[0], Hit::StepKit(-1)),
        (l.step_kit[1], Hit::StepKit(1)),
    ] {
        if r.is_positive() && r.contains(pos) {
            return Some(hit);
        }
    }
    // Only while the chip is there: where it is not, its cell is the
    // strip's empty run, and a press there moves the panel as it always did.
    if view.window.is_some() && l.win.is_positive() && l.win.contains(pos) {
        return Some(Hit::Window);
    }
    if l.strip.contains(pos) {
        return Some(Hit::Strip);
    }
    for (i, r) in l.pads.iter().enumerate() {
        if r.is_positive() && r.contains(pos) {
            return Some(Hit::Pad(i));
        }
    }
    for (k, r) in l.banks.iter().enumerate() {
        if r.is_positive() && r.contains(pos) {
            return Some(Hit::Bank(k));
        }
    }
    let sel = &view.pads[view.selected.min(DRUM_PAGE - 1)];
    let has = sel.loaded || sel.missing;
    for (r, hit, want) in [
        (l.knob_gain, Hit::Knob(Param::Gain), has),
        (l.knob_pan, Hit::Knob(Param::Pan), has),
        (l.knob_tune, Hit::Knob(Param::Tune), has),
        (l.choke, Hit::Choke, has),
        (l.clear, Hit::Clear, has),
        (l.fx[0], Hit::PadInsert(0), has),
        (l.fx[1], Hit::PadInsert(1), has),
        (l.fx[2], Hit::PadInsert(2), has),
        (l.media_up, Hit::MediaUp, true),
    ] {
        if want && r.is_positive() && r.contains(pos) {
            return Some(hit);
        }
    }
    // The rows, through the shared explorer's own hit test — the UP chip
    // above is still in this panel's priority array, because it competes
    // with the inspector's chips and the shared one cannot know that.
    match l.media_pane().hit(
        &MediaPane {
            dir: view.media_dir,
            entries: view.media,
            scroll: view.media_scroll,
            sel: view.media_sel,
        },
        pos,
    ) {
        Some(MediaHit::Row(i)) => Some(Hit::MediaRow(i)),
        Some(MediaHit::Up) => Some(Hit::MediaUp),
        None => None,
    }
}

/// **Every control of the panel that is there now**, where it is and what a
/// press on it means. Not the title strip's empty run, which is no control:
/// it is what the panel is carried by.
pub fn targets(rect: Rect, view: &DrumpadView<'_>) -> Vec<(Rect, Hit)> {
    let l = Layout::new(rect);
    let sel = &view.pads[view.selected.min(DRUM_PAGE - 1)];
    let has = sel.loaded || sel.missing;
    let mut out = vec![
        (l.close, Hit::Close),
        (l.midi, Hit::Midi),
        (l.def, Hit::Def),
        (l.save_kit, Hit::SaveKit),
        (l.load_kit, Hit::LoadKit),
    ];
    if view.window.is_some() {
        out.push((l.win, Hit::Window));
    }
    out.extend(l.pads.iter().enumerate().map(|(i, r)| (*r, Hit::Pad(i))));
    out.extend(l.banks.iter().enumerate().map(|(k, r)| (*r, Hit::Bank(k))));
    // The inspector works on a sample, and an empty pad has none.
    if has {
        out.extend([Param::Gain, Param::Pan, Param::Tune].map(|p| (l.knob_of(p), Hit::Knob(p))));
        out.extend([(l.choke, Hit::Choke), (l.clear, Hit::Clear)]);
        out.extend(l.fx.iter().enumerate().map(|(i, r)| (*r, Hit::PadInsert(i))));
    }
    out.push((l.media_up, Hit::MediaUp));
    // A row past the end of the listing is not a row (`MediaLayout::hit`).
    let entries = view.media_scroll..view.media.len();
    out.extend(l.media_rows().into_iter().zip(entries).map(|(r, i)| (r, Hit::MediaRow(i))));
    out.retain(|(r, _)| r.is_positive());
    out
}

/// The pad under `pos`, for drop targeting — pads only, nothing else.
pub fn pad_at(rect: Rect, pos: Pos2) -> Option<usize> {
    let l = Layout::new(rect);
    if !l.panel.is_positive() {
        return None;
    }
    l.pads
        .iter()
        .position(|r| r.is_positive() && r.contains(pos))
}

// ── the media explorer, shared ──────────────────────────────────────────────
//
// **Lifted out of this panel rather than copied into the next one.**
//
// The IR browser is what happens otherwise. `faces::IrEntry` is
// [`MediaEntry`] with a field added, `faces::IrLayout::browse_rows` is
// `Layout::media_rows`' arithmetic retyped, and `App::refresh_ir_browser` is
// `App::refresh_media`'s scan loop with a generation counter bolted on —
// three copies of one explorer, each with its own bugs to find. When the
// sampler grew an explorer too, the fourth copy was the moment to stop, so
// the pane's geometry, its hit test, its drawing and its file filter moved
// here and the drumpad now reads them like any other caller.

/// The extensions the explorer will list, lowercased.
///
/// It lived as a `const AUDIO` inside `App::refresh_media`, which is to say
/// it lived where nothing else could ask it. The sampler and the drumpad
/// take the same files — anything the decoder can open — and a second list
/// would be a panel that offers a file its sibling hides.
pub const MEDIA_EXTS: [&str; 11] = [
    "wav", "aiff", "aif", "mp3", "m4a", "aac", "flac", "ogg", "opus", "caf", "wma",
];

/// Whether a NAME reads as audio this build can decode. Name only: the
/// explorer's filter is string work, and string work stays on this side of
/// the firewall — see `faces::is_ir_file`, the same bargain.
pub fn is_audio_file(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| MEDIA_EXTS.contains(&x.to_ascii_lowercase().as_str()))
}

/// What a press in the explorer means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaHit {
    /// The `..` chip: out one folder.
    Up,
    /// A row, by its index in the LISTING — never the screen row. The
    /// drumpad's `Hit::MediaRow` has carried the absolute index since it
    /// was written, and a menu or a drag that remembered a screen row
    /// would name whichever file had scrolled into it.
    Row(usize),
}

/// Where the explorer's parts are, from the box it was given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaLayout {
    pub pane: Rect,
    pub head: Rect,
    pub up: Rect,
}

impl MediaLayout {
    pub fn new(pane: Rect) -> Self {
        if !pane.is_positive() {
            return Self { pane: Rect::NOTHING, head: Rect::NOTHING, up: Rect::NOTHING };
        }
        let head = Rect::from_min_size(
            pane.min,
            Vec2::new(pane.width(), 20.0_f32.min(pane.height())),
        );
        let up = Rect::from_min_size(head.min, Vec2::new(24.0, head.height()));
        Self { pane, head, up }
    }

    /// The rows below the header — however many fit; the caller scrolls the
    /// WINDOW, so row 0 here is entry `scroll` there.
    pub fn rows(&self) -> Vec<Rect> {
        if !self.pane.is_positive() {
            return Vec::new();
        }
        let top = self.head.bottom() + 2.0;
        // A fifth taller than the first cut — the owner squinted at 17.
        let h = MEDIA_ROW_H;
        let n = (((self.pane.bottom() - top) / (h + 1.0)).floor() as usize).min(64);
        (0..n)
            .map(|i| {
                Rect::from_min_size(
                    Pos2::new(self.pane.left(), top + i as f32 * (h + 1.0)),
                    Vec2::new(self.pane.width(), h),
                )
            })
            .collect()
    }

    /// What a press at `pos` means, or nothing. A row past the end of the
    /// listing is not a row: an empty pane full of drawn stripes would
    /// otherwise answer for files that are not there.
    pub fn hit(&self, view: &MediaPane<'_>, pos: Pos2) -> Option<MediaHit> {
        if !self.pane.is_positive() || !self.pane.contains(pos) {
            return None;
        }
        if self.up.is_positive() && self.up.contains(pos) {
            return Some(MediaHit::Up);
        }
        for (row, r) in self.rows().iter().enumerate() {
            if r.is_positive() && r.contains(pos) && view.entries.get(view.scroll + row).is_some() {
                return Some(MediaHit::Row(view.scroll + row));
            }
        }
        None
    }
}

/// A row's height. Named because two panels now place rows against it.
pub const MEDIA_ROW_H: f32 = 20.0;

/// **The ground a media row's word actually lands on.**
///
/// Two black veils deep: the pane's recess, and then the stripe every other
/// row wears. A caller that measures its ink against the PANEL is measuring
/// against a surface no word in this pane is printed on — which is how the
/// sampler's browser shipped its first light-theme rendering at 3.6:1 with
/// a test that said 4.5. Ink is a property of the surface it lands on, and
/// this is that surface, spelled once so both panels ask the same question.
pub fn media_row_ground(face: Color32, light_ink: bool) -> Color32 {
    let veil = |c: Color32, a: u8| {
        let k = 1.0 - f32::from(a) / 255.0;
        Color32::from_rgb(
            (f32::from(c.r()) * k) as u8,
            (f32::from(c.g()) * k) as u8,
            (f32::from(c.b()) * k) as u8,
        )
    };
    veil(veil(face, if light_ink { 60 } else { 26 }), if light_ink { 40 } else { 16 })
}

/// What the explorer draws: where it stands, what it lists, where the
/// listing is scrolled to, and which row is lit.
#[derive(Debug, Clone, Copy)]
pub struct MediaPane<'a> {
    pub dir: &'a str,
    pub entries: &'a [MediaEntry],
    pub scroll: usize,
    pub sel: Option<usize>,
}

/// The explorer, painted.
///
/// **Every ink is a parameter and none is themed here**, because this pane
/// is drawn on two different grounds: the drumpad's own dressed face and
/// the sampler face's panel. Ink is a property of the SURFACE it lands on,
/// and this function cannot know which surface that is — so its caller,
/// which does, hands the four it uses. `light_ink` is that same fact said
/// once for the two washes that depend on it: a full black recess on a pale
/// face is a bruise, the editor's own darker-rows rule.
///
/// **The two ROW inks are used as handed, not dimmed.** They used to be
/// multiplied by 0.85 and 0.9 here, which is this function quietly
/// overriding a decision its caller made with the ground in front of it —
/// and it hid the fault from every sweep that recognises inks by identity,
/// because the ink that landed equalled nothing the caller had computed.
/// The sampler's first light-theme rendering is what it looked like: an
/// LCD amber, chosen against dark glass, printed on a pale recess at about
/// one and a half to one. The header and the chip keep their dimming
/// because those are the pane's own furniture rather than its content.
#[allow(clippy::too_many_arguments)]
pub fn draw_media_pane(
    painter: &Painter,
    l: &MediaLayout,
    view: &MediaPane<'_>,
    ink: Color32,
    face: Color32,
    file_ink: Color32,
    light_ink: bool,
) {
    if !l.pane.is_positive() {
        return;
    }
    painter.rect_filled(l.pane, 2.0, Color32::from_black_alpha(if light_ink { 60 } else { 26 }));
    // The header: UP, then where we stand.
    if l.up.is_positive() {
        chip(painter, l.up, "..", false, ink.gamma_multiply(0.6), face);
    }
    let label = Rect::from_min_max(Pos2::new(l.up.right() + 4.0, l.head.top()), l.head.max);
    if label.is_positive() {
        painter.text(
            Pos2::new(label.left(), label.center().y),
            Align2::LEFT_CENTER,
            cut_text(painter, label.width(), view.dir, &font(10.5)),
            font(10.5),
            ink.gamma_multiply(0.55),
        );
    }
    let rows = l.rows();
    for (row, r) in rows.iter().enumerate() {
        let Some(e) = view.entries.get(view.scroll + row) else {
            break;
        };
        painter.rect_filled(
            *r,
            1.5,
            if view.sel == Some(view.scroll + row) {
                // The clicked file: lit, so the audition has a face. A
                // dark olive, and it stays dark on purpose — over the
                // dark faces it lifts, over a pale one it is a plate.
                Color32::from_rgba_premultiplied(0x3D, 0x50, 0x2A, 120)
            } else if row % 2 == 0 {
                Color32::from_black_alpha(if light_ink { 40 } else { 16 })
            } else {
                Color32::TRANSPARENT
            },
        );
        let word = if e.dir {
            format!("\u{25B8} {}", e.name)
        } else {
            e.name.clone()
        };
        painter.text(
            Pos2::new(r.left() + 5.0, r.center().y),
            Align2::LEFT_CENTER,
            cut_text(painter, r.width() - 10.0, &word, &font(11.0)),
            font(11.0),
            if e.dir { ink } else { file_ink },
        );
    }
    // More below? A quiet count, so a long folder says so.
    if view.entries.len() > view.scroll + rows.len() {
        painter.text(
            Pos2::new(l.pane.right() - 4.0, l.pane.bottom() - 3.0),
            Align2::RIGHT_BOTTOM,
            format!("+{}", view.entries.len() - view.scroll - rows.len()),
            font(8.0),
            ink.gamma_multiply(0.4),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>() -> DrumpadView<'a> {
        let empty = PadView {
            label: "",
            loaded: false,
            missing: false,
            wave: &[],
            params: DrumPadParams::default(),
        };
        let mut pads = [empty; DRUM_PAGE];
        pads[0] = PadView {
            label: "Kick",
            loaded: true,
            missing: false,
            wave: &[],
            params: DrumPadParams::default(),
        };
        DrumpadView {
            media_sel: None,
            def_lit: false,
            typing: None,
            pads,
            peaks: [0.0; DRUM_PAGE],
            page: 2,
            loaded_keys: 0,
            selected: 0,
            down: None,
            midi_on: true,
            drop_hover: None,
            fx: ["Pro-R 2", "", ""],
            media_dir: "/Users/x/Samples",
            media: MEDIA.get_or_init(|| {
                vec![
                    MediaEntry { name: "Kicks".to_owned(), dir: true },
                    MediaEntry { name: "kick 01.wav".to_owned(), dir: false },
                    MediaEntry { name: "snare tight.wav".to_owned(), dir: false },
                ]
            }),
            media_scroll: 0,
            window: Some(false),
            kit: "",
            kits: true,
            kit_hand: None,
        }
    }

    static MEDIA: std::sync::OnceLock<Vec<MediaEntry>> = std::sync::OnceLock::new();

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(880.0, 460.0))
    }

    /// Pad 0 stands bottom-left and pad 15 top-right — the MPC's reading
    /// order — and the sixteen neither overlap nor leave the grid.
    #[test]
    fn the_pads_stand_like_a_drum_machine() {
        let l = Layout::new(rect());
        assert!(l.panel.is_positive());
        let first = l.pads[0];
        let last = l.pads[DRUM_PAGE - 1];
        assert!(first.left() < last.left(), "pad 0 is not left of pad 15");
        assert!(first.top() > last.top(), "pad 0 is not below pad 15");
        for (i, a) in l.pads.iter().enumerate() {
            assert!(a.is_positive());
            assert!(l.grid.contains_rect(a.shrink(0.5)), "pad {i} leaks the grid");
            for (j, b) in l.pads.iter().enumerate().skip(i + 1) {
                assert!(
                    a.intersect(*b).area() < 1.0e-3,
                    "pads {i} and {j} overlap"
                );
            }
        }
    }

    /// Every pad answers a press at its centre, the chips answer theirs,
    /// the strip's empty run says "move me", and outside is nobody's.
    #[test]
    fn hits_land_where_they_look() {
        let v = view();
        let l = Layout::new(rect());
        for i in 0..DRUM_PAGE {
            assert_eq!(hit_test(rect(), &v, l.pads[i].center()), Some(Hit::Pad(i)));
            assert_eq!(pad_at(rect(), l.pads[i].center()), Some(i));
        }
        // The bank band answers with whole PAGES.
        for k in 0..DRUM_PAGES {
            assert_eq!(hit_test(rect(), &v, l.banks[k].center()), Some(Hit::Bank(k)));
        }
        assert_eq!(hit_test(rect(), &v, l.close.center()), Some(Hit::Close));
        assert_eq!(hit_test(rect(), &v, l.midi.center()), Some(Hit::Midi));
        assert_eq!(
            hit_test(rect(), &v, Pos2::new(l.strip.left() + 40.0, l.strip.center().y)),
            Some(Hit::Strip)
        );
        assert_eq!(
            hit_test(rect(), &v, l.knob_gain.center()),
            Some(Hit::Knob(Param::Gain))
        );
        // The selected pad's bays answer, and the explorer's rows do too:
        // a folder to walk into, a file to drag.
        assert_eq!(hit_test(rect(), &v, l.fx[0].center()), Some(Hit::PadInsert(0)));
        assert_eq!(hit_test(rect(), &v, l.media_up.center()), Some(Hit::MediaUp));
        let rows = l.media_rows();
        assert!(rows.len() >= 3, "the explorer holds too few rows");
        assert_eq!(hit_test(rect(), &v, rows[0].center()), Some(Hit::MediaRow(0)));
        assert_eq!(hit_test(rect(), &v, rows[1].center()), Some(Hit::MediaRow(1)));
        assert_eq!(
            hit_test(rect(), &v, rows[rows.len() - 1].center()),
            None,
            "a row past the listing answered"
        );
        assert_eq!(hit_test(rect(), &v, Pos2::new(2.0, 2.0)), None);
    }

    /// With nothing on the selected pad the per-pad controls stand down —
    /// but the kit fader still answers.
    #[test]
    fn an_empty_selection_disarms_the_pad_knobs() {
        let mut v = view();
        v.selected = 5;
        let l = Layout::new(rect());
        assert_eq!(hit_test(rect(), &v, l.knob_gain.center()), None);
        assert_eq!(hit_test(rect(), &v, l.clear.center()), None);
        assert_eq!(hit_test(rect(), &v, l.fx[0].center()), None);
    }

    /// The pads speak the drum map: 36 is C2 and the grid counts up from it.
    #[test]
    fn the_notes_read_like_the_drum_map() {
        // Pad n IS note n now; the classic sixteen live on PAGE 2, whose
        // base is the old kit's C2 home.
        assert_eq!(pad_note(0), 0);
        assert_eq!(page_base(2), 36);
        assert_eq!(note_name(36), "C2");
        assert_eq!(note_name(37), "C#2");
        assert_eq!(key_name(36), "C2");
        assert_eq!(pad_note(DRUM_PADS - 1), 127);
        assert_eq!(note_name(60), "C4");
        // The last page pads out past the keyboard, by design.
        assert!(page_base(DRUM_PAGES - 1) + DRUM_PAGE > DRUM_PADS);
    }

    /// Degenerate rects neither panic nor answer presses.
    #[test]
    fn it_survives_small_rects() {
        let v = view();
        for size in [Vec2::ZERO, Vec2::new(60.0, 30.0), Vec2::new(4000.0, 2000.0)] {
            let r = Rect::from_min_size(Pos2::new(3.0, 5.0), size);
            let _ = Layout::new(r);
            let _ = hit_test(r, &v, r.center());
            let _ = pad_at(r, r.center());
        }
    }

    /// **The popup dresses from every theme and stays readable, both modes.**
    ///
    /// The face comes through the editor's `roll_face` — dead-zone guarded —
    /// so the measured ink must clear 4.5:1 on it everywhere; the fixed
    /// lights (record red, meter green, choke amber) go through the distinct
    /// guard and must clear the 3:1 mark floor on whatever face the theme
    /// produced. The undressed door is pinned too: the shipped pair must
    /// keep rendering until the app's call sites hand a dress over.
    #[test]
    fn the_popup_wears_every_theme_legibly() {
        let mut bad: Vec<String> = Vec::new();
        for theme in crate::theme::factory() {
            for dark in [false, true] {
                let mut set = crate::settings::Settings::default();
                theme.apply(&mut set);
                let dress = Dress {
                    fx_strip: (
                        set.fx_strip_color.r,
                        set.fx_strip_color.g,
                        set.fx_strip_color.b,
                    ),
                    meter_bg: (
                        set.meter_bg_color.r,
                        set.meter_bg_color.g,
                        set.meter_bg_color.b,
                    ),
                    dark,
                };
                let face = face_of(dress);
                let ink = ink_of(face);
                let mode = if dark { "dark" } else { "light" };
                let ratio = crate::recorder_panel::contrast_ratio(ink, face);
                if ratio < 4.5 {
                    bad.push(format!("{} {mode}: ink {ratio:.2}:1", theme.name));
                }
                for (what, c) in [("red", REC_RED), ("green", METER_GREEN), ("amber", AMBER)] {
                    let lit = crate::recorder_panel::distinct_surface_at(c, face, 3.0);
                    let r = crate::recorder_panel::contrast_ratio(lit, face);
                    if r < 3.0 {
                        bad.push(format!("{} {mode}: {what} {r:.2}:1", theme.name));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "the popup goes blind:\n  {}", bad.join("\n  "));
        // The undressed pair still holds itself: the door the app uses today
        // must not quietly become unreadable either.
        assert!(
            crate::recorder_panel::contrast_ratio(SHIPPED_INK, SHIPPED_FACE) >= 4.5,
            "the shipped pair stopped carrying its own ink"
        );
    }

    /// The placement clamps back onto the screen however it is thrown.
    #[test]
    fn the_panel_stays_on_screen() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1300.0, 800.0));
        for at in [
            None,
            Some(Pos2::new(-500.0, -500.0)),
            Some(Pos2::new(5000.0, 5000.0)),
        ] {
            let p = place(screen, at);
            assert!(p.is_positive());
            assert!(screen.contains_rect(p), "{at:?} left the screen: {p:?}");
        }
    }

    /// **The lifted explorer is the SAME explorer.** When the pane moved
    /// out of `draw_with` for the sampler to share, the danger was two
    /// geometries that agree today and drift the first time either is
    /// touched — the IR browser's whole story, told once already. So the
    /// panel's own rects and rows are compared against the shared layout's,
    /// and the panel's hit test against the shared hit, at a size where the
    /// listing overflows the pane.
    #[test]
    fn the_drumpads_explorer_and_the_shared_one_are_one_explorer() {
        let v = view();
        let l = Layout::new(rect());
        let ml = MediaLayout::new(l.media);
        assert_eq!((ml.pane, ml.head, ml.up), (l.media, l.media_head, l.media_up));
        assert_eq!(ml.rows(), l.media_rows());
        let rows = l.media_rows();
        assert!(rows.len() >= 3, "the pane draws no rows to compare");
        let pane = MediaPane {
            dir: v.media_dir,
            entries: v.media,
            scroll: v.media_scroll,
            sel: v.media_sel,
        };
        for r in [l.media_up, rows[0], rows[1]] {
            let shared = ml.hit(&pane, r.center()).map(|h| match h {
                MediaHit::Up => Hit::MediaUp,
                MediaHit::Row(i) => Hit::MediaRow(i),
            });
            assert_eq!(hit_test(rect(), &v, r.center()), shared, "{r:?}");
        }
    }

    /// **One list of extensions, not one per panel.** The filter used to be
    /// a `const AUDIO` inside `App::refresh_media`, where nothing else could
    /// ask it; a sampler with its own copy is a browser that offers a file
    /// the drumpad hides. Case is not part of the question — a camera writes
    /// `.WAV`.
    #[test]
    fn the_explorer_takes_audio_by_name_whatever_its_case() {
        assert!(is_audio_file("kick.wav"));
        assert!(is_audio_file("Kick.WAV"));
        assert!(is_audio_file("take 1.flac"));
        assert!(!is_audio_file("kit.tgkit"));
        assert!(!is_audio_file("notes.txt"));
        assert!(!is_audio_file("wav"), "an extensionless file is not audio");
        assert_eq!(MEDIA_EXTS.len(), 11);
    }

    /// **Every chip on the strip fits, WIN among them, and WIN moves no
    /// other.** At every width the panel is placed at (`place` gives 600 to
    /// 1160), each chip lies inside the strip, overlaps no other chip and
    /// not the title, and writes its word at a readable size. WIN is the
    /// row's last cell, so its being there or not cannot move the others;
    /// where it is not there its cell is the strip's empty run and a press
    /// moves the panel, as it always did.
    ///
    /// Revert-check performed: with the `view.window.is_some()` gate taken
    /// out of `hit_test`, the absent chip still answered `Hit::Window` and
    /// this failed.
    #[test]
    fn every_strip_chip_fits_and_win_moves_no_other() {
        for w in [600.0_f32, 720.0, 880.0, 1040.0, 1160.0] {
            let r = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(w, w * 0.45));
            let l = Layout::new(r);
            // The title's run by the panel's own arithmetic (`fit_text`'s
            // advance), at the size `draw_with` writes it.
            let title_right = l.strip.left() + 8.0 + "DRUMPAD".len() as f32 * ADV * STRIP_H * 0.45;
            let chips = [
                (l.close, ""),
                (l.midi, "MIDI"),
                (l.def, "DEF"),
                (l.save_kit, "SAVE"),
                (l.load_kit, "LOAD"),
                (l.step_kit[0], ""),
                (l.step_kit[1], ""),
                (l.win, "WIN"),
            ];
            for (i, (a, word)) in chips.iter().enumerate() {
                assert!(a.is_positive(), "{word:?} has no cell at width {w}");
                assert!(l.strip.contains_rect(*a), "{word:?} leaves the strip at width {w}");
                assert!(a.left() > title_right, "{word:?} runs into the title at width {w}");
                if !word.is_empty() {
                    let size = fit_text(a.shrink2(Vec2::new(3.0, 0.0)), word, a.height() * 0.55);
                    assert!(size >= 8.0, "{word:?} is written at {size} at width {w}");
                }
                for (b, other) in chips.iter().skip(i + 1) {
                    assert!(a.intersect(*b).area() < 1.0e-3, "{word:?} and {other:?} overlap at width {w}");
                }
            }
            for (other, word) in &chips[..7] {
                assert!(l.win.right() < other.left(), "WIN is not the row's last cell ({word:?})");
            }
        }
        let l = Layout::new(rect());
        let mut v = view();
        assert_eq!(hit_test(rect(), &v, l.win.center()), Some(Hit::Window));
        v.window = Some(true);
        assert_eq!(hit_test(rect(), &v, l.win.center()), Some(Hit::Window));
        v.window = None;
        assert_eq!(
            hit_test(rect(), &v, l.win.center()),
            Some(Hit::Strip),
            "the absent WIN chip still answers"
        );
    }

    /// **The arrows beside LOAD answer with the way they point, over all of
    /// their ground**, and the name of the kit on the pads is written in the
    /// room the chips leave it: cut where it does not fit, over nothing, and
    /// further to the right where there is no WIN.
    ///
    /// Undone (the name written whole), a long one runs under the chips.
    #[test]
    fn the_kit_arrows_answer_and_the_kits_name_keeps_out_of_their_way() {
        let written = |v: &DrumpadView<'_>, r: Rect| {
            let ctx = crate::face::fit::a_ctx(fonts::FontChoice::default());
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| draw(ui.painter(), r, v));
            });
            let kit = v.kit.chars().take(4).collect::<String>();
            out.shapes
                .iter()
                .filter_map(|cs| match &cs.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                    _ => None,
                })
                .find(|(said, at)| said.starts_with(&kit) && at.bottom() < r.top() + STRIP_H + 2.0)
                .expect("the kit is not named")
        };
        for w in [600.0_f32, 1040.0, 1160.0] {
            let r = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(w, w * 0.45));
            let l = Layout::new(r);
            let mut v = view();
            for (at, by) in l.step_kit.into_iter().zip([-1, 1]) {
                for p in [at.center(), at.left_top() + Vec2::splat(1.0), at.right_bottom() - Vec2::splat(1.0)] {
                    assert_eq!(hit_test(r, &v, p), Some(Hit::StepKit(by)), "at {p} of the panel {w} wide");
                }
            }
            assert_eq!(l.step_kit[0].right(), l.step_kit[1].left(), "there is a gap in the pair");
            let long = "Night Bus, the long one with every hat ".repeat(5);
            v.kit = &long;
            let (said, at) = written(&v, r);
            assert!(at.right() < l.win.left(), "the name runs under WIN on a panel {w} wide");
            v.window = None;
            let (longer, at) = written(&v, r);
            assert!(at.right() < l.step_kit[0].left(), "the name runs under the arrows on a panel {w} wide");
            assert!(longer.len() > said.len() && longer.len() < v.kit.len(), "{said:?} and {longer:?} at {w}");
            v.kit = "Dust";
            assert_eq!(written(&v, r).0, "Dust", "a name that fits was cut");
        }
    }

    /// **The pictures**: the panel at its smallest and its usual size, in two
    /// dark themes and two pale ones, with a hand on an arrow and with nothing
    /// to step. Drawn only where `TANGENT_SHOT_DIR` says to put them.
    #[test]
    fn the_kit_arrows_pictures() {
        let Ok(dir) = std::env::var("TANGENT_SHOT_DIR") else { return };
        for theme in ["Default", "Urushi", "Stillwater", "Squall"] {
            let mut set = crate::settings::Settings::default();
            crate::theme::factory().into_iter().find(|t| t.name == theme).expect("no such theme").apply(&mut set);
            let (fx, bg) = (set.fx_strip_color, set.meter_bg_color);
            let dress =
                Dress { fx_strip: (fx.r, fx.g, fx.b), meter_bg: (bg.r, bg.g, bg.b), dark: set.me_dark };
            let shots: [(&str, f32, &str, bool, Option<(i32, bool)>); 5] = [
                ("drumpad", 1040.0, "Dust and Tape", true, None),
                ("drumpad-hover", 1040.0, "Dust and Tape", true, Some((1, false))),
                ("drumpad-held", 600.0, "Dust and Tape", true, Some((-1, true))),
                ("drumpad-small", 600.0, "Night Bus, the long one with every hat", true, None),
                ("drumpad-none", 600.0, "", false, None),
            ];
            for (name, w, kit, kits, kit_hand) in shots {
                let v = DrumpadView { kit, kits, kit_hand, ..view() };
                let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, (w * 0.45).max(300.0)));
                let room = r.size() + Vec2::new(0.0, crate::shell::CHROME_BAR_H);
                let s = crate::recorder_panel::surface_of(face_of(dress));
                let ctx = crate::face::fit::a_ctx(fonts::FontChoice::default());
                let (wide, high, px) = crate::face::fit::shoot(&ctx, room, "", &s, &mut |ui| {
                    let painter = ui.painter().with_clip_rect(r);
                    draw_dressed(&painter, r, &v, dress);
                });
                let to = std::path::Path::new(&dir).join(format!("{name}-{theme}.png"));
                crate::face::fit::write_png(&to, &px, wide, high);
            }
        }
    }
}
