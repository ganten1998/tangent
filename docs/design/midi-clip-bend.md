# The pitch wheel in a MIDI clip

Written 2026-11-11. The behaviour, decided where the backlog said "MIDI
clips carry no pitch bend for any instrument", and the brief for whoever
builds it. The owner may overrule any ruling below; each says what it was
chosen over.

## What is there today (read off the code, 2026-11-11)

**The wheel is live only.** A pitch-bend message from a keyboard reaches
the built-in DX7 (`Cue::Bend`, `dx7::synth::set_bend`), the Analog
(`Event::Bend`) and the sampler, each over its own range, each gliding. A
MIDI clip holds notes (`ArrNote`) and pedal movements (`ArrPedal`) and
nothing else, so a line recorded with the wheel plays back without it,
and an export of it has none either. A `.mid` brought in loses its wheel
at the door; one written out has none to write.

**The pedal is the precedent, end to end.** `ArrPedal` is a list of its
own on the clip, kept in source seconds, sorted. It is recorded with the
notes, restated at the start of every pass of a loop, lifted where the
clip ends (`clip_pedal_in_song_time`), joined across a lane's overlapping
clips (`lane_pedal_in_song_time`, the engine's `Renderer::clip_pedal_level`),
carried through split, trim, glue, duplicate and stretch, read from and
written to `.mid`, and played the same live and exported. Every place the
pedal goes is a place the wheel has to go, or to be ruled out of by name.

## Rulings

### 1. A MIDI clip holds the wheel as a list of its own

`ArrClip.bend: Vec<ArrBend>`, `ArrBend { at_s: f64, value: i16 }`, the
value the wheel's own fourteen bits less its centre: -8192 to 8191, 0 at
rest. Source seconds, sorted, exactly as the pedal's list. It is what the
keyboard sent: the range it means is the instrument's (two semitones on
the three built-ins), not the clip's.

Saved under the clip's key `bend`, and **absent when the list is empty**,
so a session with no wheel in it is written byte for byte as it is today.
Say in the report what a build without this change does with a session
that has the key (kept in `extra`, dropped, or refused), by reading the
clip's reader, and pin whichever it is.

*Chosen over* baking the bend into the notes (there is nothing to bake it
into: a wheel moves under a held note), and over a general controller
lane (mod wheel, aftertouch and the rest are not asked for; one list with
one meaning is what the pedal did and it held up).

### 2. It is recorded with the notes

An arrangement record keeps every wheel message the lane's instrument was
sent, on the clock and with the latency allowance the pedal's are kept
with. A wheel off centre when the record starts is stated at the clip's
first instant; a wheel left off centre when it stops is left as the
player left it (the clip's end recentres, ruling 3). Nothing is thinned:
a seven-bit keyboard's sweep is a few hundred small events.

The take's own `.mid` (the capture side, `tangent-record`) gets the wheel
too if its writer takes it in one place; if it is more than that, leave
it and say so.

### 3. It is played as the pedal is, live and exported alike

- The clip's wheel reaches the lane's instrument down the road the live
  wheel takes, at the frame it falls on, and an export renders what
  playing it renders (the test is the pedal's: the two renders are the
  same samples).
- **Every pass of a loop states the wheel it begins at**: the last value
  at or before that point of the source, centre if there is none. A clip
  trimmed at its start does the same at its first instant.
- **The clip's end recentres**: at `start_s + len_s` the wheel goes to 0,
  as the pedal lifts there.
- **Where clips overlap on one lane, the one that started last speaks**
  (ties by the clip's id), for as long as it lasts; when it ends, the
  clip under it speaks again from where its own wheel stands. A pedal
  joins by the highest level and a wheel has no highest, so this is the
  one place the two differ.
- **The live wheel and the clip's wheel add**, clamped to the wheel's
  range. Each is an offset from centre, and one at rest leaves the other
  exactly as it was: a clip with no wheel, or a wheel untouched, renders
  the bits it renders today.
- Stop, a locate and a clip switched off mid-bend leave no wheel standing:
  whatever silences the clip's notes there recentres its wheel.
- A hosted instrument is sent the same wheel as a pitch-bend message on
  the road its notes and pedal go. A drum kit has no use for it and is
  sent none.

### 4. Edits carry it as they carry the pedal

Split, trim, slip, glue, duplicate, loop, stretch and tempo-follow treat
the wheel's list as they treat the pedal's: find every place `pedal` is
carried through a clip edit and carry `bend` beside it, or say by name
why that edit should not. Quantize and transpose do not move it (as they
do not move the pedal; if quantize DOES move the pedal, follow it and say
so). Copying notes between clips in the editor does not take the wheel.

### 5. One way to take it off, and nothing drawn

The MIDI editor does not draw the wheel in this build. So that a wheel
recorded by accident is not a wheel for ever: the clip's own menu (the
one a right-click on a clip opens in the arrangement) gains **Clear Pitch
Bend**, there only on a MIDI clip that holds one, one undo moment. If the
menu has a budget test, it passes it; if a clip has no such menu, put the
row where the clip's other one-shot edits are and say where.

### 6. `.mid` in and out

A `.mid` read into a clip keeps its pitch-bend messages (status `0xE0`)
in the clip's list, by the rule its pedal is kept by (which tracks, which
channels). A clip or an arrangement written to `.mid` writes them. Read
what was written and the list comes back equal.

### 7. NOT in this build

Drawing or editing the curve; a bend range kept on the clip; per-note
bend; any other controller. Fixed-frequency DX7 operators still bend with
the rest (an emulation question for the owner).

## The brief

### Build

Rulings 1 to 6, in that order, each compiling and tested before the next:
the model and its serialisation; the record; the play and the export; the
edits; the menu row; `.mid`. Then the docs made true (`docs/ARRANGEMENT.md`
or whichever doc describes what a MIDI clip holds, `docs/WORKSPACE-STATE.md`
where it says clips carry no bend) and one changelog entry under
Unreleased in the house voice.

### What it has to prove

Tests beside the pedal's own, by these names, each with a revert check
you actually ran, recorded in the test's note:

- `a_session_with_no_wheel_in_it_is_written_as_it_always_was` (bytes)
- `a_clips_wheel_survives_a_save_and_a_load`
- `a_wheel_played_while_recording_is_in_the_clip` (with one off centre at
  the start)
- `a_clips_wheel_is_heard_played_as_it_is_exported` (the same samples; on
  the DX7 at least, and the pitch really moves: measure it)
- `a_clip_with_no_wheel_renders_the_bits_it_rendered` (every render
  golden unchanged, and said so)
- `every_pass_of_a_loop_states_the_wheel_it_begins_at`
- `a_clips_end_recentres_the_wheel`
- `where_clips_overlap_the_one_that_started_last_speaks`
- `the_live_wheel_and_the_clips_wheel_add`
- `stop_and_locate_leave_no_wheel_standing`
- `a_split_a_trim_and_a_glue_carry_the_wheel` (and one each for the other
  edits ruling 4 names, grouped as the pedal's tests group them)
- `clear_pitch_bend_is_one_moment_and_is_offered_only_where_there_is_one`
- `a_mid_file_keeps_its_wheel_in_and_out`
- `a_hosted_instrument_is_sent_the_clips_wheel` (as far as the pedal's
  own test for hosted instruments goes; if there is none, pin the message
  at the last place it can be seen)

### Rules

- **Follow the pedal.** Before each ruling, find how the pedal does it and
  do the wheel the same way in the same places, so that whoever knows one
  knows the other. Where the wheel has to differ, the note says so; where
  you find it has to differ and the note does not say, stop and report
  it in the final report, having built the nearest right thing.
- **Re-locate by symbol.** `app.rs` is 92,000 lines and `instrument.rs`
  67,000.
- **Bit-identical at rest** is the law of this work: no clip without a
  wheel, and no existing session, may render a different sample or be
  written a different byte.
- **Nothing on the audio thread allocates or locks** that does not today:
  the wheel's schedule is prepared where the pedal's is.
- **One gesture, one moment**, the test census (`census(<crate>): <removed>
  -> <replacement>` for any test removed), the scan tests (`ban_scan`,
  `copy_scan`, the firewall), no em dashes anywhere, comments that say
  why.
- **The lint lines are the gate's**: `cargo clippy -p tangent --all-targets
  -- -A clippy::all -D warnings`, and the same for `tangent-ui` and
  `tangent-record` if you touch it.

### Done means

1. `cargo test -p tangent-ui --lib`, `cargo test -p tangent --bin tangent`
   and, if touched, `cargo test -p tangent-record` pass whole.
2. The clippy lines are clean.
3. Commits on the branch, each message starting `clip-bend:`. Not pushed,
   not merged.
4. A report: what was built and where; every place the pedal goes and
   what the wheel does there (a table); the test result lines; each
   revert check and what it showed; the measured pitch movement; every
   departure from a ruling and why; anything in the rulings you think is
   wrong; what a person should try by hand first.

## As built (2026-11-11)

Rulings 1 to 6 are built as written, but for these, each chosen by the
builder where the ruling and the code did not meet:

1. **A movement on a loop's very first instant plays at the start of every
   pass.** The pedal's own rule dropped it on every pass after the first (it
   carried the value from the end of the pass before and skipped whatever
   fell exactly on the pass's start), so a take begun with the wheel off
   centre would have opened bent on its first pass only. The pedal was left
   as it was that day; since 2026-12-21 it keeps the wheel's rule, so a loop
   recorded with the damper already down is damped at every pass, played,
   exported, glued and written to `.mid`
   (`clip_pedal_in_song_time`, `on_the_seam`). A session that holds such a
   loop sounds different for it.
2. **A clip that holds no wheel speaks centre** where it started last over
   a bent clip: "from where its own wheel stands", read to the letter.
3. **The live wheel's ledger is kept in the MIDI drain**, where the
   pedal's is, from every message a lane's route admits (since 2026-12-21;
   it was kept in the decide walk, and only while the lane listened, so a
   wheel moved under a track that was not listening was not known until its
   next message). The live part counts only while the lane listens: a track
   disarmed under a held wheel is told centre there, and one armed under it
   is told where it stands. `units/wheel.rs` is the rule the three built-in
   instruments share: glided while they sound, taken at once after a
   silence, and moved by nothing but being told, all notes off included.
4. **A clip's movements go out on the channel the live wheel last came
   on**, 0 if it never did, where the pedal always uses channel 0: an
   instrument that keeps a wheel per channel hears one wheel.
5. **Clear Pitch Bend acts on the selected clips**, as every row of that
   menu does, and is offered when any MIDI clip among them holds a wheel.
6. **The take's own `.mid` restates a wheel that was off centre at its
   start and does not recentre it at the stop** (ruling 2: left as the
   player left it).
7. **A build without this change keeps the list as a key it does not
   know** (in the clip's `extra`), plays none of it and writes it back; its
   glue drops it, and its stretch and tempo change leave its times
   unscaled.
