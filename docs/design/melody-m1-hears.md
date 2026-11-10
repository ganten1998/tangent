# Melody, first milestone: "Melody hears"

Written 2026-11-10. The milestone, and the brief for whoever builds it.

## The milestone, and why this one

Melody's backlog entry reads "decide Melody's first useful milestone". This
is the decision, for the owner to overrule:

**M1 is the analysis half of the `tangent-melody` crate, finished and
proven, with one command that draws what it heard in a vocal.** Audio in;
a pitch per 5 ms, a voicing decision, notes with centres, each note taken
apart into centre, vibrato and drift; the same answer from a take that is
still arriving. No window, no render, no engine, no document.

Why it is first:

- **It is the part that can fail.** Everything else in the design is
  plumbing the app has done before (an offline render keyed like warp and
  stretch, a painter on the existing grid). Whether a pitch editor is any
  good is decided by whether the notes it shows are the notes that were
  sung, on this owner's own vocals. That should be known before a window
  is built around it.
- **It waits on nothing.** The window needs the shared detached-window
  helper, which is not built. The render needs a listening test between two
  backends. The analysis needs only the crate, which is already laid out,
  and the synthetic singer with its answer key, which is already written
  and tested (`tangent-melody/src/synth.rs`).
- **It is useful by itself.** `examples/hear.rs` reads a vocal and writes
  the note list and a picture of the pitch curve and the notes on a
  semitone grid. That is the first time the owner sees Melody's ears on
  their own takes, and it is the evidence the next decision (which render
  backend, how the window draws a note) should be made on.

After it, in order: **M2** the two render backends behind one interface and
their correctness tests (R1 to R9), ending in the listening test; **M3**
the edit model, the macros and `plan::compose` (R3, R6, R8); **M4** the
window, once the detached-window helper exists; **M5** the host wiring
(crew, caches, the clip seam, the streamed take).

## What is on the branch

`melody/m1-hears`, cut from main:

- `tangent-melody/`: the crate as it was preserved on 2026-10-27 (13
  files, about 3,050 lines, its 30 tests passing), a workspace member that
  nothing else depends on yet. The synthetic singer, the FFT, the types and
  every signature are real. Five bodies are `todo!()` and are this
  milestone: `analysis::analyse`, `analysis::Streaming::{push, snapshot,
  finish}` and `shape::decompose`.
- `tangent-melody/tests/m1_hears.rs`: the acceptance tests. **The contract.**
- This file.

## The brief

### Build

Fill the five bodies so that every test in `tests/m1_hears.rs` passes and
the crate's own 30 still do, then write `examples/hear.rs`.

The pipeline is stages 1 to 10 of the design's table, which names the
method, the constants and the paper for each
(`~/Library/CloudStorage/Dropbox/Projects/Apps/tangent-melody-handoff/DESIGN-INPUTS.md`,
section 3.1; `research/dsp-lit.md` and `dsp-lit.verify.md` beside it carry
the corrections, and the corrected values win over the papers' misprints):

1. fold to mono, decimate to about 16 kHz with a windowed-sinc FIR;
2. YIN difference by FFT with the cumulative mean normalised difference,
   20 ms window, 5 ms hop; pYIN's threshold prior Beta(2, 11 1/3);
3. the pYIN HMM over pitch bins of `Options::bin_c` cents with a voicing
   state, Viterbi decoded, returning the EXACT interpolated candidate
   nearest the decoded bin and not the bin's centre;
4. the octave prior; the runner-up candidate kept as `alt_cents`;
5. the three-state note HMM (attack, stable, silent), the host's onsets
   folded in as places a note may split, the 100 ms prune, the merge of
   same-pitch neighbours;
6. the centre by `shape::centre` (already real; refine it if N2 needs it,
   without changing what it answers on a steady note);
7. `shape::decompose`: the centre, one sinusoid fitted at 4 to 7 Hz, and
   the slow drift that is left once it is taken out.

`Streaming` is the same pipeline fed in pieces with a fixed lag
(`Options::lag_hops`), and `finish` must equal `analyse` bit for bit. The
simplest structure that makes that true by construction is one incremental
core that `analyse` also drives; two implementations kept in step by hand
will not pass `a_stream_finishes_on_the_bits_of_the_whole_whatever_the_chunking`.

`examples/hear.rs`: `cargo run --release -p tangent-melody --example hear --
<take.f32> <rate> [out.svg]`. It reads raw 32-bit float mono (little
endian), analyses it, prints one line a note (start in seconds, length,
note name, centre in cents, the offset from the nearest semitone, the
vibrato if it has one) and the time the analysis took, and writes an SVG:
time across, semitones up with a line a semitone and the note names at the
left, the pitch curve drawn where voiced, each detected note a rounded bar
at its centre. Plain text SVG, no dependency. The top of the file says how
to make the input (`afconvert` or `ffmpeg -f f32le -ac 1`).

### Rules

- **Only this crate.** New files under `tangent-melody/src/` and
  `tangent-melody/examples/`, and the five bodies. `Options` may gain
  fields with defaults (its doc says so); no other public signature
  changes. Nothing in any other crate, nothing in `scripts/`, not the
  root `Cargo.toml`.
- **`tests/m1_hears.rs` and `src/synth.rs` are not yours to edit.** A bar
  you cannot meet is a finding: report the measurement, what you tried, and
  why the bar is wrong or what it would take. Do not loosen it, do not
  special-case the test material, do not read the answer key from the
  analyser. Two ignored tests print the scorecard and the speed; use them.
- **Measure, then change one thing.** Run `the_scorecard` before the first
  line of tuning and after every change to a constant, and keep the table
  in your report. A hypothesis about why a number is bad is a hypothesis
  until the scorecard moves.
- **From the papers, in this repository's own code.** No code from GPL,
  LGPL, AGPL or MPL projects (the Vamp pYIN plugin, Tony, Essentia,
  TarsosDSP, librosa's source is ISC and may be READ for a constant but not
  copied). No studying or imitating any commercial pitch editor, its
  manual or its behaviour: this is an original design, and that is a
  ruling.
- **No new dependencies.** serde and serde_json are all the crate has. The
  FFT is `src/fft.rs`.
- **Deterministic.** The same input gives the same bits on any machine: no
  threads inside the analysis, no hash-map iteration order, no
  `f32::mul_add` or other fused operations whose result depends on the
  target, no time or randomness.
- **The lint policy is the workspace's.** `[lints] workspace = true` is
  already there. Run the gate's own line for this crate and leave it clean:
  `cargo clippy -p tangent-melody --all-targets -- -A clippy::all -D warnings`.
  Drop each `#[expect(clippy::todo, ...)]` with the body it guarded.
- **No em dashes** in anything a person reads (strings, the example's
  output). Comments say why, not what, in plain sentences.
- **Speed is part of it.** S1's bar is 2.5 s for three minutes at 48 kHz in
  release. If the 10-cent HMM is too slow, the design allows 20-cent bins
  at an eighth of the cost: measure both and say which the default is and
  what it cost the scorecard.

### Commands

The lane has its own checkout and its own build directory. Use both, and
nothing in the main checkout:

```
cd ~/Library/Caches/tangent-lane-melody-m1
export CARGO_TARGET_DIR=~/Library/Caches/tangent-melody-m1-target
export PATH="$(dirname "$(rustup which cargo)"):$HOME/.cargo/bin:$PATH"
cargo test -p tangent-melody                      # the suite (opt-level 1)
cargo test --release -p tangent-melody --test m1_hears -- --ignored --nocapture
cargo clippy -p tangent-melody --all-targets -- -A clippy::all -D warnings
```

Do not launch any application, do not open an audio device, do not touch
`~/.config/tangent` or the owner's media. The owner's test vocals are
read-only under `Dropbox/Audio/DAW STUFF/Older/Pro Tools Projects/`; the
handoff's `corpus/manifest.json` lists them. Convert a copy in the lane's
scratch folder (`~/Library/Caches/tangent-lane-melody-m1/.scratch/`, which
is yours and is not committed) and run the example on two or three: a low
voice, a high one, one with vibrato.

### Done means

1. `cargo test -p tangent-melody` passes: the crate's 30 and all of
   `m1_hears`, with none ignored that was not ignored when you started.
2. The clippy line is clean.
3. The two measurements were run in release, and their output is in the
   report: the scorecard at 44.1, 48 and 96 kHz, and S1's two timings.
4. `examples/hear.rs` was run on at least two of the owner's vocals, and
   the SVGs are in `.scratch/` with their note lists. Say plainly what looks
   right and what looks wrong in them: octave jumps, notes split in two,
   breaths taken for notes, a vibrato read as two notes.
5. Commits on `melody/m1-hears`, each message starting `melody-m1:` and
   saying what it does and what was measured. Not pushed, not merged.
6. A report: what was built, the numbers, every place the result departs
   from the design's table and why, every bar that was hard and what moved
   it, and what you would not trust yet.

The lead adds the crate to `scripts/check.sh`'s clippy line and to
`scripts/test-census.sh` when the branch merges; neither is this lane's.
