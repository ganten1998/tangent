//! **What a first evening with a guitar on a PC met**, as far as this machine
//! can check it: the decisions of the reopening, and that the host asks them
//! where it must. A real driver, a real switch of system and the installer's
//! last page are for hands on a PC. The rule for a plugin's arrival is
//! `tangent-ui`'s (`app_seat_rule_tests.rs`), the input's menu and its name
//! `devices.rs`'s.

use super::*;

/// This crate's host without its tests.
fn host() -> &'static str {
    let whole = include_str!("desktop.rs");
    &whole[..whole.find("\nmod tests {").expect("the tests module")]
}

/// The body of one of the host's functions.
fn body(name: &str) -> &'static str {
    let src = host();
    let at = src.find(name).unwrap_or_else(|| panic!("`{name}` is gone"));
    let rest = &src[at..];
    &rest[..rest[1..].find("\n    }\n").map_or(rest.len(), |n| n + 1)]
}

/// `needles` in the order given, each after the one before.
fn in_order(src: &str, needles: &[&str]) {
    let mut at = 0;
    for n in needles {
        at += src[at..].find(n).unwrap_or_else(|| panic!("no `{n}` where it belongs")) + n.len();
    }
}

/// **A press on the chosen system opens the audio again, once, and never
/// under a recording.** Fails with the answer always no: a driver another
/// program had let go of needed a restart.
#[test]
fn a_press_on_the_chosen_system_opens_the_audio_once() {
    assert!(opens_again(1, 0, false));
    assert!(!opens_again(1, 1, false), "one press opens it every frame");
    assert!(!opens_again(1, 0, true), "a press cut a recording");
    assert!(opens_again(2, 0, false), "a press kept through a recording is not answered after it");
    let fill = body("fn fill_recorder_state(&mut self");
    in_order(
        fill,
        &[
            "let open_again = opens_again(",
            "let path_changed = open_again\n",
            "if path_changed && !self.recorder.session.is_recording() {",
            "self.recorder.open_asks_seen = asks;",
            "if open_again {",
            "self.recorder.doa.hardware_changed();",
            "self.recorder.engine_retry = None;",
            "self.recorder.open_by_hand = true;",
            "self.retire_engine();",
            "tangent_record::audio::ask_the_system_again();",
            "self.open_audio_path(ctx);",
        ],
    );
}

/// **A press that gets the same answer is told so again**, and choosing the
/// stand-in for good is not called a way back. A stand-in is said once and
/// kept quiet through every rebuild, so a press on the system it stands in
/// for changed nothing and said nothing; and a press on the stand-in itself
/// was answered with "Back on ASIO" while the other system played. Fails
/// with `by_hand` left out of any of the three, or the setting not asked.
#[test]
fn a_press_that_changes_nothing_says_so_and_a_stand_in_kept_is_no_way_back() {
    let start = body("fn start_engine(&mut self");
    assert!(start.contains("let by_hand = std::mem::take(&mut self.recorder.open_by_hand);"));
    let said: Vec<&str> = start.split("let already_standing_in = ").skip(1).collect();
    assert_eq!(said.len(), 3, "a road to a stand-in came or went");
    for s in said {
        let asked = &s[..s.find(';').expect("its end")];
        assert!(asked.ends_with(" && !by_hand"), "a press gets no word: {asked}");
    }
    in_order(
        start,
        &[
            "if let Some(was) = self.recorder.fallback.take() {",
            "if chosen.as_deref() == Some(was.as_str()) {",
            "format!(\"Back on {was} - {}\", e.output().device)",
        ],
    );
}

/// **The input is not opened by itself on the way to a new system.** The
/// change lets go of the old input at once and the path opens a frame later;
/// in between, the frame's own look at the input found one due and opened
/// it, alone, on the new system: its driver loaded, started and thrown away
/// a frame before the output asked for it. Fails with the look taken anyway.
#[test]
fn the_input_waits_for_the_path_that_is_about_to_open() {
    assert!(input_waits_for_the_path(Some(&Chore::AudioPath)));
    assert!(!input_waits_for_the_path(None), "an input chosen in the band is never opened");
    assert!(!input_waits_for_the_path(Some(&Chore::RescanPlugins)), "work of another kind holds the input up");
    let host = host();
    assert_eq!(host.matches("self.reconcile_audio(false);").count(), 1, "a second look at the input every frame");
    in_order(host, &["if !input_waits_for_the_path(self.chore.as_ref()) {", "self.reconcile_audio(false);"]);
    in_order(body("fn open_audio_path(&mut self"), &["self.announce(", "Chore::AudioPath"]);
    // And an open Setup is told what came of it, once both halves are up.
    in_order(
        body("fn open_audio_path_now(&mut self"),
        &["self.start_engine(ctx);", "self.reconcile_audio(true);", "self.app.audio_path_opened();"],
    );
}

/// **A change of system lets go of the old one's input at the switch**, in
/// the host and in the settings both, before the new one is opened. Fails
/// with either line gone: the other one's copy is written back.
#[test]
fn a_change_of_system_lets_go_of_the_old_ones_input() {
    in_order(
        body("fn fill_recorder_state(&mut self"),
        &[
            "let system_moved = self.recorder.system_open != want_system;",
            "if system_moved {",
            "crate::devices::forget_input(&self.recorder.audio);",
            "self.app.forget_audio_input();",
            "self.recorder.system_open = want_system.clone();",
            "tangent_record::audio::set_system(want_system.as_deref());",
            // What the new system had before is asked for by the new
            // system's name, and so once the process is on it.
            ".ask_again(&tangent_record::audio::active_system(), &self.recorder.audio);",
            "self.open_audio_path(ctx);",
        ],
    );
    in_order(
        body("fn reconcile_audio(&mut self"),
        &[
            "self.app.set_input_width(crate::devices::menu_width(",
            "crate::devices::wanted_device_width(&self.recorder.audio)",
            "self.recorder.session.device_channels()",
        ],
    );
}

/// **Every road an input is settled by keeps it for the way back**, the one
/// that only picks another channel of the open device included. Fails with
/// that road settling for itself, as both did: IN 2 chosen under one system
/// came back as the IN 1 the stream was opened with.
#[test]
fn an_input_is_kept_for_its_system_wherever_it_is_settled() {
    in_order(
        body("fn settle_audio_input(&mut self)"),
        &[
            "crate::devices::settle(",
            "&self.recorder.audio,",
            ".keep(&tangent_record::audio::active_system(), &self.recorder.audio);",
        ],
    );
    let reconcile = body("fn reconcile_audio(&mut self");
    assert_eq!(reconcile.matches("self.settle_audio_input();").count(), 2);
    assert!(!reconcile.contains("devices::settle("), "a road settles an input and does not keep it");
}

/// **The live input is handed to the engine with the block its driver really
/// brings**, and not before that is known. Fails with the tap handed over as
/// it was opened: 1,024 frames under ASIO on "Device".
#[test]
fn the_live_input_is_handed_over_with_the_drivers_own_block() {
    in_order(
        body("fn push_monitor_settings(&mut self)"),
        &["self.recorder.session.input_block()", "self.recorder.pending_monitor.take()", "tap.3 = block;", "e.set_monitor(Some(tap));"],
    );
    assert_eq!(host().matches("pending_monitor.take()").count(), 1, "a second road hands the live input over");
}

/// **A copy and a paste come to a track by the app's one rule**, and the
/// host says of each load whether it plays notes, and when one failed.
/// Fails with either road back on `set_plugin`, or a load that says nothing:
/// a hosted instrument then waits for ever.
#[test]
fn the_host_copies_pastes_and_loads_by_the_one_rule() {
    for road in ["fn copy_insert(", "fn paste_insert("] {
        let b = body(road);
        assert!(b.contains("self.app.land_plugin("), "`{road}` has a rule of its own");
        assert!(!b.contains("self.app.set_plugin("), "`{road}` goes round the rule");
    }
    let load = body("pub(crate) fn load_bay(");
    in_order(load, &["Ok(loaded) => {", "app.plugin_loaded(sb, p, l.voice);", "Err(err) => {", "app.plugin_did_not_load(sb);"]);
}

/// The Windows installer, without its comments.
fn installer() -> String {
    include_str!("../../installer/windows/tangent.nsi")
        .lines()
        .filter(|l| !l.trim_start().starts_with(';'))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// **The installer's last page starts Tangent as the person.** The installer
/// runs as an administrator, and a program named to the page is started with
/// the same rights: files dragged from Explorer never reach it, and that
/// first run's projects are the administrator's. Fails with the page given
/// the program's path again.
#[test]
fn the_installers_last_page_starts_tangent_as_the_person() {
    let nsi = installer();
    assert!(nsi.contains("RequestExecutionLevel admin"), "it needs no way back to the person any more");
    assert!(nsi.contains("!define MUI_FINISHPAGE_RUN\n"), "the page starts the program itself");
    assert!(nsi.contains("!define MUI_FINISHPAGE_RUN_FUNCTION StartAsThePerson\n"));
    let start = &nsi[nsi.find("Function StartAsThePerson\n").expect("the function")..];
    let start = &start[..start.find("FunctionEnd").expect("its end")];
    assert_eq!(
        start.lines().skip(1).map(str::trim).collect::<Vec<_>>().join("\n").trim(),
        r#"Exec '"$WINDIR\explorer.exe" "$INSTDIR\tangent.exe"'"#
    );
}

/// **An open Tangent is asked to close before a file is touched**, by the
/// installer and by the uninstaller. Fails with the question gone from
/// either: the copy stops halfway over a locked file.
#[test]
fn the_installer_asks_an_open_tangent_to_close_first() {
    let nsi = installer();
    let ask = &nsi[nsi.find("!macro ASK_TO_CLOSE_TANGENT").expect("the question")..];
    in_order(
        &ask[..ask.find("!macroend").expect("its end")],
        &["${FileExists} \"$INSTDIR\\tangent.exe\"", "FileOpen $0 \"$INSTDIR\\tangent.exe\" a", "Tangent is open.", "Abort"],
    );
    for (section, first) in [
        ("Section \"Tangent application\" SEC_APP\n", "SetOutPath"),
        ("Section \"un.Tangent\" SEC_UN_APP\n", "RMDir"),
    ] {
        let s = &nsi[nsi.find(section).unwrap_or_else(|| panic!("`{section}` is gone"))..];
        let s = &s[..s.find("SectionEnd").expect("its end")];
        let asked = s.find("!insertmacro ASK_TO_CLOSE_TANGENT").expect("nothing asks an open Tangent to close");
        assert!(asked < s.find(first).expect("its first change"), "{section} changes something before it asks");
    }
}
