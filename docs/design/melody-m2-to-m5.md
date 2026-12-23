# Melody, the rest of it: render, model, window, host

Written 2026-12-21. M1 (`melody-m1-hears.md`) is built. This is the contract
for M2 to M5. The handoff's `DESIGN-INPUTS.md` was deleted on 2026-12-10, so
what it ruled is restated here from what survives: the crate's own contracts
(`tangent-melody/src/{model,plan,scale}.rs`, `render/`), the M1 page and the
owner's rulings of 2026-10-25. Where this page fills a gap it says "decided
here", and the owner may overrule it.

## The owner's rulings (2026-10-25), which nothing below may contradict

- A Melody unit sits on a track like any built-in insert. Every track that
  carries one appears together in ONE Melody window.
- Edits are remembered per session. There is NO listening pass: the unit
  reads its track's clips.
- A clip appears as good as instantly after it is recorded.
- The melody is plotted against a grid, and the grid is the one the other
  views use.
- The Melody window is an OS window of its own, not bound to the main one.
- Notes can be sliced, lengthened and shortened. `g` toggles the snap.
- Three macros by percentage, reversible and bound to the unit: pitch
  centering, pitch correction, rhythm quantize. They act on the whole track
  or on the selected notes (a per-note override).
- Tracks are overlaid, with a toggle to stacked lanes.
- Targets are chromatic; a key and scale is optional and suggested.
- Correction flattens drift and keeps vibrato, with a per-track option to
  flatten the vibrato too.
- An original design. No commercial pitch editor is studied, imitated or
  named, and no GPL, LGPL, AGPL or MPL source is read.

## The laws (R1 to R10), each a named test

- **R1, identity is the same pointer.** No edits and neutral macros play the
  decoded `Arc` itself: `render` answers `None`, the host allocates nothing.
- **R2, outside every region the bits are the source's**, on every channel.
- **R3, reversible.** Any macro back at zero and any note back at its
  snapshot give R1 again, from any order of edits.
- **R4, no step at a region's edge**: no sample-to-sample jump larger than
  the source's own neighbourhood has, at any edge, for any delta.
- **R5, the vowel keeps its formants.** Shifting the synthetic singer by up
  to 4 semitones moves the measured envelope's F1 and F2 by less than 6 %,
  and by up to 7 semitones less than 10 %.
- **R6, the shift is the shift.** Re-analysing a render gives the planned
  pitch: median error under 5 cents and the 95th percentile under 20 on
  voiced hops in each note's core, for shifts to 7 semitones both ways.
- **R7, deterministic**: the same bits from any worker count and any run.
- **R8, centering and correction commute**, and correction at 100 % with
  vibrato kept leaves the vibrato's extent within 10 % of what was sung.
- **R9, the epochs**: jitter no more than twice the f0 track's, on chest,
  falsetto and creaky voices; an inverted copy gives the same marks to 0.1 ms.
- **R10, heard is exported.** The live render and the export's are one plan:
  at another rate the plan and the analysis are rescaled, never remade.

## M2, the render (lane melody-render: `src/render/**` only)

Both backends behind `render::render`, the vocoder the default, laws R1, R2,
R4, R5, R6, R7, R9 in `tests/m2_renders.rs`, each for BOTH backends at 44.1,
48 and 96 kHz where the law is about sound. Stereo keeps its image: one set
of marks and one ratio per hop for every channel. Speed: three minutes at
48 kHz stereo with every note shifted renders in under 6 s in release on one
core (report the figure). `examples/bend.rs` renders a WAV-less `.f32` take
through a flat shift, or a snap to the nearest semitone, on either backend,
for listening pairs.

## M3, the model (lane melody-model: `src/{model,plan,scale}.rs`, `analysis.rs` for one method)

Every `todo!()` in the three files, as their MERGE-ME notes say, with laws
R3, R8 and the JSON fixed point in `tests/m3_edits.rs`. Two additions,
decided here for R10:

- `Analysis::at_rate(&self, rate: u32, frames: u64) -> Analysis`: the same
  curves (hops are seconds) with every frame rescaled; `self` when it fits.
- `Plan::at_rate(&self, from: u32, to: u32) -> Plan`, the same for a plan.

And one for the drag in the window: `ClipEdits::move_notes(&mut self, notes:
&[usize], delta: i64) -> bool`, the start and end targets of the listed notes
together, neighbours absorbing, never crossing.

The math, per note `n` and voiced hop `t`: `Delta_n(t) = m_n + p (T_n - (c_n
+ m_n)) - q g_n(t) D_n(t)`, where `m` is the manual shift, `c` the centre,
`T` the target of `c + m`, `p` centering, `q` correction, `D` the drift
(plus the vibrato when the track flattens it), and `g` a gate: zero over the
attack and release, a raised cosine to one over 30 ms. Unvoiced hops take
zero. Between two notes sung without a gap, the deltas of the two cores meet
in a raised-cosine blend across the voiced transition. The rhythm macro
moves each note's anchor point `o` to `o + r (G(o) - o)` in HEARD time.
A plan's time anchors keep the first 40 ms of a moved note at its own speed,
hold the per-segment factor to 0.5 to 2, and pin untouched neighbours.

**As built (2026-12-21), where the words above left a choice:**

- **The rows never ask for what a plan may not render.** The 0.5 to 2 limit
  binds the edit gestures too, so a drag stops where the sound stops: a rest
  gives half to twice its length, a note its part past the opening, and only
  then does the neighbour's facing edge give. Two notes sung without a gap
  share one edge. With no macro on, every start and end lands on its target
  to the frame.
- **The opening that is never stretched** is the consonant and the first
  40 ms of the vowel (at most half the vowel).
- **Who yields**, when a macro sends two edges to one place: an onset that was
  not asked to move and both ends of a row marked "not a note" stay; then the
  moved onsets, in time order; then the ends; then the file's own two ends. An
  untouched note's END gives way only to a neighbour's onset that the rest
  between them cannot let through, as it does to the hand.
- **The anchor list opens and closes on an anchor that has not moved**, so
  "the identity outside" and `warp`'s carried tail are the same thing. The
  exception is a first or last note that needs more than its lead-in or tail
  can give: then the file's first frame, or its last hop, moves too.
- **The drift is measured on the note without its attack and release**, and
  without hops over 600 cents from its centre (the tracker's slips), from the
  row's own centre.
- **Flattened vibrato** is the curve itself pulled to the centre, not the
  fitted sinusoid taken away, so a vibrato that fades in is not given one
  before it starts.
- **Voiced hops outside every note** follow the note they touch, fading to
  nothing 100 ms from it when they go on longer than that.
- **A baked clip** takes no macro, the notes' own percentages included.
- **Cost**: 100 notes over 3 minutes compose in 0.04 to 0.15 ms, except that
  a correction with the vibrato kept fits each note it acts on (a millisecond
  or more a note). `compose_with` keeps those fits in a `Drifts`, one per
  clip: 0.11 ms with everything on. The first call after an analysis still
  pays, so make it on the crew.

## M4 and M5, the window and the host

Decided after M2 and M3 are in, on the seams below.

**The unit.** `@tangent-melody`: an effect in the picker like the others.
On the audio thread it is a wire with no delay. Opening it opens the Melody
window rather than a plugin face. Bypassed, or removed, its track plays as
recorded; the edits stay in the document and act again when it is back.

**The document.** `ArrClip.extra["melody"]` and `Arrangement.extra["melody"]`
exactly as `model.rs` writes them. One gesture is one undo moment. A split,
a duplicate and a paste carry the clip's entry; glue and freeze render it in
and mark the result `baked`.

**The host.** The render is a stage in front of the warp:

    decode -> melody pitch render -> melody time render (the plan's time
    anchors composed with the clip's own map) -> stretch

in both roads that resolve a clip's audio (`clip_audio` for the live path
and the pictures, `stretched_clip_audio` for export, glue, freeze and
normalize), so nothing can be heard that is not exported. The analysis and
the render run on the crew, never on the UI thread, keyed by the file, its
content, the range and `ALGO` (analysis) and by `Plan::pitch_sig` on top
(render). While a render is owed the clip plays what it played last, and the
window draws the plan at once. Rapid changes render only what the hand
stopped on (`stretch_step`'s rule).

**The time stage as built (2026-12-22)**, `render::time`. The first build put
a voice's moves through the warp, which cuts a take at every anchor, stretches
each piece alone and butts them together. That is right for a hit. In a voice
two or three anchors a note stand in the middle of a vowel. Five real takes
at TIME 100 %, six minutes with 1,085 anchors, had 570 clicks in them that the
takes had not: 264 on an anchor, 301 at 8 to 10 ms after one, where the stretch
of the next piece begins with silence, and 5 elsewhere. The dial at 25 % had
471. This stage has 2 and 1, and all three are sharp sounds of the singers' own,
played once, at their own level and far from any crossing: the ear for clicks
tells them otherwise when they are read between two samples.

- **Nothing is cut at an anchor.** The render plays the take, sample for
  sample, and where it has to gain or lose time it crosses over, within a
  period, to the same waveform a whole number of periods away. What runs at its
  own speed (a note nobody moved, a consonant, the first 40 ms of a vowel) is a
  copy to the bit, and a move's two ends are the take's own samples on the way
  into the copies beside it.
- **Where the time goes**: into the vowels, three times as freely into a
  silence, a third as freely into a breath or a consonant.
- **What is left over**, half a period at most, goes into a silence where there
  is one, and a move that ends with a note takes up to 30 ms of the rest behind
  it for that: the note ends a few ms early or late, and the next begins where
  it did. Between notes sung without a gap it goes where it is heard least: more
  crossings by whole periods, or the take read a little off its speed. Each
  5 ms of it takes what it can hide: a held note as little as there can be, a
  glide, noise and the last of a dying note more, an attack nothing. The bounds
  are a semitone for a loud voice and a fifth of the speed for anything that
  sounds, half in the quiet; a move too short to keep the first keeps the
  second. A loud voice is not crossed between places less than 0.6 alike while
  the rest can be hidden otherwise.
- **Nothing outside the take is read.** One that was cut off in the middle of a
  note stops as sharply as any click.
- **Every channel is read at the same places**, so the image stands still.
- **An attack is heard once**, inside a note, at its beginning and in a rest. A
  crossing repeats or leaves out what it jumps over, so it waits for a place
  where that holds no burst and nothing that sets in: a millisecond with 12 dB
  more energy than any of the 12 before it. Where a move ends on the beginning
  of a note that the voice does not run on into, nothing behind that end is
  read. The first build read past it and went back, and 23 of 699 attacks in
  sixteen real takes at TIME 100 % were heard twice, 5 to 25 ms apart, where now
  4 are, each a rise of 12 to 15 dB. The same takes had 77 loud crossings between
  places that are not alike and 1.9 seconds read more than a semitone off, in 18
  minutes, and have 7 and 0.8.
- **What it costs**, three minutes and 300 notes in stereo, in millions of
  instructions for the whole chain: a turn of the dial 1,100 to 2,000 where the
  warp took 24,000 to 64,000, one note moved under the dial 180 to 280 where it
  took the same again. Drawing the result is 100 either way. Since then the
  paths, which are nearly all of a turn, look for attacks and try more than one
  way through a short move, and cost 15 % more: 1,620 where they were 1,410.
- **The laws**, `tests/m4_time.rs`, each at 44.1, 48 and 96 kHz: T1 no click
  the take does not have, at any stop of the dial and with the vowels at half to
  twice their length, no level more than 1.5 dB off, every attack behind a rest
  or in one heard once, and no loud voice crossed between places less than 0.6
  alike; T2 the pitch within 5
  cents at the median; T3 F1 and F2 within 3 %; T4 every onset within 2 ms of
  the plan; T5 a note nobody moved keeps its bits; T6 the same bits from any
  order; T7 the stereo image. The clicks are heard by `clicks`, which knows a
  glottis from a splice and is asked only for what the take does not have in
  the same place.

**A new render takes over, it is not cut to.** A turn of a dial while the song
plays puts another render of the clip under the playhead. The engine changed
lists at a block's edge, which was a step in the middle of whatever was being
sung, once a turn. It now plays the old render 22 ms longer (a lane may be that
far ahead of the song) and crosses into the new one over 10 (`Takeover`). Lists
that arrive during a takeover do not queue behind it: the newest one takes the
place of any that waits, so the last render of several is heard within two
takeovers of being sent.

**The host as built (2026-12-21)**, where the words above left a choice. All
of it is `tangent/src/melody_host.rs`; the desktop asks it per clip.

- **One chain, not two that agree.** `stretched_clip_audio` takes the clip's
  edit (`Sung`, `None` without one) and runs pitch, warp and stretch. The live
  desk's render IS that function, run on a thread, so a file cannot differ
  from what was heard. `clip_audio` still answers for the clip without its
  Melody: that is what a bypass plays that instant and what an edited clip
  plays until its first render lands.
- **A crew of its own**, two or three threads. The decoders' crew raises the
  "Loading audio" cover while it works and takes its jobs in line, and a note
  let go must do neither. One thread never listens, and a render the hand is
  waiting for goes to the head of the line.
- **By region, in time too.** What `render::time` works out for a move, its
  `Path`, is a few numbers, so all of them are kept, under the same key as the
  patches with `Move::key` for the region. A turn of the dial is the paths that
  changed, on up to four threads, and the copying of the rest.
- **By region.** `render::region`'s patches are kept under the content hash of
  the samples they were made of, that of the samples the notes were heard in,
  both rates, the range and `region_key`, in 256 MB at most, the one longest
  unused going first. A render copies the decode, lays the patches it has and
  makes the ones it lacks on up to four threads. The desk's store holds the
  desk's own decodes and nothing else: an export at another rate, or of a file
  written over since the desk read it, keeps its regions with its `Songbook`,
  and they go with it.
- **Keys.** A moved voice adds `|melody:...` to the end of the warp's and the
  stretch's keys, and the pitch stage alone is `(file, -1, that)`. A plan with
  no pitch in it adds nothing there: its clip's warp names the voice's own time
  stage as its fit, with `ALGO`, the content, the range and the rate of the
  listening behind the word, since the crossings are read off the melody; a
  plan with no move in time leaves the clip's
  own map alone; a plan with neither is no `Sung` at all, and the clip plays
  the decoded `Arc`.
- **A clip whose notes moved in time never meets the warp**: its map, the
  clip's own quantize composed in, goes to the voice's own time stage (below).
  A clip whose notes moved in pitch alone keeps its own quantize and the warp
  that renders it.
- **Listening** is once per content, rate and range. The answer is kept in
  the project's `state/melody-<hash>-<rate>-<range>-<algo>-<attacks>.bin`,
  about 250 KB for three minutes, checked by a sum and dropped when the file it
  is about is gone or holds other sound. Notes are split at the attacks
  `transient` finds with its dial in the middle, never where the quantize
  window left it; which attacks those were is the last part of the name, since
  the detector is no part of what `ALGO` counts.
- **A listening nobody waits for is called off.** `Asking` is what waits, and
  dropping it is what calls the work off: a device that reopened, a clip that
  was deleted, a range that changed, a project that was left. One still in line
  leaves it with its decode; one that has begun stops within a second of audio.
  An answer for a decode that is not the one asked for is not taken in.
- **The same sound decoded again** (a device that reopened at the same rate) is
  known at sight by its rate, its length and a few hundred samples (`Print`):
  enough to go on playing the last render and to keep the notes on the page
  while the crew hashes all of it, and never enough to render from. Once it is
  sure, the last render is the render.
- **Nothing kept by clip id outlives its document** (`MelodyHost::forget`): ids
  start at 1 in every one.
- **A song that moves takes what was kept along** (`MelodyHost::settle_home`):
  its first save moves the folder and a Save As goes on in the copy, so every
  file has another path and the same sound. The last renders go on playing and
  are the renders again once the crew has read the files in the new place.
- **A hand still moving** is one with a button down in any window and an edit
  under 40 ms old. A key, an undo and a release render at once.
- **An export at another rate** uses the desk's analysis and `at_rate`. A clip
  not listened to yet is listened to there and then. A realtime export, which
  records what plays, waits to be asked again while a render is owed. A
  listening the crew has begun is waited for and not made twice, and a
  normalize that has anything to wait for goes behind the cover.
- **A frozen lane** plays its file, so its clips are owed to nobody and an
  export leaves them out. They are still listened to and rendered, as their
  warps and stretches are: a thaw is heard at once, and a normalize measures
  the clip as it will play then.
- **Gluing** marks the new clip `baked` with no rows: they come from the first
  look at the new file. A freeze touches no clip, so unfreezing needs nothing.
- **A copied track takes its macros along**: they are kept by track, so the
  clips alone would have played other notes.
- **What it does not do.** Two clips cut from one file and then edited apart
  each hold a whole file's render, as two quantizes do. A stretch dragged on a
  tuned clip is quiet until it lands, as on any clip. A clip dragged into the
  sampler is the file as recorded.

**The window.** A client of `detached.rs`, resizable, its size and place
remembered per machine; in fullscreen and reader mode it is a panel in the
canvas. Every track with a live Melody is in it: overlaid in the tracks' own
colours, or stacked by a toggle. Down the left a pitch column (keys, in-key
rows shaded); across the top the arrangement's own bar ruler; the playhead
runs through it. Per clip: the waveform faint behind, the detected pitch
curve, each note a bar at its centre with its target tick, and what the plan
will do drawn over what was sung. Along the bottom the three macros for the
selected track (or the selected notes), key and scale, vibrato, range, grid.

Gestures: click selects, drag moves a note's pitch (snapping to semitones or
the key; Alt free) or its time once the drag goes sideways first, edge drags
set length, double-click slices at the pointer, `j` joins, Delete marks "not
a note", arrows nudge, `g` toggles the snap, Space plays, undo and redo are
the desk's. Every one of them is on the help card.

*As built* (2026-12-21, `tangent-ui/src/melody_panel.rs` and
`app_melody.rs`; `docs/ARRANGEMENT.md` describes it). Decided on the way:

- **A window always, with no chip.** The MIDI editor has a place in the
  canvas to go back to and this never had one, so WIN would choose between
  one thing and nothing.
- **A drag is worked out from where it began, every time**, never from its
  own last step, so a note pushed against its neighbour gives back what it
  took when the hand goes back.
- **A group goes up by degrees of the key**, or by semitones without one,
  not by the cents of the note under the hand: each stays as far off its own
  degree as it was sung. A
  note put somewhere with Alt is held there against PITCH
  (`TARGET_LOCKED`); one put on a degree is let go again.
- **The front edge puts the vowel on the grid**, not the consonant, and the
  consonant goes with it at its own speed.
- **A dial turned to the track's own value takes a note's override off**, so
  the note follows the track again.
- **`set_edits` writes what it is given.** It dropped rows with nothing
  moved in them, and a cut that moves nothing was lost with them.
  `melody::kept` decides now, against the analysis.
- **An hour of notes** (about 5,800 of them) paints the few dozen in view
  and no others, which a test counts. Two things go by the whole clip: its
  entry is compared with the document once a frame (0.1 ms), and each move
  of a drag plans it again (2 ms). A hand held still plans nothing.

## A note held down (2026-12-22)

The owner's words: "we need a click and hold on every note to audition it".
Four parts, each with one job.

1. **The window says what is held** (`melody_panel::Panel::listen`), once a
   frame, as a level: `melody::Held` has the press's own number, the track,
   the clip, the note's place in the file, and the hand's edits where a drag
   has changed the pitch. It is asked anew every frame of everything it
   depends on (the button, the focus, the clip, the note, the unit, the
   transport), so no way of ending it has to be remembered. What has ended
   stays ended until the next press. The note is known by its place in the
   file: an undo under the hand that joins two notes ends the hold of either,
   and one that only renumbers them does not.
2. **The host makes the note** (`melody_host::hold`), on a thread of its own
   that is hired by the first hold. It composes the clip's plan with the
   hand's edits, takes the note's regions from the desk's own patches or
   renders them into them, and puts 0.3 s of the take on either side of the
   note through `desktop::stretched_clip_audio`, as a take of its own with an
   analysis, a plan and a quantize cut to it. What is held is therefore the
   song's note, to the bit where only its pitch was moved. A stage added to
   that chain needs no word here, unless it decides something by the whole of
   what it is handed: a second round one note has not the take's rests in it
   and is another material. So whether a quantize cuts or stretches, and by
   which algorithm it and the clip's stretch go, is decided on the whole take
   first (`Verdict`), and a clip in which the plan moves any note has its
   quantize rendered as the plan's moves, wherever in it the held note is, as
   the song does. The clip's gain is in it; its fades, which
   are the clip's and not a note's, are not. Until the first render of a
   press lands, and only once 60 ms have gone by, the take as recorded stands
   in for it.
3. **The round** (`tangent_melody::sustain`). The note is played once to near
   the end of its steady part, and then a stretch of that part goes round:
   a whole number of periods, its two ends chosen where the waveform repeats
   itself best and laid over each other for 40 ms with weights that keep the
   level of two signals as alike as those are, its slow swells evened out. It
   goes round at the pitch the note is tuned to: the host says how far the
   voice is from it hop by hop, and the round is read faster or slower by as
   much, a semitone at most, the speed coming in over the fade. Read as it was
   sung, a round out of one side of a vibrato was held up to half a semitone
   off: 10 of 87 notes of three takes by more than 25 cents, and now none by
   more than 3. (Choosing the place by its pitch as well was tried on the same
   notes and changed neither that nor how long the rounds are.) A breath,
   which has no period, goes on as grains of itself.
4. **The engine plays it where the clip would be** (`held_note`): one voice,
   added in `render_lane` ahead of the lane's rack, so it has the rack, the
   fader, the pan, the folder, the sends and the delay compensation without
   any of them being told. A lane whose rack the room has plays it there
   (`mix_monitor`). `Shared::held` names the press that stands; a note made
   for any other is handed back unplayed. A roll or a take ends it for good,
   and so does a host that has not said it again for two seconds. While it
   sounds, its lane and what that goes out through are heard whatever the
   mutes and solos say; a microphone is not, for it asks another table.

**What it does not do.** Fader and pan curves are read at the playhead, which
stands, and not at the note's place in the song. A frozen track plays a file
and its Melody is not to be edited, so its notes are not heard.
A clip whose stretch was set to the tonal one is held at its pitch and its
length, but not always at its level: that stretch carries its phases on from
where it began, and how loud a voice comes out of it hangs on all that went
before. Over 84 notes of three takes stretched by 1.2 the held note was within
half a decibel of the song's in four of five and 4.6 dB under it in the worst.
Left on automatic the same takes are stretched the rhythmic way, and there it
was within 0.15 dB in four of five and 0.7 dB under in the worst.
