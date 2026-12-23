//! The four suite faces, drawn from the face kit.
//!
//! One `draw` for all of them: the path in the pushed [`BuiltinFace`] picks
//! the layout, the kit supplies every part, and what a face returns is a
//! wish (`FaceAction`) the app maps onto requests. Nothing here touches
//! `Settings`, the engine, or a disk: a face is a picture of pushed data
//! and a stream of small asks.
//!
//! **That is why the IR browser is shaped the way it is.** It
//! walks folders, but it never opens one: the face writes where it wants to
//! stand into `FaceLive::ir_dir` and the app lists it, exactly as the
//! drumpad's media explorer is listed by `app::refresh_media`. Path
//! arithmetic — a parent, a join, an extension — is string work and stays
//! here; anything that has to ask the filesystem a question is on the other
//! side of the push.

use egui::{Rect, Vec2};

use crate::control_report::{report, Drawn};
use crate::face::{
    self, correlation_meter, eq_curve, gr_meter, slider_row, stepped_row, vectorscope,
    CurveAction, CurveNode, FaceStyle,
};
use crate::ports::{BuiltinFace, BuiltinFaceParam, PresetRow};

/// The suite's units as the UI knows them: sentinel path, the name on the
/// panel, and the line under it. The engine's `builtin_fx::UNITS` is the
/// same list; the PATH is the contract between them, exactly as
/// `KEYS_PATCH_NAMES` documents for the keyboard.
pub const SUITE_UNITS: [(&str, &str, &str); 18] = [
    ("@tangent-eq", "Tangent EQ", "5 bands - no more, no less"),
    (
        "@tangent-imager",
        "Tangent Imager",
        "width that folds back to mono without apology",
    ),
    (
        "@tangent-tape",
        "Tangent Tape",
        "an honest quarter-inch machine at four speeds",
    ),
    (
        "@tangent-comp",
        "Tangent Comp",
        "dials, a needle, and nothing to hide behind",
    ),
    // The second shelf-filling: nine more kernels, registered in one wave.
    // Same naming law as `dialogs::FX_UNITS` — the NAME is Tangent's, the
    // hardware a unit is voiced after lives in the line under it — and the
    // chorus, echo and plate REUSE that table's sentinels and rows exactly,
    // because they are the fixed chain's own effects made seatable. The
    // phaser, seated later, takes that table's sentinel and name, and says
    // what it does in its own words.
    (
        "@tangent-denoise",
        "Tangent Denoise",
        "learns your noise, then takes exactly what you dial out",
    ),
    (
        "@tangent-amp",
        "Tangent Amp",
        "a clean tube combo, with a speaker in it and a mic in front",
    ),
    (
        "@tangent-drive",
        "Tangent Drive",
        "the green pedal's mid hump, oversampled",
    ),
    (
        "@tangent-trem",
        "Tangent Trem",
        "a neon lamp flashing at a photocell",
    ),
    (
        "@tangent-chorus",
        "Tangent Chorus",
        "true stereo, after the Boss CE-1",
    ),
    ("@tangent-phaser", "Tangent Phaser", "notches that travel, slow and wide or quick and thin"),
    (
        "@tangent-echo",
        "Tangent Echo",
        "warbling saturation, after the RE-201 Space Echo",
    ),
    (
        "@tangent-plate",
        "Tangent Plate",
        "legendary plate, after the EMT-140",
    ),
    // The staple reverb, beside the one it does not replace: old projects go
    // on playing the plate they were made with. Its face is its own
    // (`faces_verb`): seven keys, the tail on a glass, and the dials.
    (
        crate::faces_verb::VERB_PATH,
        "Tangent Verb",
        "a reverb: rooms, halls, domes, plates, springs, gated and reverse",
    ),
    (
        "@tangent-wah",
        "Tangent Wah",
        "a touch filter that chases how hard you play",
    ),
    (
        "@tangent-ir",
        // Experimental on the same terms the denoiser is: the wizard behind
        // it is younger than the unit and still learning what a bad capture
        // looks like. `class` stays the plain word - `preset_subfolder`
        // spells a directory out of it and a rename would hide every preset
        // already saved there - and `the_suite_faces_and_the_suite_units_are
        // _the_same_list` compares the two up to this suffix.
        "Tangent IR (Experimental)",
        "plays any impulse response you can capture",
    ),
    // Asked for by name, after the shelf was full. Its face is its own
    // (`faces_bitcrush`): a glass showing the stair over the knob rows.
    (
        crate::faces_bitcrush::BITCRUSH_PATH,
        "Tangent Bitcrush",
        "fewer bits, a slower clock, and no filter to hide the folds",
    ),
    // The hardware loop: the bay's signal out of the interface, through
    // whatever is patched there, and back. Spelled out of its own module
    // so the face and the picker share one sentinel and one name.
    (
        crate::faces_hwinsert::HWINSERT_PATH,
        crate::faces_hwinsert::HWINSERT_NAME,
        crate::faces_hwinsert::HWINSERT_ABOUT,
    ),
    // The pitch editor. Its chip opens the Melody window, not a face; the row
    // is what puts it on the shelf and names it.
    (crate::melody::UNIT, "Tangent Melody", "moves the notes somebody sang, one at a time or all at once"),
];

/// **The built-in VOICES with a face of their own** — the sibling of
/// [`SUITE_UNITS`], which is an effects table and stays one. One row so
/// far. Kept apart on purpose: the picker files instruments above the
/// suite from its own list (`dialogs::INSTRUMENT_ROWS`), the bypass row
/// does not apply to a voice, and the sweeps that walk `SUITE_UNITS`
/// walk effects. **A voice's coverage does not come from any loop over a
/// table it might not be in**: `faces_analog` carries its own named
/// tests for its window and its ink, and `face::fit::FACES` lists it
/// explicitly for the shared sweeps.
pub const VOICE_UNITS: [(&str, &str, &str); 2] = [
    (
        crate::faces_analog::ANALOG_PATH,
        crate::dialogs::ANALOG_NAME,
        crate::faces_analog::ANALOG_ABOUT,
    ),
    // The second: a sampler, seated in a bay like the analog and for the
    // same reason — it is a VOICE, so it is here and not in `SUITE_UNITS`,
    // and `is_voice_face` suppresses the bypass row for it exactly as it
    // does for the analog.
    (
        crate::faces_sampler::SAMPLER_PATH,
        crate::dialogs::SAMPLER_NAME,
        crate::faces_sampler::SAMPLER_ABOUT,
    ),
];

/// The face a sentinel names, if it is one of the suite's — or one of the
/// voices', which open through the same door and wear the same title bar.
pub fn suite_unit(path: &str) -> Option<(&'static str, &'static str)> {
    SUITE_UNITS
        .iter()
        .chain(VOICE_UNITS.iter())
        .find(|(p, _, _)| *p == path)
        .map(|(_, name, about)| (*name, *about))
}

/// Whether a sentinel names a built-in VOICE: a panel with no bypass row,
/// because bypassing bay 0 already silences the lane and the mixer already
/// has mute. Its own predicate rather than a third name in
/// [`draws_its_own_bypass`], which means "this panel draws the row itself"
/// — a different answer, and a rule that means two things is a rule
/// nobody can revert-check.
pub fn is_voice_face(path: &str) -> bool {
    VOICE_UNITS.iter().any(|(p, _, _)| *p == path)
}

/// Everything a face draws this frame, refreshed by the app before the
/// dialog shows: the pushed control surface, the meters, the tap-derived
/// pictures, and the face's own small gesture state.
#[derive(Default)]
pub struct FaceLive {
    pub face: BuiltinFace,
    /// The comp's needle, engine max-hold per frame, positive dB. The
    /// phaser's says where its sweep is: one and its turn (`faces_phaser`).
    pub gr_db: f32,
    /// Recent stereo frames off the tap, oldest first, for the goniometer.
    pub scope: Vec<(f32, f32)>,
    /// The goniometer's normalisation, from the ring's own recent peak.
    pub scope_gain: f32,
    /// Windowed correlation off the tap ring.
    pub correlation: f32,
    /// The analyzer's spectrum on the kit's log grid, dB, peak-held.
    pub analyzer_db: Vec<f32>,
    /// Presets on disk for this unit, pushed by the host.
    pub preset_rows: Vec<PresetRow>,
    /// The save-as field.
    pub preset_name: String,
    /// Which curve node a drag took.
    pub drag: Option<usize>,
    /// The EQ's band under the rows, chosen by the last gesture.
    pub band: usize,
    /// The amp face's pedal chips: each pedal's short label, empty for an
    /// empty pedal slot. `None` when the face's seat carries no pedalboard
    /// — the amp on a folder's extra rack, the master or a bus. Filled by
    /// the app each frame, like every other field here, because tenants
    /// live in settings and a face reads only what it is pushed.
    pub pedals: Option<[String; crate::recorder::AMP_PEDALS]>,
    /// **Where the IR browser is standing.** The face WRITES this — walking
    /// into a folder and walking back out is the whole of the gesture — and
    /// the app reads it to know what to list. Empty until the app has put
    /// the IRs folder in it, which is what makes that folder the root a
    /// fresh panel opens on.
    ///
    /// A wish left in the live state rather than a `FaceAction`: the walk
    /// changes nothing outside this panel, so there is nothing for the app
    /// to *do* about it beyond listing the new folder, and the save-as field
    /// beside it (`preset_name`) has always been written by the face and
    /// read by the app the same way.
    pub ir_dir: String,
    /// The IRs folder itself, pushed: `Settings::irs_root`. The browser
    /// opens here, the IRs chip walks back here, and it is what the header
    /// abbreviates paths against.
    pub ir_root: String,
    /// What [`ir_dir`](Self::ir_dir) holds, pushed: folders first, then the
    /// impulses this build can read. See [`is_ir_file`].
    pub ir_entries: Vec<IrEntry>,
    /// Which directory `ir_entries` describes. The app compares it against
    /// `ir_dir` to know whether the listing it holds is still the answer —
    /// the cache key riding with the data, so a walk costs one `read_dir`
    /// and a resting panel costs none.
    pub ir_listed: String,
    /// The shelf generation `ir_entries` was read at, so a capture that
    /// lands in the folder being browsed shows up without a walk. The app
    /// bumps its own counter whenever the host rescans.
    pub ir_gen: u64,
    /// The first row shown — the browser's own scroll.
    pub ir_scroll: usize,
    /// Wheel intent the browser has not spent yet. See `app::WheelSteps`:
    /// one mouse notch is one event, a trackpad flick is thirty, and both
    /// have to mean the same amount of walking.
    pub ir_wheel: crate::app::WheelSteps,
    /// **The row menu a secondary click opened**, or nothing.
    ///
    /// Held here rather than raised as a [`FaceAction`], for the reason
    /// [`ir_dir`](Self::ir_dir) is: opening a menu changes nothing outside
    /// this panel, so there is nothing for the app to *do* about it. The
    /// three verbs it offers are the asks; the menu itself is a gesture, and
    /// gestures live in the face's own state.
    pub ir_menu: Option<IrRowMenu>,
    /// **What Paste would put here — a PATH, pushed like everything else.**
    ///
    /// Copy remembers a file; it never reads one. So the clipboard holds the
    /// path of the impulse that was copied and nothing else: no samples, no
    /// system clipboard. Two reasons, and both are this module's own law.
    /// A face never asks the filesystem a question, so it cannot hold a
    /// file's bytes honestly; and a path is what PASTE needs anyway, because
    /// the copy itself is a host act. It also survives the walk that is the
    /// whole point of the gesture — copy an impulse out of somebody else's
    /// library, walk home, paste — which a selection tied to the visible
    /// listing would not.
    ///
    /// Empty means nothing has been copied. `dialogs::ir_clip` is where it
    /// actually lives, for the lifetime the face does not have.
    pub ir_clip: String,
    /// **Scroll the loaded impulse into view on the next listing that holds
    /// it.**
    ///
    /// The way back from the wizard sets this. Somebody who has just
    /// captured, saved and asked to go back to the panel is going back to
    /// hear the thing they made, and a browser that lands on row zero of
    /// forty makes them hunt for it — the file is highlighted, three
    /// screens down. It is a wish rather than a scroll position because the
    /// answer is not known yet on the frame it is made: the host has still
    /// to bind the file and push its path back, and the folder has still to
    /// be listed. So it stands until it can be honoured, and any gesture in
    /// the browser — a walk, a wheel, a press — cancels it, because by then
    /// the hand has said where it wants to be.
    pub ir_reveal: bool,
    /// **Is this bay bypassed right now?** Pushed by the app, appended at the
    /// END, this struct's law.
    ///
    /// Bypass has always existed — it is a row in the mixer's own bay menu —
    /// but nothing on a FACE said so or offered it, so a panel could be open
    /// with its unit switched out of circuit and look exactly like one in it.
    /// The owner asked for the button while asking for the delete to empty the
    /// bay ("there should be a bypass button somewhere anyways"), and the two
    /// belong together: the answer to "I want this impulse out of the way"
    /// should not have to be deleting the file.
    pub bypassed: bool,
    /// **Which of the seven pedal chips are switched OUT of circuit** —
    /// loaded, named, openable, and not applied. Pushed by the app,
    /// appended at the END, this struct's law.
    ///
    /// Read only where [`pedals`](Self::pedals) is `Some`, and indexed the
    /// same way, because the two answer about the same seven seats. A
    /// separate array rather than widening `pedals` to a pair for exactly
    /// that reason this struct is append-only: `pedals` is read in three
    /// places and changing its shape is a change every one of them has to
    /// be right about on the same commit.
    ///
    /// It exists because a chip had exactly two looks, empty and filled,
    /// and the seeded board now ships switched off (see
    /// the app's `seed_amp_board`). A default nobody can SEE is a board
    /// that mysteriously does nothing, which is a worse fault than the one
    /// shipping it bypassed fixes. Shift-clicking a chip has toggled this
    /// same flag since the day the chip learned to carry its own modifiers
    /// — `App::bay_gesture`, the one door every bay gesture comes through —
    /// and until now nothing on screen answered.
    pub pedals_off: [bool; crate::recorder::AMP_PEDALS],
    /// **How many amps on this one's track are in circuit**, itself included:
    /// they share the one board, which is out when none is.
    pub amps_in: usize,
    // ── the sampler's own state ─────────────────────────────────────────
    // Appended at the END, this struct's law. Every field here is either
    // pushed by the app or a gesture the face keeps to itself — the same
    // two kinds the IR browser's block above holds, and for the same
    // reasons, so the shapes are deliberately the IR's.
    /// **What the host knows about the loaded file**, pushed after every
    /// load. See [`crate::ports::SamplerInfo`].
    pub sampler: crate::ports::SamplerInfo,
    /// **Where the sampler's browser is standing.** The face WRITES this —
    /// walking in and out of a folder is the whole of the gesture — and the
    /// app reads it to know what to list. Empty until the app has put a
    /// folder in it, exactly as [`Self::ir_dir`] works.
    pub samp_dir: String,
    /// The shortcut chips over the listing: `(word, path)`, left to right.
    /// Pushed, because only the app knows where these folders are — the one
    /// the owner set as HOME, and the open project's `media/`. An empty path
    /// draws a chip that says so rather than one that walks nowhere.
    ///
    /// There was a TAKES chip here and the owner struck it out the first
    /// time he used the panel: "the takes section as a whole can just go."
    /// Nothing is reserved for it; the row is as wide as the list.
    pub samp_roots: Vec<(String, String)>,
    /// What [`Self::samp_dir`] holds, pushed: folders first, then the audio
    /// this build can read.
    pub samp_entries: Vec<crate::drumpad_panel::MediaEntry>,
    /// Which directory `samp_entries` describes, so the app can tell whether
    /// the listing it holds is still the answer — the cache key riding with
    /// the data, [`Self::ir_listed`]'s bargain.
    pub samp_listed: String,
    /// The generation `samp_entries` was read at, so a file that lands in
    /// the folder on screen shows up without a walk.
    pub samp_gen: u64,
    /// The first row shown — the browser's own scroll.
    pub samp_scroll: usize,
    /// The lit row: the file that was last pressed.
    pub samp_sel: Option<usize>,
    /// Wheel intent the browser has not spent yet. See `app::WheelSteps`:
    /// one mouse notch is one event, a trackpad flick is thirty, and both
    /// have to mean the same amount of walking.
    pub samp_wheel: crate::app::WheelSteps,
    /// **Tape start and stop, for the Tape face's pointer**: the desk's own
    /// per-project setting (`Settings::start_stop`), pushed each frame for
    /// the tape and for no other face. `None` on every other face, and on a
    /// tape nobody pushed it to, where the pointer says where the setting
    /// lives and nothing about its state. Appended at the END, this struct's
    /// law.
    pub start_stop: Option<crate::motor::StartStop>,
    /// **What stands in each of the seven seats, by its stored path**, empty
    /// for an empty one, beside [`pedals`](Self::pedals)' short labels and
    /// indexed as they are. A label is ten characters with the prefix gone,
    /// so it cannot say whether "comp" is ours or somebody's bundle, and it
    /// has already thrown away the name a pedal has room to print. Pushed by
    /// the app for the amp and for no other face; a face nobody pushed it to
    /// draws the labels on neutral boxes. Appended at the END, this struct's
    /// law.
    pub pedal_paths: [String; crate::recorder::AMP_PEDALS],
    /// **The preset the panel is on**, by name, and nothing when it is on
    /// none: what the strip's closed menu says. Worked out by the app each
    /// frame (`TangentApp::preset_standing`) and never remembered. Appended
    /// at the END, this struct's law.
    pub preset_on: String,
    /// The preset a fresh one of these opens on, by name, which is where its
    /// Init goes back to; empty for a unit that has none. Appended at the
    /// END, this struct's law.
    pub preset_start: String,
    /// The file of [`preset_on`](Self::preset_on), which tells two presets of
    /// one name apart: the menu marks that row. Empty where nobody pushed it,
    /// and then the first row of that name is the one marked. Appended at the
    /// END, this struct's law.
    pub preset_at: String,
    /// **This face is a pedal's**, standing on an amp's board: its arrows say
    /// whose presets they step, because the amp has its own. Written by the
    /// window, which knows the bay. Appended at the END, this struct's law.
    pub on_board: bool,
}

/// One row of the IR browser: a folder to walk into, or an impulse to load.
///
/// [`crate::drumpad_panel::MediaEntry`] with the duration kept — the shelf
/// this browser replaces printed how long each impulse ran, and a browser
/// meant to be an archival tool should not know less about a file than the
/// list it grew out of. Zero means nobody has measured it, which is the
/// honest answer for a folder the host's own scan has not reached.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IrEntry {
    pub name: String,
    pub dir: bool,
    pub seconds: f32,
}

/// **The browser's open row menu: what the secondary click landed on.**
///
/// The mixer's insert menu is the shape this follows — a small set of rows
/// drawn over the panel in the same frame, hit-tested before anything under
/// them, dismissed by a press anywhere else — because that is how this app
/// already answers a secondary click and a second idiom would be a second
/// thing to learn. What it adds is the two fields under `entry`, and they
/// are here because a browser's list MOVES: a capture landing in the folder
/// on screen re-lists it, and the wheel scrolls it. A menu that remembered
/// only a row number would offer "Delete" over one file's name and delete
/// whichever file had slid into that row.
///
/// So the menu carries what it was opened over and the folder it was opened
/// in, and every verb checks both before it fires. Disagreement is not an
/// error to report — the listing simply moved — so the menu closes and the
/// hand tries again, over a row it can see.
#[derive(Debug, Clone, PartialEq)]
pub struct IrRowMenu {
    /// The entry the click landed on, as an index into
    /// [`FaceLive::ir_entries`] — absolute, not a row on screen.
    ///
    /// `None` for a press on the list's empty space, and that case is not a
    /// mistake to swallow: Paste has to be reachable in a folder with
    /// nothing in it yet, which is exactly the folder somebody makes to put
    /// a copied impulse into.
    pub entry: Option<usize>,
    /// The name that entry carried when the menu opened.
    pub name: String,
    /// The folder the browser was standing in when it opened.
    pub dir: String,
    /// Where the press landed — the menu's anchor.
    pub at: egui::Pos2,
}

/// Whether a file name is an impulse this build can load.
///
/// The convolver hands its path to `wavread`, which reads RIFF/WAVE and
/// nothing else, so the browser lists `.wav` and nothing else. One spelling,
/// here, because the app does the scanning and the face does the drawing and
/// a filter that disagreed between them would show files that cannot load.
pub fn is_ir_file(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

/// What a face asked for. `Set` speaks the unit's own stable ids; the
/// preset wishes carry only names and paths — the app owns every request.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceAction {
    Set { id: u32, value: f32 },
    SavePreset { name: String },
    LoadPreset { path: String },
    /// The IR face's magic wand: open the capture wizard.
    OpenWizard,
    /// Load this impulse file into the bay.
    PickIr { path: String },
    /// The amp face's pedal chip: open the picker over pedal `pedal`'s
    /// seat. The face knows only the ordinal; the app owns the seat math.
    ///
    /// **Superseded by [`Self::PedalGesture`] and kept anyway.** The chip
    /// stopped raising this the day it learned to carry its own modifiers,
    /// and the arm that answers it still works — a picker over the pedal's
    /// seat, which is what it always meant. Kept because this enum is
    /// append-only and a variant is a promise as much as a shape: deleting
    /// it to tidy up would renumber nothing and break nothing today, and
    /// would quietly change what an older serialised or forwarded ask means
    /// the day somebody adds one.
    OpenPedal { pedal: usize },
    /// **The IR face's name field was clicked: raise the system file
    /// chooser and load whatever comes back.** Appended at the END, this
    /// enum's law.
    ///
    /// The shelf below only lists what is in `Tangent Media/IRs`, which is
    /// where the wizard saves. Everybody else's impulse libraries live
    /// wherever they were unzipped, and the name field is the obvious place
    /// to press to change what is loaded — so it is now the door to the
    /// ordinary chooser, exactly as every other file in this app is picked.
    BrowseIr,
    // ── the browser's row menu ──────────────────────────────────────────
    // Three verbs, appended at the END, this enum's law. They are asks and
    // not acts: a face does not touch a disk, so what leaves here is the
    // path and the wish, and the host owns every byte that moves.
    /// **Delete this impulse from disk.** `loaded` says it is the one the
    /// bay is playing, which the confirmation the app raises has to be able
    /// to say out loud.
    ///
    /// The face never deletes, and it does not even ask the host directly:
    /// this rides into a `Dialog::Confirm` first. The app has exactly one
    /// answer for a gesture that cannot be taken back, and an impulse is
    /// squarely in that class — a capture is a session with hardware (a
    /// plate, a cabinet, a room, somebody else's amp) that may never be set
    /// up again, and unlike a preset there is nothing on screen it could be
    /// rebuilt from.
    DeleteIr { path: String, loaded: bool },
    /// **Remember this impulse for Paste.** A path and nothing else — see
    /// [`FaceLive::ir_clip`], which is where the answer comes back in.
    ///
    /// Nothing is read from disk here and nothing is written: Copy is the
    /// cheapest verb in the menu and the only one that cannot fail. That is
    /// also why it is offered ANYWHERE the browser can walk, including deep
    /// inside somebody else's library — remembering where a file is asks
    /// nobody's permission.
    CopyIr { path: String },
    /// **Put a copy of the remembered impulse in this folder.**
    ///
    /// The folder, not the row: a paste lands BESIDE what is already there,
    /// and aiming it at a file would raise the question of replacing that
    /// file — a question with no good answer at the end of a right-click.
    /// The source is [`FaceLive::ir_clip`] and the app supplies it, because
    /// the app is where the clipboard lives.
    PasteIr { into: String },
    /// **Switch this bay out of circuit, or back in.** Appended at the END,
    /// this enum's law.
    ///
    /// The state itself is the mixer's — `insert_bypass` in the settings, the
    /// same flag its bay menu toggles — so this is a second door onto one
    /// switch and not a second switch. A face that owned its own bypass would
    /// be a unit that reads bypassed in one place and live in another.
    SetBypass { on: bool },
    /// **A pedal chip was pressed, with the modifiers this window's own
    /// keyboard was holding.** Appended at the END, this enum's law —
    /// [`Self::OpenPedal`] above is left exactly as it was rather than
    /// widened, which is the same law read from the other end.
    ///
    /// The modifiers travel in the action because they cannot be read where
    /// it lands. `App::alt_down` and `App::shift_down` are latched once a
    /// frame from the MAIN window's context, and on the desktop a face is a
    /// separate OS window with an input stream of its own — so a chip whose
    /// Alt came from the latched pair would be reporting on a keyboard
    /// nobody was typing on, and Alt-clicking a chip in the amp's window
    /// would do nothing while Alt-clicking it with the desk focused would
    /// empty a seat you could not see. Read here with `ui.input`, carried,
    /// and applied by the same function a rack bay's gesture goes through.
    PedalGesture { pedal: usize, alt: bool, shift: bool },
    /// **Two numbers in ONE frame, because some gestures move two at once.**
    /// Appended at the END, this enum's law.
    ///
    /// Everything else here is a single wish because a row is a single
    /// number. The EQ's curve is not: dragging a handle moves its frequency
    /// AND its gain, and this face may return one action per frame, so the
    /// curve used to send whichever of the two had drifted furthest and
    /// leave the other for a frame that never came while the hand kept
    /// moving. See `faces::draw_eq`'s `Move` arm for what that felt like.
    SetPair { id_a: u32, value_a: f32, id_b: u32, value_b: f32 },
    /// **A whole control back to how it shipped, in one frame.** Appended at
    /// the END, this enum's law.
    ///
    /// [`Self::SetPair`] exists for a gesture that moves two numbers and is
    /// the common case; this is for the one that moves ALL of a band's — the
    /// EQ's double-click reset, which is five. Two variants rather than one
    /// because the pair is what a DRAG sends, sixty times a second, and it
    /// costs no allocation; this fires once on a double-click and can afford
    /// a Vec.
    SetMany { sets: Vec<(u32, f32)> },
    /// **Load this file into the sampler's bay.** Appended at the END, this
    /// enum's law.
    ///
    /// A PATH and nothing else, the [`Self::PickIr`] bargain exactly: the
    /// face never opens a file, so what leaves here is where the file is
    /// and the wish, and the app and host move every byte. It is raised
    /// by all three of the sampler's doors — a press on a browser row, an
    /// in-app drag dropped on the window (a clip out of the arrangement, or
    /// a row out of either explorer), and an OS file drop — because they
    /// differ only in how the path was found.
    PickSample { path: String },
    /// **Make this folder the media explorer's remembered default.**
    /// Appended at the END, this enum's law.
    ///
    /// The drumpad's DEF chip, for the panel that shares its explorer. The
    /// owner reported the gap as a missing button — "no default button for
    /// the home media explorer" — and it is exactly that: the drumpad has
    /// carried a DEF chip since its explorer shipped, the sampler's browser
    /// was lifted out of that panel without it, and a library five folders
    /// down had to be walked to from scratch every time a face opened.
    ///
    /// A PATH and nothing else, the [`Self::PickSample`] bargain: the face
    /// knows where it is standing and the host owns the setting.
    SetMediaDefault { path: String },
    /// **A reading was typed into.** Appended at the END, this enum's law.
    ///
    /// `text` is what the hand typed and committed with Enter - "-12",
    /// "440", "1.5k", "off" - and the host turns it into a value with the
    /// unit's own mapping (`builtin_fx::value_for_reading`), because the
    /// readings are printed there and only there. The face never guesses a
    /// scale. See `face::SliderAsk::Type`.
    Type { id: u32, text: String },
    /// **The hardware insert's routing and its ping.** Appended at the END,
    /// this enum's law. The face asks; the host checks the jacks against the
    /// device, writes the bay's state and answers on the pushed lines. See
    /// `faces_hwinsert`.
    HwInsert(crate::faces_hwinsert::HwAsk),
    /// **The Tape face's pointer was pressed: take the hand to tape start
    /// and stop.** Appended at the END, this enum's law. The setting is the
    /// desk's, per project, under the varispeed dial's range; the face owns
    /// nothing of it and asks to be taken there.
    OpenStartStop,
    /// **A pedal was dragged along the board and let go over another seat.**
    /// Appended at the END, this enum's law. The app answers with the verb a
    /// rack's own bays trade by: a move onto an empty seat, a swap with the
    /// pedal standing in it.
    MovePedal { from: usize, to: usize },
    /// **Init, on a unit that opens on a preset**
    /// ([`FaceLive::preset_start`]): back onto it, all of it. Appended at the
    /// END, this enum's law. Not a [`Self::SetMany`] of defaults, because
    /// what a preset puts back can be more than knobs, and the face holds
    /// only the knobs.
    Start,
    /// **One preset on, 1, or one back, -1**: the strip's arrows, or left and
    /// right while it has the focus. Appended at the END, this enum's law.
    /// Only the way and not the preset: the app knows where the bay stands,
    /// what is still on its way to it and where the list turns round.
    StepPreset { by: i32 },
}

/// What a slider row asked for, as the action the face raises: a value is
/// a `Set`, typed words are a `Type`. One place, because three faces draw
/// kit rows and each used to spell the map itself.
pub(crate) fn ask_to_action(id: u32, ask: face::SliderAsk) -> FaceAction {
    match ask {
        face::SliderAsk::Value(value) => FaceAction::Set { id, value },
        face::SliderAsk::Type(text) => FaceAction::Type { id, text },
    }
}

fn param(face: &BuiltinFace, id: u32) -> Option<&BuiltinFaceParam> {
    face.params.iter().find(|p| p.id == id)
}

/// One continuous parameter as a kit row. Returns the ask.
pub(crate) fn row(ui: &mut egui::Ui, st: &FaceStyle, face: &BuiltinFace, id: u32) -> Option<FaceAction> {
    let p = param(face, id)?;
    slider_row(ui, st, Some(id), &p.name, &p.reading, p.value, p.default)
        .map(|ask| ask_to_action(id, ask))
}

/// One stepped parameter as a kit row: the button wears the current choice,
/// stepping wraps, and a double-click lands on the position the DSP calls
/// home — `p.default`, pushed with the parameter, never a number spelled
/// here.
pub(crate) fn step_row(
    ui: &mut egui::Ui,
    st: &FaceStyle,
    face: &BuiltinFace,
    id: u32,
    name_override: Option<&str>,
) -> Option<FaceAction> {
    let p = param(face, id)?;
    let steps = p.choices.len().max(2);
    let at = ((p.value * (steps - 1) as f32).round() as usize).min(steps - 1);
    let label = p
        .choices
        .get(at)
        .map(String::as_str)
        .unwrap_or(&p.reading);
    stepped_row(ui, st, Some(id), name_override.unwrap_or(&p.name), label).map(|ask| {
        let next = match ask {
            face::StepAsk::By(delta) => (at as i32 + delta).rem_euclid(steps as i32) as usize,
            face::StepAsk::Home => {
                ((p.default * (steps - 1) as f32).round() as usize).min(steps - 1)
            }
        };
        FaceAction::Set {
            id,
            value: next as f32 / (steps - 1) as f32,
        }
    })
}

/// **What a preset strip carries besides its menu, its name field and Save.**
///
/// Every face wears Init at the end of its strip and offers no delete. The
/// Keys window is the other way round. Its Initialise sits on the SOUND row
/// over the knobs it puts back, where it has been since the window held two
/// sounds, so an Init in the strip would be a second button for one verb.
/// And its menu offers a Delete, which no strip had: the host's road for
/// one has been there since presets were (`RecorderRequest::DeletePreset`,
/// guarded by `desktop::preset_delete_target`), with nothing on screen to
/// take it. A press on it asks, and the window wearing the strip answers
/// with the confirmation every delete is promised. So a strip is told which
/// verbs it wears, and [`preset_parts`] pays for the ones on its row; the
/// Delete costs the row nothing, inside the menu on the preset it removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StripVerbs {
    /// Init, the last part of the row.
    pub init: bool,
    /// A Delete on the lit row of the menu.
    pub delete: bool,
}

/// The strip every face wears: Init on the row, no delete.
pub(crate) const FACE_VERBS: StripVerbs = StripVerbs { init: true, delete: false };

/// The Keys window's strip: no Init, a Delete in its menu.
pub(crate) const KEYS_VERBS: StripVerbs = StripVerbs { init: false, delete: true };

/// What a preset strip was asked for this frame. Names and paths only, the
/// bargain every ask a face makes keeps: the panel wearing the strip says
/// what each one means for its own sound.
pub(crate) enum PresetAsk {
    /// Load the file at this path.
    Load(String),
    /// Save the panel's sound under this name, as typed and trimmed.
    Save(String),
    /// Delete the file at this path, once the panel has asked whether to.
    /// Only a strip that wears [`StripVerbs::delete`] asks it.
    Delete(String),
    /// Every control back to what it ships with. Only a strip that wears
    /// [`StripVerbs::init`] asks it.
    Init,
    /// One preset on, 1, or one back, -1. The strip says which way and no
    /// more: which one that is depends on where the bay stands, on a load
    /// still on its way and on the ends of the list, and the app knows those.
    Step(i32),
}

/// The preset strip as a face wears it at its foot: [`preset_bar_on`] with
/// [`FACE_VERBS`], its asks turned into the face's own.
fn preset_strip(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    let note = if live.on_board { PEDAL_NOTE } else { "" };
    // **The IR's arrows step its impulses**: what a hand steps through there is
    // the folder its browser stands in, and few of its settings are ever saved.
    let playing = live.face.extra.iter().find(|(k, _)| k == "ir_path").map_or("", |(_, v)| v.as_str());
    let playing = std::path::Path::new(playing).file_stem().unwrap_or_default().to_string_lossy();
    let impulses = (live.face.path == "@tangent-ir").then(|| crate::preset_menu::Steps {
        what: "impulse",
        note: if note.is_empty() { "" } else { "steps this pedal's own impulses" },
        on: &playing,
        can: live.ir_entries.iter().any(|e| !e.dir),
    });
    let on = Standing {
        name: &live.preset_on,
        path: &live.preset_at,
        start: &live.preset_start,
        note,
        arrows: impulses,
    };
    match preset_bar_on(ui, &st.s, &live.preset_rows, &mut live.preset_name, FACE_VERBS, on)? {
        PresetAsk::Load(path) => Some(FaceAction::LoadPreset { path }),
        PresetAsk::Save(name) => Some(FaceAction::SavePreset { name }),
        // **INIT: every control back to what the unit ships with.**
        //
        // The owner asked for it on all of them — "every plugin needs an
        // initialize button" — and it belongs here rather than on each face
        // because this strip is the one part every face wears, so one button
        // is one button on sixteen units instead of sixteen.
        //
        // The values come from the pushed parameters' own `default`, which is
        // the unit's `ParamSpec` table arriving through `ports`. The face
        // therefore holds no second opinion about what shipped — the same
        // rule the EQ's double-click reset follows, and the reason both can
        // be right when a default changes.
        //
        // One ask, not one per knob: `SetMany` exists for exactly this and
        // the host applies the run through the same road a single set takes.
        //
        // A unit that opens on a preset goes back to that preset, which the
        // app has whole (`FaceAction::Start`).
        PresetAsk::Init if !live.preset_start.is_empty() => Some(FaceAction::Start),
        PresetAsk::Init => {
            let sets: Vec<(u32, f32)> =
                live.face.params.iter().map(|p| (p.id, p.default)).collect();
            (!sets.is_empty()).then_some(FaceAction::SetMany { sets })
        }
        PresetAsk::Step(by) => Some(FaceAction::StepPreset { by }),
        // A face's menu offers no delete (`FACE_VERBS`).
        PresetAsk::Delete(_) => None,
    }
}

/// What the arrows of a pedal's own window add on hover. The pedal stands on
/// an amp that has presets of its own, and a step here is not one of those.
const PEDAL_NOTE: &str = "steps this pedal's own presets";

/// Where the panel over a strip stands, as far as the strip says it.
#[derive(Clone, Copy, Default)]
pub(crate) struct Standing<'a> {
    /// The preset it is on, or nothing.
    pub name: &'a str,
    /// That preset's file, which tells two of one name apart. Empty where
    /// nobody knows it, and then the first of that name is marked.
    pub path: &'a str,
    /// The preset a fresh one opens on, or nothing.
    pub start: &'a str,
    /// One more line on the arrows' hover, or nothing.
    pub note: &'a str,
    /// What the arrows step where it is not the presets in the menu.
    pub arrows: Option<crate::preset_menu::Steps<'a>>,
}

impl Standing<'_> {
    /// Which of the rows that is.
    fn row(&self, rows: &[PresetRow]) -> Option<usize> {
        if !self.path.is_empty() {
            return rows.iter().position(|r| r.path == self.path);
        }
        if self.name.is_empty() {
            return None;
        }
        rows.iter().position(|r| r.name == self.name)
    }
}

/// The preset strip: the saved sounds, a name to save under, and the
/// buttons. The host scans the folder and pushes the rows; sharing a preset
/// IS sharing the file, which is the point. Every face wears it at its foot
/// ([`preset_strip`]), and so does the Keys window, each with the
/// [`StripVerbs`] it needs.
///
/// **Every width here is a SHARE of the row, and the row wraps.** This strip
/// used to be four fixed numbers (a caption, a 120-point menu, a 110-point
/// field and a button) which add up to about three hundred and thirty
/// points however narrow the panel is. The Imager's own window is 340 wide
/// and the plugin margin takes twenty-four of those, so the Save button has
/// sat off the right-hand edge of that panel since the day it shipped, and
/// every other face loses it the moment the window is dragged in past ~354.
/// That is the "menus cut off on the right" the owner reported, and it was
/// never about the Imager or the Amp in particular: it was about the strip
/// they both wear.
///
/// Two things fix it and both are needed. The shares ([`preset_parts`],
/// which is where they live now) keep the strip on ONE line at every width
/// a face is opened at, and `horizontal_wrapped` makes the failure mode at
/// any width below that a SECOND LINE rather than a part that is simply not
/// there: an item that will not fit the rest of the row starts a new one
/// instead of running off the end. A layout that cannot overflow is worth
/// more than a layout whose arithmetic happens to be right today.
///
/// The shares moved out of this function so the one panel that has to
/// RESERVE room for the strip can ask the same arithmetic how tall it is
/// going to be rather than guessing. See [`preset_foot_height`].
///
/// Its menu says which preset the panel is on ([`Standing`]), and "load…"
/// while it is on none, or on the IR the impulse that plays, which is what the
/// arrows step there. The menu and the arrows either side of it are
/// [`crate::preset_menu`]'s; the strip puts them on a row with the name to
/// save under, Save and Init, all of one height and along one line.
pub(crate) fn preset_bar_on(
    ui: &mut egui::Ui,
    s: &crate::recorder_panel::Surface,
    rows: &[PresetRow],
    name: &mut String,
    verbs: StripVerbs,
    on: Standing<'_>,
) -> Option<PresetAsk> {
    use crate::preset_menu::{preset_menu, Asked, Menu, Steps};
    let mut ask = None;
    ui.add_space(PRESET_LEAD);
    let bold = |size: f32| egui::FontId::new(size, crate::fonts::courier_bold());
    let PresetParts { captioned, menu_w, name_w, line_h, .. } =
        preset_parts(ui, ui.available_width(), verbs);
    ui.horizontal_wrapped(|ui| {
        // **One height for every part, and one line through their middles.** A
        // row starts as tall as the style says a thing to hit must be and
        // grows downwards as taller parts arrive, so the caption used to stand
        // two points above the words beside it, and the buttons were shorter
        // than the menu.
        ui.spacing_mut().interact_size.y = line_h;
        if captioned {
            let word = ui.painter().layout_no_wrap("PRESET".to_owned(), bold(10.0), s.faint);
            let (_, rect) = ui.allocate_space(Vec2::new(word.rect.width(), line_h));
            let at = egui::Align2::LEFT_CENTER.align_size_within_rect(word.rect.size(), rect);
            ui.painter().galley(at.min, word, s.faint);
        }
        let says = if !on.name.is_empty() {
            on.name
        } else if rows.is_empty() {
            NONE_SAVED
        } else {
            LOAD
        };
        let plays = on.arrows.filter(|a| on.name.is_empty() && !a.on.is_empty()).map(|a| a.on);
        let menu = Menu {
            rows,
            on: on.row(rows),
            says,
            short: if rows.is_empty() { NONE_YET } else { "" },
            plays: plays.map(|p| (p, if rows.is_empty() { "no presets saved yet" } else { "on none of the saved presets" })),
            start: on.start,
            delete: verbs.delete,
            width: menu_w,
            height: line_h,
            steps: on.arrows.unwrap_or(Steps {
                what: "preset",
                note: on.note,
                on: on.name,
                can: !rows.is_empty(),
            }),
        };
        ask = preset_menu(ui, s, &menu).map(|asked| match asked {
            Asked::Step(by) => PresetAsk::Step(by),
            Asked::Load(path) => PresetAsk::Load(path),
            Asked::Delete(path) => PresetAsk::Delete(path),
        });
        let edit = egui::TextEdit::singleline(&mut *name)
            .hint_text("name…")
            .font(bold(10.0))
            .min_size(Vec2::new(0.0, line_h))
            .vertical_align(egui::Align::Center)
            .desired_width(name_w - TEXT_EDIT_MARGIN.x);
        ui.add(edit);
        let can_save = !name.trim().is_empty();
        if ui
            .add_enabled(
                can_save,
                egui::Button::new(
                    egui::RichText::new("Save").font(bold(10.0)).color(s.ink),
                )
                .fill(s.raised),
            )
            .on_hover_text("into the Presets folder, shareable as the file")
            .clicked()
        {
            ask = Some(PresetAsk::Save(name.trim().to_owned()));
        }
        // Init, on the strips that wear it: see `preset_strip` for what it
        // puts back and why it lives on the strip.
        if verbs.init
            && ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Init").font(bold(10.0)).color(s.ink),
                    )
                    .fill(s.raised),
                )
                .on_hover_text(if on.start.is_empty() {
                    "every control back to what this unit ships with".to_owned()
                } else {
                    format!("back to {}, the preset a fresh one opens on", on.start)
                })
                .clicked()
        {
            ask = Some(PresetAsk::Init);
        }
    });
    ask
}

/// What the closed menu says when the panel is on no preset, and what it says
/// over a folder with none in it.
const LOAD: &str = "load…";
const NONE_SAVED: &str = "none saved yet";
/// The same where the strip is too narrow to say it whole. A reader is told
/// the whole of it anyway.
const NONE_YET: &str = "none yet";

/// **The name the closed menu is never too narrow for**: the preset the amp
/// opens on. A longer one is cut where the strip is narrow.
const NEVER_CUT: &str = "Front Door";

/// The narrowest the save-as field may be drawn, its margin included. Below
/// this it stops being a field somebody can read their own typing back out
/// of.
const PRESET_MIN_NAME: f32 = 38.0;

/// The widest it is worth.
const PRESET_MOST_NAME: f32 = 160.0;

/// And what it gives way to for a name in the menu: six letters, in a strip
/// too narrow for both. A name is stepped to again and again and has to be
/// read at once; one that is typed slides along under the hand.
const PRESET_TIGHT_NAME: f32 = 48.0;

/// **The longest name that ships.** The menu asks for the room this one takes,
/// whatever name it says, so that its arrows stay where they are.
/// `factory::tests` has the names and holds this to them.
pub const LONGEST_SHIPPED: &str = "Fairground in the Rain";

/// What the menu takes of the room the two of them share. More than half: it
/// is the part of the strip that is read and pressed most, and the field is
/// typed into once for every preset that is kept.
const PRESET_MENU_SHARE: f32 = 0.6;

/// The space the strip opens with, so it reads as a footer rather than as
/// one more thing stacked on the last control above it.
const PRESET_LEAD: f32 = 6.0;

/// egui's own margin around a `TextEdit`'s text — `Margin::symmetric(4, 2)`,
/// which it adds to the width the caller asked for and to the row height.
/// Named here because the strip has to know what its own field will cost
/// before it draws one.
const TEXT_EDIT_MARGIN: Vec2 = egui::vec2(8.0, 4.0);

/// **What the preset strip is made of at a given width, and how tall that
/// makes it.**
///
/// One function for the drawing and for the RESERVING, because the two have
/// to agree. Most faces stack down their panel and the strip lands wherever
/// the rows above it left the cursor, so how tall it is is nobody's
/// business; the IR panel is the exception, because it fills the rect it is
/// handed and has to keep a foot back before it can lay anything else out.
///
/// That foot used to be `IR_FOOT_H`, a flat thirty-two points — the same
/// four-fixed-numbers disease [`preset_strip`] was itself cured of, and it
/// failed the same way. Below about two hundred and ninety-six points the
/// row wraps to a second line, and a second line is a whole row the
/// reservation never had: the strip ran out of the bottom of the window,
/// and the browser it was supposed to sit under ended up underneath IT.
///
/// So it is measured. Every width below is the width actually handed to a
/// widget, and the line count is the greedy walk `horizontal_wrapped` does:
/// an item that will not fit the rest of the row starts a new one.
struct PresetParts {
    /// Whether the "PRESET" caption is affordable at this width.
    captioned: bool,
    /// The menu with its arrows, as wide as it is drawn whatever it says: the
    /// arrow under the pointer must not move when the name beside it does.
    menu_w: f32,
    /// The name field, its margin included.
    name_w: f32,
    /// One row of it, from the font and the style rather than a number.
    line_h: f32,
    /// How many rows `horizontal_wrapped` will put the parts on.
    lines: usize,
}

fn preset_parts(ui: &egui::Ui, w: f32, verbs: StripVerbs) -> PresetParts {
    let font = egui::FontId::new(10.0, crate::fonts::courier_bold());
    // The fixed parts are MEASURED, not guessed: a button is its text plus
    // the theme's own padding, and both of those move with the font and the
    // style. Guessing them is how a strip gets to be 330 wide.
    let word = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
            .rect
    };
    let pad = ui.spacing().button_padding.x * 2.0;
    let gap = ui.spacing().item_spacing.x;
    let save = word("Save");
    let save_w = save.width() + pad;
    // **And INIT, which is a fixed part like Save.** It was added to the
    // strip and not to this arithmetic at first, and the two layout sweeps
    // in this file caught it immediately: the shares still summed to a row
    // that fit, the button pushed past it, and the face painted outside the
    // window it had reserved room in. A strip that does not wear it
    // (`StripVerbs::init`) pays nothing for it.
    let init_w = word("Init").width() + pad;
    let init_part = if verbs.init { init_w + gap } else { 0.0 };
    let caption_w = word("PRESET").width();
    // The least the menu is drawn at: its two arrows, and "Front Door" whole
    // between them. The arrows are counted here and nowhere else, because the
    // menu and its arrows are one part of the row and never wrap apart.
    let menu_least = crate::preset_menu::least_width(ui, NEVER_CUT);
    // The caption is the one part that is pure decoration, so it is the
    // first thing the budget spends: a narrow strip says what it is by
    // being a menu and a name field, which nobody mistakes for anything.
    let captioned = w >= caption_w + gap + menu_least + gap + PRESET_MIN_NAME;
    let caption_part = if captioned { caption_w + gap } else { 0.0 };
    // **The menu and the field share what the fixed parts leave them**, on
    // one line if both fit there at their least, and otherwise on the first
    // of two, with Save and Init under them. A point is kept back: the wrap is
    // decided by comparing sums, and a row that fits to the last bit is a row
    // that wraps on another font.
    let after = save_w + gap + init_part;
    let one = w - caption_part - gap - after - 1.0;
    let free = if one >= menu_least + PRESET_MIN_NAME { one } else { w - caption_part - gap - 1.0 };
    // Both stop growing well before the panel does: a preset menu three
    // hundred points wide is not more useful than one that holds the longest
    // name, and the empty run to its right is what tells the eye the strip is
    // a footer rather than the panel's subject.
    let whole = crate::preset_menu::least_width(ui, LONGEST_SHIPPED).min(free - PRESET_TIGHT_NAME);
    let menu_w = (free * PRESET_MENU_SHARE)
        .max(whole)
        .floor()
        .clamp(menu_least, crate::preset_menu::MOST_W)
        .min(w.floor());
    let name_w = (free - menu_w).floor().clamp(PRESET_MIN_NAME, PRESET_MOST_NAME);
    // **A row is as tall as the tallest thing on it**, and every part is drawn
    // at that height. It is what a menu of egui's own would be, its arrow laid
    // out at `icon_width` when that is more than its text, and it stays that:
    // the panels that keep a foot back for this strip were fitted to it. And
    // nothing on the row may come out under what the style says a thing you
    // can hit must measure.
    let row_h = save.height();
    let least = ui.spacing().interact_size.y;
    let pad_y = ui.spacing().button_padding.y * 2.0;
    let menu_h = (row_h.max(ui.spacing().icon_width) + pad_y).max(least);
    let button_h = (row_h + pad_y).max(least);
    let line_h = menu_h.max(button_h).max(row_h + TEXT_EDIT_MARGIN.y);
    // The walk, in the order the widgets are added, each at the width it is
    // drawn.
    let mut lines = 1usize;
    let mut used = 0.0_f32;
    for item in [
        captioned.then_some(caption_w),
        Some(menu_w),
        Some(name_w),
        Some(save_w),
        // Init walks the same wrap as everything else on the row. Left out
        // of this list it was left out of the HEIGHT, and the foot reserved
        // one line for a strip that took two — which is a face painting
        // below the window it was given, exactly what
        // `the_foot_reserves_what_the_preset_strip_actually_takes` sweeps
        // for.
        verbs.init.then_some(init_w),
    ]
    .into_iter()
    .flatten()
    {
        if used > 0.0 && used + gap + item > w {
            lines += 1;
            used = item;
        } else {
            used += if used > 0.0 { gap + item } else { item };
        }
    }
    PresetParts { captioned, menu_w, name_w, line_h, lines }
}

/// **The room a panel must keep back for the preset strip**, when it is the
/// kind of panel that has to keep any back at all.
///
/// The strip's own lead and lines, plus the gap the allocation ABOVE it
/// leaves: a panel that hands its body to `allocate_rect` gets the cursor
/// put one `item_spacing` below that rect, and the strip starts from there.
/// Every number in it comes off the live `Ui`, so a bigger font or a roomier
/// theme moves the reservation with it instead of silently overrunning it.
pub fn preset_foot_height(ui: &egui::Ui) -> f32 {
    preset_foot_height_of(ui, FACE_VERBS)
}

/// [`preset_foot_height`] for a strip wearing `verbs`: the Keys window keeps
/// its foot back with this, above a knob list that takes everything else.
pub(crate) fn preset_foot_height_of(ui: &egui::Ui, verbs: StripVerbs) -> f32 {
    let p = preset_parts(ui, ui.available_width(), verbs);
    let gap = ui.spacing().item_spacing.y;
    gap + PRESET_LEAD + p.lines as f32 * p.line_h + (p.lines as f32 - 1.0) * gap
}

/// The whole face: glass on top where a unit has a picture, rows under it,
/// the bypass switch and then the presets at the foot. Returns at most one
/// ask per frame — a hand only does one thing at a time, and a queue of asks
/// is a queue of bugs.
///
/// The two footer rows are appended HERE rather than drawn by each panel,
/// which is what makes them promises rather than habits: a face added
/// tomorrow gets both without being told, and the one panel that has to
/// RESERVE room for them has one place to read ([`preset_foot_height`]).
/// [`draws_its_own_bypass`] names the two exceptions and why.
pub fn draw(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    let path = live.face.path.clone();
    let mut action = match path.as_str() {
        "@tangent-eq" => draw_eq(ui, st, live),
        "@tangent-imager" => draw_imager(ui, st, live),
        "@tangent-comp" => draw_comp(ui, st, live),
        "@tangent-ir" => draw_ir(ui, st, live),
        crate::faces_amp::AMP_PATH => crate::faces_amp::draw_amp(ui, st, live),
        crate::faces_analog::ANALOG_PATH => crate::faces_analog::draw_analog(ui, st, live),
        crate::faces_sampler::SAMPLER_PATH => crate::faces_sampler::draw_sampler(ui, st, live),
        crate::faces_bitcrush::BITCRUSH_PATH => crate::faces_bitcrush::draw_bitcrush(ui, st, live),
        crate::faces_hwinsert::HWINSERT_PATH => crate::faces_hwinsert::draw_hwinsert(ui, st, live),
        crate::faces_phaser::PHASER_PATH => crate::faces_phaser::draw_phaser(ui, st, live),
        crate::faces_tape::TAPE_PATH => crate::faces_tape::draw_tape(ui, st, live),
        crate::faces_verb::VERB_PATH => crate::faces_verb::draw_verb(ui, st, live),
        // Every unit without a panel of its own, and anything the suite
        // grows before its face does: every parameter as a row, in id
        // order, sliders for the continuous ones and the cycling button for
        // anything stepped, so a toggle like the denoise's Learn or the
        // drive's Symmetry wears its words instead of pretending to be a
        // fader. The generic rows are the honest floor under a unit until
        // it has a panel.
        _ => {
            let mut out = None;
            let ids: Vec<(u32, bool)> = live
                .face
                .params
                .iter()
                .map(|p| (p.id, p.steps >= 2))
                .collect();
            for (id, stepped) in ids {
                face::keep(
                    &mut out,
                    if stepped {
                        step_row(ui, st, &live.face, id, None)
                    } else {
                        row(ui, st, &live.face, id)
                    },
                );
            }
            out
        }
    };
    if !draws_its_own_bypass(&path) && !is_voice_face(&path) {
        face::keep(&mut action, bypass_row(ui, st, live));
    }
    face::keep(&mut action, preset_strip(ui, st, live));
    action
}

/// **Which faces are NOT given the shared bypass row**, and why each one is
/// out. Two, and neither is an oversight.
///
/// `@tangent-ir` draws its own, in its own layout, beside the wand — it was
/// the first face to have one and the rect is part of `IrLayout`. Adding a
/// second would be two switches onto one flag on one panel.
///
/// The AMP's is its pilot lamp, at the far end of its control panel: lit
/// while the amp is in circuit, and pressing it is the switch
/// (`faces_amp`). It had none for as long as its panel was rows with a point
/// of room to spare; now the thing that says the state is the thing that
/// changes it, and a row under the pedals would be the second switch again.
fn draws_its_own_bypass(path: &str) -> bool {
    matches!(path, "@tangent-ir" | crate::faces_amp::AMP_PATH)
}

/// **BYPASS, on every face that has room for it.**
///
/// The owner asked for this while asking for a pedalboard that ships
/// switched off: "there should be a bypass button somewhere anyways". The
/// two go together and neither is honest alone — a board seeded bypassed
/// with no way to see or change it from the unit's own window is a board
/// that does nothing for no reason anybody can find, and six of the seven
/// seeded pedals (the comp on its own face, and the wah, drive, chorus,
/// tremolo, echo and plate through the generic rows) had no switch on their
/// panel at all.
///
/// **The switch is the MIXER's**, the same `insert_bypass` flag a bay menu
/// row and a shift-click both toggle, pushed in as [`FaceLive::bypassed`]
/// and asked back as [`FaceAction::SetBypass`]. A face that owned its own
/// would be a unit that reads bypassed in one place and live in another.
///
/// Lit when the unit is OUT of circuit — the same rule and the same two
/// words `draw_ir` has used since it grew the first one of these, because
/// two panels wearing one switch in two liveries is worse than either
/// livery. It is the condition somebody needs to notice from across the
/// room: a panel whose unit is switched out looks exactly like one that is
/// working.
fn bypass_row(ui: &mut egui::Ui, st: &FaceStyle, live: &FaceLive) -> Option<FaceAction> {
    ui.add_space(BYPASS_LEAD);
    let on = live.bypassed;
    let hit = ui
        .add(
            egui::Button::new(
                egui::RichText::new(if on { "BYPASSED" } else { "BYPASS" })
                    .font(egui::FontId::new(9.5, crate::fonts::courier_bold()))
                    .color(if on { st.s.bg } else { st.s.ink }),
            )
            .fill(if on { st.s.ink } else { st.s.raised }),
        )
        .on_hover_text(if on {
            "the unit is out of circuit - press to put it back"
        } else {
            "take this unit out of circuit without unloading it"
        });
    report(ui, Drawn::Bypass, hit.rect);
    hit.clicked().then_some(FaceAction::SetBypass { on: !on })
}

/// **The room [`bypass_row`] takes**, for a panel that budgets its height
/// before it draws: the lead over the button and the button itself, each
/// measured off the live `Ui` the way egui sizes it, so a taller font or a
/// roomier theme moves the figure with it. It stops at the button. The gap
/// under it is the one [`preset_foot_height`] opens with, and a budget adds
/// that next, so counted here as well it would be counted twice. The
/// reserving half of `bypass_row`, as the strip's height is the reserving
/// half of the strip, and `faces_tape`'s floor is the first panel to ask.
pub(crate) fn bypass_foot_height(ui: &egui::Ui) -> f32 {
    let word = ui
        .painter()
        .layout_no_wrap(
            "BYPASSED".to_owned(),
            egui::FontId::new(9.5, crate::fonts::courier_bold()),
            egui::Color32::WHITE,
        )
        .rect
        .height();
    BYPASS_LEAD
        + ui.spacing()
            .interact_size
            .y
            .max(word + ui.spacing().button_padding.y * 2.0)
}

/// The air over the bypass row, so it reads as part of the footer rather
/// than as one more control stacked under the last knob. Half
/// [`PRESET_LEAD`], because the strip below it opens with its own lead and
/// two full leads in a row is a gap, not a separation.
const BYPASS_LEAD: f32 = 3.0;

fn draw_comp(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    // The needle first: the face IS the reduction; the knobs serve it.
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 58.0),
        egui::Sense::hover(),
    );
    gr_meter(ui.painter(), rect, st, live.gr_db);
    ui.add_space(6.0);
    let mut out = None;
    for id in 0..=6 {
        face::keep(&mut out, row(ui, st, &live.face, id));
    }
    out
}

fn draw_imager(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    // The circle, square, centred; the correlation bar under it — the two
    // meters the brief named, and no others.
    let side = ui.available_width().min(210.0);
    ui.vertical_centered(|ui| {
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(side, side), egui::Sense::hover());
        vectorscope(ui.painter(), rect, st, &live.scope, live.scope_gain);
    });
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 26.0),
        egui::Sense::hover(),
    );
    correlation_meter(ui.painter(), rect, st, live.correlation);
    ui.add_space(6.0);
    let mut out = None;
    for id in 0..=2 {
        face::keep(&mut out, row(ui, st, &live.face, id));
    }
    out
}

/// The EQ's ids, band-major: `band * 5 + {on, kind, freq, gain, q}`.
const EQ_KNOBS: u32 = 5;
const EQ_BANDS: usize = 5;

fn draw_eq(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 190.0),
        egui::Sense::hover(),
    );
    // The handles: every band, on or off — an off band draws hollow at its
    // parked spot, and any gesture on it is first of all "wake up".
    let curve_rect = Rect::from_min_size(rect.min, rect.size());
    let mut nodes = Vec::with_capacity(EQ_BANDS);
    let mut on = [false; EQ_BANDS];
    for b in 0..EQ_BANDS {
        let base = b as u32 * EQ_KNOBS;
        let v = |k: u32| param(&live.face, base + k).map(|p| p.value).unwrap_or(0.5);
        on[b] = v(0) >= 0.5;
        let kind_at = {
            let p = param(&live.face, base + 1);
            let steps = p.map(|p| p.choices.len()).unwrap_or(6).max(2);
            ((v(1) * (steps - 1) as f32).round() as usize).min(steps - 1)
        };
        // The glyphs mirror NodeKind::ALL's order; a band's badge is its
        // shape, so the eye can read the curve's recipe at a glance.
        const GLYPHS: [&str; 6] = ["●", "⌐", "¬", "/", "\\", "○"];
        nodes.push(CurveNode {
            freq_hz: face::CURVE_LO_HZ
                * (face::CURVE_HI_HZ / face::CURVE_LO_HZ).powf(v(2)),
            gain_db: (v(3) * 2.0 - 1.0) * face::CURVE_DB,
            glyph: if on[b] { GLYPHS[kind_at.min(5)] } else { "·" },
        });
    }
    let curve = eq_curve(
        ui,
        st,
        curve_rect,
        &nodes,
        &live.face.curve_db,
        if live.analyzer_db.is_empty() {
            None
        } else {
            Some(&live.analyzer_db)
        },
        &mut live.drag,
    );
    let mut out = None;
    if let Some(act) = curve {
        out = match act {
            CurveAction::Move { node, freq_hz, gain_db } => {
                live.band = node;
                let base = node as u32 * EQ_KNOBS;
                // **BOTH numbers, every frame.** This used to send the
                // frequency whenever it disagreed with the hand by more than
                // 0.002 of the knob's travel and the gain only once it
                // agreed, on the reasoning that "a drag is many frames, and
                // the pair converges in two". The premise is false while the
                // hand is still moving: 0.002 of this log sweep is about a
                // PIXEL, so on any diagonal drag the frequency test never
                // converged, the gain was never sent, and the handle tracked
                // the pointer sideways while refusing to follow it up or
                // down until the hand stopped. The owner: "the eq needs
                // treatment as well, it is not smooth dragging those nodes
                // around."
                //
                // A curve handle is one gesture carrying two numbers, so it
                // says two. Waking a sleeping band still wins the frame — a
                // band that is off has nowhere to be dragged to yet.
                if !on[node] {
                    Some(FaceAction::Set { id: base, value: 1.0 })
                } else {
                    let f = (freq_hz.max(1.0) / face::CURVE_LO_HZ).ln()
                        / (face::CURVE_HI_HZ / face::CURVE_LO_HZ).ln();
                    let g = (gain_db / face::CURVE_DB + 1.0) * 0.5;
                    Some(FaceAction::SetPair {
                        id_a: base + 2,
                        value_a: f.clamp(0.0, 1.0),
                        id_b: base + 3,
                        value_b: g.clamp(0.0, 1.0),
                    })
                }
            }
            CurveAction::Turn { node, steps } => {
                live.band = node;
                let base = node as u32 * EQ_KNOBS;
                let q = param(&live.face, base + 4).map(|p| p.value).unwrap_or(0.5);
                Some(FaceAction::Set {
                    id: base + 4,
                    value: (q + steps * 0.03).clamp(0.0, 1.0),
                })
            }
            CurveAction::Cycle { node } => {
                live.band = node;
                let base = node as u32 * EQ_KNOBS;
                if on[node] {
                    // The ask the control was specified around: a tap walks
                    // the filter shapes.
                    let p = param(&live.face, base + 1);
                    let steps = p.map(|p| p.choices.len()).unwrap_or(6).max(2);
                    let at = p
                        .map(|p| {
                            ((p.value * (steps - 1) as f32).round() as usize)
                                .min(steps - 1)
                        })
                        .unwrap_or(0);
                    let next = (at + 1) % steps;
                    Some(FaceAction::Set {
                        id: base + 1,
                        value: next as f32 / (steps - 1) as f32,
                    })
                } else {
                    Some(FaceAction::Set { id: base, value: 1.0 })
                }
            }
            // A tap chooses which band the rows below serve, and asks the
            // engine for nothing at all.
            CurveAction::Pick { node } => {
                live.band = node;
                None
            }
            // **A double-click puts the whole band back where it shipped**,
            // which includes being off — so the curve still drops, exactly
            // as it always did, and the HANDLE goes home with it.
            //
            // This used to set the on-switch to zero and nothing else. The
            // wave flattened and the node stayed wherever the hand had left
            // it: hollow, silent, and floating twelve dB above a curve it
            // was no longer part of. The owner: "dbl click reset node should
            // make the node jump back to its default position, right now
            // only the wave moves down when reset, leaving the node stranded
            // above/below."
            //
            // Every knob, not just the two that make the position, because
            // "reset" is a word with one meaning and a band left on a shape
            // and a width somebody dialled in is not reset. The numbers come
            // from the pushed parameters' own `default`, so the face never
            // has a second opinion about what shipped — `EQ_FACE_PARAMS` is
            // the only place that is written down.
            CurveAction::Remove { node } => {
                live.band = node;
                let base = node as u32 * EQ_KNOBS;
                let sets: Vec<(u32, f32)> = (0..EQ_KNOBS)
                    .filter_map(|k| {
                        param(&live.face, base + k).map(|p| (base + k, p.default))
                    })
                    .collect();
                if sets.is_empty() {
                    // No parameters pushed yet: the old behaviour is still
                    // the right one, and it needs nothing to read.
                    Some(FaceAction::Set { id: base, value: 0.0 })
                } else {
                    Some(FaceAction::SetMany { sets })
                }
            }
            CurveAction::Add { freq_hz, .. } => {
                // Wake the nearest sleeping band and park it where the hand
                // pointed; with all three awake the tap chose the nearest
                // awake one instead, so this only fires with one to spare.
                let sleeping = (0..EQ_BANDS).find(|b| !on[*b]);
                sleeping.map(|b| {
                    live.band = b;
                    let base = b as u32 * EQ_KNOBS;
                    let f = (freq_hz.max(1.0) / face::CURVE_LO_HZ).ln()
                        / (face::CURVE_HI_HZ / face::CURVE_LO_HZ).ln();
                    // Park first, wake next frame: the wake is the visible
                    // half, so it goes last and the park never flashes at
                    // the old spot.
                    let pf = param(&live.face, base + 2).map(|p| p.value).unwrap_or(0.5);
                    if (f.clamp(0.0, 1.0) - pf).abs() > 0.002 {
                        FaceAction::Set { id: base + 2, value: f.clamp(0.0, 1.0) }
                    } else {
                        FaceAction::Set { id: base, value: 1.0 }
                    }
                })
            }
        };
    }
    ui.add_space(6.0);
    // The rows serve the chosen band: its switch, its shape, and its three
    // numbers — with a band walker on top so the panel never needs fifteen
    // rows to say five things.
    let band = live.band.min(EQ_BANDS - 1);
    let base = band as u32 * EQ_KNOBS;
    // The walker is a VIEW, not a parameter: it steps either way like any
    // other stepped row, but there is no engine number behind it. Home
    // therefore cannot mean "what the DSP says" — it means the first band,
    // which is a real answer and the one the row's hover text is promising.
    // A row that silently dropped the gesture would be a row whose tooltip
    // lied, and this walker is the only stepped row in the suite with
    // nobody behind it to catch the ask.
    match stepped_row(ui, st, None, "Band", &format!("{}", band + 1)) {
        Some(face::StepAsk::By(delta)) => {
            live.band = (band as i32 + delta).rem_euclid(EQ_BANDS as i32) as usize;
        }
        Some(face::StepAsk::Home) => live.band = 0,
        None => {}
    }
    face::keep(&mut out, step_row(ui, st, &live.face, base, None));
    face::keep(&mut out, step_row(ui, st, &live.face, base + 1, Some("Shape")));
    face::keep(&mut out, row(ui, st, &live.face, base + 2));
    face::keep(&mut out, row(ui, st, &live.face, base + 3));
    face::keep(&mut out, row(ui, st, &live.face, base + 4));
    out
}

// ── the IR panel ────────────────────────────────────────────────────────────
// Two halves, modelled on the drumpad: the machine on the left, the browser
// on the right. The owner asked for it in those words — "a whole half window
// modeled just like the drums" — and the shape below is deliberately the
// drumpad's, down to the split, the header, the UP chip and the row height,
// so the two panels read as one family and neither has to be learned twice.

/// The drumpad's own split, reused so the two panels line up. See
/// `drumpad_panel::Layout::new`, which spells the same number inline.
const IR_SPLIT: f32 = 0.52;
/// The gap between the parts, and their inset from the panel edge — the
/// drumpad's `GAP`.
const IR_GAP: f32 = 6.0;
/// The browser's row height and the hairline between rows. The drumpad's
/// numbers: "a fifth taller than the first cut — the owner squinted at 17".
const IR_ROW_H: f32 = 20.0;
const IR_ROW_GAP: f32 = 1.0;
/// The browser's header, where the chips and the path live.
const IR_HEAD_H: f32 = 20.0;
/// The UP chip, and the one that walks home to the IRs folder.
const IR_UP_W: f32 = 24.0;
const IR_HOME_W: f32 = 34.0;
/// The loaded-impulse readout: the LCD bar the name field has always been.
const IR_NAME_H: f32 = 26.0;
/// The Wizard button at the foot of the left half.
const IR_WIZARD_H: f32 = 24.0;
/// **The least the foot may be**, whatever the strip says it wants.
///
/// The strip's height is measured — [`preset_foot_height`] — and a
/// measurement taken from a `Ui` that has not been given a real style yet
/// can come back tiny. A floor under it costs nothing on a panel of any
/// usable height and stops a foot of two points from ever being reserved.
const IR_FOOT_MIN: f32 = 26.0;
/// Narrower than this and the two halves stop being halves: the browser
/// goes UNDER the controls instead of beside them, and takes the whole width
/// while it is there.
///
/// The number is the drumpad's own floor less a little: `drumpad_panel::place`
/// never opens narrower than six hundred points, so a panel that has been
/// dragged well under that is not a drumpad-sized window any more and
/// pretending otherwise buys a hundred-and-eighty-point column of truncated
/// filenames. Stacking gives the same list the FULL width instead, which is
/// what a browser actually wants — impulse names are long and there are
/// never so many that three more rows beat readable ones. Losing the
/// browser entirely at small sizes was never an option: it is the panel's
/// whole point.
const IR_SIDE_BY_SIDE: f32 = 520.0;

/// Every part of the IR panel, from one function.
///
/// The drumpad's `Layout` bargain: the painter, the hit test and the tests
/// all read the same rects, so the header cannot drift off the pane and the
/// rows cannot drift out from under the fingers that press them. Nothing
/// below bakes in a size — the panel is laid out inside whatever rect it is
/// handed, at every width the window can be dragged to.
pub struct IrLayout {
    pub panel: Rect,
    /// Everything above the preset strip.
    pub body: Rect,
    /// The preset strip's room at the foot, which `draw` fills.
    pub foot: Rect,
    /// The left half: the loaded impulse, its controls, the Wizard.
    pub left: Rect,
    /// The LCD bar that names what is loaded — and summons the system file
    /// chooser, which is still the road to an impulse living far away.
    pub name: Rect,
    /// Where the kit rows go.
    pub controls: Rect,
    pub wizard: Rect,
    /// The BYPASS chip, beside the wand at the foot of the left half.
    pub bypass: Rect,
    /// The browser: the pane, its header, the two chips, the list.
    pub browse: Rect,
    pub browse_head: Rect,
    pub browse_up: Rect,
    pub browse_home: Rect,
    pub browse_list: Rect,
    /// Whether the browser is beside the controls or under them.
    pub stacked: bool,
}

impl IrLayout {
    /// The layout for the `Ui` the panel is about to be drawn into: the rect
    /// it has been given, and a foot measured from the preset strip that is
    /// going to land in it.
    ///
    /// The one door `draw_ir` and its tests both go through, so the foot the
    /// layout reserves and the foot the strip actually fills are the same
    /// number by construction rather than by two people agreeing.
    pub fn for_ui(ui: &egui::Ui) -> Self {
        Self::new(ui.available_rect_before_wrap(), preset_foot_height(ui))
    }

    /// `foot` is what the preset strip will cost — see [`preset_foot_height`],
    /// which is where that number comes from on every live path. Passed in
    /// rather than looked up so this stays a pure function of two rectangles
    /// and can be reasoned about at sizes no window ever opens at.
    pub fn new(rect: Rect, foot: f32) -> Self {
        let nothing = Self {
            panel: rect,
            body: Rect::NOTHING,
            foot: Rect::NOTHING,
            left: Rect::NOTHING,
            name: Rect::NOTHING,
            controls: Rect::NOTHING,
            wizard: Rect::NOTHING,
            bypass: Rect::NOTHING,
            browse: Rect::NOTHING,
            browse_head: Rect::NOTHING,
            browse_up: Rect::NOTHING,
            browse_home: Rect::NOTHING,
            browse_list: Rect::NOTHING,
            stacked: false,
        };
        // **An infinite rect is a real answer here.** `available_rect_before_wrap`
        // reports unbounded room to a Ui inside a scroll area, and a panel
        // laid out in one of those would put its foot at infinity and draw
        // nothing anybody could press. Falling back to a workable size is
        // what a layout owes its caller; refusing is not.
        let rect = Rect::from_min_size(
            rect.min,
            egui::vec2(
                if rect.width().is_finite() { rect.width() } else { 640.0 },
                if rect.height().is_finite() { rect.height() } else { 460.0 },
            ),
        );
        if !rect.is_positive() || rect.width() < 80.0 || rect.height() < 80.0 {
            return nothing;
        }
        // The strip at the foot is the panel's, not the browser's: it spans
        // the whole width the way it does on every other face, so the two
        // halves above it stop at its top edge.
        //
        // Capped at a quarter of the panel, because a foot bigger than that
        // is a panel with no body left: on a window dragged down to nothing
        // there is no arrangement that works and the browser is the part
        // worth keeping. Every size a face can actually be opened at is far
        // above that cap.
        let foot_h = foot.max(IR_FOOT_MIN).min(rect.height() * 0.25);
        let body = Rect::from_min_max(
            rect.min,
            egui::pos2(rect.right(), rect.bottom() - foot_h),
        );
        let foot = Rect::from_min_max(
            egui::pos2(rect.left(), body.bottom()),
            rect.max,
        );
        let stacked = rect.width() < IR_SIDE_BY_SIDE;
        let (left, browse) = if stacked {
            // The controls take exactly what they need — the readout, two
            // rows, the Wizard — and the browser takes the rest, so the
            // list is the part that grows with the window.
            let need = (IR_NAME_H + IR_GAP + IR_STACKED_CONTROLS + IR_GAP + IR_WIZARD_H)
                .min(body.height() * 0.62);
            let split = body.top() + need;
            (
                Rect::from_min_max(body.min, egui::pos2(body.right(), split)),
                Rect::from_min_max(
                    egui::pos2(body.left(), split + IR_GAP),
                    body.max,
                ),
            )
        } else {
            let split = body.left() + body.width() * IR_SPLIT;
            (
                Rect::from_min_max(body.min, egui::pos2(split - IR_GAP * 0.5, body.bottom())),
                Rect::from_min_max(
                    egui::pos2(split + IR_GAP * 0.5, body.top()),
                    body.max,
                ),
            )
        };
        // ── the left half ───────────────────────────────────────────────
        let name = Rect::from_min_size(
            left.min,
            egui::vec2(left.width(), IR_NAME_H.min(left.height())),
        );
        let wizard_top = (left.bottom() - IR_WIZARD_H).max(name.bottom() + IR_GAP);
        // **The wand row carries the BYPASS chip beside it.** The foot of the
        // left half is the one strip of this panel that is neither a control
        // nor the browser, and bypass belongs with the doors rather than among
        // the knobs — it is not a parameter of the unit, it is whether the
        // unit is in circuit at all.
        let row = Rect::from_min_max(
            egui::pos2(left.left(), wizard_top),
            egui::pos2(left.right(), left.bottom()),
        );
        let bypass_w = IR_BYPASS_W.min(row.width() * 0.45);
        let bypass = Rect::from_min_max(
            row.min,
            egui::pos2(row.left() + bypass_w, row.bottom()),
        );
        let wizard = Rect::from_min_max(
            egui::pos2((bypass.right() + IR_GAP).min(row.right()), row.top()),
            row.max,
        );
        let controls = Rect::from_min_max(
            egui::pos2(left.left(), name.bottom() + IR_GAP),
            egui::pos2(left.right(), (wizard.top() - IR_GAP).max(name.bottom() + IR_GAP)),
        );
        // ── the browser ─────────────────────────────────────────────────
        let browse_head = Rect::from_min_size(
            browse.min,
            egui::vec2(browse.width(), IR_HEAD_H.min(browse.height())),
        );
        let browse_up = Rect::from_min_size(
            browse_head.min,
            egui::vec2(IR_UP_W.min(browse_head.width()), browse_head.height()),
        );
        let browse_home = Rect::from_min_size(
            egui::pos2(browse_up.right() + 2.0, browse_head.top()),
            egui::vec2(
                IR_HOME_W.min((browse_head.right() - browse_up.right() - 2.0).max(0.0)),
                browse_head.height(),
            ),
        );
        let browse_list = Rect::from_min_max(
            egui::pos2(browse.left(), browse_head.bottom() + 2.0),
            browse.max,
        );
        Self {
            panel: rect,
            body,
            foot,
            left,
            name,
            controls,
            wizard,
            bypass,
            browse,
            browse_head,
            browse_up,
            browse_home,
            browse_list,
            stacked,
        }
    }

    /// The rows the list has room for, top down — however many fit. Row 0
    /// here is entry `ir_scroll` there, exactly as the drumpad's explorer
    /// scrolls its window over a listing the app holds.
    pub fn browse_rows(&self) -> Vec<Rect> {
        if !self.browse_list.is_positive() {
            return Vec::new();
        }
        let step = IR_ROW_H + IR_ROW_GAP;
        let n = ((self.browse_list.height() / step).floor() as usize).min(256);
        (0..n)
            .map(|i| {
                Rect::from_min_size(
                    egui::pos2(
                        self.browse_list.left(),
                        self.browse_list.top() + i as f32 * step,
                    ),
                    egui::vec2(self.browse_list.width(), IR_ROW_H),
                )
            })
            .collect()
    }

    /// **Where an open row menu's rows go**, anchored at the press and
    /// clamped inside the browser pane.
    ///
    /// `mixer_panel::fx_menu_rows`'s bargain, on a different panel: a menu
    /// that overhung its pane would be a menu whose press lands on somebody
    /// else's control — here, the kit rows in the other half — and one that
    /// ran off the bottom of the window would have a row nobody can reach.
    /// So the whole stack is pushed back inside the pane rather than drawn
    /// where the pointer happened to be.
    ///
    /// A pane with no room for the stack answers `Rect::NOTHING`, and the
    /// browser closes the menu rather than drawing one that cannot be
    /// pressed: a menu you can see and cannot dismiss is worse than none.
    pub fn menu_rows(&self, at: egui::Pos2) -> Vec<Rect> {
        let none = vec![Rect::NOTHING; IR_MENU_ROWS];
        if !self.browse.is_positive() {
            return none;
        }
        let n = IR_MENU_ROWS as f32;
        let total = IR_MENU_ROW_H * n + IR_MENU_GAP * (n - 1.0);
        let pane = self.browse.shrink(3.0);
        if pane.width() < 60.0 || pane.height() < total {
            return none;
        }
        let w = IR_MENU_W.min(pane.width());
        let left = at.x.clamp(pane.left(), pane.right() - w);
        let top = at.y.clamp(pane.top(), pane.bottom() - total);
        (0..IR_MENU_ROWS)
            .map(|i| {
                Rect::from_min_size(
                    egui::pos2(left, top + (IR_MENU_ROW_H + IR_MENU_GAP) * i as f32),
                    egui::vec2(w, IR_MENU_ROW_H),
                )
            })
            .collect()
    }
}

/// The row menu's own numbers: a pressing height rather than a reading one
/// (the mixer's insert menu makes the same move, and for the same reason —
/// these are targets, not text), a hairline between rows, and a width wide
/// enough for `Paste "a-long-impulse-name.wav"` without being so wide it
/// cannot sit inside a stacked panel's browser.
/// How wide the BYPASS chip is at the foot of the IR panel, points — or
/// 45% of the row, whichever is less, so a panel dragged narrow gives the
/// wand room rather than two chips that both say nothing.
const IR_BYPASS_W: f32 = 78.0;

const IR_MENU_ROW_H: f32 = 20.0;
const IR_MENU_GAP: f32 = 1.0;
const IR_MENU_W: f32 = 168.0;

/// What the two kit rows need when the panel is stacked rather than split.
/// `slider_row` draws at eighteen points and `ui.horizontal` adds its own
/// spacing; two of them plus that is what the number is.
const IR_STACKED_CONTROLS: f32 = 48.0;

/// **The quiet ink for a row that has a FILL under it.**
///
/// `faint` is a ratio of ink to ground, held at 4.5:1 against the panel it
/// was derived from — and a highlighted row is not that ground. `raised` and
/// `hover` are steps AWAY from the panel in the direction the ink came from,
/// so every step costs `faint` contrast: on Ember and Mono it lands
/// at 2.95:1, under the floor a caption has to clear, and the duration at
/// the right of the loaded impulse's own row — the one row a person is most
/// likely to be reading — is the thing that goes blind.
///
/// The header chips answer the same question by moving the SURFACE: a dead
/// chip loses its raised ground and prints on the well instead. A row cannot
/// do that, because its fill is what SAYS it is the loaded one or the one
/// under the pointer. So the ink moves instead, walking back toward full
/// strength by the least it takes — `recorder_panel::hold_ink`'s move,
/// against a caption's floor rather than a body's, and against the surface
/// the words are actually landing on rather than the one they were derived
/// from.
fn row_faint(st: &FaceStyle, on: egui::Color32) -> egui::Color32 {
    /// A duration at the end of a row is a caption, not body text.
    const FLOOR: f32 = 3.0;
    if crate::recorder_panel::contrast_ratio(st.s.faint, on) >= FLOOR {
        return st.s.faint;
    }
    // Toward `ink`, which is guaranteed to clear both fills — `surface_of`
    // holds `raised` and `hover` at 4.5:1 against it — so this terminates on
    // something readable however far it has to walk.
    for k in 1u8..=12 {
        let t = f32::from(k) / 12.0;
        let mix = |a: u8, b: u8| {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8
        };
        let out = egui::Color32::from_rgb(
            mix(st.s.faint.r(), st.s.ink.r()),
            mix(st.s.faint.g(), st.s.ink.g()),
            mix(st.s.faint.b(), st.s.ink.b()),
        );
        if crate::recorder_panel::contrast_ratio(out, on) >= FLOOR {
            return out;
        }
    }
    st.s.ink
}

/// Where the browser walks when the UP chip is pressed.
///
/// A pure string answer, so the walk can be tested without a disk: the
/// parent of where we stand, and where we stand when there is no parent —
/// the root of a volume has nowhere further up, and a chip that emptied the
/// path would be a chip that lost the browser.
pub fn ir_parent(dir: &str) -> String {
    std::path::Path::new(dir)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_owned())
}

/// **Two paths naming the same place, whatever they are spelled with.**
///
/// The sibling of [`ir_under_root`] and for the same reason: a plain `==` on
/// these strings compares SPELLING, and on Windows the same place has two
/// spellings. `Path` equality compares COMPONENTS, and Windows treats both
/// `/` and `\` as separators, so the two agree there and nothing changes on
/// Unix, where only one of them is a separator in the first place.
///
/// This is not hypothetical here. Every path the browser builds comes out of
/// `PathBuf::join`, which spells with the platform's separator — but
/// `ir_path` is a PERSISTED plugin parameter, so a session saved on macOS or
/// Linux carries `/` into a Windows machine that spells its own `\`. The
/// impulse still LOADS, because `wavread` goes through `Path` and Windows
/// accepts either; what broke was every comparison downstream of it, so the
/// row would not show as loaded and Delete's confirmation would not know it
/// was about to remove the impulse currently playing.
/// **Leave this as a `Path` comparison.** It is one line, and turning it into
/// string work would throw away four normalisations that come free with it and
/// that nobody would think to write by hand. Measured on Windows, rustc 1.97:
///
/// | | |
/// |---|---|
/// | `/m/IRs\Cabs` vs `/m/IRs/Cabs` | equal - the case this exists for |
/// | `C:\m\IRs\` vs `C:\m\IRs` | equal - a trailing separator folds |
/// | `C:\m\\IRs` vs `C:\m\IRs` | equal - a doubled separator folds |
/// | `c:\m\IRs` vs `C:\m\IRs` | equal - `parse_drive` uppercases the letter |
///
/// That last one is deliberate in `std`, not luck: the Windows prefix parser
/// ends `[drive, b':', ..] => Some(drive.to_ascii_uppercase())`.
///
/// **What it does NOT fold is CASE below the prefix**, because `Path` compares
/// `OsStr` bytes: `C:\m\IRs` and `C:\m\irs` are different paths here and the
/// same folder on Windows. Left alone on purpose - case-insensitive comparison
/// is wrong on Linux and usually right on macOS, so the correct answer depends
/// on the FILESYSTEM and no `cfg` can express it, and in practice both sides of
/// every comparison in this panel come from one `read_dir` or one file dialog,
/// which agree on casing.
///
/// **The one place that reasoning is thin is a UNC path.** `std` folds the disk
/// prefix and does NOT fold a UNC one, so `\\srv\Share` and `\\SRV\SHARE`
/// compare unequal while Windows treats them as one location - and an impulse
/// library on a network share is an ordinary studio setup, where two machines
/// can disagree on the casing with nobody hand-editing anything. The MECHANISM
/// is demonstrated; a reachable path is not, so this is a flag rather than a
/// defect. If an IR folder ever lives on a UNC path, start here.
pub fn ir_same(a: &str, b: &str) -> bool {
    std::path::Path::new(a) == std::path::Path::new(b)
}

/// **Whether a path is the IRs folder or somewhere inside it.**
///
/// The line the row menu's two writing verbs are drawn on, and the whole of
/// this panel's answer to "the browser can walk anywhere, so these verbs can
/// be aimed at a file outside the IRs folder".
///
/// **Read anywhere, write only at home.** The browser walks the whole disk
/// on purpose — "you load any irs there" — so at any moment it may be
/// standing in a library somebody bought, unzipped and has one copy of. Copy
/// is fine there: remembering where a file is changes nothing. Delete and
/// Paste are not, and the reason is not that they are risky in general but
/// that they would be this app doing them: a DAW that can erase a file it
/// did not create, out of a folder it was never given, is a DAW nobody can
/// leave pointed at their sample drive. The confirmation in front of Delete
/// guards against a mis-aimed click; it does not grant a mandate.
///
/// The IRs folder is where the Wizard writes and where the panel opens, so
/// it is the one place the app already owns files in — and the road from a
/// foreign library into it is exactly the pair of verbs left live
/// everywhere: copy there, walk home, paste. Nothing a person can reasonably
/// want to do is out of reach; it just goes through their own folder.
///
/// String work, so it stays on this side of the push with the rest of the
/// path arithmetic. `Path::starts_with` compares COMPONENTS, which is what
/// makes `IRs-old` not a child of `IRs`; a `str::starts_with` here would
/// have quietly said it was.
pub fn ir_under_root(path: &str, root: &str) -> bool {
    if path.is_empty() || root.is_empty() {
        // Before the app has said where home is, nothing is home. A default
        // of "yes" here would arm Delete on the first frame of a panel that
        // has not been told anything yet.
        return false;
    }
    std::path::Path::new(path).starts_with(std::path::Path::new(root))
}

/// How many rows the browser's context menu has. Named because the layout,
/// the painter and the tests all count to it.
pub const IR_MENU_ROWS: usize = 3;

/// One row of that menu: the word on it, whether it can be pressed, and the
/// sentence it says on hover.
///
/// **A row that cannot act is drawn dead, never hidden.** The Track menu's
/// own rule, in its own words: "a row that appears only sometimes is a row
/// nobody learns is there". A menu whose length changed with where the
/// browser was standing would teach nobody that Paste exists, and the one
/// question a person actually has — *why can I not delete this?* — is
/// answered by the row itself rather than by nothing at all.
#[derive(Debug, Clone, PartialEq)]
pub struct IrMenuRow {
    pub label: String,
    pub live: bool,
    pub tip: String,
    /// What pressing it asks for. `None` on a dead row.
    pub ask: Option<IrMenuAsk>,
}

/// What a live menu row does. Resolved with the row so the painter never
/// re-derives a path the words were chosen against.
#[derive(Debug, Clone, PartialEq)]
pub enum IrMenuAsk {
    Delete { path: String, loaded: bool },
    Copy { path: String },
    Paste { into: String },
}

/// **The three rows of an open menu, resolved.**
///
/// One function for the words, the enablement and the ask, because the three
/// have to agree: a row that said "Delete" and was live while its ask
/// resolved to nothing would be a menu row that does nothing, and a row
/// greyed for one reason while its hover text gave another is worse than no
/// hover text. The painter draws exactly what comes back and the tests press
/// exactly what comes back.
///
/// `loaded` is the impulse the bay is playing, so Delete can carry the fact
/// the confirmation needs.
pub fn ir_menu_rows(live: &FaceLive, menu: &IrRowMenu, loaded: &str) -> Vec<IrMenuRow> {
    // **The row the menu was opened over, and only if it is still that
    // row.** See [`IrRowMenu`]: the listing moves under an open menu.
    let file = menu
        .entry
        .and_then(|i| live.ir_entries.get(i))
        .filter(|e| !e.dir && e.name == menu.name);
    let target = file.map(|e| {
        std::path::Path::new(&menu.dir)
            .join(&e.name)
            .to_string_lossy()
            .into_owned()
    });
    let home = ir_under_root(&menu.dir, &live.ir_root);
    let dead = |label: &str, tip: &str| IrMenuRow {
        label: label.to_owned(),
        live: false,
        tip: tip.to_owned(),
        ask: None,
    };
    let delete = match (&target, home) {
        (Some(path), true) => IrMenuRow {
            label: "Delete".to_owned(),
            live: true,
            tip: format!("{path}\n\nremove this file from the disk; there is no undo"),
            ask: Some(IrMenuAsk::Delete {
                path: path.clone(),
                loaded: ir_same(&path, loaded),
            }),
        },
        (Some(_), false) => dead(
            "Delete",
            "Tangent only deletes inside its own IRs folder: copy this\n\
             impulse home first if you want to manage it here",
        ),
        (None, _) => dead("Delete", "right-click an impulse to delete it"),
    };
    let copy = match &target {
        Some(path) => IrMenuRow {
            label: "Copy".to_owned(),
            live: true,
            tip: format!("{path}\n\nremember this file, so Paste can put a copy of it\n\
                          in another folder"),
            ask: Some(IrMenuAsk::Copy { path: path.clone() }),
        },
        None => dead("Copy", "right-click an impulse to copy it"),
    };
    let held = std::path::Path::new(&live.ir_clip)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let paste = match (held.is_empty(), home) {
        (false, true) => IrMenuRow {
            label: format!("Paste “{held}”"),
            live: true,
            // **The folder is NAMED**, not called "this folder". Paste
            // always lands where the browser is STANDING, and the menu can
            // be opened over a folder row — so "this folder" is exactly the
            // word somebody would read as the one they right-clicked.
            tip: format!(
                "{}\n\nput a copy in {}. A name already there is never\n\
                 written over: the copy is numbered and the app says which\n\
                 name it got",
                live.ir_clip,
                ir_where(&menu.dir, &live.ir_root)
            ),
            ask: Some(IrMenuAsk::Paste { into: menu.dir.clone() }),
        },
        (true, _) => dead("Paste", "nothing copied yet: Copy an impulse first"),
        (false, false) => dead(
            "Paste",
            "Tangent only writes inside its own IRs folder: walk home\n\
             with the IRs chip and paste there",
        ),
    };
    vec![delete, copy, paste]
}

/// The path the header prints: inside the IRs folder it is written relative
/// to it, because "Cabs/Marshall" says more in the room a header has than
/// the forty characters of absolute path in front of it. Outside, the whole
/// path is the only honest answer — that is the case where a hand needs to
/// know exactly where it has walked to.
pub fn ir_where(dir: &str, root: &str) -> String {
    if ir_same(dir, root) {
        return "IRs".to_owned();
    }
    if !root.is_empty() {
        if let Ok(rel) = std::path::Path::new(dir).strip_prefix(root) {
            return format!("IRs/{}", rel.to_string_lossy());
        }
    }
    dir.to_owned()
}

/// The IR panel: the loaded impulse and its controls on the left, a browser
/// that walks the whole disk on the right.
///
/// The old face was a readout, a flat shelf of whatever the host had found
/// one level down inside `Tangent Media/IRs`, and a name field that opened
/// the system chooser for everything else. The owner's ruling: "it's a
/// legitimate archival tool if you can get it right with the tail... the
/// impulses option is a whole half window modeled just like the drums." So
/// the shelf becomes a real browser with the drumpad's shape and the
/// drumpad's manners — walk into a folder, walk back out with the chip,
/// press a file to LOAD it, the wheel steps the listing — rooted at the IRs
/// folder but free to go anywhere, because "you load any irs there".
///
/// The name bar keeps its click. A browser is the ordinary road; the system
/// chooser is still the short one to a library on another volume, and the
/// two do not compete.
fn draw_ir(ui: &mut egui::Ui, st: &FaceStyle, live: &mut FaceLive) -> Option<FaceAction> {
    let mut out = None;
    let l = IrLayout::for_ui(ui);
    if !l.body.is_positive() {
        return None;
    }
    // Everything above the foot is drawn by hand into `l`; taking the body
    // in one allocation is what keeps this panel from fighting the layout
    // above it.
    ui.allocate_rect(l.body, egui::Sense::hover());
    let bold = |size: f32| egui::FontId::new(size, crate::fonts::courier_bold());

    // What is loaded, said plainly on the glass.
    let loaded = live
        .face
        .extra
        .iter()
        .find(|(k, _)| k == "ir_path")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    // **The name field is a button.** Pressing it raises the system file
    // chooser, because a bought or downloaded impulse library lives wherever
    // it was unzipped and walking there one folder at a time is the long
    // way round. The bar keeps its LCD look — it is still a readout of what
    // is loaded — and only gains a click, a hover cursor and a hover
    // sentence saying so.
    if l.name.is_positive() {
        face::lcd_glass(ui.painter(), l.name, st);
        let shown = if loaded.is_empty() {
            "no impulse loaded: click to load one".to_owned()
        } else {
            std::path::Path::new(&loaded)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(loaded.clone())
        };
        face::lcd_text(
            ui.painter(),
            l.name.left_center() + Vec2::new(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &shown,
            face::fit_mono(l.name.shrink(6.0), &shown, 11.0),
            face::LcdTier::Primary,
            st,
        );
        // The sentence says the panel closes, because it does: the chooser
        // is parented to the main window and this face floats above it, so
        // the face steps aside for the answer. Said out loud rather than
        // left as a surprise — see `dialogs::IR_BROWSE`.
        let hit = ui
            .interact(l.name, ui.id().with("ir-name"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hit = if loaded.is_empty() {
            hit.on_hover_text(
                "load an impulse response from anywhere on disk\n\
                 (this panel steps aside while the chooser is up)",
            )
        } else {
            hit.on_hover_text(format!(
                "{loaded}\n\nclick to load a different impulse\n\
                 (this panel steps aside while the chooser is up)"
            ))
        };
        if hit.clicked() {
            out = Some(FaceAction::BrowseIr);
        }
    }

    // The unit's own two knobs, in a child of the left half so the kit rows
    // lay themselves out exactly as they do on every other face.
    if l.controls.is_positive() {
        let mut sub = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(l.controls)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        for id in 0..=1 {
            face::keep(&mut out, row(&mut sub, st, &live.face, id));
        }
    }

    // **BYPASS, beside the wand.** The switch itself is the mixer's — the
    // same `insert_bypass` flag its bay menu toggles — so this is a second
    // door onto one state. Lit when the unit is OUT of circuit, because that
    // is the condition somebody needs to notice from across the room: a panel
    // whose unit is switched out looked exactly like one that was working.
    if l.bypass.is_positive() {
        let on = live.bypassed;
        let hit = ui.put(
            l.bypass,
            egui::Button::new(
                egui::RichText::new(if on { "BYPASSED" } else { "BYPASS" })
                    .font(bold(9.5))
                    .color(if on { st.s.bg } else { st.s.ink }),
            )
            .fill(if on { st.s.ink } else { st.s.raised }),
        );
        report(ui, Drawn::Bypass, hit.rect);
        if hit
            .on_hover_text(if on {
                "the unit is out of circuit - press to put it back"
            } else {
                "take this unit out of circuit without unloading it"
            })
            .clicked()
        {
            out = Some(FaceAction::SetBypass { on: !on });
        }
    }

    // The wand at the foot of the left half: capturing your own is the
    // point of the folder this browser opens on.
    if l.wizard.is_positive()
        && ui
            .put(
                l.wizard,
                egui::Button::new(
                    egui::RichText::new("Wizard…").font(bold(10.0)).color(st.s.ink),
                )
                .fill(st.s.raised),
            )
            .on_hover_text("capture an impulse from hardware, level-staged and honest")
            .clicked()
    {
        out = Some(FaceAction::OpenWizard);
    }

    face::keep(&mut out, draw_ir_browser(ui, st, live, &l, &loaded));
    // **The cursor is put on the foot LAST, and that is the whole of it.**
    //
    // Claiming the body up front is not enough, because `Ui::put` — which
    // is how the Wizard button is drawn into its rect — advances the cursor
    // after the child, and `Layout::advance_after_rects` SETS the cursor to
    // the child's bottom rather than taking the further of the two. The
    // Wizard sits at the foot of the LEFT HALF, and whenever the panel is
    // stacked the left half ends well above the body does. So the cursor
    // came back up into the middle of the pane and the preset strip drew
    // itself on top of the browser, over the ".." chip, eating its clicks —
    // at every width the face actually opens at, because the face opens
    // stacked.
    //
    // Re-asserting it here means no widget drawn above can move it, whatever
    // order they are drawn in and whatever egui does with the cursor on the
    // way: the last word belongs to the layout.
    ui.advance_cursor_after_rect(l.body);
    out
}

/// The right half: where we stand, the two chips, and the rows.
fn draw_ir_browser(
    ui: &mut egui::Ui,
    st: &FaceStyle,
    live: &mut FaceLive,
    l: &IrLayout,
    loaded: &str,
) -> Option<FaceAction> {
    if !l.browse.is_positive() {
        return None;
    }
    let mut out = None;
    let bold = |size: f32| egui::FontId::new(size, crate::fonts::courier_bold());
    // **Where the rows came from, taken before a chip can move it.** The
    // entries below describe the folder the panel opened the frame in, and a
    // row's path is that folder plus its name. Reading `live.ir_dir` again
    // further down would join a row onto a folder the UP chip had already
    // walked out of, on the one frame between the press and the app's next
    // listing — a browser that loads the wrong file once in a while.
    let dir = live.ir_dir.clone();
    // The pane is a WELL: the surface `surface_of` derives by stepping away
    // from the ink, so a list drawn on it reads at least as well as the
    // panel around it on every theme. The sweep test measures it rather than
    // trusting that sentence.
    ui.painter().rect_filled(l.browse, 2.0, st.s.well);
    ui.painter().rect_stroke(
        l.browse,
        2.0,
        egui::Stroke::new(1.0_f32, st.s.edge),
        egui::StrokeKind::Inside,
    );

    // ── the header: up, home, and where we stand ────────────────────────
    // **A chip that cannot go anywhere says so, and it says it by sitting
    // FLAT.** At a volume's root there is no up, and standing in the IRs
    // folder there is nowhere to go home to; a chip that looked live and did
    // nothing would be the same lie the amp's clipped pedals were.
    //
    // The dead chip loses its raised ground rather than dimming its word,
    // and that is the theme law rather than a preference: `faint` on
    // `raised` measures 2.95:1 on Ember and Mono, which is under the
    // floor a caption has to clear. When the ink cannot clear the surface
    // the SURFACE moves — so it does, onto the well, where the same word
    // reads. It is also the drumpad's own idiom for the same idea: an empty
    // pad sits visibly flatter.
    let chip =
        |ui: &mut egui::Ui, r: Rect, word: &str, id: &str, tip: &str, live: bool| -> bool {
            if !r.is_positive() {
                return false;
            }
            if live {
                ui.painter().rect_filled(r, 2.0, st.s.raised);
            }
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                word,
                bold(10.0),
                if live { st.s.ink } else { st.s.faint },
            );
            if !live {
                return false;
            }
            ui.interact(r, ui.id().with(id), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip)
                .clicked()
        };
    let at_root = ir_same(&live.ir_dir, &live.ir_root);
    let parent = ir_parent(&live.ir_dir);
    if chip(
        ui,
        l.browse_up,
        "..",
        "ir-up",
        "up one folder: the browser goes anywhere on disk",
        parent != live.ir_dir,
    ) {
        live.ir_dir = parent;
        live.ir_scroll = 0;
        // A chip is a gesture like any other, so it spends the reveal — see
        // [`FaceLive::ir_reveal`]. Without this a wish the folder could not
        // honour stands, and the browser scrolls itself somewhere a frame
        // after the hand said where it wanted to be.
        live.ir_reveal = false;
    }
    if chip(
        ui,
        l.browse_home,
        "IRs",
        "ir-home",
        "back to the IRs folder, where the Wizard saves and where this opens",
        !at_root && !live.ir_root.is_empty(),
    ) {
        live.ir_dir = live.ir_root.clone();
        live.ir_scroll = 0;
        live.ir_reveal = false;
    }
    let where_r = Rect::from_min_max(
        egui::pos2(l.browse_home.right() + 6.0, l.browse_head.top()),
        l.browse_head.max,
    );
    if where_r.is_positive() {
        let word = ir_where(&live.ir_dir, &live.ir_root);
        ui.painter().text(
            where_r.left_center(),
            egui::Align2::LEFT_CENTER,
            crate::drumpad_panel::cut_text(ui.painter(), where_r.width(), &word, &bold(10.0)),
            bold(10.0),
            st.s.faint,
        );
        // Cut for the room, whole on the hover: an archival tool has to be
        // able to say exactly where a file came from.
        ui.interact(where_r, ui.id().with("ir-where"), egui::Sense::hover())
            .on_hover_text(&live.ir_dir);
    }

    // ── the wheel walks the listing ─────────────────────────────────────
    // Three rows a NOTCH of accrued intent, the drumpad explorer's own feel:
    // a mouse notch arrives as one big event and a trackpad flick as thirty
    // small ones, and `WheelSteps` is what makes the two mean the same
    // amount of walking.
    let rows = l.browse_rows();
    let over = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| l.browse.contains(p));
    let delta = if over {
        ui.ctx().input(|i| i.raw_scroll_delta.y)
    } else {
        0.0
    };
    let steps = live.ir_wheel.steps(delta);
    // The last page, never past it: scrolling into an empty list is the
    // classic way a browser looks broken with nothing wrong underneath.
    let max_scroll = live.ir_entries.len().saturating_sub(rows.len().max(1));
    if steps != 0 {
        live.ir_scroll = (live.ir_scroll as isize - 3 * steps as isize)
            .clamp(0, max_scroll as isize) as usize;
    }
    live.ir_scroll = live.ir_scroll.min(max_scroll);
    // **A wheel step closes an open menu.** The words on it name a row, and
    // scrolling slides a different row under them — see [`IrRowMenu`]. The
    // stale check further down would catch it, but catching it here is what
    // stops the menu from sitting over a list that has visibly moved.
    if steps != 0 {
        live.ir_menu = None;
        live.ir_reveal = false;
    }

    // ── the impulse the way back came here to show ──────────────────────
    // **Scroll the loaded impulse into view, once, when it can be found.**
    // See [`FaceLive::ir_reveal`]: somebody who has just captured and saved
    // has come back to hear it, and a folder of forty with the new one three
    // screens down is a hunt. It is honoured LATE — after the scroll clamp
    // above and before the rows are drawn — because the answer only exists
    // once the host has bound the file and listed the folder, which is one
    // or two frames after the wish was made.
    if live.ir_reveal && !loaded.is_empty() && !rows.is_empty() {
        let here = std::path::Path::new(loaded).parent();
        if here == Some(std::path::Path::new(&dir)) {
            let name = std::path::Path::new(loaded)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(at) = live.ir_entries.iter().position(|e| !e.dir && e.name == name) {
                // The row lands on screen wherever it already was if it was
                // already showing, and at the top of the window otherwise:
                // a reveal that always scrolled would jump a list somebody
                // is already looking at the right part of.
                if at < live.ir_scroll || at >= live.ir_scroll + rows.len() {
                    live.ir_scroll = at.min(max_scroll);
                }
                live.ir_reveal = false;
            }
        }
    }

    // ── the rows ────────────────────────────────────────────────────────
    if live.ir_entries.is_empty() {
        if let Some(r) = rows.first() {
            ui.painter().text(
                egui::pos2(r.left() + 5.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                crate::drumpad_panel::cut_text(
                    ui.painter(),
                    r.width() - 10.0,
                    if at_root {
                        "no impulses here yet: the Wizard fills this folder"
                    } else {
                        "no impulses in this folder"
                    },
                    &bold(10.0),
                ),
                bold(10.0),
                st.s.faint,
            );
        }
    }
    // **The walk is decided after the loop, never inside it.** Two reasons,
    // and both have bitten this app before. A row that changed `ir_dir`
    // mid-list would leave the rows under it joined onto a folder they did
    // not come from; and returning early would stop DRAWING them on the
    // frame the press landed, which is the strobe
    // `face::a_dragged_row_never_moves_the_rows_under_it` was written for —
    // a widget that is absent every other frame cannot be double-clicked
    // and looks like a list that flinches.
    let mut walk_to: Option<String> = None;
    // **Nothing under an open menu answers a press.**
    //
    // The alternative is to draw the menu on top and trust egui to resolve
    // the overlap, and that is a bet this panel does not need to take: the
    // rows are still DRAWN (the strobe rule above), they simply stop being
    // interactive while a menu names one of them. It also happens to be the
    // right behaviour — a click on the list with a menu up means "not that,
    // then", not "load this one instead".
    let menu_up = live.ir_menu.is_some();
    // **The list's own ground, registered BEFORE the rows.** egui hands a
    // press to the last widget registered over the point, so a background
    // added after the rows would eat every one of their clicks. It is here
    // for the secondary press on EMPTY space, which is not a mistake to
    // swallow: Paste has to be reachable in a folder with nothing in it.
    let ground = (!menu_up).then(|| {
        ui.interact(l.browse_list, ui.id().with("ir-list"), egui::Sense::click())
    });
    let mut open_menu: Option<IrRowMenu> = None;
    for (i, r) in rows.iter().enumerate() {
        let Some(e) = live.ir_entries.get(live.ir_scroll + i) else {
            break;
        };
        let path = std::path::Path::new(&dir)
            .join(&e.name)
            .to_string_lossy()
            .into_owned();
        let here = !e.dir && ir_same(&path, loaded);
        let hit = (!menu_up)
            .then(|| ui.interact(*r, ui.id().with(("ir-row", i)), egui::Sense::click()));
        let hovered = hit.as_ref().is_some_and(egui::Response::hovered);
        // **The row's own surface, named once**: the loaded impulse wears
        // the raised ground, the row under the pointer the hover shade, and
        // everything else is the pane it is drawn on. Both the fill and the
        // ink below read this, because ink is a property of the surface it
        // lands on and never of the row it came from.
        let under = if here {
            st.s.raised
        } else if hovered {
            st.s.hover
        } else {
            st.s.well
        };
        if here || hovered {
            ui.painter().rect_filled(*r, 1.5, under);
        }
        // A folder wears the pointing triangle the drumpad's explorer uses,
        // so the two lists are read the same way. The duration sits at the
        // right end where a column of them lines up; a folder has none and
        // a file nobody has measured says nothing rather than "0.0s".
        let tail = if e.dir || e.seconds <= 0.0 {
            String::new()
        } else {
            format!("{:.1}s", e.seconds)
        };
        let quiet = row_faint(st, under);
        let tail_w = if tail.is_empty() {
            0.0
        } else {
            ui.painter()
                .layout_no_wrap(tail.clone(), bold(10.0), quiet)
                .rect
                .width()
                + 8.0
        };
        let word = if e.dir {
            format!("\u{25B8} {}", e.name)
        } else {
            e.name.clone()
        };
        ui.painter().text(
            egui::pos2(r.left() + 5.0, r.center().y),
            egui::Align2::LEFT_CENTER,
            crate::drumpad_panel::cut_text(
                ui.painter(),
                (r.width() - 10.0 - tail_w).max(0.0),
                &word,
                &bold(11.0),
            ),
            bold(11.0),
            st.s.ink,
        );
        if !tail.is_empty() {
            ui.painter().text(
                egui::pos2(r.right() - 5.0, r.center().y),
                egui::Align2::RIGHT_CENTER,
                &tail,
                bold(10.0),
                quiet,
            );
        }
        // A menu is up, so this row was drawn and nothing more — the rest of
        // the body is the interaction it does not have this frame.
        let Some(hit) = hit else { continue };
        let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        // **A folder is not promised the three verbs**, because two of them
        // are dead over one: an impulse can be deleted and copied and a
        // folder cannot. Saying so here rather than letting the menu say it
        // — the menu still opens, and still explains itself — because a
        // tooltip that offers what the next click will grey out is the sort
        // of small lie that makes a whole panel feel untrustworthy.
        let hit = hit.on_hover_text(if e.dir {
            format!("{}\n\nclick to walk in\n\nright-click for the impulse menu", e.name)
        } else {
            format!(
                "{path}\n\nclick to load this impulse\n\nright-click to delete, copy \
                 or paste"
            )
        });
        // **The secondary press opens the menu over THIS row**, carrying the
        // name and the folder it was opened in so the verbs cannot be handed
        // a different file later. See [`IrRowMenu`].
        // **And the Delete key, on the row under the pointer.**
        //
        // The owner asked for it beside the menu — "delete key should work
        // too" — and the row under the pointer is the right target for the
        // same reason the right-click's is: this browser has no selection to
        // aim at. A press LOADS, so a selection would either fight the load
        // or shadow it; the pointer is already how the user says which file
        // they mean, and hovering one is the gesture they are making when
        // they reach for the key.
        //
        // It goes through the same `DeleteIr` the menu's row does, so it
        // lands on the same confirmation with the same file named in it —
        // which is what makes a key that deletes safe to offer at all. Dead
        // over a folder and outside the IRs folder, exactly as the menu row
        // is; `ir_menu_rows` decides that once and this asks it rather than
        // re-deriving the rule.
        if !e.dir
            && hit.hovered()
            && ui.input(|inp| {
                inp.key_pressed(egui::Key::Delete) || inp.key_pressed(egui::Key::Backspace)
            })
            && ir_under_root(&dir, &live.ir_root)
        {
            out = Some(FaceAction::DeleteIr {
                path: path.clone(),
                loaded: here,
            });
        }
        if hit.secondary_clicked() {
            open_menu = Some(IrRowMenu {
                entry: Some(live.ir_scroll + i),
                name: e.name.clone(),
                dir: dir.clone(),
                at: hit.interact_pointer_pos().unwrap_or_else(|| r.left_top()),
            });
        } else if hit.clicked() {
            if e.dir {
                walk_to = Some(path);
            } else if !here {
                // **A browser, not a picker.** One press loads; there is no
                // OK button to hunt for, and the readout above says what
                // took.
                out = Some(FaceAction::PickIr { path });
                // And the press spends the reveal: the loaded impulse is
                // about to be the one under the pointer.
                live.ir_reveal = false;
            }
        }
    }
    // The empty space below the rows answers the same press, with no file
    // under it: Delete and Copy come up dead and say why, and Paste — the
    // one verb that is about the FOLDER — is live.
    if let Some(g) = ground {
        if open_menu.is_none() && g.secondary_clicked() {
            open_menu = Some(IrRowMenu {
                entry: None,
                name: String::new(),
                dir: dir.clone(),
                at: g
                    .interact_pointer_pos()
                    .unwrap_or_else(|| l.browse_list.left_top()),
            });
        }
    }
    let fresh = open_menu.is_some();
    if let Some(m) = open_menu {
        live.ir_menu = Some(m);
        // A hand that has started aiming at rows does not need the panel
        // scrolling itself somewhere else underneath it.
        live.ir_reveal = false;
    }
    if let Some(into) = walk_to {
        live.ir_dir = into;
        live.ir_scroll = 0;
        live.ir_reveal = false;
    }
    // More below? A quiet count, so a long folder says so — the drumpad's
    // own marker, for the same reason.
    let shown = live.ir_scroll + rows.len();
    if live.ir_entries.len() > shown {
        ui.painter().text(
            egui::pos2(l.browse.right() - 4.0, l.browse.bottom() - 3.0),
            egui::Align2::RIGHT_BOTTOM,
            format!("+{}", live.ir_entries.len() - shown),
            bold(8.0),
            st.s.faint,
        );
    }
    // Last, so it is on top of everything it covers — and registered last,
    // which is what makes its presses beat the pane under it.
    face::keep(&mut out, draw_ir_menu(ui, st, live, l, loaded, fresh));
    out
}

/// **The row menu: three verbs over the browser.**
///
/// Drawn and hit-tested here rather than through egui's own context menu,
/// because this app hand-draws its menus — the mixer's insert menu is rows
/// painted over the strip, the arrangement's is a dialog — and a popup with
/// egui's stock frame inside a themed face would be the one surface in the
/// panel wearing somebody else's paint.
///
/// **Every colour is measured on the surface it lands on.** The stack sits
/// on `raised` (the ground the header chips already use, held at 4.5:1
/// against `ink` by `surface_of`), a live row under the pointer moves to
/// `hover`, and a DEAD row's word takes [`row_faint`] against whichever of
/// the two it is actually on — the same walk the browser's own durations
/// take, and for the same reason: `faint` measures 2.95:1 on `raised` on
/// Ember and Mono, which is under the floor a caption has to clear.
fn draw_ir_menu(
    ui: &mut egui::Ui,
    st: &FaceStyle,
    live: &mut FaceLive,
    l: &IrLayout,
    loaded: &str,
    fresh: bool,
) -> Option<FaceAction> {
    let Some(menu) = live.ir_menu.clone() else {
        return None;
    };
    // **A menu whose folder has moved is not this menu.** The chips above
    // still walk while it is open, and the words on a menu opened in
    // `IRs/Cabs` mean nothing standing in `IRs`. Closing is the whole
    // answer: nothing was done, and the hand can press again on a row it
    // can see.
    if menu.dir != live.ir_dir {
        live.ir_menu = None;
        return None;
    }
    let rects = l.menu_rows(menu.at);
    if rects.iter().any(|r| !r.is_positive()) {
        // No room to draw it, so no menu — see `IrLayout::menu_rows`.
        live.ir_menu = None;
        return None;
    }
    let rows = ir_menu_rows(live, &menu, loaded);
    let bold = |size: f32| egui::FontId::new(size, crate::fonts::courier_bold());
    let bounds = rects
        .iter()
        .fold(Rect::NOTHING, |a, r| a.union(*r))
        .expand(2.0);
    ui.painter().rect_filled(bounds, 2.0, st.s.raised);
    ui.painter().rect_stroke(
        bounds,
        2.0,
        egui::Stroke::new(1.0_f32, st.s.edge),
        egui::StrokeKind::Inside,
    );
    let mut out = None;
    let mut close = false;
    for (i, (r, row)) in rects.iter().zip(rows.iter()).enumerate() {
        let hit = ui.interact(*r, ui.id().with(("ir-menu", i)), egui::Sense::click());
        let on = if row.live && hit.hovered() {
            st.s.hover
        } else {
            st.s.raised
        };
        if row.live && hit.hovered() {
            ui.painter().rect_filled(*r, 1.5, on);
        }
        ui.painter().text(
            egui::pos2(r.left() + 6.0, r.center().y),
            egui::Align2::LEFT_CENTER,
            crate::drumpad_panel::cut_text(
                ui.painter(),
                (r.width() - 12.0).max(0.0),
                &row.label,
                &bold(11.0),
            ),
            bold(11.0),
            if row.live { st.s.ink } else { row_faint(st, on) },
        );
        let hit = if row.live {
            hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            hit
        };
        let hit = hit.on_hover_text(&row.tip);
        // A DEAD row swallows its press and stays put, which is deliberate:
        // it is the one row somebody has a question about, and closing the
        // menu out from under the sentence that answers it would mean
        // opening it again to read the rest.
        if hit.clicked() {
            if let Some(ask) = row.ask.clone() {
                close = true;
                out = Some(match ask {
                    IrMenuAsk::Delete { path, loaded } => {
                        FaceAction::DeleteIr { path, loaded }
                    }
                    IrMenuAsk::Copy { path } => FaceAction::CopyIr { path },
                    IrMenuAsk::Paste { into } => FaceAction::PasteIr { into },
                });
            }
        }
    }
    // **A press anywhere else dismisses it**, the mixer's manner. Read off
    // the raw pointer rather than a scrim widget, because a scrim big enough
    // to catch every press would also have to sit under the menu and over
    // the rows, and this panel has just gone to some trouble to have no
    // ambiguous overlaps in it at all.
    //
    // **Never on the frame the menu opened**, which is belt to the clamp's
    // braces rather than the thing holding the trousers up. The press that
    // opens a menu is itself a press, and it arrives with the release in the
    // same frame often enough — so the rule above would be asked whether
    // that press landed away from a menu that did not exist when it was
    // made.
    //
    // It never has, and cannot: `IrLayout::menu_rows` clamps the stack with
    // `at.clamp(pane.min, pane.max - size)`, so whenever the clamp moves the
    // stack it moves it far enough that the far edge reaches the pointer, and
    // the opening press is by construction inside the pane. An earlier note
    // here claimed the opposite — that a corner right-click lands outside the
    // menu it just summoned — and it is worth correcting rather than
    // deleting, because the guard reads as load-bearing and is not.
    // `the_ir_parts_come_from_one_layout`'s neighbour pins the containment
    // from five corners of the pane.
    if !close && !fresh {
        let away = ui
            .ctx()
            .pointer_interact_pos()
            .is_none_or(|p| !bounds.contains(p));
        if away && ui.input(|i| i.pointer.any_click()) {
            close = true;
        }
    }
    if close {
        live.ir_menu = None;
    }
    out
}

// ── the analyzer ────────────────────────────────────────────────────────────

/// Where the analyzer rests.
const FLOOR_DB: f32 = -90.0;

/// The analyzer with nothing to hear: every point a frame's fall nearer the
/// floor. All of it, for a face the tap is not on, and the first half of
/// [`analyzer_tick`] for the one it is.
pub fn analyzer_fall(held_db: &mut Vec<f32>, dt: f32) {
    if held_db.len() != face::CURVE_POINTS {
        held_db.clear();
        held_db.resize(face::CURVE_POINTS, FLOOR_DB);
    }
    let decay = 20.0 * dt.clamp(0.0, 0.25);
    for v in held_db.iter_mut() {
        *v = (*v - decay).max(FLOOR_DB);
    }
}

/// Update a peak-held spectrum from the tap ring, on the kit's log grid.
///
/// A ~43 Hz-resolution Hann window at 48 k: coarse under 100 Hz and honest
/// everywhere the EQ's decisions live. Hand-rolled radix-2, the same forty
/// lines `stretch.rs` keeps for the same licensing reason. Peaks fall at
/// ~20 dB/s so a transient stays readable for a beat without smearing the
/// picture.
pub fn analyzer_tick(
    ring: &crate::tapring::TapRing,
    held_db: &mut Vec<f32>,
    dt: f32,
) {
    const N: usize = 2048;
    analyzer_fall(held_db, dt);
    if ring.frames() < N {
        return;
    }
    let mut re = [0.0f32; N];
    let mut im = [0.0f32; N];
    for i in 0..N {
        // Hann, because a rectangle's leakage floor buries quiet partials —
        // the bench's hardest-won lesson, applied to the picture too.
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
        re[i] = ring.mono_back(N - 1 - i) * w;
    }
    fft(&mut re, &mut im);
    let rate = ring.rate().max(8_000.0);
    // Log-grid bins: each grid point takes the loudest FFT bin in its span,
    // which is what a peak analyzer is.
    let half = N / 2;
    let to_db = |p: f32| 10.0 * (p.max(1e-12)).log10();
    // Single-sided amplitude, normalised for the window's coherent gain.
    let norm = 2.0 / (N as f32 * 0.5);
    for (g, out) in held_db.iter_mut().enumerate() {
        let f0 = face::CURVE_LO_HZ
            * (face::CURVE_HI_HZ / face::CURVE_LO_HZ)
                .powf(g as f32 / (face::CURVE_POINTS - 1) as f32);
        let f1 = face::CURVE_LO_HZ
            * (face::CURVE_HI_HZ / face::CURVE_LO_HZ)
                .powf((g + 1) as f32 / (face::CURVE_POINTS - 1) as f32);
        let b0 = ((f0 / rate * N as f32) as usize).clamp(1, half - 1);
        let b1 = ((f1 / rate * N as f32) as usize).clamp(b0, half - 1);
        let mut peak = 0.0f32;
        for b in b0..=b1 {
            let a = (re[b] * re[b] + im[b] * im[b]).sqrt() * norm;
            peak = peak.max(a);
        }
        let db = to_db(peak * peak).max(FLOOR_DB);
        if db > *out {
            *out = db;
        }
    }
}

/// In-place radix-2, power-of-two length. The forty lines, kept here rather
/// than a crate for the reason `stretch.rs` wrote down: a dependency costs a
/// THIRD-PARTY-LICENSES diff at release time and this does not.
pub(crate) fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two());
    let mut j = 0usize;
    for i in 0..n {
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
        let mut m = n >> 1;
        while m >= 1 && j & m != 0 {
            j ^= m;
            m >>= 1;
        }
        j |= m;
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        let (ws, wc) = ang.sin_cos();
        for start in (0..n).step_by(len) {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..len / 2 {
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nwr = wr * wc - wi * ws;
                wi = wr * ws + wi * wc;
                wr = nwr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The analyzer's transform finds a tone where it is and nowhere else —
    /// the ruler is only as honest as its marks.
    #[test]
    fn the_analyzer_fft_finds_a_tone_at_its_own_bin() {
        const N: usize = 2048;
        let mut re = [0.0f32; N];
        let mut im = [0.0f32; N];
        let bin = 100;
        for i in 0..N {
            re[i] = (std::f32::consts::TAU * bin as f32 * i as f32 / N as f32).cos();
        }
        fft(&mut re, &mut im);
        let mag =
            |b: usize| (re[b] * re[b] + im[b] * im[b]).sqrt();
        let peak = mag(bin);
        assert!((peak - N as f32 / 2.0).abs() < 1.0, "peak {peak}");
        for b in [10usize, 50, 200, 500] {
            assert!(mag(b) < peak * 1e-3, "leak at bin {b}: {}", mag(b));
        }
    }

    /// A tone fed through the whole analyzer lands on the grid point that
    /// owns its frequency, at about its true level, and decays when it
    /// stops — peak-hold, not paint-forever.
    #[test]
    fn the_analyzer_hears_a_tone_then_lets_it_fall() {
        let mut ring = crate::tapring::TapRing::new(48_000.0);
        let hz = 1_000.0;
        let frames: Vec<f32> = (0..4096)
            .flat_map(|i| {
                let s =
                    0.5 * (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin();
                [s, s]
            })
            .collect();
        ring.tick(&frames);
        let mut held = Vec::new();
        analyzer_tick(&ring, &mut held, 0.016);
        let grid_at = |f: f32| {
            ((f / face::CURVE_LO_HZ).ln()
                / (face::CURVE_HI_HZ / face::CURVE_LO_HZ).ln()
                * (face::CURVE_POINTS - 1) as f32)
                .round() as usize
        };
        let at = grid_at(hz);
        let there = held[at.saturating_sub(1)..=(at + 1).min(held.len() - 1)]
            .iter()
            .fold(f32::MIN, |a, b| a.max(*b));
        // 0.5 amplitude is about -6 dB; the Hann and binning cost a little.
        assert!(there > -12.0, "the tone read {there} dB");
        let far = held[grid_at(8_000.0)];
        assert!(far < there - 30.0, "8 kHz read {far} dB against {there}");
        // And it falls once the input stops arriving — silence pushes the
        // tone out of the window, and the hold decays instead of repainting.
        let before = there;
        ring.tick(&vec![0.0f32; 4096 * 2]);
        for _ in 0..10 {
            analyzer_tick(&ring, &mut held, 0.1);
        }
        let after = held[at];
        assert!(after <= before - 15.0, "held {before} → {after}, no decay");
    }

    /// The suite table and the face router agree with themselves.
    #[test]
    fn every_suite_unit_routes_to_a_face() {
        for (path, name, about) in SUITE_UNITS {
            let (n, a) = suite_unit(path).expect("routes");
            assert_eq!(n, name);
            assert_eq!(a, about);
            assert!(!about.is_empty());
        }
        assert!(suite_unit("@tangent-nonsense").is_none());
    }

    /// **Build a fixture path the way the panel builds a real one.**
    ///
    /// The browser joins with `PathBuf::join`, which spells with the
    /// PLATFORM's separator. A fixture written `format!("/m/IRs/{name}")`
    /// spells with `/` on every platform, so on Windows the two disagreed and
    /// four of these tests failed on their own fixture rather than on the
    /// panel. Joining here the same way production joins is what makes the
    /// comparison mean something on all four.
    fn ir_join(dir: &str, name: &str) -> String {
        std::path::Path::new(dir)
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    /// **A session carried from another platform still knows what is loaded.**
    ///
    /// `ir_path` is a persisted plugin parameter, so a song saved on macOS or
    /// Linux arrives on Windows spelling its paths with `/` while everything
    /// the browser builds there spells `\`. The impulse LOADS either way -
    /// `wavread` goes through `Path` and Windows accepts both - so the bug was
    /// invisible in the sound and visible only in the panel: the row would not
    /// wear the loaded fill, the home chip would not know it was home, the
    /// header would print an absolute path instead of `IRs`, and Delete's
    /// confirmation would not know it was about to remove the impulse that was
    /// playing.
    ///
    /// **The mixed-spelling half of this asserts something DIFFERENT on each
    /// platform, deliberately.** The Windows tester's point, and it was a fair
    /// one: written only as "these two are equal", the whole test is a
    /// tautology on macOS and Linux, where the two spellings are already the
    /// same string - so it would read as coverage on the machine this suite is
    /// usually run on while only Windows was actually checking anything.
    ///
    /// So the backslash case is asserted BOTH ways. On Windows `\` is a
    /// separator and the two name one place. On Unix it is an ordinary
    /// character in a filename, so they are genuinely different paths, and
    /// asserting they stay different is worth as much: it is what would catch
    /// somebody "fixing" this by normalising separators by hand, which would
    /// silently merge two real, distinct Unix filenames.
    #[test]
    fn a_path_from_another_platform_names_the_same_impulse() {
        // The spelling a Windows browser builds, against the spelling a
        // session saved elsewhere carries.
        let built = ir_join("/m/IRs", "Cabs");
        assert!(ir_same(&built, "/m/IRs/Cabs"), "{built} is not /m/IRs/Cabs");
        assert!(ir_same("/m/IRs", "/m/IRs"), "a path is not itself");

        // The literal mixed spelling, which is the case that only ARISES on
        // Windows - and the only assertion in here with teeth on both.
        #[cfg(windows)]
        assert!(
            ir_same("/m/IRs\\Cabs", "/m/IRs/Cabs"),
            "a backslash is a separator on Windows and these name one place"
        );
        #[cfg(not(windows))]
        assert!(
            !ir_same("/m/IRs\\Cabs", "/m/IRs/Cabs"),
            "a backslash is a FILENAME character here; merging these would \
             collapse two real and different paths"
        );

        // And the three panel answers that hang off it.
        assert_eq!(ir_where(&built, "/m/IRs"), "IRs/Cabs");
        assert_eq!(ir_where("/m/IRs", "/m/IRs"), "IRs");
        assert!(ir_under_root(&built, "/m/IRs"), "{built} is not under its root");

        // Still not equal to a DIFFERENT place: the fix must not make every
        // path match every other one, which is the way a separator-blind
        // compare usually goes wrong.
        assert!(!ir_same("/m/IRs/Cabs", "/m/IRs/Rooms"));
        assert!(!ir_same("/m/IRs-old", "/m/IRs"));
        assert!(!ir_under_root("/m/IRs-old/x.wav", "/m/IRs"), "IRs-old is not inside IRs");
    }

    // ── the panels fit the rooms they are given ─────────────────────────

    fn a_test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, crate::fonts::FontChoice::default(), None);
        crate::fonts::apply_text_styles(&ctx);
        ctx
    }

    fn a_test_style() -> FaceStyle {
        let set = crate::settings::Settings::default();
        let p = crate::recorder_panel::palette(&set);
        FaceStyle::new(p.bg, p.lcd, p.lcd_face)
    }

    /// A face of `n` plain rows, with everything the four hand-built panels
    /// read pushed into it — a saved preset, a full pedalboard, a folder of
    /// impulses — so a width sweep exercises the widest thing each face can
    /// ever be asked to draw rather than its emptiest.
    fn a_full_face(path: &str, n: usize) -> FaceLive {
        FaceLive {
            face: BuiltinFace {
                path: path.to_owned(),
                params: (0..n)
                    .map(|i| BuiltinFaceParam {
                        id: i as u32,
                        symbol: format!("p{i}"),
                        name: format!("KNOB {i}"),
                        units: "%".to_owned(),
                        default: 0.25,
                        reading: "50%".to_owned(),
                        choices: Vec::new(),
                        steps: 0,
                        value: 0.5,
                    })
                    .collect(),
                notes: crate::faces_tape::longest_notes(),
                ..Default::default()
            },
            // The longest label a pedal chip can carry — `pedal_label` cuts
            // at ten characters, so this is the worst case by construction.
            pedals: Some(std::array::from_fn(|_| "compresso\u{2026}".to_owned())),
            preset_rows: vec![PresetRow {
                name: "a saved sound".to_owned(),
                path: "/p/a.tanfx".to_owned(),
                ..Default::default()
            }],
            preset_name: "typed".to_owned(),
            ir_root: "/m/IRs".to_owned(),
            ir_dir: "/m/IRs".to_owned(),
            ir_entries: a_folder(),
            // The longest line the tape's pointer can say: both times at
            // their longest reading, nine point nine nine seconds.
            start_stop: Some(crate::motor::StartStop::new(true, 9.99, 9.99)),
            ..Default::default()
        }
    }

    /// **The style the faces are actually drawn under.**
    ///
    /// `dialogs::apply_theme` widens `button_padding` to the twelve-by-four
    /// every dialog in this app wears, and that number decides where the
    /// preset strip wraps: at egui's own four-by-one it holds one line down
    /// to about two hundred and twenty points, and at the dialog's it gives
    /// up around two hundred and ninety-six. Both are swept, because the
    /// point of measuring the foot rather than naming it is that the answer
    /// follows the style rather than a width somebody wrote down once.
    fn padded(ctx: &egui::Context, pad: Vec2) {
        ctx.style_mut(|s| s.spacing.button_padding = pad);
    }

    /// The layout the IR panel will actually be drawn with in a `w` × `h`
    /// window — the same door `draw_ir` goes through, so a test that presses
    /// at `l.browse_up.center()` presses the chip that is really there.
    ///
    /// It has to be this rather than `IrLayout::new(rect, ..)` with a foot
    /// of the test's own choosing: the foot is measured off the live `Ui`,
    /// and a test that guessed it would be testing a panel the app never
    /// draws.
    fn ir_layout(ctx: &egui::Context, size: Vec2) -> IrLayout {
        let mut out = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| out = Some(IrLayout::for_ui(ui)));
            },
        );
        out.expect("the panel was never laid out")
    }

    /// A folder with both kinds of row in it, one of them named far longer
    /// than any column could hold.
    fn a_folder() -> Vec<IrEntry> {
        let mut v = vec![
            IrEntry { name: "Cabs".to_owned(), dir: true, seconds: 0.0 },
            IrEntry { name: "Halls".to_owned(), dir: true, seconds: 0.0 },
        ];
        v.push(IrEntry {
            name: "a-genuinely-absurd-impulse-response-file-name-from-somebody-\
                   elses-library-2024-remaster.wav"
                .to_owned(),
            dir: false,
            seconds: 12.75,
        });
        for i in 0..30 {
            v.push(IrEntry {
                name: format!("cab-{i:02}.wav"),
                dir: false,
                seconds: 0.5,
            });
        }
        v
    }

    /// Draw `body` into a `w` × `h` panel and report the right-hand edge of
    /// the space it took and of the furthest thing it painted.
    ///
    /// Both numbers matter and they fail differently. `min_rect` catches a
    /// row that asked for more room than the panel has — the layout fault —
    /// and the shape sweep catches a widget that was allocated correctly and
    /// then painted past its allocation, which is what a button whose text
    /// will not fit does. egui CLIPS the second kind, so it leaves no trace
    /// at all in the picture except the part that is missing.
    fn extent(
        ctx: &egui::Context,
        w: f32,
        h: f32,
        body: &mut dyn FnMut(&mut egui::Ui),
    ) -> (Rect, Rect) {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, h));
        let mut took = Rect::NOTHING;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        took = ui.scope(&mut *body).response.rect;
                    });
            },
        );
        let mut painted = Rect::NOTHING;
        for cs in &out.shapes {
            let b = cs.shape.visual_bounding_rect();
            if b.is_positive() && b.max.is_finite() {
                painted = painted.union(b);
            }
        }
        (took, painted)
    }

    /// **Nothing runs off the right-hand edge, at any width the window can
    /// be.** The owner's report was "menus that are cut off in them (cut off
    /// on the right side): Imager, Amp", and both were the same shape of
    /// fault: a row built out of fixed numbers instead of shares of the room
    /// it was handed. The preset strip wanted a flat 330 points — more than
    /// the Imager's whole 340-point window less its margins — and the amp's
    /// seven pedal chips wanted about 480, because a button cannot be sized
    /// below its own text. Every other face wore the same strip and lost the
    /// Save button the moment its window was dragged in.
    ///
    /// So the sweep is every face, from the narrowest a dialog can be
    /// dragged to (the 320-point floor, less the plugin margin) out to a
    /// width nobody will ever use, and it asks the two questions separately.
    #[test]
    fn no_face_runs_off_the_right_of_the_rect_it_is_given() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let mut bad: Vec<String> = Vec::new();
        for (path, n) in [
            ("@tangent-eq", 15usize),
            ("@tangent-imager", 3),
            ("@tangent-comp", 7),
            ("@tangent-amp", crate::faces_amp::ID_CEILING),
            ("@tangent-ir", 2),
            (crate::faces_tape::TAPE_PATH, crate::faces_tape::ID_CEILING),
            // The generic rows, on a sentinel no unit is, so the renderer
            // most of the shelf wears is still swept now the tape that used
            // to stand in for it has a panel of its own.
            (face::fit::GENERIC_ROWS, 8),
            ("@tangent-bitcrush", 6),
            ("@tangent-phaser", 6),
            (crate::faces_verb::VERB_PATH, crate::faces_verb::ID_CEILING),
        ] {
            for w in [200.0f32, 296.0, 316.0, 376.0, 446.0, 516.0, 900.0, 1400.0] {
                let mut live = a_full_face(path, n);
                let (took, painted) = extent(&ctx, w, 900.0, &mut |ui| {
                    let _ = draw(ui, &st, &mut live);
                });
                // A point of slack: egui justifies a widget to a fractional
                // width and rounds the galley it lays out inside it, so a
                // sub-pixel overhang is arithmetic, not a cut-off menu. The
                // faults this pins ran to eighty points and more.
                if took.right() > w + 1.0 {
                    bad.push(format!("{path} at {w}: took {:.1}", took.right()));
                }
                if painted.right() > w + 1.0 {
                    bad.push(format!("{path} at {w}: painted to {:.1}", painted.right()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "content escapes the panel:\n  {}",
            bad.join("\n  ")
        );
    }

    // ── the IR panel ────────────────────────────────────────────────────

    /// **Every part of the IR panel comes from one layout**, so the header
    /// cannot drift off its pane, the UP chip cannot drift out of the
    /// header, and a row cannot drift out from under the finger pressing it.
    /// `shell::the_chrome_parts_come_from_one_layout`'s bargain, on the
    /// panel the drumpad's shape was borrowed for.
    #[test]
    fn the_ir_parts_come_from_one_layout() {
        for (w, h, foot) in [
            (1160.0f32, 700.0f32, 30.0f32), // the widest the drumpad ever opens
            (1000.0, 620.0, 30.0),          // a drumpad-sized window
            (620.0, 420.0, 30.0),
            (520.0, 360.0, 30.0), // the last width that still splits
            (519.0, 360.0, 30.0), // and the first that stacks
            (400.0, 300.0, 30.0),
            (296.0, 300.0, 56.0), // the narrowest a dialog can be dragged to,
            (296.0, 300.0, 30.0), // where the strip wraps and where it does not
            (200.0, 200.0, 56.0),
            (200.0, 200.0, 0.0), // a foot nobody measured: the floor holds
        ] {
            let rect = Rect::from_min_size(egui::pos2(17.0, 23.0), Vec2::new(w, h));
            let l = IrLayout::new(rect, foot);
            let at = format!("{w}x{h} foot {foot}");
            assert!(l.body.is_positive(), "{at}: no body");
            // The panel divides into a body and a foot, with nothing lost
            // between them — the preset strip's room is the foot.
            assert!((l.body.bottom() - l.foot.top()).abs() < 0.01, "{at}");
            assert!((l.foot.bottom() - rect.bottom()).abs() < 0.01, "{at}");
            assert!(l.foot.height() > 0.0, "{at}: no room for the presets");
            // The two halves share the body and never each other.
            assert!(l.body.expand(0.01).contains_rect(l.left), "{at}: left");
            assert!(l.body.expand(0.01).contains_rect(l.browse), "{at}: browse");
            // **An open row menu never leaves the browser pane.** Summoned
            // from any of the pane's four corners and from its middle, at
            // every size the panel can be dragged to — `mixer_panel`'s rule
            // that a menu row overhanging its pane is a press that lands on
            // somebody else's control, which here means the kit rows in the
            // other half. A pane too small for the stack answers
            // `Rect::NOTHING`, and the browser closes the menu rather than
            // drawing one nobody can dismiss.
            for corner in [
                l.browse.left_top(),
                l.browse.right_top(),
                l.browse.left_bottom(),
                l.browse.right_bottom(),
                l.browse.center(),
            ] {
                let stack = l.menu_rows(corner);
                assert_eq!(stack.len(), IR_MENU_ROWS, "{at}: wrong number of verbs");
                if stack.iter().all(|r| !r.is_positive()) {
                    continue;
                }
                for (i, r) in stack.iter().enumerate() {
                    assert!(
                        l.browse.expand(0.5).contains_rect(*r),
                        "{at}: menu row {i} summoned at {corner:?} escaped to {r:?}"
                    );
                }
            }
            assert!(
                !l.left.intersects(l.browse),
                "{at}: the halves overlap - {:?} and {:?}",
                l.left,
                l.browse
            );
            if l.stacked {
                assert!(l.browse.top() >= l.left.bottom(), "{at}: not stacked");
            } else {
                assert!(l.browse.left() >= l.left.right(), "{at}: not beside");
            }
            // The left half's three parts, in order, inside it.
            for (what, r) in [("name", l.name), ("controls", l.controls), ("wizard", l.wizard)] {
                assert!(
                    l.left.expand(0.01).contains_rect(r),
                    "{at}: {what} {r:?} escapes the left half {:?}",
                    l.left
                );
            }
            assert!(l.name.top() <= l.controls.top() + 0.01, "{at}");
            assert!(l.controls.bottom() <= l.wizard.top() + 0.01, "{at}");
            // The browser's parts, inside the pane, in order.
            for (what, r) in [
                ("head", l.browse_head),
                ("up", l.browse_up),
                ("home", l.browse_home),
                ("list", l.browse_list),
            ] {
                assert!(
                    l.browse.expand(0.01).contains_rect(r),
                    "{at}: {what} {r:?} escapes the pane {:?}",
                    l.browse
                );
            }
            assert!(l.browse_head.contains_rect(l.browse_up), "{at}: up left the header");
            assert!(l.browse_head.contains_rect(l.browse_home), "{at}: home left it");
            assert!(!l.browse_up.intersects(l.browse_home), "{at}: the chips overlap");
            assert!(l.browse_list.top() >= l.browse_head.bottom(), "{at}");
            // And every row is inside the list, in order, all the same size.
            let rows = l.browse_rows();
            for (i, r) in rows.iter().enumerate() {
                assert!(
                    l.browse_list.expand(0.01).contains_rect(*r),
                    "{at}: row {i} {r:?} escapes the list {:?}",
                    l.browse_list
                );
                assert!((r.height() - IR_ROW_H).abs() < 0.01, "{at}: row {i} is short");
                if i > 0 {
                    assert!(r.top() > rows[i - 1].bottom(), "{at}: rows {i} overlap");
                }
            }
            // Nothing at all leaves the panel it was handed.
            for r in [
                l.body, l.foot, l.left, l.name, l.controls, l.wizard, l.browse,
                l.browse_head, l.browse_up, l.browse_home, l.browse_list,
            ] {
                assert!(rect.expand(0.01).contains_rect(r), "{at}: {r:?} escapes {rect:?}");
            }
        }
    }

    /// A drumpad-sized panel has a real browser in it: a list somebody can
    /// read, not two rows and a scrollbar.
    #[test]
    fn a_drumpad_sized_panel_lists_a_folder_whole() {
        let l = IrLayout::new(
            Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(1000.0, 620.0)),
            32.0,
        );
        assert!(!l.stacked, "a wide panel should split");
        assert!(l.browse.width() > 380.0, "the browser is a sliver: {:?}", l.browse);
        assert!(l.browse_rows().len() >= 20, "only {} rows", l.browse_rows().len());
        // And a panel dragged well under the drumpad's own floor still has a
        // browser — the whole width of one, stacked under the controls.
        let narrow = IrLayout::new(
            Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(400.0, 360.0)),
            32.0,
        );
        assert!(narrow.stacked, "a narrow panel should stack");
        assert!(
            (narrow.browse.width() - 400.0).abs() < 0.01,
            "the stacked browser is not the full width: {:?}",
            narrow.browse
        );
        assert!(narrow.browse_rows().len() >= 6, "only {} rows", narrow.browse_rows().len());
    }

    /// An unbounded rect — what a Ui inside a scroll area offers — still
    /// lays out. A panel whose foot is at infinity draws nothing.
    #[test]
    fn an_infinite_rect_still_lays_out() {
        let l = IrLayout::new(
            Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(f32::INFINITY, f32::INFINITY),
            ),
            32.0,
        );
        assert!(l.body.is_positive());
        assert!(l.body.width().is_finite() && l.body.height().is_finite());
        assert!(!l.browse_rows().is_empty());
    }

    /// The path readouts: at home it says so, inside the folder it says
    /// where inside, and outside it tells the whole truth.
    #[test]
    fn the_browser_says_where_it_is_standing() {
        assert_eq!(ir_where("/m/IRs", "/m/IRs"), "IRs");
        assert_eq!(ir_where("/m/IRs/Cabs", "/m/IRs"), "IRs/Cabs");
        assert_eq!(ir_where("/elsewhere/lib", "/m/IRs"), "/elsewhere/lib");
        // Up walks out of the tree and stops at the volume's root rather
        // than emptying the path, which would lose the browser.
        assert_eq!(ir_parent("/m/IRs/Cabs"), "/m/IRs");
        assert_eq!(ir_parent("/m"), "/");
        assert_eq!(ir_parent("/"), "/");
    }

    /// The filter is the WAV reader's own reach and nothing wider: a file
    /// the browser offers has to be a file the convolver can load.
    #[test]
    fn the_browser_lists_only_what_the_reader_can_read() {
        assert!(is_ir_file("hall.wav"));
        assert!(is_ir_file("HALL.WAV"));
        assert!(is_ir_file("a.b.c.Wav"));
        assert!(!is_ir_file("hall.aiff"));
        assert!(!is_ir_file("hall.mp3"));
        assert!(!is_ir_file("hall"));
        assert!(!is_ir_file("wav"));
    }

    /// Press once at `at`, and report what the face asked for. Three frames,
    /// because a click is a press and a release and egui needs the widget to
    /// have been laid out before either.
    fn press(
        ctx: &egui::Context,
        st: &FaceStyle,
        live: &mut FaceLive,
        size: Vec2,
        at: egui::Pos2,
    ) -> Option<FaceAction> {
        press_with(ctx, st, live, size, at, egui::PointerButton::Primary)
    }

    /// The same, with the button named — the secondary press is a whole
    /// gesture on this panel now, and it has to be driven the way the mouse
    /// drives it rather than by writing `live.ir_menu` from a test.
    fn press_with(
        ctx: &egui::Context,
        st: &FaceStyle,
        live: &mut FaceLive,
        size: Vec2,
        at: egui::Pos2,
        button: egui::PointerButton,
    ) -> Option<FaceAction> {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let mut asked = None;
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![egui::Event::PointerButton {
                pos: at,
                button,
                pressed: true,
                modifiers: Default::default(),
            }],
            vec![egui::Event::PointerButton {
                pos: at,
                button,
                pressed: false,
                modifiers: Default::default(),
            }],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            if let Some(a) = draw(ui, st, live) {
                                asked = Some(a);
                            }
                        });
                },
            );
        }
        asked
    }


    /// Hover `at` and press `key`, and answer what the face asked for. Two
    /// frames: egui hit-tests against the previous frame's layout, so the
    /// move has to land before the key does.
    fn key_over(
        ctx: &egui::Context,
        st: &FaceStyle,
        live: &mut FaceLive,
        size: Vec2,
        at: egui::Pos2,
        key: egui::Key,
    ) -> Option<FaceAction> {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let mut asked = None;
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                },
            ],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            if let Some(a) = draw(ui, st, live) {
                                asked = Some(a);
                            }
                        });
                },
            );
        }
        asked
    }

    /// **The Delete key deletes the impulse under the pointer**, and it asks
    /// for it exactly the way the menu row does.
    ///
    /// The owner asked for it beside the right-click: "delete key should work
    /// too". The row under the pointer is the target because this browser has
    /// no selection to aim at — a press LOADS, so a selection would either
    /// fight the load or shadow it — and the pointer is already how the user
    /// says which file they mean.
    ///
    /// What makes a key that deletes safe to offer is that it goes through the
    /// same `DeleteIr` the menu does, so it lands on the same confirmation
    /// with the same file named in it. The three things it must NOT do are
    /// each pinned below: no folder, nothing outside the IRs folder, and
    /// nothing when the pointer is not on a row at all.
    #[test]
    fn the_delete_key_removes_the_impulse_under_the_pointer() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();

        // Rows 0 and 1 are folders; row 2 is the first impulse.
        let mut live = a_full_face("@tangent-ir", 2);
        assert!(!live.ir_entries[2].dir, "the fixture's row 2 is not a file");
        let name = live.ir_entries[2].name.clone();
        let want = ir_join("/m/IRs", &name);
        let asked = key_over(
            &ctx,
            &st,
            &mut live,
            size,
            rows[2].center(),
            egui::Key::Delete,
        );
        match asked {
            Some(FaceAction::DeleteIr { path, loaded }) => {
                assert_eq!(path, want, "the key deleted a different row");
                assert!(!loaded, "the fixture's row 2 is not the loaded impulse");
            }
            other => panic!("Delete over an impulse asked for something else: {}", other.is_some()),
        }

        // Backspace too: the key that means "delete" on a laptop.
        let mut live = a_full_face("@tangent-ir", 2);
        assert!(matches!(
            key_over(&ctx, &st, &mut live, size, rows[2].center(), egui::Key::Backspace),
            Some(FaceAction::DeleteIr { .. })
        ));

        // **A FOLDER is not an impulse.** The menu draws its Delete row dead
        // over one; the key is dead over one for the same reason.
        let mut live = a_full_face("@tangent-ir", 2);
        assert!(live.ir_entries[0].dir);
        assert!(
            key_over(&ctx, &st, &mut live, size, rows[0].center(), egui::Key::Delete)
                .is_none(),
            "the key deleted a folder"
        );

        // **And nothing outside the IRs folder.** Read anywhere, write only
        // at home — `ir_under_root`'s rule, which the key asks rather than
        // re-derives.
        let mut live = a_full_face("@tangent-ir", 2);
        live.ir_dir = "/elsewhere/library".to_owned();
        assert!(
            key_over(&ctx, &st, &mut live, size, rows[2].center(), egui::Key::Delete)
                .is_none(),
            "the key erased a file out of somebody else's library"
        );

        // **And nothing at all when the pointer is not on a row.** A key that
        // deleted whatever was loaded whenever the panel had focus would be a
        // different and much worse feature.
        let mut live = a_full_face("@tangent-ir", 2);
        assert!(
            key_over(
                &ctx,
                &st,
                &mut live,
                size,
                l.browse_head.center(),
                egui::Key::Delete
            )
            .is_none(),
            "the key acted with the pointer off the list"
        );
    }

    /// **The browser opens on the IRs folder, walks anywhere, and comes
    /// back.** The owner's two sentences about it — "you load any irs
    /// there" and "it defaults in the tangent media irs folder though" — are
    /// both promises about walking, so this drives the panel with real
    /// presses: into a folder, out with the UP chip, and home with the chip
    /// beside it.
    #[test]
    fn the_browser_walks_out_of_the_irs_folder_and_back() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        // The panel opens where the app put it: the IRs folder.
        assert_eq!(live.ir_dir, "/m/IRs");
        // Row 0 is the first folder — the listing is folders then files.
        assert!(live.ir_entries[0].dir);
        let _ = press(&ctx, &st, &mut live, size, rows[0].center());
        assert!(ir_same(&live.ir_dir, "/m/IRs/Cabs"), "walking in went nowhere: {}", live.ir_dir);
        assert_eq!(live.ir_scroll, 0, "the scroll came along into the new folder");
        // Up: out of the folder, then out of the IRs tree entirely, which
        // is the whole of "you load any irs there".
        let _ = press(&ctx, &st, &mut live, size, l.browse_up.center());
        assert_eq!(live.ir_dir, "/m/IRs");
        let _ = press(&ctx, &st, &mut live, size, l.browse_up.center());
        assert_eq!(live.ir_dir, "/m", "up would not leave the IRs folder");
        assert_eq!(ir_where(&live.ir_dir, &live.ir_root), "/m");
        // And the chip beside it walks home from wherever that got to.
        let _ = press(&ctx, &st, &mut live, size, l.browse_home.center());
        assert_eq!(live.ir_dir, "/m/IRs", "the IRs chip did not go home");
    }

    /// **Pressing an impulse LOADS it.** A browser, not a picker: there is
    /// no OK button, and the ask that comes back names the file's whole
    /// path, joined onto the folder the browser is standing in.
    #[test]
    fn pressing_an_impulse_loads_it_and_the_name_bar_still_browses() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        // Row 2 is the first file; rows 0 and 1 are the folders.
        assert!(!live.ir_entries[2].dir);
        let want = ir_join("/m/IRs", &live.ir_entries[2].name);
        match press(&ctx, &st, &mut live, size, rows[2].center()) {
            Some(FaceAction::PickIr { path }) => assert_eq!(path, want),
            other => panic!(
                "pressing an impulse asked for {:?}",
                other.map(|a| std::mem::discriminant(&a))
            ),
        }
        assert_eq!(live.ir_dir, "/m/IRs", "loading a file walked somewhere");
        // The name bar keeps its own road to the system chooser — the way
        // to a library on another volume, which no amount of walking beats.
        match press(&ctx, &st, &mut live, size, l.name.center()) {
            Some(FaceAction::BrowseIr) => {}
            other => panic!(
                "the name bar asked for {:?}",
                other.map(|a| std::mem::discriminant(&a))
            ),
        }
        // And the Wizard is still one press away.
        match press(&ctx, &st, &mut live, size, l.wizard.center()) {
            Some(FaceAction::OpenWizard) => {}
            other => panic!(
                "the wand asked for {:?}",
                other.map(|a| std::mem::discriminant(&a))
            ),
        }
    }

    // ── the browser's row menu ──────────────────────────────────────────

    /// One ordinary frame with nothing pressed — the panel drawing itself.
    fn settle(ctx: &egui::Context, st: &FaceStyle, live: &mut FaceLive, size: Vec2) {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let _ = draw(ui, st, live);
                    });
            },
        );
    }

    /// Open the menu with a real secondary press on row `row`, and hand back
    /// the rects its three verbs are drawn into.
    ///
    /// Through the same door the app goes through — a pointer event, the
    /// production `draw`, and then `IrLayout::menu_rows` with the anchor the
    /// PANEL stored — so a test that presses `rects[0].center()` presses the
    /// row that is really there.
    fn open_menu_on(
        ctx: &egui::Context,
        st: &FaceStyle,
        live: &mut FaceLive,
        size: Vec2,
        at: egui::Pos2,
    ) -> Vec<Rect> {
        let asked = press_with(ctx, st, live, size, at, egui::PointerButton::Secondary);
        assert!(
            asked.is_none(),
            "opening a menu is not an ask; the panel acted on the secondary press"
        );
        let menu = live
            .ir_menu
            .clone()
            .expect("the secondary press opened no menu");
        ir_layout(ctx, size).menu_rows(menu.at)
    }

    /// **The secondary press opens the menu over the row it landed on, and
    /// each verb acts on THAT file.**
    ///
    /// The owner's second ask — "the picker needs a right click to
    /// delete/copy/paste ir" — driven as events rather than by writing the
    /// menu into the live state, because the interesting half is the aiming:
    /// a browser's list scrolls and re-lists under an open menu, so a row
    /// number is not an identity. The menu carries the name and the folder
    /// and every verb is resolved against them.
    #[test]
    fn a_right_click_opens_the_menu_and_every_verb_acts_on_that_row() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        // Rows 0 and 1 are the folders; row 2 is the first impulse.
        assert!(!live.ir_entries[2].dir);
        let name = live.ir_entries[2].name.clone();
        let want = ir_join("/m/IRs", &name);

        // **The menu opened by a press the clamp cannot reach.**
        //
        // `menu_rows` clamps the stack into `browse.shrink(3.0)`, and the
        // rows it is summoned from span the whole of `browse_list` — so a
        // secondary press in the outermost three points of the browser lands
        // on a row while the menu it opens sits up to three points away from
        // the pointer. "A press anywhere else dismisses it" is then TRUE of
        // the press that opened it, and the menu appears and vanishes in one
        // frame. `!fresh` is what stops that, and it is reachable only there
        // and only when the press and its release arrive together — which is
        // what a quick right-click looks like at sixty frames a second.
        {
            let at = egui::pos2(l.browse_list.right(), l.browse_list.top() + 4.0);
            let stack = l.menu_rows(at);
            let bounds = stack.iter().fold(Rect::NOTHING, |a, r| a.union(*r)).expand(2.0);
            assert!(
                !bounds.contains(at),
                "the fixture no longer reproduces the gap between the row and the \
                 clamped menu, so the guard below is inert here and this proves nothing"
            );
            let mut edge = a_full_face("@tangent-ir", 2);
            let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
            // One quiet frame first, so the rows have been laid out and there
            // is something for the press to land on.
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let _ = draw(ui, &st, &mut edge);
                        });
                },
            );
            // Then the whole click in ONE frame, which is the case the guard
            // is for: three separate frames put the release on a frame where
            // the menu is no longer fresh.
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Secondary,
                            pressed: true,
                            modifiers: Default::default(),
                        },
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Secondary,
                            pressed: false,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let _ = draw(ui, &st, &mut edge);
                        });
                },
            );
            assert!(
                edge.ir_menu.is_some(),
                "a right-click at the edge of the browser opened a menu and dismissed \
                 it in the same frame"
            );
        }

        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());
        {
            let menu = live.ir_menu.clone().expect("no menu");
            assert_eq!(menu.entry, Some(2), "the menu aimed at the wrong row");
            assert_eq!(menu.name, name, "the menu did not remember the file");
            assert_eq!(menu.dir, "/m/IRs", "the menu did not remember the folder");
        }
        // The whole stack sits inside the browser pane, wherever it was
        // summoned — `mixer_panel::fx_menu_rows`'s rule.
        for (i, r) in menu_rects.iter().enumerate() {
            assert!(
                l.browse.expand(0.5).contains_rect(*r),
                "menu row {i} escaped the pane: {r:?} against {:?}",
                l.browse
            );
        }

        // COPY: a path, and nothing read from disk.
        match press(&ctx, &st, &mut live, size, menu_rects[1].center()) {
            Some(FaceAction::CopyIr { path }) => assert_eq!(path, want),
            other => panic!("Copy asked for {}", named(other.as_ref())),
        }
        assert!(live.ir_menu.is_none(), "the menu stayed up after a verb");

        // DELETE, on the same row: the whole path, and the fact the
        // confirmation needs — this one is not the impulse in the bay.
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());
        match press(&ctx, &st, &mut live, size, menu_rects[0].center()) {
            Some(FaceAction::DeleteIr { path, loaded }) => {
                assert_eq!(path, want);
                assert!(!loaded, "an impulse nobody loaded was called loaded");
            }
            other => panic!("Delete asked for {}", named(other.as_ref())),
        }

        // And DELETE over the row the bay IS playing says so, because the
        // question in front of it has to be able to.
        live.face.extra = vec![("ir_path".to_owned(), want.clone())];
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());
        match press(&ctx, &st, &mut live, size, menu_rects[0].center()) {
            Some(FaceAction::DeleteIr { path, loaded }) => {
                assert_eq!(path, want);
                assert!(loaded, "the loaded impulse was not reported as loaded");
            }
            other => panic!("Delete asked for {}", named(other.as_ref())),
        }

        // PASTE is about the FOLDER, not the row: it lands beside what is
        // there and cannot name a file to write over.
        live.ir_clip = "/elsewhere/library/plate.wav".to_owned();
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());
        match press(&ctx, &st, &mut live, size, menu_rects[2].center()) {
            Some(FaceAction::PasteIr { into }) => assert_eq!(into, "/m/IRs"),
            other => panic!("Paste asked for {}", named(other.as_ref())),
        }
    }

    /// A name for whatever came back, for a panic message. `FaceAction` has
    /// no `Debug` and does not want one — it carries paths.
    fn named(a: Option<&FaceAction>) -> String {
        match a {
            None => "nothing".to_owned(),
            Some(FaceAction::PickIr { path }) => format!("PickIr({path})"),
            Some(FaceAction::DeleteIr { path, loaded }) => {
                format!("DeleteIr({path}, loaded={loaded})")
            }
            Some(FaceAction::CopyIr { path }) => format!("CopyIr({path})"),
            Some(FaceAction::PasteIr { into }) => format!("PasteIr({into})"),
            Some(FaceAction::BrowseIr) => "BrowseIr".to_owned(),
            Some(FaceAction::OpenWizard) => "OpenWizard".to_owned(),
            Some(_) => "some other ask".to_owned(),
        }
    }

    /// **A press on the empty space below the rows opens the menu too**, with
    /// no file under it: Delete and Copy come up dead and say why, and Paste
    /// — the one verb that is about the folder — is live.
    ///
    /// Not a nicety. Copy an impulse, make a folder for it, walk in: there is
    /// no row to right-click, and a menu that only opened over rows would put
    /// Paste out of reach in the one place somebody has just walked to in
    /// order to use it.
    #[test]
    fn the_empty_space_below_the_rows_still_answers_the_right_click() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        live.ir_entries.clear();
        live.ir_clip = "/elsewhere/library/plate.wav".to_owned();
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        // Row 4 of an empty listing is empty space by construction.
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[4].center());
        let menu = live.ir_menu.clone().expect("no menu");
        assert_eq!(menu.entry, None, "empty space claimed to be a row");
        let verbs = ir_menu_rows(&live, &menu, "");
        assert!(!verbs[0].live, "Delete was live with no file under it");
        assert!(!verbs[1].live, "Copy was live with no file under it");
        assert!(verbs[2].live, "Paste was dead in the folder it is for");
        assert!(
            verbs[0].tip.contains("right-click an impulse"),
            "the dead Delete row does not say what it wants: {:?}",
            verbs[0].tip
        );
        match press(&ctx, &st, &mut live, size, menu_rects[2].center()) {
            Some(FaceAction::PasteIr { into }) => assert_eq!(into, "/m/IRs"),
            other => panic!("Paste asked for {}", named(other.as_ref())),
        }
        // And the two dead rows swallow their press: nothing is asked for,
        // and the menu stays up so the sentence explaining them can be read.
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[4].center());
        assert!(
            press(&ctx, &st, &mut live, size, menu_rects[0].center()).is_none(),
            "a dead Delete row acted"
        );
        assert!(live.ir_menu.is_some(), "a dead row dismissed the menu");
    }

    /// **Read anywhere, write only at home.**
    ///
    /// The browser walks the whole disk, so the two writing verbs have to
    /// answer for where they are aimed. Copy is live everywhere — remembering
    /// a path changes nothing — and Delete and Paste are live only inside the
    /// IRs folder, which is the only place this app has any business writing.
    /// See [`ir_under_root`], which carries the argument.
    #[test]
    fn delete_and_paste_stop_at_the_edge_of_the_irs_folder() {
        // The line itself, componentwise: a sibling whose name merely starts
        // the same way is NOT inside.
        assert!(ir_under_root("/m/IRs", "/m/IRs"));
        assert!(ir_under_root("/m/IRs/Cabs/Marshall", "/m/IRs"));
        assert!(!ir_under_root("/m/IRs-old", "/m/IRs"));
        assert!(!ir_under_root("/m", "/m/IRs"));
        assert!(!ir_under_root("/elsewhere/library", "/m/IRs"));
        // And before the app has said where home is, nothing is home.
        assert!(!ir_under_root("/m/IRs", ""));

        let mut live = a_full_face("@tangent-ir", 2);
        live.ir_clip = "/m/IRs/plate.wav".to_owned();
        let over_a_file = |live: &FaceLive, dir: &str| IrRowMenu {
            entry: Some(2),
            name: live.ir_entries[2].name.clone(),
            dir: dir.to_owned(),
            at: egui::pos2(0.0, 0.0),
        };

        let home = ir_menu_rows(&live, &over_a_file(&live, "/m/IRs"), "");
        assert!(home[0].live && home[1].live && home[2].live, "all three sleep at home");

        // Standing in somebody else's library: Copy still works, and it is
        // the road home — copy there, walk back, paste.
        live.ir_dir = "/elsewhere/library".to_owned();
        let away = ir_menu_rows(&live, &over_a_file(&live, "/elsewhere/library"), "");
        assert!(!away[0].live, "Delete was offered outside the IRs folder");
        assert!(away[1].live, "Copy was refused outside the IRs folder");
        assert!(!away[2].live, "Paste was offered outside the IRs folder");
        for row in [&away[0], &away[2]] {
            assert!(
                row.tip.contains("IRs folder"),
                "a dead row does not say why: {:?}",
                row.tip
            );
        }
    }

    /// **Pasting onto a name that is already there is OFFERED, not refused —
    /// and the ask cannot express an overwrite.**
    ///
    /// The two failures the owner ruled out are a silent overwrite and a
    /// cryptic refusal, and the shape of the ask is what rules the first one
    /// out for good: [`FaceAction::PasteIr`] carries a FOLDER. There is no
    /// field in it that could name the file to write over, so no arm on the
    /// far side can be written that does. What the host does with the
    /// collision — number the copy and say which name it got, exactly as
    /// `desktop::save_ir` already does for two captures named the same thing
    /// — is the other half, and it is stated on `dialogs::ir_paste_ask`.
    #[test]
    fn pasting_onto_a_name_already_in_the_folder_is_offered_not_refused() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        // The clipboard holds a file whose name is ALREADY in this folder.
        let clash = live.ir_entries[3].name.clone();
        assert!(!live.ir_entries[3].dir);
        live.ir_clip = format!("/elsewhere/library/{clash}");
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[3].center());
        let menu = live.ir_menu.clone().expect("no menu");
        let verbs = ir_menu_rows(&live, &menu, "");
        assert!(
            verbs[2].live,
            "Paste refused a name already in the folder: {:?}",
            verbs[2].tip
        );
        assert!(
            verbs[2].label.contains(&clash),
            "the Paste row does not name what it would put here: {:?}",
            verbs[2].label
        );
        match press(&ctx, &st, &mut live, size, menu_rects[2].center()) {
            // The folder, and only the folder.
            Some(FaceAction::PasteIr { into }) => assert_eq!(into, "/m/IRs"),
            other => panic!("Paste asked for {}", named(other.as_ref())),
        }
    }

    /// **The menu cannot be handed a different file from the one it names.**
    ///
    /// A capture landing in the folder on screen re-lists it and the wheel
    /// scrolls it, both while a menu is open. The menu remembers the name and
    /// the folder; when either stops matching it closes, because nothing was
    /// done and the hand can press again on a row it can see.
    #[test]
    fn a_menu_over_a_listing_that_moved_closes_rather_than_aiming_somewhere_else() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());

        // The row the menu names is now a DIFFERENT file — the shape a
        // re-listing takes when a capture lands ahead of it in the sort.
        live.ir_entries[2].name = "something-else.wav".to_owned();
        let stale = live.ir_menu.clone().expect("the menu vanished on its own");
        assert!(
            ir_menu_rows(&live, &stale, "")[0].ask.is_none(),
            "Delete resolved against a row whose file had changed"
        );
        assert!(
            press(&ctx, &st, &mut live, size, menu_rects[0].center()).is_none(),
            "a menu over a moved listing still deleted something"
        );

        // **A folder change with no press at all still closes it.** The
        // walk below closes it twice over — the press lands outside the menu
        // AND the folder moves — so the folder check has to be cornered on
        // its own, or a rule this panel depends on is guarded by nothing.
        // It is not a hypothetical road: the app owns `ir_dir` too, and
        // `refresh_ir_browser` writes it.
        let _ = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());
        live.ir_dir = "/m/IRs/Cabs".to_owned();
        settle(&ctx, &st, &mut live, size);
        assert!(
            live.ir_menu.is_none(),
            "the menu survived the browser moving to another folder"
        );
        live.ir_dir = "/m/IRs".to_owned();

        // And a walk out from under it closes it outright: the words on a
        // menu opened in one folder mean nothing standing in another.
        let menu_rects = open_menu_on(&ctx, &st, &mut live, size, rows[2].center());
        let _ = press(&ctx, &st, &mut live, size, l.browse_up.center());
        assert_eq!(live.ir_dir, "/m");
        assert!(live.ir_menu.is_none(), "the menu survived the walk");
        // Pressing where its rows WERE is now a press on the list again —
        // which is the point: the menu is gone, so nothing it offered can
        // still be reached. Whatever the row under the pointer does, it is
        // not one of the three verbs.
        let after = press(&ctx, &st, &mut live, size, menu_rects[1].center());
        assert!(
            !matches!(
                after,
                Some(FaceAction::DeleteIr { .. })
                    | Some(FaceAction::CopyIr { .. })
                    | Some(FaceAction::PasteIr { .. })
            ),
            "a menu closed by a walk still ran a verb: {}",
            named(after.as_ref())
        );
    }

    /// **The way back from the wizard lands with the new impulse in view.**
    ///
    /// `FaceLive::ir_reveal` is a wish rather than a scroll position because
    /// the answer does not exist yet on the frame it is made: the host has
    /// still to bind the file and list the folder. So it stands until it can
    /// be honoured — and then honours itself once, and only for a file that
    /// is actually in the folder on screen.
    #[test]
    fn the_way_back_scrolls_the_impulse_it_came_to_show_into_view() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        let l = ir_layout(&ctx, size);
        let rows = l.browse_rows();
        // Something far enough down the folder to be off the first page.
        let at = live.ir_entries.len() - 1;
        let name = live.ir_entries[at].name.clone();
        assert!(at >= rows.len(), "the fixture is too short to test a scroll");
        let path = ir_join("/m/IRs", &name);
        live.face.extra = vec![("ir_path".to_owned(), path)];
        live.ir_reveal = true;
        assert_eq!(live.ir_scroll, 0);

        // One ordinary frame is all it takes, once the listing holds it.
        let _ = press(&ctx, &st, &mut live, size, l.browse.left_bottom());
        assert!(!live.ir_reveal, "the wish was not spent");
        assert!(
            live.ir_scroll > 0 && at >= live.ir_scroll && at < live.ir_scroll + rows.len(),
            "row {at} is not on screen: scroll {} of {} rows",
            live.ir_scroll,
            rows.len()
        );

        // A wish aimed at a file this folder does NOT hold stands rather than
        // scrolling somewhere arbitrary — the file may be about to arrive.
        let mut live = a_full_face("@tangent-ir", 2);
        live.face.extra = vec![("ir_path".to_owned(), "/other/place/x.wav".to_owned())];
        live.ir_reveal = true;
        let _ = press(&ctx, &st, &mut live, size, l.browse.left_bottom());
        assert!(live.ir_reveal, "a wish that could not be honoured was thrown away");
        assert_eq!(live.ir_scroll, 0, "the browser scrolled to a file it does not hold");
    }

    /// Draw one frame of the panel with `live` as it stands and hand back
    /// every rectangle filled and every run of text painted: the fill's
    /// colour and rect, and each text's colour and where it landed.
    ///
    /// **The sweep below reads this rather than the palette**, and that is
    /// the whole point of it. A theme test that measures `row_faint(&st,
    /// st.s.raised)` is measuring `row_faint`, which nobody broke; it goes on
    /// passing after the painter has been changed to write `st.s.faint`
    /// straight onto the button. Asking the picture what colour it actually
    /// is, is the only version of this test that can fail for the reason it
    /// was written.
    fn painted(
        ctx: &egui::Context,
        st: &FaceStyle,
        live: &mut FaceLive,
        size: Vec2,
    ) -> (Vec<(Rect, egui::Color32)>, Vec<(Rect, egui::Color32)>) {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let _ = draw(ui, st, live);
                    });
            },
        );
        let mut fills = Vec::new();
        let mut texts = Vec::new();
        for cs in &out.shapes {
            match &cs.shape {
                egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT => {
                    fills.push((r.rect, r.fill));
                }
                egui::Shape::Text(t) => {
                    let r = Rect::from_min_size(t.pos, t.galley.rect.size());
                    texts.push((
                        r,
                        t.override_text_color.unwrap_or(t.fallback_color),
                    ));
                }
                _ => {}
            }
        }
        (fills, texts)
    }

    /// **Every theme dresses the row menu, in both modes — measured off the
    /// picture.**
    ///
    /// The menu is new SURFACE: a stack over the browser's well with live
    /// words, dead words and a hover shade on it. This app's most repeated
    /// fault, seven times now, is ink inherited from a role instead of
    /// measured on the ground it lands on, and every one of those seven was
    /// found in a SCREENSHOT rather than by a test — because the tests were
    /// measuring the helper that would have got it right.
    ///
    /// So this one draws the menu and reads the shapes back: for every run of
    /// text inside the stack, the fill actually painted under it, and the
    /// contrast between the two. A dead row is a caption and clears 3:1; a
    /// live one is body text and clears 4.5:1.
    #[test]
    fn every_theme_dresses_the_row_menu_in_both_modes() {
        let ctx = a_test_ctx();
        let size = Vec2::new(1000.0, 620.0);
        let l = ir_layout(&ctx, size);
        let mut bad: Vec<String> = Vec::new();
        for theme in crate::theme::factory() {
            for dark in [false, true] {
                let mut set = crate::settings::Settings::default();
                theme.apply(&mut set);
                set.dark_mode = dark;
                let p = crate::recorder_panel::palette(&set);
                let st = FaceStyle::new(p.bg, p.lcd, p.lcd_face);
                let mode = if dark { "dark" } else { "light" };
                let at = format!("{} {mode}", theme.name);

                // A menu over a FOLDER row: Delete and Copy come up dead
                // (a folder is not an impulse) and Paste is live, so one
                // frame carries both kinds of word.
                let mut live = a_full_face("@tangent-ir", 2);
                live.ir_clip = "/elsewhere/plate.wav".to_owned();
                let rows = l.browse_rows();
                live.ir_menu = Some(IrRowMenu {
                    entry: Some(0),
                    name: live.ir_entries[0].name.clone(),
                    dir: live.ir_dir.clone(),
                    at: rows[0].center(),
                });
                let verbs = ir_menu_rows(
                    &live,
                    live.ir_menu.as_ref().expect("the fixture set a menu"),
                    "",
                );
                assert!(
                    verbs.iter().any(|v| v.live) && verbs.iter().any(|v| !v.live),
                    "the fixture stopped carrying both a live and a dead row"
                );
                let stack = l
                    .menu_rows(rows[0].center())
                    .iter()
                    .fold(Rect::NOTHING, |a, r| a.union(*r));
                let (fills, texts) = painted(&ctx, &st, &mut live, size);

                // The stack has to be FINDABLE over the pane it covers, or a
                // menu is three words floating on a list. Read off the fill
                // that was actually painted at the stack's own rectangle.
                let ground = fills
                    .iter()
                    .filter(|(r, _)| r.contains_rect(stack.shrink(1.0)) && r.width() < l.browse.width())
                    .map(|(_, c)| *c)
                    .next_back();
                match ground {
                    None => bad.push(format!("{at}: the menu painted no ground of its own")),
                    Some(c) => {
                        let over = crate::recorder_panel::contrast_ratio(c, st.s.well);
                        if over < 1.1 {
                            bad.push(format!("{at}: the menu is {over:.2}:1 on the pane"));
                        }
                    }
                }
                let ground = ground.unwrap_or(st.s.raised);

                // And every word inside it, against that ground. The floor
                // is a caption's, because the dead rows are the ones somebody
                // stops to read and they are the quietest thing here.
                let mut words = 0;
                for (r, ink) in &texts {
                    // A run with no width is a galley that laid out nothing,
                    // which is a row with no word on it however honest its
                    // colour is. Counted out, so the tally below notices.
                    if !stack.expand(1.0).contains_rect(*r) || r.width() < 1.0 {
                        continue;
                    }
                    words += 1;
                    let ratio = crate::recorder_panel::contrast_ratio(*ink, ground);
                    if ratio < 3.0 {
                        bad.push(format!("{at}: a menu word is {ratio:.2}:1 on its ground"));
                    }
                }
                if words < IR_MENU_ROWS {
                    bad.push(format!("{at}: only {words} of three verbs were painted"));
                }
                // The live words are body text and owe the full bar. Read
                // from the palette, because THAT is what the painter writes
                // for a live row — and the picture above has already proved
                // it is the palette the painter is reading.
                let live_ink = crate::recorder_panel::contrast_ratio(st.s.ink, ground);
                if live_ink < 4.5 {
                    bad.push(format!("{at}: a live verb is {live_ink:.2}:1"));
                }
                let hovered = crate::recorder_panel::contrast_ratio(st.s.ink, st.s.hover);
                if hovered < 4.5 {
                    bad.push(format!("{at}: a live verb under the pointer is {hovered:.2}:1"));
                }
                // Dead has to READ as dead beside live, or greying it out
                // says nothing at all.
                let apart =
                    crate::recorder_panel::contrast_ratio(row_faint(&st, ground), st.s.ink);
                if apart < 1.15 {
                    bad.push(format!("{at}: a dead verb is only {apart:.2}:1 from a live one"));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "the row menu is unreadable on some theme:\n  {}",
            bad.join("\n  ")
        );
    }

    /// An empty folder and a filename nobody could have meant both lay out
    /// inside the panel — on all FOUR sides.
    ///
    /// The long name is the one that would run off the right if it were
    /// printed whole, and the bottom edge is checked here and nowhere else
    /// because this is the only face that fills the rect it is given rather
    /// than stacking down it: its foot has to be enough for the preset strip
    /// that lands in it — see `preset_foot_height` — and a foot a point short
    /// would push the strip off the bottom of the window.
    #[test]
    fn an_empty_folder_and_an_absurd_filename_both_lay_out() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        for entries in [Vec::new(), a_folder()] {
            for (w, h) in [(1000.0f32, 620.0f32), (620.0, 420.0), (296.0, 300.0)] {
                let mut live = a_full_face("@tangent-ir", 2);
                live.ir_entries = entries.clone();
                let (took, painted) = extent(&ctx, w, h, &mut |ui| {
                    let _ = draw(ui, &st, &mut live);
                });
                let panel = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, h))
                    .expand(1.0);
                assert!(panel.contains_rect(took), "{w}x{h}: took {took:?}");
                assert!(panel.contains_rect(painted), "{w}x{h}: painted {painted:?}");
            }
        }
    }



    /// **The preset strip can never land inside the browser.**
    ///
    /// Three lanes built this panel at once and each assumed another had
    /// done the sizing, and this is where it showed: `draw_ir` allocates the
    /// body up front so the cursor lands on the foot, and then draws the
    /// Wizard with `ui.put`, which advances the cursor AFTER its child —
    /// `Layout::advance_after_rects` sets the cursor to that child's bottom
    /// rather than taking the further of the two. The Wizard sits at the
    /// foot of the LEFT HALF, so on every stacked width — which is every
    /// width the face actually opens at — the cursor came back up into the
    /// middle of the pane and the strip drew itself across the browser.
    ///
    /// The contract is the cursor, so that is what this asks, at a walk of
    /// widths either side of the split rather than at one size: after the
    /// panel has drawn, the next thing to be laid out starts at the foot.
    #[test]
    fn the_preset_strip_never_lands_inside_the_browser_at_any_width() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let mut bad: Vec<String> = Vec::new();
        let mut stacked = 0;
        for pad in [Vec2::new(4.0, 1.0), Vec2::new(12.0, 4.0)] {
            padded(&ctx, pad);
            for w in [
                200.0f32, 260.0, 296.0, 340.0, 400.0, 460.0, 519.0, 520.0, 560.0,
                700.0, 900.0, 1160.0,
            ] {
                for h in [300.0f32, 420.0, 620.0, 700.0] {
                    let mut live = a_full_face("@tangent-ir", 2);
                    let mut seen = None;
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                egui::pos2(0.0, 0.0),
                                Vec2::new(w, h),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default()
                                .frame(egui::Frame::NONE)
                                .show(ctx, |ui| {
                                    let l = IrLayout::for_ui(ui);
                                    let _ = draw_ir(ui, &st, &mut live);
                                    seen = Some((l, ui.cursor().top()));
                                });
                        },
                    );
                    let (l, cursor) = seen.expect("the panel never drew");
                    if l.stacked {
                        stacked += 1;
                    }
                    if cursor < l.body.bottom() - 0.01 {
                        bad.push(format!(
                            "{pad:?} {w}x{h}: the strip starts at {cursor:.1}, \
                             {:.1} points inside a pane that ends at {:.1}",
                            l.body.bottom() - cursor,
                            l.body.bottom(),
                        ));
                    }
                }
            }
        }
        assert!(stacked > 0, "no width in the sweep stacks, so this proves nothing");
        assert!(
            bad.is_empty(),
            "the preset strip is drawn over the browser:\n  {}",
            bad.join("\n  ")
        );
    }

    /// **And the ".." chip still takes a press with the strip under it.**
    ///
    /// The cost of the fault above, said the way the owner would meet it: a
    /// strip drawn across the header is a strip whose own widgets are on
    /// top of the chip, and egui gives a click to the last thing registered
    /// at the point — so the browser lost the one control that gets it back
    /// out of a folder. A stacked panel, which is what the face opens as.
    #[test]
    fn the_up_chip_still_walks_out_of_a_folder_with_the_strip_below_it() {
        let ctx = a_test_ctx();
        padded(&ctx, Vec2::new(12.0, 4.0));
        let st = a_test_style();
        for size in [
            Vec2::new(400.0, 420.0),
            Vec2::new(460.0, 620.0),
            Vec2::new(519.0, 500.0),
        ] {
            let l = ir_layout(&ctx, size);
            assert!(l.stacked, "{size:?} is not a stacked panel");
            let mut live = a_full_face("@tangent-ir", 2);
            live.ir_dir = "/m/IRs/Cabs".to_owned();
            let _ = press(&ctx, &st, &mut live, size, l.browse_up.center());
            assert_eq!(
                live.ir_dir, "/m/IRs",
                "{size:?}: the UP chip took no press — \
                 something is drawn on top of it"
            );
        }
    }

    /// **The foot reserves what the strip actually takes.**
    ///
    /// `IR_FOOT_H` was a flat thirty-two points, guessed once from a strip
    /// on one line under one style — the same four-fixed-numbers disease
    /// `preset_strip` had already been cured of. A strip that wraps needs
    /// half again as much, and what it does not get it takes: the whole face
    /// runs off the bottom of the window it was handed.
    ///
    /// So this sweeps into the widths where the row really does wrap, under
    /// both styles, and asserts that it does — a sweep that never wrapped
    /// would pass against the bug it is meant to indict.
    #[test]
    fn the_foot_reserves_what_the_preset_strip_actually_takes() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let mut bad: Vec<String> = Vec::new();
        let mut wrapped = 0;
        for pad in [Vec2::new(4.0, 1.0), Vec2::new(12.0, 4.0)] {
            padded(&ctx, pad);
            for w in [
                160.0f32, 180.0, 200.0, 220.0, 240.0, 260.0, 280.0, 296.0, 300.0,
                340.0, 400.0, 520.0, 700.0, 1000.0,
            ] {
                let h = 620.0;
                // What the layout reserves, against what the strip really
                // takes when it is drawn at that width. The reservation
                // starts one `item_spacing` above the strip, because that is
                // where the body's own allocation leaves the cursor.
                let mut seen = None;
                let mut live = a_full_face("@tangent-ir", 2);
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::pos2(0.0, 0.0),
                            Vec2::new(w, h),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let reserved = preset_foot_height(ui);
                                let lines = preset_parts(ui, ui.available_width(), FACE_VERBS).lines;
                                let gap = ui.spacing().item_spacing.y;
                                let drew = ui
                                    .scope(|ui| {
                                        let _ = preset_strip(ui, &st, &mut live);
                                    })
                                    .response
                                    .rect
                                    .height();
                                seen = Some((reserved, lines, gap + drew));
                            });
                    },
                );
                let (reserved, lines, took_foot) = seen.expect("the strip never drew");
                if lines > 1 {
                    wrapped += 1;
                }
                if reserved < took_foot - 0.01 {
                    bad.push(format!(
                        "{pad:?} {w} wide, strip on {lines}: reserved {reserved:.1} \
                         for a foot that takes {took_foot:.1}"
                    ));
                }
                let mut live = a_full_face("@tangent-ir", 2);
                let (took, painted) = extent(&ctx, w, h, &mut |ui| {
                    let _ = draw(ui, &st, &mut live);
                });
                let panel =
                    Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, h)).expand(1.0);
                if !panel.contains_rect(took) {
                    bad.push(format!(
                        "{pad:?} {w} wide, strip on {lines}: took to {:.1} of {h}",
                        took.bottom()
                    ));
                }
                if !panel.contains_rect(painted) {
                    bad.push(format!(
                        "{pad:?} {w} wide, strip on {lines}: painted to {:.1} of {h}",
                        painted.bottom()
                    ));
                }
            }
        }
        assert!(
            wrapped > 0,
            "no width in the sweep wraps the strip, so this proves nothing"
        );
        assert!(
            bad.is_empty(),
            "the face runs out of the window it was given:\n  {}",
            bad.join("\n  ")
        );
    }

    /// **The bypass row's reserve is what the row takes.** A panel that
    /// budgets its height before it draws counts a footer it cannot see,
    /// and [`bypass_foot_height`] is how it counts the bypass row: the lead
    /// and the button, measured. The reserve and the row are the two halves
    /// of one bargain, as the preset strip's are, so this draws the row and
    /// measures what it took, at egui's own padding and the dialogs', on all
    /// three fonts, lit and unlit: the two words differ in length and must
    /// not differ in height. A reserve a point short is a panel spending air
    /// out of room it did not have, and the tape's floor is exactly that
    /// budget.
    #[test]
    fn the_bypass_rows_reserve_is_what_it_takes() {
        let st = a_test_style();
        let mut bad: Vec<String> = Vec::new();
        let mut measured = 0;
        for font in face::fit::FONTS {
            let ctx = face::fit::a_ctx(font);
            for pad in [Vec2::new(4.0, 1.0), Vec2::new(12.0, 4.0)] {
                padded(&ctx, pad);
                for on in [false, true] {
                    let live = FaceLive { bypassed: on, ..Default::default() };
                    let mut seen = None;
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                egui::pos2(0.0, 0.0),
                                Vec2::new(400.0, 200.0),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default()
                                .frame(egui::Frame::NONE)
                                .show(ctx, |ui| {
                                    let reserved = bypass_foot_height(ui);
                                    let took = ui
                                        .scope(|ui| {
                                            let _ = bypass_row(ui, &st, &live);
                                        })
                                        .response
                                        .rect
                                        .height();
                                    seen = Some((reserved, took));
                                });
                        },
                    );
                    let (reserved, took) = seen.expect("the row never drew");
                    measured += 1;
                    if (reserved - took).abs() > 0.01 {
                        bad.push(format!(
                            "{} {pad:?} {}: reserved {reserved:.3}, the row takes {took:.3}",
                            font.key(),
                            if on { "BYPASSED" } else { "BYPASS" }
                        ));
                    }
                }
            }
        }
        assert_eq!(measured, 12, "the sweep measured {measured} rows, wanted every case");
        assert!(
            bad.is_empty(),
            "the bypass row's reserve is not what it takes:\n  {}",
            bad.join("\n  ")
        );
    }

    /// **Every strip reserves what it takes, saved presets or none.**
    ///
    /// `the_foot_reserves_what_the_preset_strip_actually_takes` draws a
    /// face that always has a preset saved, so its closed menu always says
    /// "load…". Until a folder has one it says "none saved yet", which egui
    /// draws wider than the menu's share, and the walk counted the share, so
    /// it reserved a line fewer than the strip drew. Swept in steps of two
    /// points on all three fonts, a face's empty strip was short from 124 to
    /// 132 and from 248 to 342 points across under egui's own padding, and
    /// from 108 to 148 and from 264 to 374 under the app's, on Courier Prime
    /// and JetBrains Mono (Terminess, narrower, to 302 and 334); "load…" was
    /// short too, from 264 to 272 under the app's padding. What is reserved
    /// and what is drawn have to agree at every width, the rule this file's
    /// other sweeps hold the strip to, and 360 and 372 pin that upper edge.
    /// It is a narrow miss for the faces that keep a foot back: the
    /// bitcrush's strip is 376 points across at its 400-point floor, two
    /// clear of 374, and the IR, the analog and the sampler open wider.
    ///
    /// **And for the Keys window's strip**, the same function with other
    /// verbs ([`StripVerbs`]): no Init, so its row is shorter and wraps
    /// later, and a Delete on every row of its menu, which costs the row
    /// nothing. The window keeps this foot back above its knob list, so a
    /// short one hands the list room the strip then takes back. The walk
    /// that counted the share was short for it from 208 to 318 points under
    /// the app's padding (198 to 282 on Terminess), and from 208 to 216 with
    /// a preset saved, all narrower than its strip at the window's smallest,
    /// 336 points across.
    #[test]
    fn every_strip_reserves_what_it_takes_with_presets_or_none() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let saved = vec![PresetRow {
            name: "Warm Felt".to_owned(),
            path: "/Presets/Tangent Keys/Warm Felt.tangentpreset".to_owned(),
            ..Default::default()
        }];
        let mut bad: Vec<String> = Vec::new();
        let mut wrapped = 0;
        for (strip, verbs) in [("a face's", FACE_VERBS), ("the Keys window's", KEYS_VERBS)] {
            for rows in [Vec::new(), saved.clone()] {
                for pad in [Vec2::new(4.0, 1.0), Vec2::new(12.0, 4.0)] {
                    padded(&ctx, pad);
                    for w in [
                        120.0f32, 140.0, 160.0, 180.0, 200.0, 220.0, 240.0, 260.0, 280.0,
                        296.0, 300.0, 340.0, 360.0, 372.0, 400.0, 520.0, 700.0,
                    ] {
                        let mut seen = None;
                        let mut name = String::new();
                        let _ = ctx.run(
                            egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(
                                    egui::pos2(0.0, 0.0),
                                    Vec2::new(w, 620.0),
                                )),
                                ..Default::default()
                            },
                            |ctx| {
                                egui::CentralPanel::default()
                                    .frame(egui::Frame::NONE)
                                    .show(ctx, |ui| {
                                        let reserved = preset_foot_height_of(ui, verbs);
                                        let lines = preset_parts(ui, ui.available_width(), verbs).lines;
                                        let gap = ui.spacing().item_spacing.y;
                                        let drew = ui
                                            .scope(|ui| {
                                                let _ = preset_bar_on(ui, &st.s, &rows, &mut name, verbs, Standing::default());
                                            })
                                            .response
                                            .rect;
                                        seen = Some((reserved, lines, gap + drew.height(), drew.right()));
                                    });
                            },
                        );
                        let (reserved, lines, took, right) = seen.expect("the strip never drew");
                        let at = format!("{strip} strip, {} rows, {pad:?}, {w} wide, on {lines}", rows.len());
                        if lines > 1 {
                            wrapped += 1;
                        }
                        if reserved < took - 0.01 {
                            bad.push(format!("{at}: reserved {reserved:.1} for a foot that takes {took:.1}"));
                        }
                        if right > w + 1.0 {
                            bad.push(format!("{at}: the strip runs to {right:.1}"));
                        }
                    }
                }
            }
        }
        // The Keys strip carries less on its row, so it never wraps sooner
        // than a face's at the same width.
        for w in [160.0f32, 200.0, 240.0, 300.0, 400.0] {
            padded(&ctx, Vec2::new(12.0, 4.0));
            let mut lines = (0, 0);
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, 620.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        let at = ui.available_width();
                        lines = (preset_parts(ui, at, FACE_VERBS).lines, preset_parts(ui, at, KEYS_VERBS).lines);
                    });
                },
            );
            if lines.1 > lines.0 {
                bad.push(format!("{w} wide: the Keys strip is on {} lines to a face's {}", lines.1, lines.0));
            }
        }
        assert!(wrapped > 0, "no width in the sweep wraps a strip, so this proves nothing");
        assert!(bad.is_empty(), "a strip's foot is wrong:\n  {}", bad.join("\n  "));
    }

    /// **The closed menu says the preset the panel is on**, whole where it
    /// fits and cut where it does not, in the room the strip already counted
    /// for it: the strip is as tall and as wide as the foot kept back for it
    /// at every width, with the longest name a preset ships with and with one
    /// of the user's own. On none it says what it said.
    ///
    /// Undone (the name printed uncut), a long name takes the strip onto a
    /// line nobody kept back.
    #[test]
    fn the_strip_says_the_preset_it_is_on_in_the_room_it_has() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let rows = [PresetRow { name: "Warm Felt".to_owned(), path: "/p/warm".to_owned(), ..Default::default() }];
        let long = "The one from the second evening, with the window open";
        let mut bad: Vec<String> = Vec::new();
        for name in ["", "Front Door", "Seventeenth Floor", long] {
            for pad in [Vec2::new(4.0, 1.0), Vec2::new(12.0, 4.0)] {
                padded(&ctx, pad);
                for w in (120..=700).step_by(20).map(|w| w as f32) {
                    let mut typed = String::new();
                    let mut seen = None;
                    let out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, 620.0))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                                let kept = preset_foot_height(ui);
                                let gap = ui.spacing().item_spacing.y;
                                let on = Standing { name, ..Default::default() };
                                let drew = ui
                                    .scope(|ui| preset_bar_on(ui, &st.s, &rows, &mut typed, FACE_VERBS, on))
                                    .response
                                    .rect;
                                seen = Some((kept, gap + drew.height(), drew.right()));
                            });
                        },
                    );
                    let (kept, took, right) = seen.expect("the strip never drew");
                    let at = format!("{name:?}, {pad:?}, {w} wide");
                    if kept < took - 0.01 || right > w + 1.0 {
                        bad.push(format!("{at}: kept {kept:.1}, took {took:.1}, runs to {right:.1}"));
                    }
                    let words: Vec<String> = out
                        .shapes
                        .iter()
                        .filter_map(|cs| match &cs.shape {
                            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                            _ => None,
                        })
                        .collect();
                    let says = words.iter().any(|t| match (name, t.strip_suffix('\u{2026}')) {
                        ("", _) => t == LOAD,
                        (name, None) => t == name,
                        (name, Some(cut)) => name != "Front Door" && !cut.is_empty() && name.starts_with(cut),
                    });
                    if !says {
                        bad.push(format!("{at}: the menu says none of it: {words:?}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "the strip:\n  {}", bad.join("\n  "));
    }

    /// **A screen reader is told which preset the panel is on, whole**, in a
    /// strip too narrow to print it too, and that it is the preset it is
    /// being told; and with none, what the closed menu says.
    ///
    /// Undone (the menu left as egui says it), it has no name at all: a reader
    /// hears "Front Door" and not of what.
    #[test]
    fn a_reader_hears_the_whole_name_of_the_preset() {
        let st = a_test_style();
        let rows = [PresetRow { name: "Warm Felt".to_owned(), path: "/p/warm".to_owned(), ..Default::default() }];
        for (name, rows, said) in [
            ("Front Door", &rows[..], "Front Door"),
            ("Seventeenth Floor", &rows[..], "Seventeenth Floor"),
            ("", &rows[..], LOAD),
            ("", &[][..], NONE_SAVED),
        ] {
            for w in [180.0, 600.0] {
                let ctx = a_test_ctx();
                // Tabbed onto, frame by frame, until the menu has the focus:
                // that is when what a reader says of it can be read here.
                let mut heard = None;
                for _ in 0..6 {
                    let press = |pressed| egui::Event::Key {
                        key: egui::Key::Tab,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    };
                    let mut typed = String::new();
                    let out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, 200.0))),
                            events: vec![press(true), press(false)],
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                                let on = Standing { name, ..Default::default() };
                                preset_bar_on(ui, &st.s, rows, &mut typed, FACE_VERBS, on);
                            });
                        },
                    );
                    heard = heard.or(out.platform_output.events.iter().rev().find_map(|e| match e {
                        egui::output::OutputEvent::FocusGained(info) if info.typ == egui::WidgetType::ComboBox => {
                            Some((info.label.clone(), info.current_text_value.clone()))
                        }
                        _ => None,
                    }));
                }
                let (label, value) = heard.expect("the menu never had the focus");
                assert_eq!((label.as_deref(), value.as_deref()), (Some("preset"), Some(said)), "{name:?}, {w} wide");
            }
        }
    }

    /// **Nothing on the strip moves when the preset does.** Steps are pressed
    /// one after another with the pointer resting on an arrow, so the menu is
    /// as wide as its share whatever it says: under every name, and under none,
    /// each word beside it is where it was, at every width a strip is drawn at.
    ///
    /// Undone (the menu drawn as wide as its words), Save walks about.
    #[test]
    fn nothing_on_the_strip_moves_with_the_name() {
        let st = a_test_style();
        for font in face::fit::FONTS {
            let ctx = face::fit::a_ctx(font);
            padded(&ctx, Vec2::new(12.0, 4.0));
            for w in [316.0f32, 336.0, 376.0, 446.0, 576.0, 876.0] {
                let mut were: Option<Vec<(String, Rect)>> = None;
                for name in ["", "Dry Lake", "Front Door", "Seventeenth Floor", "A name of twenty-four le"] {
                    let rows = [PresetRow { name: name.to_owned(), path: "/p".to_owned(), ..Default::default() }];
                    let mut typed = String::new();
                    let out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, 200.0))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                                let on = Standing { name, ..Default::default() };
                                preset_bar_on(ui, &st.s, &rows, &mut typed, FACE_VERBS, on);
                            });
                        },
                    );
                    let mut at: Vec<(String, Rect)> = Vec::new();
                    for cs in &out.shapes {
                        match &cs.shape {
                            egui::Shape::Text(t) if ["PRESET", "Save", "Init"].contains(&t.galley.text()) => {
                                at.push((t.galley.text().to_owned(), Rect::from_min_size(t.pos, t.galley.rect.size())));
                            }
                            // The arrows and the menu's own triangle.
                            egui::Shape::Path(p) => at.push(("triangle".to_owned(), p.visual_bounding_rect())),
                            _ => {}
                        }
                    }
                    assert_eq!(at.len(), 6, "{} at {w}: {at:?}", font.key());
                    match &were {
                        None => were = Some(at),
                        Some(were) => assert_eq!(&at, were, "{} at {w}, under {name:?}", font.key()),
                    }
                }
            }
        }
    }

    /// **How many lines the strip is, at the widths that were decided**: one
    /// at the 376 points of the ten faces that go down to a 400 point window,
    /// one in the Keys window at its smallest, two in the Imager's 340, in all
    /// three fonts and with "Front Door" whole in every one.
    #[test]
    fn the_strip_is_on_the_lines_it_was_planned_on() {
        for font in face::fit::FONTS {
            let ctx = face::fit::a_ctx(font);
            padded(&ctx, Vec2::new(12.0, 4.0));
            for (w, verbs, lines) in
                [(376.0f32, FACE_VERBS, 1), (336.0, KEYS_VERBS, 1), (316.0, FACE_VERBS, 2), (446.0, FACE_VERBS, 1)]
            {
                let mut seen = None;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(w, 200.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                            let p = preset_parts(ui, w, verbs);
                            seen = Some((p.lines, p.captioned, p.menu_w >= crate::preset_menu::least_width(ui, NEVER_CUT)));
                        });
                    },
                );
                assert_eq!(seen, Some((lines, true, true)), "{} at {w}", font.key());
            }
            // And how far the 376 points of ten windows are from the wrap.
            let mut narrowest = 376.0f32;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    while preset_parts(ui, narrowest - 0.25, FACE_VERBS).lines == 1 {
                        narrowest -= 0.25;
                    }
                });
            });
            assert!(narrowest <= 336.0, "{}: one line only down to {narrowest}", font.key());
        }
    }

    /// Press the strip's left (`by` -1) or right arrow: what the strip asked
    /// for, and every word on it with the pointer still there.
    fn press_an_arrow(live: &mut FaceLive, by: i32) -> (Vec<FaceAction>, Vec<String>) {
        let st = a_test_style();
        let ctx = a_test_ctx();
        ctx.all_styles_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let mut asked = Vec::new();
        let mut clock = 0.0;
        let mut frame = |events: Vec<egui::Event>| {
            clock += 0.1;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(376.0, 200.0))),
                    time: Some(clock),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        asked.extend(preset_strip(ui, &st, live));
                    });
                },
            );
            let (mut arrows, mut words) = (Vec::new(), Vec::new());
            for cs in &out.shapes {
                match &cs.shape {
                    egui::Shape::Path(p) => arrows.push(p.visual_bounding_rect()),
                    egui::Shape::Text(t) => words.push(t.galley.text().to_owned()),
                    _ => {}
                }
            }
            arrows.sort_by(|a, b| a.left().total_cmp(&b.left()));
            (arrows, words)
        };
        let arrows = frame(Vec::new()).0;
        let at = if by < 0 { arrows[0] } else { arrows[arrows.len() - 1] }.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Rested on it first, for its words. On the frame they first show, egui
        // does not know their size yet and may have them over the arrow.
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(Vec::new());
        let words = frame(Vec::new()).1;
        frame(vec![button(true)]);
        frame(vec![button(false)]);
        frame(Vec::new());
        (asked, words)
    }

    /// **An arrow leaves the strip as the way it points and nothing more**;
    /// over an empty folder it asks nothing.
    ///
    /// Undone (`own.disable()` taken out of the arrow), the empty folder is
    /// stepped.
    #[test]
    fn an_arrow_asks_for_a_step() {
        for (saved, by) in [(true, -1), (true, 1), (false, -1), (false, 1)] {
            let mut live = a_full_face("@tangent-comp", 7);
            live.preset_rows = vec![PresetRow { name: "One".to_owned(), path: "/p/1".to_owned(), ..Default::default() }];
            if !saved {
                live.preset_rows.clear();
            }
            let asked = press_an_arrow(&mut live, by).0;
            let want = if saved { vec![FaceAction::StepPreset { by }] } else { Vec::new() };
            assert_eq!(asked, want, "saved {saved}, by {by}");
        }
    }

    /// **The IR's arrows are its impulses'**: they say so, and there is
    /// something to step when there is an impulse in the folder its browser
    /// stands in, whether or not a preset was ever saved.
    ///
    /// Undone (the strip's own steps for every face), they say "next preset"
    /// and are dead until something is saved.
    #[test]
    fn the_irs_arrows_step_its_impulses() {
        let entry = |name: &str, dir: bool| IrEntry { name: name.to_owned(), dir, seconds: 0.0 };
        for (entries, can) in [
            (vec![entry("halls", true), entry("a.wav", false)], true),
            (vec![entry("halls", true)], false),
            (Vec::new(), false),
        ] {
            let mut live = a_full_face("@tangent-ir", 2);
            live.preset_rows.clear();
            live.ir_entries = entries;
            let (asked, words) = press_an_arrow(&mut live, 1);
            let want = if can { vec![FaceAction::StepPreset { by: 1 }] } else { Vec::new() };
            assert_eq!(asked, want);
            assert!(words.iter().any(|w| w == "next impulse"), "{words:?}");
        }
    }

    /// **The words between the IR's arrows change with a press**: on no preset
    /// the menu says the impulse that plays, which is what the arrows step, and
    /// on hover that there is no preset. On a preset it says the preset, as
    /// every other panel does; with no impulse, what every other panel says
    /// there; and a unit whose arrows step presets says nothing of an impulse.
    ///
    /// Undone (`plays` left at nothing), it says "none saved yet" between two
    /// arrows that work, whichever impulse is heard.
    #[test]
    fn the_irs_menu_says_the_impulse_that_plays() {
        let st = a_test_style();
        let rows = [PresetRow { name: "My Room".to_owned(), path: "/p/room".to_owned(), ..Default::default() }];
        for (path, impulse, rows, on, says, hover) in [
            ("@tangent-ir", "/m/IRs/cab-03.wav", &[][..], "", "cab-03", Some("no presets saved yet")),
            ("@tangent-ir", "/m/IRs/cab-04.wav", &rows[..], "", "cab-04", Some("on none of the saved presets")),
            ("@tangent-ir", "/m/IRs/cab-04.wav", &rows[..], "My Room", "My Room", None),
            ("@tangent-ir", "", &rows[..], "", LOAD, None),
            ("@tangent-ir", "", &[][..], "", NONE_SAVED, None),
            ("@tangent-eq", "/m/IRs/cab-03.wav", &rows[..], "", LOAD, None),
        ] {
            let ctx = a_test_ctx();
            ctx.style_mut(|s| {
                s.interaction.tooltip_delay = 0.0;
                s.interaction.show_tooltips_only_when_still = false;
            });
            let mut live = a_full_face(path, 2);
            live.preset_rows = rows.to_vec();
            live.preset_on = on.to_owned();
            live.face.extra = vec![("ir_path".to_owned(), impulse.to_owned())];
            let mut clock = 0.0;
            let mut frame = |events: Vec<egui::Event>| -> Vec<(String, egui::Pos2)> {
                clock += 0.1;
                let screen_rect = Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(520.0, 200.0)));
                let input = egui::RawInput { screen_rect, time: Some(clock), events, ..Default::default() };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        let _ = preset_strip(ui, &st, &mut live);
                    });
                });
                let word = |cs: &egui::epaint::ClippedShape| match &cs.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_owned(), Rect::from_min_size(t.pos, t.galley.rect.size()).center())),
                    _ => None,
                };
                out.shapes.iter().filter_map(word).collect()
            };
            let words = frame(Vec::new());
            let at = words.iter().find(|(w, _)| w == says).unwrap_or_else(|| panic!("{path} {on:?}: {words:?}")).1;
            for _ in 0..3 {
                frame(vec![egui::Event::PointerMoved(at)]);
            }
            let words = frame(Vec::new());
            for note in ["no presets saved yet", "on none of the saved presets"] {
                assert_eq!(words.iter().any(|(w, _)| w == note), hover == Some(note), "{path} {says}: {words:?}");
            }
        }
    }

    /// **The menu marks the row the panel is on by its file**: of two presets
    /// of one name the second is the one marked when it is the one loaded.
    #[test]
    fn of_two_presets_of_one_name_the_right_one_stands() {
        let row = |path: &str| PresetRow { name: "Warm".to_owned(), path: path.to_owned(), ..Default::default() };
        let rows = [row("/p/a"), row("/p/b")];
        let on = |name, path| Standing { name, path, ..Default::default() }.row(&rows);
        assert_eq!(on("Warm", "/p/b"), Some(1));
        assert_eq!(on("Warm", ""), Some(0), "with no file told, the first of that name");
        assert_eq!(on("", ""), None);
        assert_eq!(on("Gone", "/p/gone"), None);
    }

    /// **Init asks for the preset the unit opens on where there is one**, and
    /// for a run of defaults where there is not; and its words say which.
    ///
    /// Undone (the `Start` arm taken out of `preset_strip`), the amp's Init is
    /// a run of its knobs and says nothing of its pedals.
    #[test]
    fn init_asks_for_the_start_where_there_is_one() {
        for (start, says) in [("Front Door", "back to Front Door, the preset a fresh one opens on"), ("", "every control back to what this unit ships with")] {
            let ctx = a_test_ctx();
            ctx.style_mut(|s| {
                s.animation_time = 0.0;
                s.interaction.tooltip_delay = 0.0;
                s.interaction.show_tooltips_only_when_still = false;
            });
            let st = a_test_style();
            let mut live = a_full_face(crate::faces_amp::AMP_PATH, 3);
            live.preset_start = start.to_owned();
            let mut clock = 0.0;
            let mut frame = |events: Vec<egui::Event>| {
                clock += 0.1;
                let mut ask = None;
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(520.0, 200.0))),
                        time: Some(clock),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                            ask = preset_strip(ui, &st, &mut live);
                        });
                    },
                );
                let words: Vec<(String, egui::Pos2)> = out
                    .shapes
                    .iter()
                    .filter_map(|cs| match &cs.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_owned(), Rect::from_min_size(t.pos, t.galley.rect.size()).center()))
                        }
                        _ => None,
                    })
                    .collect();
                (ask, words)
            };
            let (_, words) = frame(Vec::new());
            let at = words.iter().find(|(w, _)| w == "Init").expect("no Init").1;
            let mut said = Vec::new();
            for _ in 0..4 {
                said = frame(vec![egui::Event::PointerMoved(at)]).1;
            }
            assert!(said.iter().any(|(w, _)| w == says), "Init says {said:?}");
            let press = |pressed| {
                let modifiers = egui::Modifiers::NONE;
                vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers }]
            };
            let _ = frame(press(true));
            let ask = frame(press(false)).0;
            match start {
                "" => assert!(matches!(&ask, Some(FaceAction::SetMany { sets }) if !sets.is_empty()), "{ask:?}"),
                _ => assert_eq!(ask, Some(FaceAction::Start)),
            }
        }
    }

    /// **The preset menu wears the surface its strip stands on**, on every
    /// theme in both modes, for a face's strip and for the Keys window's.
    ///
    /// egui builds a popup from the context's style and puts only the menu's
    /// `popup_style` on top, and the window's dressing is on the strip's
    /// `Ui`, so the menu was egui's stock popup on every theme: its rows in
    /// the stock grey on the stock ground, and the Keys strip's Delete, in
    /// the surface's raised and ink, a second palette inside it. The rows
    /// read, which is why no sweep that read the panel saw it; the law is
    /// that ink belongs to the surface it lands on.
    ///
    /// So the menu is opened by a real press and release, and every word it
    /// paints is asked for the colour it is really drawn in (its galley's
    /// own, or the fallback where it left the placeholder, which is how a
    /// row's name is painted) and for the ground under it: the surface's ink,
    /// on one of the surface's grounds, reading there. The rows are found by
    /// name, so a menu that never opened fails rather than passes.
    #[test]
    fn the_preset_menu_wears_the_surface_it_opens_from() {
        use crate::recorder_panel::contrast_ratio;
        let ctx = a_test_ctx();
        // A popup fades in, and a word read mid-fade is its ink at part
        // opacity: the colour under test, not the one on screen.
        ctx.style_mut(|s| s.animation_time = 0.0);
        let rows: Vec<PresetRow> = ["Warm Felt", "Hard Hammers"]
            .iter()
            .map(|name| PresetRow {
                name: (*name).to_owned(),
                path: format!("/Presets/Tangent Keys/{name}.tangentpreset"),
                ..Default::default()
            })
            .collect();
        let ink_of = |t: &egui::epaint::TextShape| {
            t.override_text_color.unwrap_or_else(|| {
                t.galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.color)
                    .filter(|c| *c != egui::Color32::PLACEHOLDER)
                    .unwrap_or(t.fallback_color)
            })
        };
        let mut bad: Vec<String> = Vec::new();
        let mut case = 0usize;
        for theme in crate::theme::factory() {
            for dark in [false, true] {
                let mut set = crate::settings::Settings::default();
                theme.apply(&mut set);
                set.dark_mode = dark;
                let s = crate::recorder_panel::surface_of(crate::recorder_panel::panel_face(&set));
                for (strip, verbs) in [("a face's", FACE_VERBS), ("the Keys window's", KEYS_VERBS)] {
                    // A menu of its own per case, so no case finds the last
                    // one's open.
                    case += 1;
                    let at = format!("{} {} {strip}", theme.name, if dark { "dark" } else { "light" });
                    let mut name = String::new();
                    let mut frame = |events: Vec<egui::Event>| {
                        ctx.run(
                            egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(420.0, 300.0))),
                                events,
                                ..Default::default()
                            },
                            |ctx| {
                                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                                    face::fit::dress(ui.style_mut(), &s);
                                    ui.painter().rect_filled(ui.max_rect(), 0.0, s.bg);
                                    ui.push_id(case, |ui| {
                                        let _ = preset_bar_on(ui, &s, &rows, &mut name, verbs, Standing::default());
                                    });
                                });
                            },
                        )
                    };
                    let shut = frame(Vec::new());
                    let menu = shut
                        .shapes
                        .iter()
                        .find_map(|cs| match &cs.shape {
                            egui::Shape::Text(t) if t.galley.text() == "load\u{2026}" => {
                                Some(Rect::from_min_size(t.pos, t.galley.rect.size()).center())
                            }
                            _ => None,
                        })
                        .expect("the strip has no menu");
                    for pressed in [true, false] {
                        let mut events = vec![egui::Event::PointerMoved(menu)];
                        events.push(egui::Event::PointerButton {
                            pos: menu,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                        let _ = frame(events);
                    }
                    let _ = frame(Vec::new());
                    let open = frame(Vec::new());
                    // Paint order: the ground under a word is the last opaque
                    // rectangle painted before it that holds it.
                    let mut grounds: Vec<(Rect, egui::Color32)> = Vec::new();
                    let mut named = 0usize;
                    for cs in &open.shapes {
                        match &cs.shape {
                            egui::Shape::Rect(r) if r.fill.a() == 255 && r.rect.is_positive() => {
                                grounds.push((r.rect, r.fill));
                            }
                            egui::Shape::Text(t) => {
                                let word = t.galley.text();
                                let in_menu = rows.iter().any(|r| r.name == word) || word == "Delete";
                                if !in_menu {
                                    continue;
                                }
                                named += usize::from(word != "Delete");
                                let box_ = Rect::from_min_size(t.pos, t.galley.rect.size());
                                let under = grounds
                                    .iter()
                                    .rev()
                                    .find(|(r, _)| r.contains_rect(box_))
                                    .map_or(s.bg, |&(_, c)| c);
                                let ink = ink_of(t);
                                if ink != s.ink {
                                    bad.push(format!("{at}: {word:?} is {ink:?}, not the surface's ink {:?}", s.ink));
                                }
                                if ![s.bg, s.raised, s.hover].contains(&under) {
                                    bad.push(format!("{at}: {word:?} lands on {under:?}, none of the surface's grounds"));
                                }
                                if contrast_ratio(ink, under) < 4.5 {
                                    bad.push(format!("{at}: {word:?} reads {:.2}:1", contrast_ratio(ink, under)));
                                }
                            }
                            _ => {}
                        }
                    }
                    if named < rows.len() {
                        bad.push(format!("{at}: the menu did not open, or lost a row ({named} of {})", rows.len()));
                    }
                }
            }
        }
        bad.dedup();
        assert!(bad.is_empty(), "the preset menu is not dressed as its strip:\n  {}", bad.join("\n  "));
    }

    /// **A preset says what it is when the pointer rests on its row**, on a
    /// face's strip and on the Keys window's, and the menu is otherwise the
    /// menu it was: a preset whose file says nothing shows nothing, resting
    /// on a row asks for nothing, the rows do not move while the words are
    /// up, and a press through them still loads.
    ///
    /// The menu is opened by a real press and release and read off the
    /// shape stream. Undone (the row drawn without its hover), it fails with
    /// "resting on Night Harbour says nothing".
    #[test]
    fn a_preset_row_says_what_it_is_on_hover_and_loads_as_before() {
        let line = "the two speakers trading every chord";
        let rows = vec![
            PresetRow { name: "Night Harbour".to_owned(), path: "/p/night".to_owned(), about: line.to_owned(), ..Default::default() },
            PresetRow { name: "My Own".to_owned(), path: "/p/own".to_owned(), ..Default::default() },
        ];
        for verbs in [FACE_VERBS, KEYS_VERBS] {
            let ctx = a_test_ctx();
            ctx.style_mut(|s| {
                s.animation_time = 0.0;
                s.interaction.tooltip_delay = 0.0;
                s.interaction.show_tooltips_only_when_still = false;
            });
            let st = a_test_style();
            let mut name = String::new();
            let mut clock = 0.0;
            let mut frame = |events: Vec<egui::Event>| {
                clock += 0.1;
                let mut ask = None;
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(520.0, 400.0))),
                        time: Some(clock),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                            ask = preset_bar_on(ui, &st.s, &rows, &mut name, verbs, Standing::default());
                        });
                    },
                );
                let words: Vec<(String, Rect)> = out
                    .shapes
                    .iter()
                    .filter_map(|cs| match &cs.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_owned(), Rect::from_min_size(t.pos, t.galley.rect.size())))
                        }
                        _ => None,
                    })
                    .collect();
                (ask, words)
            };
            let find = |words: &[(String, Rect)], text: &str| {
                words.iter().find(|(w, _)| w == text).map(|(_, r)| *r)
            };
            let press = |pos: egui::Pos2, pressed: bool| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            let (_, shut) = frame(Vec::new());
            let menu = find(&shut, "load\u{2026}").expect("the strip has no menu").center();
            let _ = frame(press(menu, true));
            let _ = frame(press(menu, false));
            let _ = frame(Vec::new());
            let (_, open) = frame(Vec::new());
            let [first, second] = ["Night Harbour", "My Own"].map(|n| find(&open, n).expect("the menu did not open"));

            let mut rest = |at: egui::Pos2| {
                let mut last = (None, Vec::new());
                for _ in 0..4 {
                    last = frame(vec![egui::Event::PointerMoved(at)]);
                    assert!(last.0.is_none(), "resting on a row asked for something");
                }
                last.1
            };
            let over = rest(first.center());
            assert!(find(&over, line).is_some(), "resting on Night Harbour says nothing: {over:?}");
            assert_eq!(find(&over, "Night Harbour"), Some(first), "the row moved under its own words");
            assert_eq!(find(&over, "My Own"), Some(second), "the row below moved");
            let over = rest(second.center());
            assert!(find(&over, line).is_none(), "one preset's words stand over another");
            // The lit row of the Keys window's menu has its Delete on it.
            let more = usize::from(verbs.delete);
            assert_eq!(over.len(), open.len() + more, "a preset that says nothing shows something: {over:?}");

            let _ = rest(first.center());
            let (down, _) = frame(press(first.center(), true));
            let (up, _) = frame(press(first.center(), false));
            assert!(
                matches!(down.or(up), Some(PresetAsk::Load(path)) if path == "/p/night"),
                "a press on a row with its words up did not load it"
            );
        }
    }

    /// **The list does not flinch when it is pressed.**
    ///
    /// `face::a_dragged_row_never_moves_the_rows_under_it` is the same
    /// proof for the kit rows, and it exists because the obvious spelling of
    /// "keep the first ask" stops drawing everything under whichever widget
    /// acted. A browser that dropped its lower rows on the frame a press
    /// landed would strobe under every click, and — worse — no row could
    /// ever see a second press, because a widget that is absent every other
    /// frame is a widget nothing can be double-clicked on.
    ///
    /// So: count what gets painted inside the list on a resting frame, then
    /// on the press and the release, and demand the three agree.
    #[test]
    fn the_list_does_not_flinch_on_the_frame_it_is_pressed() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        let size = Vec2::new(1000.0, 620.0);
        let mut live = a_full_face("@tangent-ir", 2);
        let l = ir_layout(&ctx, size);
        let at = l.browse_rows()[4].center();
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let mut counts = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        ] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let _ = draw(ui, &st, &mut live);
                        });
                },
            );
            // The WORDS in the list, not every shape in it: the row under
            // the pointer grows a highlight on the frames it is hovered,
            // and that appearing is the panel working rather than flinching.
            // A row that stopped being drawn takes its name with it.
            counts.push(
                out.shapes
                    .iter()
                    .filter(|cs| {
                        let b = cs.shape.visual_bounding_rect();
                        matches!(cs.shape, egui::Shape::Text(_))
                            && b.is_positive()
                            && l.browse_list.contains_rect(b)
                    })
                    .count(),
            );
        }
        assert!(
            counts.windows(2).all(|w| w[0] == w[1]),
            "the list flinched under the press: {counts:?}"
        );
        assert!(counts[0] > 10, "nothing was drawn to flinch: {counts:?}");
    }

    /// **The wheel walks the listing, and stops at the ends.** The drumpad
    /// explorer's own feel, from the drumpad's own accrual: three rows a
    /// NOTCH of intent, so one mouse notch and a thirty-event trackpad flick
    /// mean the same amount of walking rather than the flick throwing the
    /// list end to end.
    #[test]
    fn the_wheel_walks_the_listing_and_stops_at_both_ends() {
        let ctx = a_test_ctx();
        let st = a_test_style();
        // A short panel, so a listing of thirty-three has somewhere to go.
        let size = Vec2::new(1000.0, 260.0);
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let l = ir_layout(&ctx, size);
        let over = l.browse_list.center();
        let mut live = a_full_face("@tangent-ir", 2);
        let rows = l.browse_rows().len();
        assert!(
            live.ir_entries.len() > rows,
            "the folder fits the pane, so there is nothing to scroll"
        );
        let turn = |live: &mut FaceLive, delta: f32, n: usize| {
            for _ in 0..n {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events: vec![
                            egui::Event::PointerMoved(over),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0.0, delta),
                                modifiers: Default::default(),
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let _ = draw(ui, &st, live);
                            });
                    },
                );
            }
        };
        // One notch, one step of three rows — a wheel that walked per EVENT
        // would have thrown the list to its end on the flick below.
        turn(&mut live, -40.0, 1);
        assert_eq!(live.ir_scroll, 3, "one notch did not walk three rows");
        // A flick: thirty small events worth three notches in total.
        turn(&mut live, -4.0, 30);
        assert_eq!(live.ir_scroll, 12, "the flick walked {} rows", live.ir_scroll);
        // Down to the end and no further: a browser scrolled into empty
        // space is a browser that looks broken with nothing wrong under it.
        turn(&mut live, -40.0, 40);
        assert_eq!(live.ir_scroll, live.ir_entries.len() - rows);
        // And back to the top, which is where it stops.
        turn(&mut live, 40.0, 60);
        assert_eq!(live.ir_scroll, 0);
    }

}
