# Tangent workspace and next steps

Updated 2026-10-27 after consolidating the development workspace.

## Working baseline

- The installed application remains 5.3.0.
- Main's code baseline is `a6c5687253fdc9500515e47271bc567277c82c26`
  (5.3.1-dev). The consolidation does not change application behavior.
- There is one active checkout: this repository. Historical branch names
  remain available; branch age alone does not establish that work is obsolete.
- The main `target` link still uses `~/Library/Caches/tangent-target`.
  That build cache, the fulfilment build cache and the main packaged-release
  directory are retained. The separate experiment build-output folders were
  retired; rebuild them only when the corresponding work resumes.

## Short backlog

These are preserved tasks, not promises that their implementations are complete.

1. **Finish verification of the hardware-like monitoring behavior.** The
   previous session retained the pitch bend while monitoring through a delayed
   path, matching off-tape monitoring. Its regression-test and wording changes
   are shelved in `main-pending.patch`. Restore and review that patch, run the
   tape-motor tests and the release checks, then commit it separately. The
   previous final verification stopped at a usage limit; it is not a passing
   release gate. This cleanup did not run or certify that gate.
2. **Decide Melody's first useful milestone.** Its new crate and workspace
   wiring are preserved in the source archive under `tangent-lane-melody/`.
   At preservation it contained 13 Rust files, about 3,052 lines and 29
   `todo!()` bodies. Resume it as isolated work; do not wire an unfinished
   scaffold into the main application.
3. **Implement shared separate windows.** The interrupted request was for
   plugin windows, a separate drumpad window, and a MIDI editor pop-out, with
   one shared helper that Melody can use. The existing MIDI floating view
   remains inside the main window; it does not satisfy this request.
4. **Review and complete arrangement interactions.** Two requested outcomes
   remain to be checked against current behavior: dragging a track onto
   another track to route it, and allowing any clip type on any track.
   Establish the missing behavior and acceptance checks before implementing.
5. **Reconcile older branch history when relevant.** Old Keys, performance,
   screenshot and scrub branches include rewritten or partially equivalent
   history. Preserve them until their changes are reconciled. Retiring their
   worktrees and compiled outputs does not discard their committed work.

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
