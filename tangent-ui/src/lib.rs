//! Tangent's user interface, drawn by the desktop app.
//!
//! Everything here draws with `egui` and nothing here knows what is hosting it.
//! See `Cargo.toml` for why the absent dependencies matter more than the
//! present ones.

/// Focus, keyboard reach and screen-reader semantics for surfaces made of one
/// `Painter`. See the module for why every panel needed a second enumerator.
pub mod a11y;
pub mod app;
/// Automation curves: a control's value written down as a shape over time.
pub mod automation;
/// The busy overlay: what covers a mid-session stall, and says what it is.
pub mod busy;
pub mod chord_strip;
/// Identity on the desk: tracks, racks and bays named by what they are, not
/// by where they sit. Pure; see the module for why positions had to go.
pub mod desk_id;
/// The desk's shape worked out once: drawn order, ranks, classes, folders
/// and clip counts, so every view is O(visible).
pub mod desk_index;
/// The frozen 32-channel seat map and its one road to identity.
pub mod desk_legacy;
/// The desk as the list of tracks that exist, by identity: rows, the
/// specials, plugins by bay, routes, keys. Pure until W6 makes it live.
pub mod desk_model;
/// Format 2: the one desk reader and writer for settings and documents,
/// and the one switch every format-2 side effect reads.
pub mod desk_format;
/// Which way audio flows between the desk's strips, and the one question a
/// route or send picker asks of it: would this close a loop.
pub mod desk_topology;
/// A panel in a window of its own: the one road between such a panel and
/// `shell::surface`, and every rule that window keeps.
pub mod detached;
pub mod dialogs;
pub mod face;
pub mod faces;
pub mod faces_amp;
pub mod faces_analog;
pub mod faces_bitcrush;
pub mod faces_hwinsert;
pub mod faces_phaser;
pub mod faces_sampler;
pub mod faces_tape;
pub mod faces_verb;
/// The drumpad's document: the kit, saved beside the arrangement.
pub mod drumpad;
/// The drumpad: sixteen sample pads in a popup that floats over any view.
pub mod drumpad_panel;
pub mod fonts;
pub mod fretboard_panel;
pub mod host;
/// The instrument icon set: raw coverage, tinted by the caller.
pub mod icons;
pub mod keys;
pub mod melody;
pub mod melody_panel;
pub mod menu;
pub mod midi_event;
/// What a MIDI port is called, where the system's own name does not last.
pub mod midi_port_name;
/// Small moulded parts, lit from above: the transport row's buttons and the
/// theory view's frames.
mod moulded;
/// The app's important messages, said in the corner of the window rather than
/// in a child window that has to win a z-order fight to be seen.
pub mod notify;
pub mod piano;
pub mod peaks;
pub mod ports;
pub mod preset;
/// The preset menu every strip wears, and the arrows either side of it.
mod preset_menu;
mod preset_way;
pub mod quantize;
pub mod recorder;
pub mod analyzer;
pub mod scope;
/// The mixer view: every source in the app, drawn as a channel strip.
pub mod mixer_panel;
pub mod recorder_panel;
pub mod arrangement;
pub mod smf_read;
/// Writing arrangement notes back out as a `.mid`. The mirror of
/// [`smf_read`], hand-rolled behind the same firewall and for the same
/// reason — see its header for why `tangent-record`'s writer is unreachable
/// and would be the wrong shape even if it were not.
pub mod smf_write;
pub mod arrangement_panel;
pub mod midi_editor;
pub mod settings;
/// Every desk this app ever wrote, lifted onto the frozen 32-wide shape:
/// the era lifts, their provenance and the legacy global-shelf map.
pub mod desk_lift;
/// The era corpus: one literal fixture per desk shape the app has written,
/// and the scans that keep the lifts off the live constants. Test-only.
#[cfg(test)]
mod era_corpus;
/// The phrase scan over every surface that says what a supporter key does.
/// Test-only.
#[cfg(test)]
mod copy_scan;
/// The ban scan over every crate's shipped code: no live code names the
/// fixed desk's width or what grew from it. Test-only.
#[cfg(test)]
mod ban_scan;
/// Musical time: the tempo map, the meter map, and the two conversions
/// everything else in the app used to do with a multiply.
pub mod tempo;
pub mod varispeed;
/// Tape start and stop: whether Play spins the desk up and Stop winds it
/// down, and how long each takes. The setting only; the engine is the motor.
pub mod motor;
pub mod confetti;
/// The names a MIDI assignment is saved by: which control, which knob of the
/// controller, and how the one moves the other.
pub mod control_name;
/// What a frame's messages from a controller mean: pickup, encoders, pairs
/// and presses. Pure.
pub mod control_brain;
/// What is assigned: the app's list, the project's, and the table the MIDI
/// callback and the audio thread read.
pub mod control_map;
/// What a plugin window drew, control by control: the widgets say it as they
/// go, and only while somebody asks.
mod control_report;
/// What a person sees and presses while they assign a controller: the lit
/// controls, and the press that picks one and reaches nothing else.
mod control_lights;
/// The two windows of the controllers: what to do now, and the list.
mod assign_panel;
pub mod splash;
pub mod staff;
pub mod shell;
pub mod routing;
pub mod theme;
pub mod theory_panel;
pub mod tapring;
/// Documents of a known size for the perf probes, and the probes that need
/// nothing but a document. Test-only; see the module header.
#[cfg(test)]
pub(crate) mod perf_fixtures;

/// The version the About box reports.
///
/// Named rather than incidental: `env!("CARGO_PKG_VERSION")` inside `dialogs`
/// now reads THIS crate's version, not the binary's. They are the same string
/// because both take `version.workspace = true`, and this constant is where
/// that coupling is written down so it cannot quietly stop being true.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
