//! **The host's half of an amp preset's board**: which of its pedals this
//! machine can stand in front of the amp, and the settings of all of them put
//! on what is playing.
//!
//! The file's format is `tangent_ui::preset::BoardSeat`'s and the desk's half
//! is `tangent_ui`'s `app_board.rs`, which says which bay is to stand where
//! and hands the host its settings (`TangentApp::take_bay_settings`).

use tangent_ui::app::TangentApp;
use tangent_ui::desk_id::SeatBay;
use tangent_ui::ports::{BaySettings, SeatLoaded};
use tangent_ui::recorder::AMP_PEDALS;

use crate::builtin_fx::{
    extra_from_state, is_extra_symbol, preset_values, spec_for, state_text, values_from_state, UnitSpec, DENOISE_PATH, IR_PATH,
};
use crate::desktop::{is_instrument_sentinel, preset_impulse};
use crate::engine_bridge::{Bridge, EngineBay};
use crate::instrument::Engine;
use crate::shelf::{shelve_displaced, DisplacedShelf};

/// **The board a preset carries, as far as this machine can stand it**, and
/// the name of every pedal it cannot: a built-in this build does not have, a
/// hosted plugin `installed` does not know. Their places come out empty.
/// `None` for a preset with no board in it.
///
/// A preset can come from anybody, so a hosted plugin is only ever one the
/// app's own list has, never a file the preset points at, and of what a
/// built-in keeps that is no knob only a denoiser's learned levels and a
/// convolver's impulse are read, the impulse by the rule its own presets go
/// by (`preset_impulse`).
pub(crate) fn preset_board(
    state: &[(String, String)],
    installed: impl Fn(&str) -> bool,
) -> Option<(Vec<SeatLoaded>, Vec<String>)> {
    let mut missing: Vec<String> = Vec::new();
    let mut seats = Vec::with_capacity(AMP_PEDALS);
    for seat in tangent_ui::preset::board_of(state)? {
        let ours = tangent_ui::dialogs::is_builtin(&seat.path);
        let here = seat.path.is_empty()
            || if ours { spec_for(&seat.path).is_some() || is_instrument_sentinel(&seat.path) } else { installed(&seat.path) };
        if !here {
            let name = pedal_name(&seat.path);
            if !missing.contains(&name) {
                missing.push(name);
            }
            seats.push(SeatLoaded::default());
            continue;
        }
        let knobs: Vec<(String, f64)> = seat
            .lines
            .iter()
            .filter(|(symbol, _)| !is_extra_symbol(&seat.path, symbol))
            .filter_map(|(symbol, v)| Some((symbol.clone(), v.parse::<f64>().ok().filter(|v| v.is_finite())?)))
            .collect();
        let extra = match seat.path.as_str() {
            DENOISE_PATH => learned_levels(DENOISE_PATH, &seat.lines),
            IR_PATH => Some(preset_impulse(IR_PATH, &seat.lines))
                .filter(|path| !path.is_empty())
                .map(|path| ("ir_path".to_owned(), path))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        };
        let values = preset_values(&seat.path, &knobs).unwrap_or_default();
        seats.push(SeatLoaded { path: seat.path, on: seat.on, values, extra });
    }
    Some((seats, missing))
}

/// **The levels a denoiser's preset was saved with**, out of a preset's own
/// lines or out of a place on an amp's board: what it had learned, line by
/// line, those that read as a number. Nothing for any other unit.
pub(crate) fn learned_levels(unit: &str, lines: &[(String, String)]) -> Vec<(String, String)> {
    let level = |(symbol, v): &&(String, String)| {
        is_extra_symbol(DENOISE_PATH, symbol) && v.parse::<f32>().is_ok_and(f32::is_finite)
    };
    if unit == DENOISE_PATH { lines.iter().filter(level).cloned().collect() } else { Vec::new() }
}

/// What a pedal is called when it is not here to be asked: a bundle by its
/// file's name, a built-in by its path spelled out.
fn pedal_name(path: &str) -> String {
    if !tangent_ui::dialogs::is_builtin(path) {
        let leaf = path.rsplit(['/', '\\']).next().unwrap_or(path);
        return leaf.strip_suffix(".vst3").unwrap_or(leaf).to_owned();
    }
    let word = |w: &str| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>();
    path.trim_start_matches('@').split('-').map(word).collect::<Vec<_>>().join(" ")
}

/// The one line a load says about the pedals it could not stand, or nothing.
pub(crate) fn missing_line(preset: &str, missing: &[String]) -> Option<String> {
    let (last, rest) = missing.split_last()?;
    let names = if rest.is_empty() { last.clone() } else { format!("{} and {last}", rest.join(", ")) };
    let (are, places) = if rest.is_empty() { ("is", "its place is") } else { ("are", "their places are") };
    Some(format!("{preset}: {names} {are} not on this machine, so {places} empty."))
}

/// **Settings landed on their bays**, before the reconcile loads anything:
/// a preset's, its undo's, its redo's.
///
/// A bay whose plugin is playing already is turned knob by knob, so what is
/// ringing rings on through the units' own ramps. A plugin on its way in is
/// handed them through the displaced shelf, which is what the reconcile seats
/// it from first (`shelf::incoming_state`), so it plays them from its first
/// block; and what this writes there outranks what the plugin was playing
/// when it last left that bay, because an undo knows which visit it is going
/// back to and the shelf holds only the last.
///
/// Answers the bays that hold the right plugin and have to be built again
/// for it: what is not a knob (an impulse) is read when a unit is built. Only
/// what the unit keeps counts (`is_extra_symbol`). A face carries more than
/// that, such as the levels at a hardware insert's jacks, and a unit rebuilt
/// because a level had moved would click at every preset and every undo.
///
/// `due` says a bay is waiting to be built again already, for a file bound
/// since the last frame. What plays there is on its way out and what replaces
/// it is read from the state written as the file was bound, so a knob turned
/// on it now would be lost with it: these go in through the shelf as well.
pub(crate) fn land_settings(
    app: &mut TangentApp,
    bridge: &Bridge,
    mut engine: Option<&mut Engine>,
    displaced: &mut DisplacedShelf,
    due: impl Fn(EngineBay) -> bool,
    settings: Vec<BaySettings>,
) -> Vec<SeatBay> {
    let mut rebuild = Vec::new();
    for s in settings {
        let Some(spec) = spec_for(&s.path) else { continue };
        let keeps: Vec<(String, String)> = s.extra.iter().filter(|(k, _)| is_extra_symbol(&s.path, k)).cloned().collect();
        let named = |symbol: &str| s.values.iter().find(|(k, v)| k == symbol && v.is_finite()).map(|(_, v)| *v);
        let playing = engine.as_deref_mut().zip(bridge.engine_bay(s.bay)).filter(|(e, at)| {
            !due(*at)
                && app.plugin(s.bay) == Some(s.path.as_str())
                && e.insert_at(at.0, at.1).and_then(|l| l.bundle.to_str()) == Some(s.path.as_str())
        });
        if let Some((e, at)) = playing {
            if e.builtin_extra_at(at.0, at.1) == keeps.as_slice() {
                let stands = e.builtin_insert_at(at.0, at.1).map(|(_, v)| v.to_vec()).unwrap_or_default();
                for (p, stands) in spec.params.iter().zip(stands) {
                    if let Some(v) = named(p.symbol).filter(|v| *v != stands) {
                        e.set_insert_param_at(at.0, at.1, p.id, v);
                    }
                }
                crate::desktop::push_builtin_faces(app, e, (s.bay.seat, at.0));
                continue;
            }
            rebuild.push(s.bay);
        }
        let values: Vec<f32> = spec.params.iter().map(|p| named(p.symbol).unwrap_or(p.default)).collect();
        shelve_displaced(displaced, (s.bay, s.path), state_text(spec, &values, &keeps).into_bytes());
    }
    rebuild
}

/// **A file bound to a bay whose settings may still be on their way in.**
/// What the bay holds from here on that is no knob, with `lines` in place of
/// what those say now, and the state to write for the unit that will play it.
///
/// `plays` is what the engine has there: its knobs and its lines. The shelf
/// outranks that, because a preset landed on a bay that is about to be built
/// again left its knobs there and not on the unit (`land_settings`). It
/// outranks the state file as well (`shelf::incoming_state`), so what waited
/// there is taken off it and written with the file. Left standing, two sampler
/// presets a frame apart ended on the second one's knobs over the first one's
/// sample.
pub(crate) fn bind_lines(
    displaced: &mut DisplacedShelf,
    bay: SeatBay,
    spec: &UnitSpec,
    plays: (&[f32], &[(String, String)]),
    lines: &[(&str, String)],
) -> (Vec<(String, String)>, Vec<u8>) {
    let waits = displaced.remove(&(bay, spec.path.to_owned()));
    let waits = waits.and_then(|s| Some((values_from_state(spec, &s.blob).ok()?, extra_from_state(spec, &s.blob))));
    let (values, mut extra) = waits.unwrap_or_else(|| (plays.0.to_vec(), plays.1.to_vec()));
    extra.retain(|(k, _)| !lines.iter().any(|(line, _)| line == k));
    extra.extend(lines.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    let blob = state_text(spec, &values, &extra).into_bytes();
    (extra, blob)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tangent_ui::preset::board_key;

    fn state(places: &[(usize, &str)]) -> Vec<(String, String)> {
        places.iter().map(|(n, text)| (board_key(*n), (*text).to_owned())).collect()
    }

    /// **A preset's board is stood as far as this machine can stand it.** A
    /// built-in comes with every one of its knobs, those the file does not
    /// name at their defaults and those it names that this build does not
    /// have carried along; a hosted plugin only if it is installed; a pedal
    /// this build does not have, and a plugin that is not here, each leave
    /// their place empty and are named, once each, in one line.
    #[test]
    fn a_board_is_stood_as_far_as_this_machine_can_and_says_the_rest_once() {
        let state = state(&[
            (0, "@tangent-comp\non\nthreshold=0.25\nsheen=0.5\n"),
            (1, "@tangent-flanger\non\nrate=0.5\n"),
            (2, "/Plug-Ins/Room.vst3\noff\n"),
            (3, "/Plug-Ins/Gone.vst3\non\n"),
            (4, "/Other/Gone.vst3\non\n"),
            (5, ""),
        ]);
        let (board, missing) = preset_board(&state, |p| p == "/Plug-Ins/Room.vst3").expect("a board");
        assert_eq!(board.len(), AMP_PEDALS);
        let comp = &board[0];
        assert!(comp.on && comp.path == crate::builtin_fx::COMP_PATH);
        let knob = |s: &str| comp.values.iter().find(|(k, _)| k == s).map(|(_, v)| *v);
        assert_eq!(knob("threshold"), Some(0.25));
        assert_eq!(knob("ratio"), Some(f64::from(0.463_f32)), "a knob the file does not name is not at its default");
        assert_eq!(knob("sheen"), Some(0.5));
        assert_eq!((board[2].path.as_str(), board[2].on), ("/Plug-Ins/Room.vst3", false));
        assert!(board[2].values.is_empty());
        for n in [1, 3, 4, 5, 6] {
            assert_eq!(board[n], SeatLoaded::default(), "place {n}");
        }
        assert_eq!(missing, ["Tangent Flanger", "Gone"]);
        assert_eq!(
            missing_line("Tone", &missing).as_deref(),
            Some("Tone: Tangent Flanger and Gone are not on this machine, so their places are empty.")
        );
        assert_eq!(
            missing_line("Tone", &missing[1..]).as_deref(),
            Some("Tone: Gone is not on this machine, so its place is empty.")
        );
        assert_eq!(missing_line("Tone", &[]), None);
        assert_eq!(preset_board(&[("ir_path".to_owned(), "/x.wav".to_owned())], |_| true), None);
    }

    /// What a pedal keeps that is no knob is read from a preset only where it
    /// cannot do harm: an impulse by an absolute path and never one of the
    /// impulse road's asks, a denoiser's levels as numbers, and a hardware
    /// insert's jacks not at all.
    #[test]
    fn a_board_takes_an_impulse_and_never_an_ask_or_somebody_elses_jacks() {
        let plate = std::env::temp_dir().join("Plate.wav").to_string_lossy().into_owned();
        let extra = |path: &str, line: &str| {
            let (board, _) = preset_board(&state(&[(0, &format!("{path}\non\n{line}\n"))]), |_| true).expect("a board");
            board[0].extra.clone()
        };
        assert_eq!(extra(IR_PATH, &format!("ir_path={plate}")), [("ir_path".to_owned(), plate.clone())]);
        let ask = tangent_ui::dialogs::ir_delete_ask(&plate);
        assert!(extra(IR_PATH, &format!("ir_path={ask}")).is_empty());
        assert!(extra(IR_PATH, "ir_path=Plate.wav").is_empty());
        assert_eq!(extra(DENOISE_PATH, "t3=-61.5"), [("t3".to_owned(), "-61.5".to_owned())]);
        assert!(extra(DENOISE_PATH, "t3=loud").is_empty());
        assert!(extra(crate::builtin_fx::HWINSERT_PATH, "send=1,2").is_empty());
    }

    /// **What a denoiser learned comes out of its preset whole**, both halves
    /// of it and nothing else; and no other unit's preset hands a line on.
    ///
    /// Undone (`learned_levels` answering nothing), the levels a save wrote
    /// are lost at the load, as they were.
    #[test]
    fn a_denoisers_levels_come_out_of_its_preset() {
        let line = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        let state = [line("t0", "-61.5"), line("k0", "0.5"), line("t31", "NaN"), line("t32", "1"), line("ir_path", "/x.wav")];
        assert_eq!(learned_levels(DENOISE_PATH, &state), [line("t0", "-61.5"), line("k0", "0.5")]);
        assert!(learned_levels(IR_PATH, &state).is_empty());
        // And the load is where they go: a save writes them, so a load that
        // does not read them loses them.
        let host = include_str!("desktop.rs");
        assert!(host.contains("extra: crate::board::learned_levels(unit, &p.state),"));
    }
}
