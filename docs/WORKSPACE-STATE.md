# Tangent workspace and next steps

Updated 2026-11-11. The 2026-10-27 consolidation is the history below this
section; the backlog it preserved is restated here with what has happened
to each item since.

## Working baseline

- Main is 5.3.1-dev and is pushed to `origin` (2026-11-11). Nothing on it
  since 5.3.0 has been released, and the GitHub mirror only receives
  releases. The newest build is a notarized universal build of main made on
  2026-11-11 (`dist/`), holding everything this page calls built. It was
  installed to `/Applications` on 2026-11-12, when the session that had
  been open since the afternoon before was closed.
- One normal checkout: this repository, and no lane checkouts. The lanes of
  2026-11-11 are merged and their checkouts and build directories removed;
  the branch named under "Held back" below is a ref only, and wants main
  merged into it again before it is taken.
- The suite is compiled at opt-level 1 and `scripts/check.sh` runs its
  thirteen legs side by side: about four minutes at full priority and
  twenty-three at utility. While Tangent itself is open, run cargo and the
  gate under `taskpolicy -c utility`: full-priority builds drop audio in a
  live session at a 64-frame buffer. The clamp has not been shown to be
  enough. On 2026-11-11 a session logged four dropouts in seventy minutes
  with clamped builds running throughout, about the rate the sessions of
  the two days before logged, and whether builds ran during those is not on
  record. The same session logged three more in ten minutes the next
  morning with no build running at all, so builds are not the whole of it
  (see the dropout item under "Found since"). A helper that checks for the
  app must really prefix the command:
  one that tested inside a subshell ran a third of a lane's builds at full
  priority that day.

## Held back, on purpose

- **`fix/withheld-folder-delay`** mends what
  `docs/design/withheld-folder-residue.md` measures: an armed input kept out
  of the room, under a folder whose rack delays, is played in the speakers
  against itself. It is built and tested and NOT merged, because the owner
  is watching for a doubled microphone to come back by itself first. Main
  only reports the condition (`monitor: the speakers are playing an armed
  input against itself` in `tangent.log`). Merge it when that watch is
  over.

  Seen on the owner's desk on 2026-11-11: both launches that day logged the
  condition within four seconds of opening (132 frames, 3.0 ms), the first
  for 31 seconds and the second from 21:28:31Z until 12:22:09Z the next
  morning, close to fifteen hours. The report is of the desk's state, not
  of sound: it is on
  whenever an armed live input is more than half kept out of the room under
  a folder chain that delays. The reason the line prints ("its strip is
  muted or soloed out") is what it falls back to whenever monitoring is on
  and no rack is still loading, and the line does not name the input.

## Short backlog

These are preserved tasks, not promises that their implementations are complete.

1. **Hardware-like monitoring behavior: done.** `main-pending.patch` was
   restored onto main, applied cleanly, and its test passes
   (`a_tracking_desks_player_bends_with_the_tape_behind_a_latent_rack`).
2. **Melody: the first milestone is decided and built.** The analysis half
   of the `tangent-melody` crate ("Melody hears",
   `docs/design/melody-m1-hears.md`), a workspace member nothing depends on
   yet. Known weak spots, from the owner's own vocals: syllables under
   100 ms are dropped, glides break into short notes, and a streamed take's
   notes appear about 0.6 s behind the audio. Next is the render (two
   backends behind one interface, then a listening test), which wants the
   owner's ears.
3. **Shared separate windows: the helper and the drumpad are built.**
   `tangent-ui/src/detached.rs` is the one road from a panel to a window of
   its own (`docs/design/detached-windows.md`, after section 4.3 of the
   Melody handoff's `DESIGN-INPUTS.md`), and the drumpad is its first
   client: a WIN chip on the drumpad's strip moves it between the canvas
   and a borderless window, remembered per machine. It was built without a
   window server (the tests drive it embedded) and wants the owner at the
   machine: moving the window by its strip, focus and Space, Escape, the
   cross, fullscreen and back, a second display, quitting with it up.
   The MIDI editor and the Melody window have come by the same road since,
   both resizable, and want the same things tried at the machine. Still to
   come: more than one plugin face at a time.
4. **Arrangement interactions: built.** A track is routed by dragging its
   routing control onto another track, in both views, and an audio clip may
   sit on any track that is not a bus
   (`docs/design/arrangement-route-drag-and-any-clip.md`). The gesture was
   a ruling made without the owner; the note gives the alternative. Found
   in the same work and done since (2026-11-11): a MIDI clip on an audio
   track was silent when played and audible when exported. The owner ruled
   that a clip sounds wherever an instrument is, played as exported, and a
   track's kind governs only its live input; the live render of such a desk
   is now its export to the bit (ruling 4 of the note says how).
5. **Reconcile older branch history when relevant.** Unchanged: old Keys,
   performance, screenshot and scrub branches include rewritten or partially
   equivalent history. Preserve them until their changes are reconciled.
6. **Pitch bend on the built-in DX7: done.** Two semitones either way, the
   range the Analog and the sampler ship with, gliding; and since
   2026-11-11 the Analog's and the sampler's wheels glide by the same five
   milliseconds. Left open by it: fixed-frequency operators bend with the
   rest (an emulation question).
7. **The pitch wheel in a MIDI clip: built**
   (`docs/design/midi-clip-bend.md`, rulings 1 to 6). A clip holds the wheel
   as its own list (`ArrClip::bend`), recorded with the notes, played and
   exported as the pedal is, carried by the clip edits, cleared from the
   clip menu, and kept in and out of `.mid`. Not in it: drawing the curve,
   a bend range on the clip, per-note bend, any other controller. Built
   without the owner's hands on a wheel: it wants a recorded bend played
   back, looped, split and glued, exported, and an old session opened and
   saved.

Found since and not done:

- With the MIDI editor open on a clip that sits on an audio track, the
  hardware keyboard plays nothing: the editor's lane takes the app's own
  notes and no device's (`recorder::live_midi_route`), where on a MIDI track
  the keyboard plays the editor's track. Built that way from the ruling
  that the keyboard does not reach an audio track; the owner has not been
  asked about this case. Two lines in `plan_inputs` if it should audition.
- A drum pad's carry (`pad_carry`) has the shape the mixer's strip and
  insert carries had until 2026-11-11: it lands on any frame with the
  button up without asking whether it saw the release. Read off the code,
  not measured.
- In the drumpad's own window, a pad's name or a knob's number left open
  stays open when the main window is clicked, and holds the main window's
  shortcuts while it does. On the canvas any press commits it.
- `close_drumpad` drops a trim drag in flight without its undo moment.
- Turning reader mode off sets `caps.child_windows` whatever the host
  allowed.
- The Analog does not render the same under every call length off its
  32-frame grid (measured on `ae288785`, before the wheel's glide). At the
  shipped Osc Drift the wander steps once per chunk, and 1, 7 and 333-frame
  calls differ by -20 to -32 dB; in mono a voice that falls silent inside a
  span ticks on to the span's end, and 1 and 7-frame calls differ by
  +5.2 dB re peak from the first note after a silence. So an Analog line
  played and the same line exported need not be the same samples.
- `desktop.rs::muted_out_of_the_take` counts an audio channel as live only
  by its input, so a muted audio track that holds an instrument and clips
  is not named as a loss during a take.
- The three built-in wheels differ at the edges: the DX7 freezes its glide
  through a silence and sends the wheel home on all-notes-off, the Analog
  and the sampler land at once after a silence and do not send it home.
  Each keeps its own copy of the 5 ms constant and no test holds them
  equal.
- The pedal's restatement on a loop drops a movement that falls on the
  loop's very first instant on every pass after the first, so a looped take
  recorded with the damper already down presses it on its first pass only.
  The wheel, built beside it, states it on every pass; the pedal was left
  as it is because changing it moves existing sessions.
- A lane whose last clip is deleted in the middle of a bend or a held pedal,
  and which is not listening, parks: the DX7 is told the return, but an
  instrument in the rack (the Analog, the sampler, a plugin) can stay bent
  or held.
- The wheel and the pedal restated at a record's press (`bend_live`,
  `pedal_live`) are kept for the whole room and not per route, so a wheel
  held on one keyboard is stated on another keyboard's track.
- Where two overlapping clips start within a frame of each other, the
  engine tells them apart by start frame and glue by start second, so which
  one's wheel speaks could differ between the two by less than a frame.
- A launch at a 64-frame buffer logs a few dropouts in its first seconds:
  five of the seven launches at that size in the log, against two of some
  forty-five opens at 256. They are not a new engine's first blocks running
  long. Measured offline on the owner's kind of desk (an armed input in a
  folder, the denoiser on the folder's rack), the first block costs 186 us
  and the ones after it 13, in a block that has 1,333
  (`what_the_first_blocks_of_a_newborn_engine_cost`, ignored, in
  `instrument.rs`). What does make them is not known. Every `audio
  dropouts:` line in the log now ends with what the render did meanwhile,
  so the next launch that logs one says whether a block of ours ran long.
  A lead, not followed: of the eight dropout lines the session of
  2026-11-11 logged in sixteen hours, four fall within a minute of another
  program's playback on the interface stopping (the system's power log
  keeps `coreaudiod`'s sleep assertions per device, `pmset -g log`), where
  an instant of that session taken at random does so 3.4% of the time.
  Three of the eight came in ten minutes with no build running and other
  programs starting and stopping sound.
- The fix to the vendored cpal's macOS host (`tangent-record/vendor/
  README.md`, the seventh change) needs nothing sent upstream: cpal's
  `master` already reads that way. It goes when the vendored version does.
- What moves the interface's sample rate between 44.1 and 48 kHz is not
  known. The log now names the other programs running audio when it moves.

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
