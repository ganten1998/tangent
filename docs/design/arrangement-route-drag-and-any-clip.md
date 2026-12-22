# Two arrangement interactions: drag to route, and any clip on any track

Written 2026-11-10. The behaviour, decided where the backlog said
"establish the missing behavior and acceptance checks before implementing",
and the brief for whoever builds it. The owner may overrule any ruling
below; each says what it was chosen over.

## What is there today (read off the code, 2026-11-10)

**Routes.** A route MOVES a track's output into another row (`routing.rs`).
Any used row that is not a folder, not the track itself and not upstream of
it can take one. Routes are made in one place only, the routing window's
Add, whose logic sits inline in `TangentApp::apply_dialog_action`
(`DialogAction::AddRoute`): it refuses a loop and a duplicate, and does not
check for a folder or an unused row, because the window never offers one.

**Header drags.** A track dragged by its name or number is reordered: the
whole body of the row it is dropped on means "move to here" (an amber line
at that row's top). The bottom strip of a folder or of a folder's member
means "into this folder" (a filled strip). The mixer has the same grammar.
There is no gesture that makes a route.

**Clips and kinds.** A track's kind comes from its input ("the input IS the
kind"). A MIDI clip may be put on any track that is not a bus, since 4.62.
An audio clip is refused by a MIDI track in two places (`import_audio_at`,
which a drop from the Finder and Insert Media both reach, and `arr_move`,
single and group) and allowed in a third (`arr_paste` checks only for a
bus). The engine plays an audio clip on any lane and never asked the kind.

## Rulings

### 1. A track is routed by dragging its routing control onto another track

Press a row's routing control (the one that opens the routing window:
`Hit::HdrRouting` on the arrangement header, `Hit::Routing` on the mixer
strip), drag, and let go over another row: the track is routed into that
row. A press and release without a drag opens the window, as it does now.

- While the drag is out, a line runs from the control to the pointer and
  the row under the pointer is marked: filled, the folder-attach fill, when
  it can take the route; unmarked when it cannot.
- Let go over a row that cannot take it (itself, a folder, a row nobody
  uses, a row upstream of it, a route already there) and nothing is made;
  the refusal is said in the notice area in one plain sentence. Let go over
  nothing and nothing happens and nothing is said.
- It is one undo moment.
- The same in the mixer, from a strip's routing button onto another strip.

*Chosen over* giving a row's bottom strip that meaning for a header drag
(the folder gesture's shape). That changes what a quarter of every row
means in the one gesture people use most, and an accidental route takes a
track off the master without a sound to say so. The routing control is
where routing already lives, a drag from it cannot be mistaken for a
reorder, and it is the gesture the owner's other host uses. The bottom
strip stays open as a later addition on top of the same road if wanted.

### 2. One road makes a route

`TangentApp::route_track_to(from: usize, to: usize) -> Result<(),
routing::RouteRefusal>`, rows as the app counts them. The window's Add for
a channel target calls it, the drags call it, and it is where every rule
is: held (`routes_held`), itself, not a used row, a folder, a loop
(`desk_topology().would_cycle`), already there. On `Ok` it has added the
route, refreshed the route labels, saved and committed one moment. On `Err`
it has changed nothing and committed nothing; the caller says
`RouteRefusal::said()`.

`routing::RouteRefusal` is `Held`, `Itself`, `NotARow`, `Folder`, `Loop`,
`Already` (`Debug, Clone, Copy, PartialEq, Eq`), and `said(self) ->
&'static str` is a sentence a person reads: the loop keeps today's "That
route would feed the channel back into itself."

### 3. An audio clip may be on any track that is not a bus

The two refusals go. A file dropped or inserted onto a MIDI track lands on
it; an audio clip dragged onto a MIDI track goes; a group move follows the
same rule for each clip. The track's kind does not change: kind is what a
track takes in. Paste already behaved this way, so the three roads agree.
A bus still holds no clip, by every road.

Left as it is: audio that is not aimed at a lane still looks for a lane
that is not a MIDI track first (`lane_for_audio`), because a file dropped
on nothing should not land on somebody's piano. Recording still follows
the track's kind.

*Chosen over* keeping the refusal the 4.62 notes call deliberate. The
backlog asks for any clip on any track, the engine already plays it, and
Melody's design counts on MIDI tracks holding audio clips.

### 4. Built 2026-11-11: a MIDI clip on an audio track sounds

Found while mapping, and the owner's to rule. A MIDI clip may sit on an
audio-kind track; the 4.62 note says "an audio channel just doesn't sound
them". On 2026-11-10 that was true live and false in an export: the
built-in DX7 and Keys were only run live on MIDI-kind rows
(`engine_bridge`'s `midi_ok`, `instrument_lanes` and the Keys patch loop),
exports skipped that rule, and a hosted instrument or a drum kit had no
kind check at all. So the same session could sound one way played and
another exported.

**Ruled by the owner and built on 2026-11-11, as recommended: a clip sounds
wherever an instrument is, played as exported, and a track's kind governs
only its live input.** It reverses that one sentence of the 4.62 note. How:

- The bridge's three kind gates are gone (`Bridge::instrument_lanes`, the
  `BUILTIN` and `KEYS` flags in `plan_inputs`, the Keys patch loop in
  `store_levels`): the live engine ships, flags and dials the DX7 and Keys
  on any row that holds them, as the export always did. Nothing about a
  MIDI-kind row changed.
- The keyboard still does not play an audio track, armed or not: rule 1 of
  `recorder::live_midi_off` stands for device input.
- The MIDI editor's audition (rule 3) opens the lane the editor is on
  whatever its kind and closes every other row as before. Built so that such
  a lane heard the app's own notes and no keyboard's; ruled on 2026-12-21
  that it hears the keyboard too, as a MIDI track's does under the editor,
  for as long as the editor is open on it. Nothing else about an audio
  track's keyboard changed: outside the editor it is not played, and a
  record takes its input and never the notes.
- The tests: `a_midi_clip_on_an_audio_track_sounds_played_as_it_does_exported`
  (the live render of such a desk is the export's to the bit, stem and
  master, for the DX7 and for Keys),
  `the_keyboard_does_not_play_an_audio_track_that_holds_an_instrument` and
  `an_audition_in_an_editor_on_an_audio_track_sounds_through_its_instrument`
  in `engine_bridge`, and
  `an_editor_on_an_audio_track_auditions_through_its_instrument` beside
  `live_midi_off` in `tangent-ui/src/recorder.rs`.

## The brief

### Build

1. `routing::RouteRefusal` and `TangentApp::route_track_to` (ruling 2), and
   the window's Add through it.
2. The drag in the arrangement and in the mixer (ruling 1): a new arm of
   each view's drag state, armed on the routing control, the candidate row
   under the pointer, the paint, the release, the notice.
3. The two refusals lifted (ruling 3), in `import_audio_at` and in both
   branches of `arr_move`, and their comments made true.
4. The tests below, and the old tests that pinned the refusals made to pin
   the new rule.
5. The docs made true: `docs/ARRANGEMENT.md` where it says a MIDI lane
   refuses audio, `docs/FOLDERS-AND-SESSIONS.md` where it gives the drop
   grammar (add the routing drag), and two changelog entries under
   Unreleased in the house voice.

### The contract

`tangent-ui/src/app_arrange_tests.rs` (five tests) is the contract for the
model. It is not yours to edit. It does not compile until
`route_track_to` and `RouteRefusal` exist, which is step one.

The gestures are yours to test, beside the header-drag tests in `app.rs`
and with their helpers (`headless_with_band`, `press`, `move_to`,
`release`, `drag_through`, `run_frame`; model on
`a_track_is_carried_by_its_name_and_by_its_number` and
`a_folders_bottom_strip_attaches_and_so_does_a_members`). By these names:

- `a_track_is_routed_by_dragging_its_routing_control_onto_another_track`
- `a_press_and_release_on_the_routing_control_still_opens_the_window`
- `a_route_drag_let_go_over_what_cannot_take_it_makes_nothing_and_says_why`
  (a folder, itself, an upstream row; and over empty ground, nothing said)
- `a_route_drag_is_one_moment_and_undo_takes_the_route_away`
- `a_route_drag_marks_the_row_that_would_take_it_and_no_other` (the paint:
  what is drawn for a legal candidate and for a refused one)
- `a_strip_is_routed_by_dragging_its_routing_button_onto_another_strip`
  (the mixer)
- `a_group_of_clips_moved_onto_a_midi_track_all_go`
- `a_file_dropped_on_a_midi_track_lands_on_it` (through the road a Finder
  drop takes, `insert_media_files`)

Each with a revert check you actually ran: undo the line that makes it
pass, see it fail, put it back, and say so in the test's note.

### Rules

- **Only what the rulings name.** `tangent-ui` (app.rs, routing.rs,
  arrangement_panel.rs, mixer_panel.rs, dialogs.rs if the window needs a
  line), the docs, the changelog. Nothing in the engine, the binary, the
  recorder or `scripts/`. Ruling 4 is not yours to build. (It was ruled
  and built on its own afterwards, on 2026-11-11: see ruling 4.)
- **Re-locate by symbol.** `app.rs` is 91,000 lines and line numbers in any
  note are stale by the time you read them.
- **One gesture, one moment.** The drag commits at release and nowhere
  else; a drag that makes nothing leaves no moment. The source scan
  `every_hold_is_released_on_every_exit_of_its_own_function` will tell you
  if you leave one open.
- **Scan tests are part of the suite.** Several tests read this crate's
  source for banned shapes (`ban_scan`, `copy_scan`, the strip-reference
  scans). If one fails on your code, read what it guards before touching
  it; do not add an exemption to get past it.
- **No em dashes** in any string a person reads, and `copy_scan` will fail
  the build on one.
- **The test census.** A commit that lowers a crate's `#[test]` count must
  carry a ledger line in its body for each test it removes:
  `census(tangent-ui): <removed test> -> <its replacement>`. Renaming a test
  is a removal and an addition; changing its body is not.
- **The lint line is the gate's**: `cargo clippy -p tangent-ui --all-targets
  -- -A clippy::all -D warnings` must be clean.

### Commands

```
cd ~/Library/Caches/tangent-lane-arrange
export CARGO_TARGET_DIR=~/Library/Caches/tangent-arrange-target
export PATH="$(dirname "$(rustup which cargo)"):$HOME/.cargo/bin:$PATH"
cargo test -p tangent-ui --lib arrange_tests       # the contract
cargo test -p tangent-ui --lib                     # the crate (about 2,100 tests)
cargo clippy -p tangent-ui --all-targets -- -A clippy::all -D warnings
```

The first build in that directory compiles every dependency and takes a
few minutes. Prefix cargo with `taskpolicy -c utility` while the owner's
Tangent is running (`pgrep -x tangent`): full-priority builds drop audio in
their live session. Never launch an application, never touch the main
checkout under Dropbox, `~/.config/tangent` or the owner's media. Your
scratch folder is `~/Library/Caches/tangent-lane-arrange/.scratch/`.

### Done means

1. `cargo test -p tangent-ui --lib` passes whole, the five contract tests
   and the eight gesture tests among them.
2. The clippy line is clean.
3. Commits on `arrange/route-drag-any-clip`, each message starting
   `arrange:`, saying what it does, with census lines where a test went.
   Not pushed, not merged.
4. A report: what was built and where, the test result lines, each revert
   check and what it showed, every place the build departs from a ruling
   and why, anything in the rulings you think is wrong, and what you would
   want a person to try by hand first.
