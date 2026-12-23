# The Drumpad — design and integration notes

Built on the `drumpad` branch, in a separate worktree, against `main` as of
"Every input of every interface" (4.48.0-era). Written for whoever merges
it — the session that owns the arrangement and the coming media manager.

## What it is

Sixteen one-shot sample pads in a floating popup, modelled on the RS5k
manager's rack. `W` raises it over whichever view is open (gated on the
band, because the engine lives and dies with the band); Esc, the ×, `W`
again, or a press on the world outside puts it away. It is a POPUP in the
MIDI editor's exact family — same face, ink, strip, chips and close glyph —
and it is draggable by its title strip.

- **Pads count up from the BOTTOM-LEFT at note 36 (C2)** — the MPC's
  reading order and the General MIDI kick. Pad *n* answers note `36 + n`.
- **Samples arrive by dropping.** A file from Finder onto a pad loads it;
  N files land on N consecutive pads; a drop on an occupied pad replaces
  its sample and keeps the knobs. The file is copied into the project's
  `media/` like every import, and the kit is saved in a `drumpad.json`
  sidecar beside the project document — a project folder stays
  self-contained, and old projects (no sidecar) open with an empty kit.
- **A pad strikes on the press** (velocity 112), selects for the inspector,
  and lights from the AUDIO — the engine's own peak — so a hardware strike
  shows exactly like a mouse one. Strikes land in a rolling take's `.mid`
  via `capture_app_midi`, like auditions.
- **MIDI channel 10 is the pads' address.** While a kit is loaded, the
  engine diverts channel-10 notes to the pads and they never reach the
  lanes (a kick that also plays a piano C is a surprise, not a layer).
  With no kit loaded the diversion never happens, so nobody's channel-10
  rig is eaten. While the panel is up with its MIDI chip lit, live notes
  36–51 from the keyboard are ALSO mirrored onto channel 10 host-side, so
  a controller plays the pads without any routing ceremony.
- **Per pad**: gain, pan, tune (±12 st, varispeed), and a choke group
  (–/A/B/C/D; pads sharing a group cut each other — the hat pattern). Per
  kit: one master fader. Knobs drag vertically (150 pt = full travel,
  Shift = fine), double-click resets. A retriggered pad self-chokes
  through a ~5 ms stealing fade, so rolls never turn to mush and cuts
  never click.

## The machinery (where everything lives)

| Piece | File | Notes |
|---|---|---|
| Panel painter | `tangent-ui/src/drumpad_panel.rs` | pure painter + `Layout`/`targets`-style `hit_test`, geometry tests |
| Kit document | `tangent-ui/src/drumpad.rs` | `drumpad.json` sidecar, write-then-rename, lenient load, tests |
| Shared contract | `tangent-ui/src/recorder.rs` | `DRUM_PADS`, `DRUM_PAD_BASE`, `DRUM_PAD_VELOCITY`, `DrumPadParams`, `DrumKitParams`, `RecorderRequest::PadHit` |
| Host→UI status | `tangent-ui/src/ports.rs` | `PadStatus { loaded, missing, wave }` |
| App wiring | `tangent-ui/src/app.rs` | state fields by `midi_edit`'s; the method cluster sits just above `close_midi_editor`; draw call after `draw_setup`; `drumpad_input` runs before `midi_editor_input` |
| Key | `tangent-ui/src/keys.rs` | `W` → `ToggleDrumpad`, gated on `recorder_shown`, clustered with Enter/Space at the table's end |
| Engine | `tangent/src/instrument.rs` | `PadKit` (clips' swap protocol exactly), `PadVoice`/`PadPlay`, channel-10 branch in `collect_notes`, `mix_pads` between `mix_monitor` and the click, `Shared` pad atomics, `Engine::{set_pad_kit, set_pad_params, pad_peaks}`; render tests at the bottom |
| Host | `tangent/src/desktop.rs` | `reload_pads` (+ its own `pad_cache` — `track_cache` evicts by what the ARRANGEMENT references), `PadHit` arm by `Audition`'s, params push in `push_monitor_settings`, peaks read in `after_frame`, the live mirror in the `pump_midi` closure |
| Screenshot | `tangent/src/composite.rs` | `shot::drumpad` — `TANGENT_SHOT=/tmp/dp.png cargo test -p tangent --bins shot::drumpad -- --ignored --nocapture` |

The seams follow the house pattern end to end: the UI marks
`drumpad_dirty`, the host drains `take_drumpad_dirty` and re-decodes;
`PadHit` goes through `RecorderRequest`; knobs are pushed whole every
frame beside `set_desk`; the pads sum onto `mix` upstream of the bus
return, the room split and the master insert, so they are limited,
mastered, heard and taped like every other source, and the audio thread
never allocates, locks or frees a sample.

## The media manager's half of the bargain

`drumpad_panel.rs` declares the drag payload:

```rust
pub struct DraggedMedia(pub std::path::PathBuf);
```

When the media manager starts an internal drag, it calls
`egui::DragAndDrop::set_payload(ctx, DraggedMedia(path))`. That is ALL it
has to do. While a payload of that type is in flight the drumpad
highlights the pad under the pointer, and on release it takes the payload
(`DragAndDrop::take_payload`) and loads the pad — same code path as an OS
drop, copy-into-`media/` included. If the manager wants other drop
TARGETS later (lanes, bays), the same payload type should stay the
crate-wide currency for "a media file being dragged".

## Merge notes for the other session

- `instrument.rs` was untouched by 4.48's work, so the engine half should
  merge clean. The app half touches `app.rs`, `keys.rs`, `recorder.rs`,
  `ports.rs`, `lib.rs`, `desktop.rs`, `composite.rs` in small, commented
  blocks — each anchored beside an existing landmark named in the table
  above.
- If `W` has been claimed in the meantime, `keys.rs`'s uniqueness test
  will say so on merge; the free letters at branch time were J, Q, X, Y.
- One keys test was extended (`the_card_does_not_list_space_...`): the
  band now adds THREE rows (W, Enter, Space), not two.
- The drumpad stands down for nothing and everything stands down for the
  drumpad: `drumpad_owns` mirrors `midi_edit_owns`, the arrangement's
  drop handler explicitly refuses drops inside the panel (drops can
  arrive with no interact position, so the pointer stand-down alone is
  not enough), and one Esc closes only the topmost popup.

## Known slack, written down on purpose

- **No sustained pads**: obey-note-off is OFF and not yet a control; pads
  are one-shots. `PadHit` already carries the release edge, so obey-off
  pads need no protocol change.
- **No per-pad send** to the effects bus; the kit rides dry (through the
  master insert). A kit-level send is the natural first follow-up.
- **No sample-start/end trim, no ADSR, no layers, no kits/database** —
  RS5k manager features deliberately out of v1.
- **Choke reads as classic groups** (A–D), not RS5k's per-pad
  "which pads cut me" table.
- **The panel's position is session state** (not saved), as is
  `drumpad_open` and the MIDI chip. Its window's place is not: see "A window
  of its own" below.
- A kit is swapped in whole, and the pads whose sample changed stop; the
  others ring on (since 2026-12-21).

## v2 (4.50.0)

The pad window doubled in width for a MEDIA EXPLORER pane on the right:
browse the filesystem (`..` walks up), drag an audio row straight onto a
pad (`DraggedMedia`, the same drop contract). The inspector row gained
three FX bays and a pan per pad — the bays ride the desk's insert space
at `pad_rack_index(pad) = STRIPS+1+pad`, so loading, editors and state
sidecars are the desk's own machinery; each pad renders through its rack
(live racks keep processing silence so tails ring out), the sixteen sum
through the DRUM BUS rack and fold with `drums_gain/drums_pan`. The bus
itself is a desk strip now (`Strip::Drums`, settings v14, left of the
click) — its fader, pan, mutes and inserts live on the desk, not here.
The volume slider answers horizontal drag (it is horizontal); the
inspector knobs read value-top/label-bottom like every dial in the app.

## A window of its own

The **WIN** chip on the strip (the row's last chip, so its being there or
not moves no other) moves the open drumpad between the canvas, where it has
always floated, and a borderless window of its own. The chip is lit while
the pads are in their window, and the choice is remembered per machine
(`Settings::drumpad_window`, written only once it is on), so the pads open
where they were last put. Moving is not an edit: no undo moment, and the
kit, page, selection and open menu stay as they were.

- **The window is the panel.** No title bar: the strip is the bar (a press
  on its empty run moves the window), the cross closes the drumpad, the
  panel fills the window edge to edge. Its size is the size the panel would
  have on the main window's display, at most 1160 points wide; not
  resizable. Its place is read off the window and remembered
  (`drumpad_window_x`/`_y`), written once the hand stops; it opens there
  next time, brought back onto the screen if that place has gone, and
  beside the main window the first time.
- **An ordinary window.** It does not float over the main window, a tiling
  window manager tiles it, and a question (a modal dialog) still comes in
  front of it. While a question is up the pads go on being drawn and take
  nothing; a press on them brings the question forward.
- **Its keys.** Escape peels a layer (a typed field, the pad menu) and then
  closes the drumpad. Space, T, undo, redo and save pressed in the window
  do what they do in the main window, except while a pad's name or a knob's
  number is being typed. A press in the main window takes what is being
  typed (`drumpad_commits_typing_elsewhere`), as a press outside the panel
  does on the canvas, and the keys are the main window's again on that same
  frame. The pad menu, which holds no keys, stays up.
- **Where a window is not allowed** (fullscreen, screen-reader mode, Wayland,
  a host without child windows) the chip is not there and the pads are in the
  canvas, whatever the setting says. Going fullscreen with the window up
  brings them into the canvas on that frame, and back out when fullscreen
  ends; a gesture in flight is let go as closing the drumpad lets it go:
  a knob or a trim handle keeps what it was turned to, one undo moment, and
  a pad being carried goes back. A carry lands only on a release its own
  surface saw (`drumpad_drops_unseen`).
- **One drumpad, one surface.** The surface is decided once a frame, before
  either draws or reads input; every read of the pointer and the keyboard
  is made on the surface the pads are drawn on, and nothing in the main
  window stands down for pads that are in another window. Whatever closes
  or re-points the canvas panel does the same to the window, because the
  window is drawn from the same state every frame.
- **Not carried, on purpose.** A file dragged from the main window's media
  explorer (anything riding `DraggedMedia` from another window) does not
  land on pads in their window: the release belongs to the window it
  happened in. The window's own explorer pane and a drop from the Finder do
  land. A take films the main window, so pads in their own window are not
  in its picture.

The machinery: `tangent-ui/src/detached.rs` (the helper every such window
goes through), `TangentApp::show_drumpad_window` and
`settle_drumpad_surface` in `app.rs`, and the one drawing road both
surfaces share, `draw_drumpad_on`. The design and its rulings are
`docs/design/detached-windows.md`.

## Stepping the kits (since 2026-12-22)

The two arrows left of LOAD step the `.kit` files in `Presets/Tangent Drums/` by
name and wrap at both ends; `tangent-ui/src/app_step.rs` has all of it. The
drawer is read at the press. A kit that cannot be read is passed over and
named. The panel stands on the kit whose samples are on its pads
(`Steps::kits`, the last 200 loads, which an undo is found in too); after a
reopen it is found by the text at the head of each kit file
(`KitPreset::layout`), without reading the samples.

A run of presses is one undo moment, from where it began to where it ended. It
ends at two seconds of rest, at any other edit, and at another track.

Loading a kit copies its samples into the project's `media/`. LOAD leaves them
there for good. A run of steps takes away what it brought for the kits it has
left, and a file has to pass four questions first:

1. **This run made it.** `lay_sample` opens every sample as a NEW file
   (`create_new`), so what it says it made, it made; a file that was there
   already with the same bytes is used as it stands and is never on the list.
2. **It is as the run left it**: the same length and the same time of writing.
3. **It is in the `media/` of the project that is open now.**
4. **Nothing names it** (`files_named`): no pad on any track, clip, frozen
   lane, clipboard, bay, sampler on its way, click sample, no moment an undo or
   a redo can go to, and not the `drumpad.json` on the disk. By the file's name
   alone, in small letters, so a doubt keeps the file.

So after a run the project holds the samples of the kit it ended on and of the
kit it began from, which the undo needs. Steps more than two seconds apart are
runs of their own, and each leaves its kit's samples behind for its own undo.

A name that comes free this way can be another sample's a few steps later, and
the host remembers decoded samples by their path. `take_media_rewritten` tells
it which names were written again (`tangent/src/pad_files.rs`).
