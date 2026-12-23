# A MIDI controller on any control

Written 2026-12-22. The behaviour, decided, and the shape of the code that
carries it. The owner asked: "we need to be able to assign midi CC to UI
elements including plugins and the recorder band/mixer/arrange". It was a
blind spot, pointed out by somebody who plays with a controller. He may
overrule any decision below, so the code keeps each in one place.

## What a person does

1. Turns on **Assign MIDI**, a row in the main menu, with a key once one is
   free on the help card. Every control that can be assigned is lit, in every
   window. The rest is dimmed a little.
2. Clicks a control. It is picked and does nothing else. Then turns a knob or
   presses a button on the controller. Done: the control wears "CC 21". They
   can pick the next one, or leave with Escape. The other order works too:
   turn first, then click.
3. Picking an assigned control shows what it has, with **Remove**.
4. **MIDI assignments...** in the same menu opens a list: control, device,
   controller, how it behaves, Remove. It is the only place for controls that
   are not on screen.

## Decisions

- **What an assignment holds**: the device by its port name (kept when it is
  unplugged), the channel, the kind and number (a controller, a note, the
  pitch wheel), the target, a behaviour, and a range (from, to; a `from`
  above `to` turns it round).
- **Where it is kept**: things every song has (transport, tempo, master, band
  knobs, metronome) in the app's settings. Tracks, buses, sends and plugins in
  the project. The person is not asked: the target decides.
- **It follows the track and the plugin**, not the position. With another
  plugin in the bay the assignment waits, says so in the list, and works again
  when the first one returns.
- **It moves one control.** Never the selected tracks, and never affected by
  Alt or Shift.
- **Pickup**: an absolute knob takes hold when it reaches or passes the
  control's value. Until then the control shows where the knob is. "Jump" is a
  choice in the list. Endless encoders (three common ways of sending) move by
  steps and need no pickup; the first turns while assigning tell which kind.
- **Buttons**: a press (from under 64 to 64 or over) toggles a switch or does
  the action. "Follow the button" is a choice in the list, for buttons that
  latch by themselves. A note counts as a button.
- **An assigned controller does only that**: it no longer reaches instruments
  and is not recorded. The sustain, soft and sostenuto pedals (64, 67, 66)
  cannot be assigned, nor controllers 98 to 101 and 120 to 127.
- **A drawn curve**: as with the mouse. The curve wins, and an armed row
  writes what the controller does.
- **One movement is one undo step**: it is over when it has rested for 600 ms.
- **Never assignable**: the take button (the owner's rule: "nothing but the
  click button"), Remove, Clear, Delete, and anything that opens a file or a
  question. Record on the transport can be.
- **While a question is on screen** only knobs work, no actions. While a hand
  holds a control, the hand wins.
- **For everyone**, not only supporters.
- **Minimised**: macOS gives a minimised window no frames, so knobs rest
  there. That is a known limit.

## Names

The saved format, append-only and as strict as `desk_id`: a name is accepted
only if writing it again gives the same text. `tangent-ui/src/control_name.rs`,
`enum ControlName` with `Display` and `FromStr`:

    do:play  do:stop  do:pause  do:record  do:tap  do:metronome
    do:marker-next  do:marker-prev  do:transpose-up  do:transpose-down  do:snap
    band:tempo  band:master  band:pitch
    band:fx:<reverb|delay|chorus|phaser|highpass|lowpass|gain|limiter>
    met:level
    <node>:<gain|pan|send|mute|solo|arm|phase|mono|theory|folder>
    <node>:send:<node>
    <node>:route:<node>
    <seatbay>:p:<param id>
    <seatbay>:bypass
    <seatbay>:preset-next
    <seatbay>:preset-prev
    <track>:keys:<sound>:<knob>
    <track>:pad:<n>:<gain|pan|tune>

`<node>` and `<seatbay>` are `desk_id`'s (`t7`, `drums`, `click`, `fx`,
`master`; `t7-c0-b1`), and `<track>` is a node that is a track, because only
a track has Keys or pads.

- `band:master` and `master:gain` are one control, and so are `met:level` and
  `click:gain`: the click strip's fader is how loud the metronome is. The
  desk's text is read and turned into the other. Those two are the only texts
  that come back different.
- `do:metronome` and `do:snap` are switches as well as actions: a button that
  latches can be followed by them.
- The grammar does not say which strip has which control. `click:pan` is a
  name, and a strip without that control answers that it is not there.
- A sound, a knob or a pad past the last one is refused, since each is an
  index into a table.

Beside a `<seatbay>` name the record keeps the path of the unit it was made
for, the **tenant**.

## An assignment on disk

One JSON object each, in a list:

    { "device": "USB Knobs", "channel": 0, "source": "cc:21",
      "target": "t7-c0-b1:p:2", "tenant": "@tangent-amp",
      "way": "pickup", "from": 0.0, "to": 1.0 }

- `channel` is the channel on the wire, 0 to 15, as a track's MIDI input is
  saved. A person is shown 1 to 16.
- `source`: `cc:<n>`, `cc14:<n>` (a pair, `n` from 0 to 31 with `n + 32` for
  the fine half), `note:<n>`, `bend`.
- `way`: `pickup`, `jump`, `relative:<twos|sign|offset>`, `press`, `follow`.
  The three encoders are the three ways of saying "one step back": 127, 65
  and 63.
- `tenant` is there only when the target is in a bay. A missing `from` and
  `to` are the whole travel.

**Everything unknown in a file is kept and written back.** A key nobody knows
stays on its assignment. An entry this build cannot read (a target, a source
or a behaviour from a later build) is kept whole, in its place, and stands
idle.

## The shape of the code

| File in `tangent-ui/src` | What it is |
|---|---|
| `control_name.rs` | The names and the assignment, with their texts. |
| `control_map.rs` | The two lists, the app's and the project's, and the shared table of what is assigned. |
| `control_brain.rs` | What a frame's messages mean: pickup, encoders, pairs, presses. Pure. |
| `control_doors.rs` | Reading, setting, pressing and naming one control. |
| `app_controls.rs` | Where a frame's messages arrive and where a movement ends. |

**The road.** The port's callback asks the shared table whether a message is
assigned: if so it wakes the window. The instruments and the take are not
given it. The host hands the frame's messages to `TangentApp::hear_control`
and then calls `TangentApp::move_controls`, which asks the brain what they
mean and goes through the doors. The settings stay the one truth: nothing goes
from a controller straight to the engine.

**The shared table** is atomics only, because the callback and the audio
thread both read it. A device is its slot there, which is good for one session
and never written down.

**A note that is let go always passes.** A pad can be held down at the moment
it is assigned. Withholding its release would leave the instrument sounding
for ever, and a release of a note that is not down does nothing.

**Four functions per target**, in `control_doors.rs`:

    fn control_read(&self, c: &ControlName) -> Option<f32>     // 0..1, None: not there now
    fn control_set(&mut self, c: &ControlName, v: f32) -> bool // absolute, one control, no undo moment
    fn control_press(&mut self, c: &ControlName) -> bool       // a toggle or an action
    fn control_words(&self, c: &ControlName) -> String         // "Bass, volume"

- The desk: `apply_mixer_hit_one`, with Alt and Shift taken out of it. A set
  of a switch is absolute.
- The band: `apply_recorder_hit(hit.with_value(v))`, after `band_refuses`.
- Units: `set_bay_param`, after `face_param_automated`. An open window
  follows.
- Keys: by the sound in the name, which need not be the one the track plays.
  An open window follows.
- Presets: one step along the unit's list.
- A frozen track refuses in silence.
- `control_set` never saves at once and never commits. The caller owns the
  moment.

## Plugins from others

| File | What it is |
|---|---|
| `tangent-host/src/params.rs` | `Knobs`: a VST3 plugin's parameters set, read and picked, and the table that carries a value to its processor. |
| `tangent-host/src/lv2.rs` | The same table, at the head of an LV2 instance's block. |
| `tangent-host/src/fake.rs` | A plugin of plain Rust, both halves, for tests. In no shipped build. |
| `tangent/src/hosted_params.rs` | From a bay to its plugin, for the engine. |
| `tangent/src/hosted_watch.rs` | Once a frame, between the app and the plugins. |
| `tangent-ui/src/app_hosted.rs` | What the app reads, sets and picks. |

**A plugin is two halves**, and a set moves both or neither. The processor is
given a point at the head of its next block, by the road its own window uses,
the same for an effect and an instrument. The controller is told with
`setParamNormalized` on the main thread, so the plugin's window follows. The
request is the one a built-in's knob makes, `RecorderRequest::SetInsertParam`.

- **What is asked is what is read back**, until something else moves the
  knob. A plugin that rounds is not another hand, which would make the
  controller let go.
- **A plugin that answers with another value has the last word**, and that
  value is the one that plays.
- **A stepped parameter** goes to its step by the format's own rule, and a
  sweep inside one step sends nothing.
- **A parked track is woken for it.** What a plugin saves is what its
  processor has. A plugin that is bypassed is not run, so there the turn
  waits: it is heard when the plugin comes back, and a project saved before
  that does not have it. The plugin's own window has the same limit.
- **A curve** holds an effect's parameter, and the controller does nothing. On
  a hosted instrument a drawn curve does not play today, so it holds nothing.

**The limit.** The table to the processor cannot grow, because the audio
thread reads it. A plugin's own window has 64 places in the life of one
instance, one per different parameter, as before. A controller has 32 more
that the window cannot take, because one preset chosen in a window can use up
all of its own. When both are gone the next parameter is refused in both
halves, its reading says `Full`, and `hosted_param_read` answers `None`, as
for a control that is not there. The ones that have a place go on working.
Loading the plugin again empties the table. LV2 has a place for every control.

**Picking one by touching it.** While a person is assigning, the parameter
whose knob they took last in the plugin's window is the one to pick:
`TangentApp::take_touched_param`. A touch is the plugin's own word that a hand
has a knob (`beginEdit`), or a value from a plugin that never says that. What
it answers to a controller is none, nor is a preset, which is more than eight
different parameters between two looks.

**The host says where they stand** once a frame, before the messages are
heard, and only for the parameters that are assigned or just touched. So a
knob moved in the plugin's window while Tangent drew nothing is where it is,
and the controller waits to reach it.

**LV2** has one writer, the host, which keeps the record. A set goes into the
record, to the sound and to the window. The plugin's own window goes by the
same road, so the later of the two is what plays, and an instrument hears its
window as an effect does.

## What the rest has to do

- **Ports.** The devices that hold assignments are opened too, without closing
  the keyboard the chord display uses.
- **Every press counts, and only the last value of a knob.** A press and its
  release inside one frame are still a press.
- **A movement that is not over** holds back the frame's own commit
  (`commit_view_change`) and the save that a new tempo makes.
- **Keeping.** A project that has no list replaces the last project's with
  none. A bay that moves takes its assignments along.
- **Plugins from others**: the doors of a parameter in a bay go to
  `app_hosted.rs` when `is_hosted_bay` says so, and the picking asks
  `take_touched_param` each frame.
- **Smoothing.** Master, pan and send step once a block today, and a
  controller has 128 positions. They need a slew that lands exactly on the
  target. So do the EQ's coefficients.

## Tests

- A controller on a selected track's fader moves that track only.
- A sweep of 128 values is one undo step, tempo included.
- 127, 0, 127, 0 on a mute that follows the button ends where the last value
  says.
- An assignment follows its track through a reorder and its plugin through a
  move, and goes quiet when another plugin takes the bay.
- A device no track names is opened, and removing its last assignment closes
  it again without closing the keyboard.
- A project with no list, opened after one with a list, has none.
- A controller that is not assigned does not ask for a frame.
- `ControlName` reads back every form it writes and refuses everything else.
- Every control of every panel is decided on, with no catch-all arm, so a new
  one does not compile until somebody says whether it can be assigned.
