# Tangent: design

What the program is made of and the rules that hold it together. Rewritten
2026-12-21; the page before it described 2.0, when Tangent was a chord monitor
in two crates (git history has it). What is being built and what is left is in
`WORKSPACE-STATE.md`; what each part does in depth is in the page for that
part, listed in `docs/README.md`.

Tangent is a digital audio workstation for one person at an instrument: it
records audio and MIDI on any number of tracks, arranges, mixes and exports
them, hosts plugins, ships its own instruments and effects, and names the
chords you play while you play them. macOS, Windows, Linux and FreeBSD, MIT,
pay what you can.

## The workspace

Six crates, one version (`[workspace.package]` in the root `Cargo.toml`).

| Crate | What it is | What it may not reach |
|---|---|---|
| `tangent-core` | The chord engine, the fretboard and its voicings, the taught names, supporter licences, where files live. | Any GUI, any device. |
| `tangent-ui` | Everything that is drawn and every gesture, in egui: the app's state, the documents, settings, themes, panels, dialogs, plugin faces. | A device, a file dialog, a thread, the engine. |
| `tangent` | The binary: the window, the audio engine, the built-in instruments and effects, export, the compositor. | |
| `tangent-record` | Capture, clocks, WAV and MIDI files, takes, decoding, cameras, video encoding. | The GUI. |
| `tangent-host` | VST3 and LV2 hosting: scanning, instances, editors, state. | The GUI. |
| `tangent-melody` | Hearing the notes in a voice, the edits to them, and the render that sings them. Pure functions, no device and no GUI. | Everything above. |

**The firewall is the point of the split.** `tangent-ui` pushes nothing to a
device and reads no disk: it holds plain data, answers gestures with asks
(`RecorderRequest`, `FaceAction`), and is handed what is true (`ports.rs`).
`scripts/check-firewall.sh` holds the dependencies, and the gate runs it. What
it buys is that nearly everything the app does can be tested with no window
and no sound card. Where a fact is needed on both sides (a parameter table, a
unit's path) each keeps its own copy and a test holds the two equal.

Vendored crates live under `<crate>/vendor/` with a README each saying what
was changed, why, and when the copy can go: cpal, asio-sys, jack-sys,
linuxvideo, rfd, winit, lv2-sys, lilv, livi.

## The documents

- **Settings** (`tangent-ui/src/settings.rs`): `~/.config/tangent/settings.json`
  on every platform, pretty JSON, unknown keys kept. Format 2 since 5.1: a
  desk is a list of tracks that exist, by identity. A file from a newer build
  opens without being written over.
- **The arrangement** (`arrangement.rs`): the project, in its own folder with
  its media. It is written when the owner saves and at no other time.
- **Identity** (`desk_id.rs`, `desk_model.rs`): a track, a rack and a bay have
  names that survive a reorder. The engine names lanes, which are recycled;
  `engine_bridge.rs` is the one place that translates.
- Every format is append-only: a new field has a default that reads as the
  old behaviour, a parameter's number never moves, and a default that does
  move is pinned for old files (`builtin_fx::absent_reads_as`).
- **One gesture, one undo moment.** A drag is one, a preset is one, and so is
  a run of steps from one preset to the next, until two seconds of rest or
  any other edit (`app_presets.rs`).
- **A preset lands on the bay that asked for it**, by the bay's identity and
  never by its unit. The file's category is one line, and the order of the
  categories belongs to the unit (`factory::Table`).

## The engine

`tangent/src/instrument.rs`, and the longest file in the tree for a reason:
the callback, the lanes, the racks and the transport are one machine.

- **The audio thread owns what it plays** and allocates nothing, frees
  nothing, locks nothing and logs nothing. New state arrives by ring, and what
  it displaces goes back by ring to die on the UI thread.
- **The desk is an immutable plan** (`desk_plan.rs`), built on the UI thread
  for each change of shape and adopted whole between two blocks.
- **Lanes render in parallel** on a real-time pool; folders and buses fold
  after, in the plan's order.
- **Delay is compensated by pulling**: a lane whose rack looks ahead is
  started early by that much, so everything meets on the same frame, played
  or exported.
- **What is heard is what is exported.** Playback, bounce, freeze and glue go
  through the same functions, and the tests compare them to the bit where the
  parts are deterministic. A feature that needs a second road for export is
  designed wrong.
- **A take is capture only.** Recording writes what arrived; nothing is played
  into it, and an input kept out of the room is still on the tape.
- **Decoding, stretching and warping happen off both threads**, on a small
  crew (`DecodePool`), into caches the engine reads by `Arc`. A file that is
  refused is remembered, and forgotten when the reason for it has gone.
- **A helper thread says how much it matters** (`tangent_record::background`).
  Work somebody waits for is user-initiated: all of Melody's listening and
  rendering, the IR Wizard's deconvolution, a take's writers. Only work
  nobody waits for is Utility: the drifts Melody works out ahead of a dial,
  an encoder behind a take. **The decode crew has no class, and nor have the
  converters it starts**: Utility gives way to everything else on the Mac, so
  with the machine full a project of twenty files took 16.8 s to read instead
  of 0.8 s. The audio callbacks, the lane pool, MIDI and the watches on the
  device have none either and keep their own terms. Every thread and its
  class is on a list that a test reads the source against, so a new one is a
  decision. macOS only; elsewhere a class changes nothing.
- **While an engine is open the process is held latency-critical** on macOS
  (`macwin::hold_latency_critical`): no App Nap and no coalesced timers. The
  hold does not keep the Mac awake by itself; the open device does that, as
  it always has. A precaution; `TANGENT_ACTIVITY=0` turns it off.

## The instruments and effects

Built in and named by a path that starts with `@` (`@tangent-keys`,
`@tangent-amp`), which travels through pickers, sessions and presets as a
plugin's path does. Instruments: Keys (`KEYS.md`), an FM synth that reads DX7
cartridges, Analog (`ANALOG.md`), Sampler, Drums (`DRUMPAD.md`). Effects are
one kernel each in `tangent/src/units/`, seated by `builtin_fx.rs`, which holds
the parameter tables; their faces are `tangent-ui/src/faces*.rs`, drawn from
one kit (`face.rs`).

Everything is designed from hertz, seconds and component values, so every
sample rate sounds the same, and nothing may put NaN in the room.

## The window

- eframe and egui 0.33: wgpu on Metal for macOS, glow elsewhere. The size is
  pinned to the layout and moves by the app's own hand, or by a tiler's.
- **No frames at rest.** A window with nothing moving asks for none, and tests
  hold each panel to it.
- **A second window is made by one road**, `detached.rs`: born where it was
  last, never fighting the hand that moves it, giving its keys back to the
  desk.
- **Colour comes from the theme** and ink is measured against its ground.
  Three bundled typefaces, and no text may leave its box in any of them.
- **Reader mode** (`J`) draws every panel as ordinary widgets a screen reader
  can walk.
- `keys.rs` is the one table of shortcuts, and the help cards are drawn from
  it.

## The chord engine (`tangent-core`)

- **API**: `ChordDetector::detect(&self, notes: &[u8]) -> Option<Detection>`
  where `Detection { label, kind: Chord|Interval|Scale, root, bass,
  pattern_key, candidates }`. GUI renders `label` verbatim; `candidates`
  powers the teach dialog and debug overlay. Formatting matches shipped
  Python exactly (Δ7 glyph, `m7b5`, parenthesized comma-joined tensions,
  `C(add9)`, `6/9`, `/Bass`, root-prefixed 2-note intervals).
- **Tables**: Python's ordered tables verbatim minus the two D14 hygiene
  deletions. First-listed pattern wins score ties — ordered slices, never
  hash maps.
- **Pipeline**: same stages as Python with the DIVERGENCES fixes. All
  scoring constants preserved unless a D-rule requires change; every
  changed constant is documented at the change site with its D-rule ID.
- **Determinism**: no PC-reduction step (D13/D17): ≤7 unique PCs use all;
  ≥8 unique PCs go to scale detection or None. No iteration-order
  dependence anywhere.
- **Tests, three layers**:
  1. Unit tests from the old Rust core (42) — kept green, updated only
     where a D-rule demands (each update cites its rule).
  2. The acceptance table: the 146 machine-verified vectors, with doc-§
     examples and Python's 30-case suite folded in as tagged rows (one
     expectation set, not three). Expectations updated per DIVERGENCES,
     each flip annotated with its D-rule.
  3. **Differential harness** (`tests/golden/`): runs the engine over
     `corpus.json` (13,133 sets × flat/sharp). The *enforced* invariant is
     `tangent-core/tests/differential.rs` vs the frozen `rust-golden.json`
     baseline — a 1500-row fast subset by default, with the full sweep behind
     `#[ignore]` (see RELEASE.md gate 3). `classified-divergences.json`
     (note-set → D-rule, both naming prefs) is a hand-audited snapshot
     regenerated by `classify.py`; **no test asserts against it.**

## Teach layer (`overrides.rs`)

- **Exact overrides**: keyed by sorted interval-set from the
  bass. Value = name template; if the taught name starts with a
  recognizable note name and "apply in all keys" is checked, the root is
  parameterized (transposition-invariant); otherwise literal for that
  voicing. Consulted *before* detection scoring. Persisted to
  `~/.config/tangent/overrides.json` (schema versioned; also carries
  `learning_mode` — Python never touches this file).
- **Learned re-ranker (cargo feature `learning`; since 2.1.0 always enabled
  by the `tangent` GUI crate, and OFF at runtime until the user turns it on)**:
  online perceptron re-scorer over candidate features (pattern class,
  root-vs-bass interval, span, note count, cluster flag, inversion);
  corrections are training examples; bounded adjustment (±100 against raw
  scores in the hundreds-to-thousands, so it only ever flips near-ties);
  never overrides exact matches; resettable. No ML crates. The differential
  harness always constructs the detector with zero weights, and zero weights
  or `learning_mode: false` make the adjustment exactly 0.0 — detection is
  then bit-identical to stock (asserted by tests).
  `train_on_correction` takes up to 25 bounded perceptron steps toward the
  user's pick, judges success on the **displayed label** (winning the score
  loop is not sufficient: the D21 completeness rule can still swap in a
  note-complete reading within 12 points, and the slash step then appends the
  bass), and rolls the attempt back entirely if it cannot get there.
- **UI**: per D-UI-5 — `Teach Chord Name...` (notes + current label +
  input + "apply in all keys"; greyed when nothing held) and `Manage
  Taught Chords...` (list + delete), placed inside the detection block
  after Detach/Attach with their own separator.

## Building, testing, releasing

- `rust-toolchain.toml` pins the compiler. A cargo from elsewhere on the path
  (Homebrew's) shadows it.
- `scripts/check.sh` is the gate: thirteen legs side by side, among them the
  suite, the release-profile goldens, the build without features, the Windows
  build, the firewall, the lints, the copy scans and a census that notices a
  test that went away. There is no CI, by decision; `release.sh` runs it.
- Tests never touch a person's files: a test build's home is a scratch folder
  (`test-home`), and the gate watches for a write outside it.
- `main` carries the next version with `-dev`. Only `scripts/release.sh` writes
  a version, and the public mirror receives releases only (`RELEASE.md`).
- macOS builds are signed and notarized, Windows builds Authenticode-signed
  (`WINDOWS-SIGNING.md`), Linux needs glibc 2.30. `THIRD-PARTY-LICENSES` is
  generated (`gen-third-party-licenses.sh`) and compared at release.

## Deliberate absences

Four things Tangent does not do, on purpose rather than not yet. Each
rationale below is the position as read from the code and the planning
documents by the 5.1 audit, written down so it stops living only in the
code's shape; the owner should approve or amend each one before it is quoted
anywhere public.

- **Surround.** The desk is stereo from the first insert to the export.
  Tangent records a person at an instrument for an audience on phones and
  laptops; surround would multiply every buffer, meter, insert and file
  format by a speaker layout that audience does not have, and it cannot be
  retrofitted as a setting. It is an engine rewrite. Not planned.
- **MIDI output.** MIDI flows in. The instruments Tangent drives are the
  ones it hosts; driving external hardware means MIDI clock, cross-device
  latency alignment and a routing matrix, which is a different program
  (REAPER exists). The take records what was played into Tangent, and that
  stays true with no out ports to reason about.
- **Scripting.** No scripting API, deliberately. An API is a permanent
  compatibility contract, and this project's positioning (no telemetry, no
  network, one person) depends on promising only surfaces it can actually
  honour. The developer switches (`TANGENT_*`) are switches, not an interface.
- **ARA.** ARA lets a DAW hand its audio timeline to an editor plugin.
  Tangent edits audio itself: clips warp to the grid, stretch, glue and
  freeze, and Tangent Melody edits pitch in the program's own window on the
  clip's own data. There is no comping (`recorder.rs`, "Why there is no
  comping") and no destructive editing for a third party to serve. A host
  for ARA plugins would be a second road to what the clips already do.
