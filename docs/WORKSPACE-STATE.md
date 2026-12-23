# Tangent workspace and next steps

Updated 2026-12-23. This is the one page that is kept current. It says where
the work stands, what is known to be wrong, and what is next; it wins over any
page that disagrees with it. `CHANGELOG.md` says what each build changed.

## Where main is

- 5.4.0-beta.1 is cut from here, tag `v5.4.0-beta.1`. 5.3.0 stays the stable
  release and every "latest" link gives it. The GitHub mirror only receives
  releases. `release/5.4.0/` holds the beta's notes.
- One normal checkout, no lane checkouts, no branch held back.
- `scripts/check.sh` is the gate: thirteen legs side by side, about four
  minutes on a free machine. It builds for this Mac only: Linux and Windows
  were built with the beta in December 2026, but their test suites and all of
  FreeBSD were last run in November. While Tangent itself is open, run cargo and the
  gate under `taskpolicy -c utility`, and make sure the helper that does it
  really prefixes the command. It lowers what a build does to a session and
  does not remove it (see the dropouts below).

## Built in December 2026, and what each still wants

Each was built and tested without anybody playing it. What a person has to
try is in the last column. The files to listen to are in
`~/Library/Caches/tangent-listen/`, numbered in the order to take them.

| What | Page | Wants |
|---|---|---|
| **Tangent Melody**: opens on a clip under it, moves notes in pitch and time, tunes a track by its dials | `design/melody-m2-to-m5.md` | A real voice. The listening files, the two renderers by ear, a long take, a glued clip opened |
| **The amp**: valve stages, spring, cabinet, microphone; its own panel; pedals; opens on Front Door, a clean tone voiced by measurement | `design/amp-rework.md` | The owner's guitar through it, on Front Door first. An old song that drives it hard is quieter now |
| **Factory presets**: forty for the amp in six groups, each with its pedals, the first (Front Door) being what a fresh amp opens on, and the last twenty-two heard by nobody yet, thirty for the keyboards, thirteen more for the Analog, which has thirty-seven | `design/presets-1979.md` | Ears. They were matched by measurement |
| **Presets for the EQ, the Imager, the Tape, the Comp, the Denoise and the Drive**: five or six each, named by the job, none of them where a fresh one opens | `tangent/src/units/unit_presets_a.rs`, voiced and held to a law on the bench in `preset_rig.rs` | Ears. Voiced on made-up takes, a sampled kit and a few seconds of real singing, by measurement |
| **Presets for the Trem, the Chorus, the Echo, the Plate, the Wah and the Bitcrush**, thirty-five in all, on a track and in the window of an amp's pedal | `tangent/src/units/unit_presets_b.rs`, on the same bench | Ears. Voiced on made-up takes, by measurement. Open a pedal from the amp and step through its presets |
| **The preset menu by category, with an arrow at each end**, on every effect, the Analog, the Sampler and the Keys; arrows on the FM instrument, the drum pad and the IR as well. A run of steps is one undo | `design/presets-menu.md`, with a table of every plugin | A hand on it: the slant from a category to its presets, the 120 ms of rest, a run of steps while playing. The Wah's five presets and the Trem's are the quickest to go through |
| **Fifteen nature skins** in place of fifteen old ones, which are kept in `retired-themes/`. There were sixteen for a day: Centennial has its row back, and Moorland is in `retired-themes/` too | `spec/ui-spec.md` 15 | A look at each on the owner's screen |
| **The transport buttons answer the hand**: a lip under the pointer, a press that goes down | `spec/ui-spec.md` 16 | A look. The knobs beside the row do not light, on purpose so far |
| **A Melody note held down is heard**, with the mouse or L | `design/melody-m2-to-m5.md` | A long hold and a short one, on a real voice |
| **The reed pianos' Reed knob** | `KEYS.md` | Ears, hard notes in the top octave most of all. The files are in `tangent-listen/6 reed knob` |
| **A plugin's window is let go of while it is dragged** (macOS). The owner found the cause: without the tie to the main window and its guard there was no lag | `design/detached-windows.md` | The drag itself, a third-party window, a click on a bar without a drag |
| **The transport buttons redrawn, and a border round each theory view** (Theory > Hide Theory Frames has the open one back) | `spec/ui-spec.md` 16 | The same. Follow MIDI is in that menu now, one step deeper |
| **Plugin faces, the MIDI editor and the drumpad in windows of their own** | `design/detached-windows.md` | A window server: focus, a second display, fullscreen and back, Escape, quitting with one up |
| **A MIDI controller on any control**: Assign MIDI in the main menu (Cmd or Ctrl+Shift+A), a click and a turn; the list is under MIDI Assignments. Knobs on a preset's arrows are a name in the format and do nothing yet | `design/midi-assign.md` | A real controller, knobs, buttons and pads both: pickup by hand, an endless encoder, a button that latches, a box pulled out and put back. The look on the owner's screen, over a plugin of somebody else's too. A screen reader |
| **A withheld microphone is out of the room** through a folder, a bus or a track whose rack delays | `design/withheld-folder-residue.md` | The owner's own desk, monitoring off |
| **A closed lid is known for asleep**, and a dead output is retried less and less often | `instrument::RebuildPace` | An afternoon with the lid shut |

## Known to be wrong, and not done

1. **A few audio dropouts whose cause is not known.** Read on 2026-12-22, most
   of the dropouts in the log fell while a training job or a test program was
   filling the machine. About fourteen are left that look like Tangent's own:
   single blocks of 5.4 to 12 ms on ordinary days, in which the audio thread
   was mostly waiting, and nothing recorded for what. The lines from before
   that day are also wrong about whose some of them were: they called a block
   late only past its whole length, and the system gives up at about 94.5
   percent of it.

   So the log line was made to say what held the block up. `blockwatch.rs` is
   the record a late callback leaves and the words made of it. After
   `audio dropouts: N since this stream opened (+M just now)` the line has,
   for up to four late blocks, oldest first:
   - how long before the line it was, and how late it was called (what our own
     input callback took is not counted as lateness);
   - the callback's time against the block's, its input and render parts, and
     how much of the output callback was on a processor (our code, the kernel,
     and the machine's slower kind of core by the system's name for it) and how
     much was waiting;
   - the slowest bay that took over 200 us, by track, bay and the unit that was
     in it at the time, and what other such bays took;
   - the lane pool: how often the tracks were shared out in that block, what
     the audio thread waited for the others, and how often its sleep ran out;
   - what the window thread was doing, and the length of the block before.

   Then when the system complained, the machine's load and memory and the
   app's page faults (all its threads: there is no count for one) over the
   last ten seconds or so, and last a verdict: `our own work`,
   `waited inside` a bay, `waited in the render, perhaps inside` a bay,
   `waited for the lane pool`, `waited elsewhere in the render`,
   `the machine did not run us`, `the device was changing`, or `cannot tell`.
   `Elsewhere in the render` is said only when the bays cannot have held half of
   the wait. When no block of ours was late it says so, with the longest
   callback and the longest gap since the last report.

   The line is written a tenth of a second after the last complaint and not at
   once, because the system complains before the block it complains of is over;
   in a burst it is a line a second. After twenty of them in ten minutes the
   lines are short, `in short until 10 minutes pass without a dropout`, with the
   number of late blocks and the verdicts. A plugin's state save over 20 ms has
   a line of its own (`plugin state:`), which names the bay as this one does.

   One way for the audio thread to be held up was found and closed the same
   day. While it waited for the last shared track it could hand its core to any
   program on the Mac for up to ten milliseconds. On real-time threads, old and
   new in turns over 16,000 blocks each, the old wait did so 104 times and once
   came back 1.4 ms after the last track was done; the new one sleeps, is woken,
   and was never later than 0.03 ms. No block missed its time with either, so
   this is a proven fault and not a proven cause: `rtwork.rs`, `parker.rs`. The
   next dropout's line is what to read.
2. **A master plugin that delays, and a tight take.** The master's racks run
   once, so a take with monitoring on holds the player as late as those racks
   make the song, and a withheld input is in the take without them. Both want
   a second copy of every master plugin, one for the speakers and one for the
   take: twice the cost of the master and two states to keep alike. Not begun.
   `ARRANGEMENT.md` says how to keep a take tight meanwhile.
3. **Moving one note of a Melody clip that has a stretch of its own** (the
   clip pulled longer or shorter by its edge, or played at a rate) runs the
   whole file through that stretch again: five seconds on a three minute take.
   The last render plays until it is done. A note moved in time, and the TIME
   dial, are rendered by region and no longer pay this.
   What Melody hears has its own weak spots, known since the first milestone
   (`design/melody-m1-hears.md`): syllables under 100 ms are dropped, and a
   glide breaks into short notes.
4. **Melody's second renderer on a low closed vowel** ("ee" from a low voice)
   moves the first formant by 6 to 8 % where the bar is 5. The default
   renderer is inside it. `r5_psola_on_a_low_closed_vowel`, ignored, holds the
   figure.
5. **Record pressed on a count-in** states the pedal and the wheel up to one
   frame of the UI late.
6. **What moves the interface between 44.1 and 48 kHz** is not known. The log
   names the other programs running audio when it moves.
7. **Keys**: the electric grand's Pickup does little above a quarter.
   `KEYS.md` lists the tone model's other gaps.
8. **Fixed-frequency operators on the DX7** bend with the rest. Whether the
   hardware's do has not been checked against one. An emulation question, not
   a fault anybody has heard.
9. **LV2 plugins on Linux and FreeBSD** do not save their `state:`.
10. **What goes wrong with the audio output is not said on the screen.** The
    sentence is made (`Recorder::engine_error`: "no audio output", "could not
    open the plugin's window", the input's and the camera's) and handed to the
    band as `message`, which nothing draws. The same in 5.3.0. The log has it.
    A plugin that did not load is said since 5.4, as a standing message.
11. **Under Wayland a covered dialog can still stop the program from drawing**,
    by the sources; nobody has seen it. The panels stay in the main window for
    that reason (`design/detached-windows.md`), but the Keys window, quantize
    and the questions are windows as in 5.3.0. The cure is to swap without an
    interval there, which means changing eframe.

Not begun, and the owner's to ask for: drawing the bend curve in the MIDI
editor, a bend range on the clip, per-note bend, any controller beyond the
pedal and the wheel.

Outside the code, from `AUDIT-5.1-WORKLIST.md`: W33 (the licence ledger's
backup), W34 (the fulfilment page), W41 (a hint on an empty timeline, perhaps
quiet on purpose), W57 (a clean machine in the release path), W66.

## Recovery archive

Local archive: `~/Documents/Tangent Archive/2026-10-27-consolidation/`.

- `all-branches.bundle`: verified Git bundle of the pre-cleanup refs.
- `preserved-source.tar.gz`: verified source snapshots of all 12 retired
  worktrees, plus the three changed main files under `main-pending/`.
- `main-pending.patch`: the complete uncommitted main diff, including binary
  patch support. Its base commit is recorded above.
- `manifest.json`: original worktree heads, statuses, branch refs and file
  checksums. The archive's source files were checked against their originals
  before removing a worktree.
- `old-agent-workspaces/`: 19 older hidden agent directories preserved intact.
- `hotfix-release-packages/`: release packages formerly inside the hotfix
  worktree, preserved separately from generated compilation outputs.
- `build-cleanup.json`: the selected generated folders removed, with actual
  free-space readings. Directory sizes may count shared APFS copies more
  than once; use actual volume free space to assess the saving.

To resume: inspect the manifest, recover the relevant source snapshot into a
temporary directory, and compare it with its recorded base before applying
changes. Keep the archive intact until recovery has been verified. It is a
local recovery copy, not an independently verified off-device backup.

## Keeping the workspace tidy

- Keep one normal development checkout and its main build cache.
- Create temporary worktrees only for concurrent work that needs isolation.
- When a task finishes, merge or archive its unique source before removing
  its worktree and the corresponding generated outputs.
- Do not copy an entire multi-platform build tree for each experiment.
- Never clear `Library/Caches` wholesale: it has contained real source and
  useful diagnostic artifacts as well as rebuildable outputs.
- Review actual free space after a build-heavy milestone. Keep packaged
  releases and intentional diagnostic records separate from build caches.
