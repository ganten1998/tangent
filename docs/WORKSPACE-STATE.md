# Tangent workspace and next steps

Updated 2026-11-10. The 2026-10-27 consolidation is the history below this
section; the backlog it preserved is restated here with what has happened
to each item since.

## Working baseline

- Main is 5.3.1-dev. The installed application is a notarized build of main
  (2026-11-10); nothing on main since 5.3.0 has been released or pushed.
- One normal checkout: this repository. Two lane checkouts are still on
  disk under `~/Library/Caches/` (`tangent-lane-arrange`,
  `tangent-lane-melody-m1`), each with a build directory beside it
  (`tangent-arrange-target`, `tangent-melody-m1-target`, about 12 GB
  together). Everything they held is merged except the branch named under
  "Held back" below; remove them when that is settled.
- The suite is compiled at opt-level 1 and `scripts/check.sh` runs its
  thirteen legs side by side: about four minutes at full priority. While
  Tangent itself is open, run cargo and the gate under `taskpolicy -c
  utility`: full-priority builds drop audio in a live session at a 64-frame
  buffer, and at utility priority none were logged.

## Held back, on purpose

- **`fix/withheld-folder-delay`** mends what
  `docs/design/withheld-folder-residue.md` measures: an armed input kept out
  of the room, under a folder whose rack delays, is played in the speakers
  against itself. It is built and tested and NOT merged, because the owner
  is watching for a doubled microphone to come back by itself first. Main
  only reports the condition (`monitor: the speakers are playing an armed
  input against itself` in `tangent.log`). Merge it when that watch is
  over.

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
   Still to come by the same road: the MIDI editor, Melody's editor, more
   than one plugin face at a time, a resizable panel window.
4. **Arrangement interactions: built.** A track is routed by dragging its
   routing control onto another track, in both views, and an audio clip may
   sit on any track that is not a bus
   (`docs/design/arrangement-route-drag-and-any-clip.md`). The gesture was
   a ruling made without the owner; the note gives the alternative. Open
   from the same work: a MIDI clip on an audio track is silent when played
   and audible when exported, which is a fault whichever way it is ruled.
5. **Reconcile older branch history when relevant.** Unchanged: old Keys,
   performance, screenshot and scrub branches include rewritten or partially
   equivalent history. Preserve them until their changes are reconciled.
6. **Pitch bend on the built-in DX7: done.** Two semitones either way, the
   range the Analog and the sampler ship with, gliding. Left open by it:
   fixed-frequency operators bend with the rest (an emulation question),
   and MIDI clips carry no pitch bend for any instrument.

Found since and not done:

- The Analog's and the sampler's wheels step where the DX7's now glides.
- A mixer carry (reorder or routing) is not dropped if the pointer has left
  the window when the mixer first sees the button up after a release it
  missed.
- Each audio open at a 64-frame buffer logs a few dropouts in its first
  second.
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
