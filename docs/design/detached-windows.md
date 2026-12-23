# A panel in a window of its own: the shared helper, and the drumpad first

Written 2026-11-11. The behaviour, decided where the backlog said "shared
separate windows: not started", and the brief for whoever builds it. The
owner may overrule any ruling below; each says what it was chosen over.
The design this follows is section 4.3 of the Melody handoff
(`~/Library/CloudStorage/Dropbox/Projects/Apps/tangent-melody-handoff/DESIGN-INPUTS.md`),
whose line numbers are stale: find everything by symbol.

## What is there today (read off the code, 2026-11-11)

**One decider.** `shell::surface` is the only place in `tangent-ui` that
chooses between an OS window and a layer in the canvas, and holds the only
`show_viewport_immediate`. Its callers are the menu, the submenu, the
dialog slot (`dialogs::show_dialog_viewport`, id `DIALOG_ID`), the stacked
pedal window (`PEDAL_ID`) and the export window (`EXPORT_ID`). A plugin
face is a dialog: it wears the in-house bar (`shell::Chrome`), floats, and
there is one of it.

**The drumpad is not a window.** It is a panel painted into the main
canvas by a pure painter (`drumpad_panel::draw_dressed` at the rect
`drumpad_panel::place` gives), over every view, and all its input is one
function reading the main window's input (`TangentApp::drumpad_input`). Its
strip moves it about the canvas (`Hit::Strip`, `drumpad_pos`), its cross
closes it, and Escape peels one layer at a time (a typed field, the pad
menu, then the panel).

**Windows were taken out in 4.82** (`menu.rs`,
`nothing_can_be_detached_any_more`). Four bands could be popped into
windows from menu rows, and they were the source of most of what felt
wrong: a band on screen and in a window at once, a window that outlived
what it showed, children stacked behind a fullscreen main window. The
settings keys that placed them are left unread.

**A child window hears only its own keys.** While one has the focus the
main window reads nothing, which is why the chrome bar carries T and Space
back (`SurfaceReport::cycle_theme`, `transport`) and why the quantize
window once stopped playback. Undo, redo and save are read in
`TangentApp::paint` from the main window's input and are not carried by
anything.

## Rulings

### 1. One helper stands between a panel and `shell::surface`

`tangent-ui/src/detached.rs`. It is the only new caller of
`shell::surface`, and every panel that gets a window of its own goes
through it: the drumpad now, the MIDI editor and Melody's editor later,
plugin faces after that. What it owns, so no client can get it differently:

- **Whether a window is allowed right now.** Not in fullscreen or
  maximised-as-fullscreen (wherever the dialogs' `Placement` caps are
  cleared for it, the helper asks the same question the same way), not in
  screen-reader mode, not under `Caps::NONE` or any host with
  `child_windows` off. One function answers; the client asks it and
  nothing else.
- **Its own id.** Never `DIALOG_ID`, `PEDAL_ID` or `EXPORT_ID`: two
  immediate viewports under one id in one frame are one window. The id is
  a `&str` the client passes, so a later client can have one window per
  instance.
- **Its level.** An ordinary application window: `on_top: false`, tier
  `Ordinary`, `window_type: None`, `modal: false`. It is not bound to the
  main window, a tiling manager tiles it, and a question still comes
  forward over it because a question stands at `SurfaceTier::Asking`.
- **Where it opens, decided once.** The position is settled on the pass
  the window is born and the same value is handed to the builder for as
  long as it lives (egui sends a move whenever the builder's position
  changes, so echoing the window's own position back is a window that
  fights the hand moving it). Born at the remembered place if there is
  one, clamped onto a screen that exists (`dialogs::clamp_into`,
  `settings::clamp_size_to_monitor`; make what is needed `pub(crate)`),
  else beside the main window's centre as a dialog would be.
- **Where it was, remembered per machine.** Read from the child itself
  (`i.viewport().outer_rect` inside the window), handed back in the
  report, and only when `caps.child_windows && caps.window_sizing` (an
  embedded context reports the root's rect, which is not the window's).
  The client stores it in `Settings` and writes the file with the
  discipline the main window's own geometry write-back uses: not on every
  frame of a move.
- **Escape is the body's.** `SurfaceSpec` gains `escape_closes: bool`,
  default `true`, which is what every surface does today. The helper
  passes `false`: a panel with layers of its own peels them first and
  closes last, and the helper only reports that Escape was pressed.
- **The keys that belong to no surface, carried back.** Transport (Space),
  theme (T), undo, redo, save: read from the window's own input, through
  the one keymap where the keymap has them (`keys::pressed`, asked once,
  transport ungated as the chrome bar asks it) and by the same chords
  `paint` reads for the other three. Not while a field is being typed
  into; the app's own painted fields are not egui widgets, so the client
  says whether one is open. The report carries which were pressed; the
  client runs each down the road the main window's press takes.
- **A question holds it.** While a modal dialog is up (the dialog slot's
  or the stacked window's), the panel goes on drawing and takes no input,
  and a press on it raises the question (`raise_dialog`), as a press on
  the main window does.
- **It asks for no frames.** An immediate child is repainted whenever the
  parent is and asking from the child repaints the parent, so the helper
  asks only for the one reveal pass a newborn window needs. A panel left
  open and still costs nothing.

*Chosen over* the zero-new-API road (`dialogs::Placement` with a
`surface` id, the pedal window's road). That road hard-codes
`window_type: Dialog` and floats above the main window, which is a plugin
window's manners and the opposite of "a window of its own".

### 2. The drumpad is its first client, by a chip on its own strip

A chip on the drumpad's title strip, beside MIDI and DEF, reading `WIN`,
lit while the pads are in a window. Pressing it moves the open drumpad
between the canvas and a window; nothing else changes about it. The
choice is remembered per machine (`Settings::drumpad_window`, default
`false`), so the pads open where they were last put. With no press of
that chip, nothing about the app is different from today.

- **The window IS the panel.** Borderless, no bar of ours on top of it:
  the panel's own strip is the window's bar. A press on the strip's empty
  run moves the window (`ViewportCommand::StartDrag`, from the press, as
  the chrome bar does), the cross closes the drumpad, and the panel fills
  the window edge to edge. Title "Drumpad", constant.
- **Its size is the panel's.** The size `drumpad_panel::place` would give
  on the monitor the main window is on (so at most 1160 points wide), not
  resizable in this build. The layout already takes whatever rect it is
  given, so a tiling manager that resizes the window anyway gets a panel
  that fits it.
- **Where windows are not allowed, the chip is not there** and the
  drumpad is the panel in the canvas it has always been, whatever the
  setting says. An inert control is worse than an absent one. Going
  fullscreen with the window up brings the pads into the canvas on that
  frame and back out when fullscreen ends; a gesture in flight is let go
  the way `close_drumpad` lets it go, and the drumpad stays open.
- **One instance, a window or a panel and never both.** Every read the
  drumpad makes of the pointer and the keyboard is made on the surface it
  is drawn on: in the window, `drumpad_input` runs inside the window with
  the window's input, and the main window's pass skips it. Nothing in the
  main window stands down for a rect that is in another window
  (`drumpad_owns` and anything like it answers for the canvas panel only).
- **It goes when what it shows goes.** Whatever closes or re-points the
  canvas panel today (its lane removed, a session loaded, the kit gone)
  does the same to the window, checked each frame and not on an event.
- **Not carried in this build, and said in the docs:** a file dragged
  from the main window's media manager onto pads in the window does not
  land (the release is the main window's and the window never sees it);
  the window's own explorer pane and a drop from the Finder do. A take's
  picture is the main window, so pads in their own window are not in it.

*Chosen over* a menu row (the 4.82 lesson, and the menu budget), over the
in-house chrome bar (two bars with two crosses on one small panel), and
over floating above the main window (see ruling 1).

### 3. NOT in this build

(The MIDI editor, the resizable window and more than one plugin face were
built after it: see "As built, 2026-12-21" at the end.)

The MIDI editor in a window, Melody's editor, more than one plugin face
at a time, a resizable panel window and its remembered size, an `Area`
fallback of the helper's own (the drumpad's fallback is its panel;
`shell::surface` already has the inline path for a client that needs
one). The helper must not make any of them harder: nothing in it may name
the drumpad.

*Since then* (2026-12-21) the MIDI editor and the Melody window have come
through it, and the helper sizes a window by hand and remembers the size
(`Spec::resizable`). The Melody window is the first with no chip to choose
by: it is a window wherever one is allowed, and a panel over the canvas
where one is not (`tangent-ui/src/app_melody.rs`).

## The brief

### Build

1. `SurfaceSpec::escape_closes` in `shell.rs`, on both paths, default
   `true`, with a test beside the shell's own that the default is
   unchanged and `false` leaves Escape to the body.
2. `tangent-ui/src/detached.rs` (ruling 1), registered in `lib.rs`. Pure
   decisions as plain functions with unit tests (allowed-or-not, the birth
   position and its clamp, which keys a frame's input means, what is
   reported for remembering). Keep the surface call thin.
3. The drumpad through it (ruling 2): the chip (`drumpad_panel` layout,
   hit, paint, the fit laws the other chips pass), the setting (every
   site a per-machine setting travels: the field, the default, the read,
   the write, the live re-apply; follow `midi_editor_floating`), the
   remembered position, one body-drawing road shared by the canvas and
   the window so the two cannot drift, the input moved with it, the
   forwarded keys, the fullscreen and reader-mode fallback, the
   close-when-gone check.
4. The docs made true: the doc on `nothing_can_be_detached_any_more`
   (still no menu row; one panel now has a window, by its own chip,
   through the helper, and why that is not the 4.82 shape), the help card
   if it lists the drumpad's controls, `docs/WORKSPACE-STATE.md` item 3,
   whichever doc describes the drumpad, and one changelog entry under
   Unreleased in the house voice.

### What it has to prove

In a bare `egui::Context` under `Caps::DESKTOP`, `show_viewport_immediate`
runs embedded with the root's own input (see the note on
`shell::surface`), so the window path is driven in tests with root events:
one event a frame, with the helpers the drumpad and header-drag tests in
`app.rs` already use. By these names, each with a revert check you
actually ran (undo the line that makes it pass, see it fail, put it back)
recorded in the test's note:

- `the_win_chip_moves_the_open_drumpad_into_a_window_and_back` (the
  setting flips, the drumpad stays open, the kit and selection untouched,
  no undo moment made)
- `a_pad_struck_in_its_window_strikes_once` (the main pass did not also
  handle it)
- `the_window_and_the_canvas_draw_the_same_panel` (one road: the shapes
  painted for the same state at the same rect are the same)
- `escape_in_the_window_peels_a_layer_before_it_closes` (pad menu up:
  one Escape closes the menu and leaves the window; the next closes the
  drumpad)
- `keys_pressed_in_the_window_reach_the_desk_once` (Space, T, undo, redo
  and save each do what they do from the main window, once; none of them
  while a pad name is being typed)
- `a_question_holds_the_window_and_a_press_on_it_raises_the_question`
- `where_windows_are_not_allowed_the_pads_are_in_the_canvas_and_the_chip_is_gone`
  (fullscreen, reader mode, `Caps::NONE`; and the round trip: into
  fullscreen with the window up, a knob held, and out again)
- `the_desk_does_not_stand_down_for_a_panel_in_another_window`
- `the_window_goes_when_what_it_shows_goes`
- `the_windows_place_is_remembered_and_not_echoed` (born at the
  remembered place, clamped onto the screen; the builder position does
  not change while it lives; the report offers a place to remember only
  when the host lets the app size windows)
- `an_open_window_left_alone_asks_for_no_frames`
- `the_pads_open_where_they_were_last_put` (the setting survives a
  settings round trip and a fresh app opens the drumpad in a window)

If one of these cannot be asserted in an embedded context, say exactly
why and pin the nearest thing that can (a pure function, or a source
scan in the style of the scans already in `app.rs`), do not drop it.

### Rules

- **Only what the rulings name.** `tangent-ui` (`detached.rs`, `shell.rs`,
  `lib.rs`, `app.rs`, `drumpad_panel.rs`, `settings.rs`, `dialogs.rs` for
  visibility of the clamps, `keys.rs` and `menu.rs` for docs and the
  help card), the docs, the changelog. Nothing in the engine, the binary,
  the recorder or `scripts/`. Ruling 3 is not yours to build.
- **Re-locate by symbol.** `app.rs` is 92,000 lines.
- **The canvas panel must not change.** Every drumpad test that passes on
  main passes unchanged, and with `drumpad_window` false a frame paints
  what it painted before (the shot road `draw_drumpad_for_shot` included,
  apart from the new chip).
- **One gesture, one moment.** Moving between the canvas and the window
  is not an edit and leaves no moment; a gesture let go by the move
  commits exactly as it would at its release. The source scan
  `every_hold_is_released_on_every_exit_of_its_own_function` will tell
  you if you leave a hold open.
- **Scan tests are part of the suite** (`ban_scan`, `copy_scan`, the
  strip-reference scans, the help-card laws in `keys.rs`, the menu laws in
  `menu.rs`, the firewall: `tangent-ui` may not depend on eframe or
  winit). If one fails on your code, read what it guards; do not add an
  exemption to get past it.
- **No em dashes** in anything a person reads, and none in what you
  write. Comments say why, in plain sentences.
- **The test census.** A commit that lowers the crate's `#[test]` count
  needs a body line for each test removed: `census(tangent-ui): <removed
  test> -> <its replacement>`.
- **The lint line is the gate's**: `cargo clippy -p tangent-ui
  --all-targets -- -A clippy::all -D warnings`, clean. Also check the
  other builds still compile, since `tangent-ui` is built without default
  features elsewhere: `cargo check -p tangent-ui --no-default-features`.

### Commands

```
cd ~/Library/Caches/tangent-lane-arrange
export CARGO_TARGET_DIR=~/Library/Caches/tangent-arrange-target
export PATH="$(dirname "$(rustup which cargo)"):$HOME/.cargo/bin:$PATH"
cargo test -p tangent-ui --lib drumpad            # the pads' own tests
cargo test -p tangent-ui --lib                    # the crate (about 2,150)
cargo clippy -p tangent-ui --all-targets -- -A clippy::all -D warnings
```

Before every cargo command run `pgrep -x tangent`; if it prints a pid,
the owner's audio app is open and cargo runs under `taskpolicy -c
utility`, because full-priority builds drop audio in a live session.
Never launch an application or any GUI binary, never open a real window
(the tests' bare contexts open none), never touch the main checkout under
Dropbox, `~/.config/tangent` or the owner's media. Your scratch folder is
`~/Library/Caches/tangent-lane-arrange/.scratch/`.

### Done means

1. `cargo test -p tangent-ui --lib` passes whole, the twelve tests above
   among them.
2. The clippy line and the no-default-features check are clean.
3. Commits on `ui/detached-windows`, each message starting `detached:`,
   saying what it does. Not pushed, not merged.
4. A report: what was built and where; the test result lines; each revert
   check and what it showed; every place the build departs from a ruling
   and why; anything in the rulings you think is wrong; what could not be
   proven without a real window; and, in order, what a person should try
   by hand first on macOS (moving the window by its strip, focus and
   Space, Escape, the cross, fullscreen and back, a second display,
   quitting with the window up).

## As built, 2026-12-21: a size the hand sets, the MIDI editor, and several plugin faces

### The helper grew two things

- **`Spec::resizable`** (`Resizable { min, remembered, ink }`). The size has
  the discipline the place has: settled on the pass the window is born
  (`birth_size`: the remembered one, held between the client's minimum and
  the display), handed to the builder unchanged while it lives, and offered
  back in `Report::size` to be remembered, only where the host lets the app
  size windows. One thing is the size's own: **a size set within the first
  second is the window manager's**, not the hand's, and is never offered,
  or one launch under a tiling manager would write the tile over the size
  somebody chose. The grip in the corner says it was the hand. The grip
  asks for a size (`ViewportCommand::InnerSize`), because `BeginResize`
  does nothing on macOS, and is `shell::resize_grip`, the chrome's own.
  `None` is the drumpad's fixed window, which is unchanged.
- **`Spec::raise`**, for one pass: the client was asked for from another
  window while its own stood behind.

Nothing in it names a client, still. The editor's own answers (what a main
window's press puts away, what follows its clip) are in `app.rs` beside the
drumpad's.

### The MIDI editor is its second client

`settle_midi_editor_surface`, `draw_midi_editor_on`,
`show_midi_editor_window`, `midi_editor_window_input` and
`midi_editor_window_answers`, each the drumpad's namesake; what a person
sees is in `docs/ARRANGEMENT.md`, "The MIDI editor in a window of its own".
What the drumpad did not need:

- **`midi_editor_input` takes the surface it reads** (the rect it drew in,
  and whether that is a window). What differs in the window is only what the
  canvas shares with the desk around it: no layer over it, no outside to
  press on, and its keys not waiting for the hand to be over the roll.
- **`midi_edit_on_canvas` replaced `midi_edit.is_some()`** at every place the
  main window stands down for the editor, because with the editor in a
  window the timeline under it is live for the first time. The quantize
  window asks where it was raised from (`quantize_notes`).
- **It can have nowhere to stand.** The canvas editor hangs in one view and
  closes when it is left; an editor whose window is taken away by fullscreen
  while the mixer is up WAITS (`midi_edit_waiting`), and holds nothing
  meanwhile. Chosen over closing it, which would lose a window to a press
  of Z, and over bringing the timeline up, which would change the view
  nobody asked to change.
- **The window follows what the timeline does to its clip**
  (`midi_edit_seen`): the view moves with it, and a selection does not
  outlive the notes it was of.

### Several plugin faces, on the dialogs' road and not this one

Ruling 1 put the plugin faces behind this helper "after that". They are not,
on purpose. A face already had a window: it wears the in-house bar, floats
over the main window and is a dialog to a window manager, and all three are
what this helper exists to refuse. What it lacked was company: there was one
dialog slot and so one face. So a face keeps the dialogs' road
(`dialogs::show_dialog_viewport`) and is given a surface of its own there
(`Placement::own`, `dialogs::FaceWindow`); this module is asked the one
question it owns, `detached::allowed`.

- **The slot goes on meaning the face in hand.** Some seventy places write
  it and the presets, the tap, the pedal window and the IR wizard's way back
  all read it. A face pushed out of it is PARKED (`TangentApp::parked_faces`,
  `ParkedFace`) and drawn, live, in the window it is in; focused, or asking
  for anything, it is handed back into the slot first (`bring_parked_face`),
  so nothing that reads the slot had to learn there is more than one.
  *Chosen over* taking the faces out of the slot, which is the cleaner shape
  and would have put every one of those roads at risk at once.
- **A window has a number** (`face_window`), not its bay's name, so it stays
  the same window when its face is parked, brought back, or follows its unit
  to another bay.
- **One tap, on the face in hand.** The analyzer of a parked equaliser falls
  to rest and a parked imager's scope is empty (`refreshed_face`'s `tapped`),
  rather than drawing another bay's sound. Gain reduction, knobs and
  automation are each bay's own and go on moving in every face.
- **A face goes with its insert or its session** (`settle_parked_faces`), the
  one in hand too. An amp's pedal window is parked and brought back with it.
- **A question holds them all**: drawn, dimmed, deaf, and a press on one
  brings the question forward. They are there after it.
- **Where windows are not allowed there is one face at a time**, in the
  canvas, as before; the others wait.
- **Not built:** remembering where a face stood after it is closed (a second
  face is born a step down and right of the first), and a tap per face,
  which is the engine's.

## A window under the hand, 2026-12-22 (macOS)

The owner's report: most plugin windows lag when dragged, Melody's does not.
Both kinds go through `shell::surface`, and
`tangent-ui/src/app_windrag_tests.rs` drives both as real child windows, a
step at a time, writing down every command and counting every pass. What it
showed, with nothing playing:

| | a face (`dialogs`) | Melody (`detached`) |
|---|---|---|
| sent in a drag of sixty steps | one `StartDrag` | one `StartDrag` |
| sent a step of the corner grip | one `InnerSize` | one `InnerSize` |
| place, size, level or title said again | never | never |
| passes a second asked for in the hand | about sixty | none |
| place in the window server | a CHILD of the main window | a window of its own |
| put back by `guard_child_frames` | yes, at the end of a drag | never looked at |

What a pass costs does not sort them. In one and the same project, millions of
instructions for a pass of the main window and the one other window:

| none | Comp | Tape | EQ | Analog | Melody | Amp |
|---|---|---|---|---|---|---|
| 9.6 | 11.7 | 12.2 | 13.3 | 13.6 | 14.2 | 18.2 |

The Amp is dearer than Melody by four million and the rest are cheaper, and
all of them lagged.

**The lag is one of the last two rows, or both.** The tests may open no
window, so the owner tried it on a real one the same day: the build without
this change, started with `TANGENT_CHILD_WINDOWS=0`, which switches off the
adoption and the guard together and nothing else. The plugin windows and
Melody's then dragged alike. The switch does not say which of the two it was,
and nothing read in AppKit's drag or in the window server's treats a dragged
child differently, so both are taken away while a window is in the hand. The
passes were still there in that trial, so they are not the lag, but each one
paints and presents the main window and every window open, and a drag has no
use for them. They go too:

- **A face in the hand asks for no frames** (`host::Gesture::carried`,
  `TangentApp::refreshed_face`). Its meters asked for sixty passes a second
  for as long as it was open. The playhead and a level that moves ask for
  their own, and the face is drawn in those, as Melody's window is.
- **A face in the hand is not a child** (`take_in_hand`). `StartDrag` ends in
  `performWindowDragWithEvent:`, and there, before the window server has the
  window, the main window lets go of it and it floats. The grip's first step
  does the same. `adopt_floating` takes it back once the button is up and it
  has stood still for `HAND_SETTLES`, whatever its level is by then; the look
  that finds it so is asked for (`owe_a_look`), because nothing else may be
  painting. It comes back on top, and whatever came forward while it was out
  goes over it again (`sweep`): a question raised in the middle of the drag, a
  face pressed just after it. While a question is up nothing is let go of: a
  floating face would stand in front of the question that holds it, so it is
  dragged under it as a child.
- **A move is told once, at rest** (`install_move_hook`). winit reports every
  step of a drag as `Moved` and eframe answers each with a pass of the main
  window and of every window it has, though a move changes nothing in any of
  them. For every window of ours, Melody's and the main one included, winit
  now hears of a move when the window has stood still for a tenth of a
  second. That one pass is what a window's remembered place is written from.
  Only while a mouse button is down: a window manager's moves are told one by
  one as before, because the guard below looks between them.
- **The guard knows a hand by its press** (`Watched`), and not by the button
  at the moment of the look, which is up again at the first look after a
  drag. It took the last stretch of a drag for a move nobody asked for and
  pulled the window back over it.

A third-party plugin's window is AppKit's own: titled, dragged by its title
bar, painted by the plugin. Nothing of ours is sent to it or painted for a
move of it, so what we pass and paint cannot slow it, but for the passes a
face open beside it asks for, and those stop too. It is a child of the main
window like a face, and it is let go of for a drag in the same way, **from the
press and not from the drag**: AppKit tells the window server where a title
bar is and the server starts the drag itself, so
`performWindowDragWithEvent:` is never called for it. `watch_presses` sees
every press before AppKit does; one above the layout and off the three
buttons, in a window of a class that is ours, takes the window in hand. `tangent_host::editor` gives these
windows a class of their own for that (`TangentEditorWindow`), because
`NSWindow` is shared with the plugins.

By hand, on a build that has this section in it: whether a face now drags as
Melody's window does, which nobody has tried yet. If one still lags,
`TANGENT_CHILD_WINDOWS=0` says whether the tie is to blame after all, and
`TANGENT_MOVE_HOOK=0` brings the pass a step back.

On Windows and Linux nothing changed: a face there floats by its window level
and is nobody's child, and the hand is not known (`Gesture::mouse_known`), so
an open face keeps asking for its frames.

## No panel windows on Wayland, 2026-12-23

On Linux and FreeBSD, where the window library will choose Wayland, no panel
has a window of its own: the drumpad, the MIDI editor, Melody, the plugin faces
(one at a time, and an amp's pedal over it) and the two windows of MIDI assign
are drawn in the canvas, as in fullscreen. Read off the sources, not seen on a
Wayland desktop:

- eframe's glow renderer sets a swap interval of one on every window and swaps
  each on the interface thread (`glow_integration.rs`, `initialize_window` and
  `render_immediate_viewport`). A child window is painted and swapped on every
  pass of the main one, with no question whether it can be seen.
- On Wayland such a swap waits until the compositor has asked for the next
  frame of that window. Mesa's `dri2_wl_swap_buffers` waits with no limit, and
  a compositor need not ask while the window is covered. glutin warns of it at
  `SwapInterval`. Nothing gets in the way earlier: eframe never calls winit's
  `pre_present_notify`, so winit does not hold redraws back, and winit's
  Wayland side never reports a window as covered.
- An ordinary window goes behind the main one at a press on the main one, and
  no window level can prevent it, since `set_window_level` does nothing there.

So the second frame after a panel's window is covered could stop every window
until it is seen again. `display::panel_windows` answers it once, in `main`,
from the two variables winit reads (`WAYLAND_DISPLAY`, `WAYLAND_SOCKET`),
before the connection takes the second one away. The answer is
`Caps::panel_windows`, and `allowed_when` asks it, so every client is refused by
the one question. The WIN chips are not there, and the remembered choice and
places are kept for the day the same machine runs X11.

A plugin's face had a window in 5.3.0 too, one at a time. It is with the panels
all the same, because it is what is left open beside the desk longest and so
what is covered first. The price is fullscreen's: while one is open the desk
hears Space and T and no other key.

**Every other dialog, the menus and the export window stay windows**, the
pickers, the Keys window and the quantize window among them, as they were in
5.3.0, and so the same wait is still possible with one of those covered, or with
the main window itself out of sight. A hosted plugin's own
window is not eframe's and is not touched. The way back is to swap without an
interval on Wayland and let winit's frame callbacks set the pace; with that,
this section and `Caps::panel_windows` can go.
