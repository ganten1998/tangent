# A MIDI controller on any control

Written 2026-12-22. The behaviour, decided, and the shape of the code that
carries it. The owner asked: "we need to be able to assign midi CC to UI
elements including plugins and the recorder band/mixer/arrange". It was a
blind spot, pointed out by somebody who plays with a controller. He may
overrule any decision below, so the code keeps each in one place.

## What a person does

1. Turns on **Assign MIDI**: the row in the main menu, or Cmd+Shift+A (Ctrl
   elsewhere), which is on the help card. Every control that can be assigned
   is lit, in every window. The rest is dimmed a little. A small window says
   that the mode is on and what to do now.
2. Clicks a control. It is picked and does nothing else. Then turns a knob or
   presses a button on the controller. Done: the control wears "CC 21". They
   can pick the next one, or leave with Escape, Done, the row or the key. The
   other order works too: turn first, then click.
3. Picking an assigned control shows what it has, with **Remove**. A knob that
   was on another control already is said to be, with **Only here** and **Keep
   both**: until one is pressed it is on both.
4. **MIDI Assignments...** in the same menu, and in the small window, opens a
   list: control, controller and device, how it behaves, its range, Remove. It
   is the only place for controls that are not on screen, and the four that
   never are (the next and the previous marker, transposing up and down) are
   picked there. What rests says why.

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
  control's value. Until then the control shows where the knob is, while it is
  turned and 1.6 seconds more. "Jump" is a choice in the list. Endless
  encoders (three common ways of sending) move by steps and need no pickup;
  the first turns while assigning tell which kind. A device that is pulled out
  is forgotten: its knobs may have been turned since, and wait for their
  controls again when it is back.
- **Buttons**: a press (from under 64 to 64 or over) toggles a switch or does
  the action. "Follow the button" is a choice in the list, for buttons that
  latch by themselves. A note counts as a button.
- **An assigned controller does only that**: it no longer reaches instruments
  and is not recorded. While a person is assigning, no knob and no wheel is
  played, or the turn that assigns a volume would leave an instrument quiet.
  The sustain, soft and sostenuto pedals (64, 67, 66) cannot be assigned, nor
  controllers 98 to 101 and 120 to 127; the small window says so when one is
  pressed.
- **A drawn curve**: as with the mouse. The curve wins, and an armed row
  writes what the controller does.
- **One movement is one undo step**: it is over when it has rested for 600 ms,
  also when the song stops in the middle of it. A click on something else in
  the middle is a step of its own and ends the first half: to hold it back
  would mean that a knob which trembles for ever keeps every undo step from
  being taken.
- **Never assignable**: the take button (the owner's rule: "nothing but the
  click button"), Remove, Clear, Delete, and anything that opens a file or a
  question. Record on the transport can be.
- **While a question is on screen** only knobs work, no actions. While a hand
  holds a control, the hand wins.
- **For everyone**, not only supporters.
- **Minimised**: macOS gives a minimised window no frames, so knobs rest
  there. That is a known limit. When frames come again, after that or after a
  file panel, a knob is taken where it stands and a press that is older than a
  second is not done.
- **Two devices of one name** cannot be told apart, and the first is the one
  that is opened. The small window says so.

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
      "called": "Treble", "way": "pickup", "from": 0.0, "to": 1.0 }

- `channel` is the channel on the wire, 0 to 15, as a track's MIDI input is
  saved. A person is shown 1 to 16.
- `source`: `cc:<n>`, `cc14:<n>` (a pair, `n` from 0 to 31 with `n + 32` for
  the fine half), `note:<n>`, `bend`.
- `way`: `pickup`, `jump`, `relative:<twos|sign|offset>`, `press`, `follow`.
  The three encoders are the three ways of saying "one step back": 127, 65
  and 63.
- `tenant` is there only when the target is in a bay. A missing `from` and
  `to` are the whole travel.
- `called` is what the unit called its parameter when it was assigned, for the
  list while the unit is not there to ask. It is words and decides nothing.

**Everything unknown in a file is kept and written back.** A key nobody knows
stays on its assignment. An entry this build cannot read (a target, a source
or a behaviour from a later build) is kept whole, in its place, and stands
idle.

**Where the lists are.** The app's is `midi_controls` in the settings file.
The project's is `midi_controls` on the document's desk, and `desk_midi_controls`
in the settings file, which is the open project's live desk. None of them is
written when it is empty, so a file of somebody without a controller keeps its
bytes. The project's list is part of the undo history and of what makes a
project changed; the app's is neither. A build from before the lists drops the
document's when it saves the song, as it does every desk key it does not know.

A list that somebody has edited by hand is taken as far as it makes sense: an
entry in the wrong one of the two stands idle and the list says so, and of two
for the same knob and control the later one is meant.

**The same knob on the same control is there once**, and a control of a plugin
is that plugin's: what waits for the unit that stood in a bay before is
another entry than what is made for the one that stands there now.

A drum pad's knob is its number's. When two pads trade places, controller 30
goes on being pad 3, as it is on the controller; what is on the pad's plugins
goes with the plugins.

## The shape of the code

| File in `tangent-ui/src` | What it is |
|---|---|
| `control_name.rs` | The names and the assignment, with their texts. |
| `control_map.rs` | The two lists, the app's and the project's, and the shared table of what is assigned. |
| `control_brain.rs` | What a frame's messages mean: pickup, encoders, pairs, presses, and which knob a person means while assigning. Pure. |
| `control_doors.rs` | Reading, setting, pressing and naming one control. |
| `control_tables.rs` | Which control a place on a panel is, and every control a surface shows. |
| `control_report.rs` | What a plugin's window drew, control by control, while somebody asks. |
| `app_controls.rs` | Where a frame's messages arrive and where a movement ends, the hand that wins, the one road that changes a list, and assigning. |
| `app_control_ports.rs` | Which devices are open for the controllers. |
| `control_lights.rs` | What is lit and dimmed in a window, the words on the controls, and which press is taken. Knows no app. |
| `assign_panel.rs` | The two windows' bodies, the small one and the list. Pure. |
| `app_assign.rs` | Between those two and the app: the mode, what the windows show, what a press in them does, and the reasons an assignment rests. |

**The road.** The port's callback (`PortEars` in `tangent/src/midi.rs`) asks
the gate (`tangent/src/midi_gate.rs`) who a message is for, and the gate asks
the shared table whether it is assigned: if so it wakes the window, and the
instruments, the pads, the chord display and the take are not given it. That is
decided once, before the ring to the audio thread, and the message carries the
answer to the frame (`For`): asked again a frame later the table could say
otherwise, and a take would hold a note nobody heard. The window is woken once
until it has looked, however many messages come meanwhile. Once a frame the
host
runs `hear_the_ports`: it hands the messages to `TangentApp::hear_control` and
then calls `TangentApp::move_controls`, which asks the brain what they mean and
goes through the doors. That is before the settings go to the engine, so the
frame that hears a knob is the frame that tells the engine. The settings stay
the one truth: nothing goes from a controller straight to the engine.

**A movement** begins with the first value that is set and is over when 600 ms
have passed without another (`Controls::moved_at`). Until then nothing takes an
undo step: the frame's deeds are held together, a press joins the movement, and
what a door has put off (`Owed`) waits for the end. A press outside a movement
is a step of its own, and is seen to go down on the band as a key's is.

**One drain** (`Session::pump_midi`). Every message reaches the brain once, in
the order it came. The end of a take drains as well, in the middle of a frame,
for the take's last notes: what it finds is kept for the next frame, or a
button pressed in that instant would do nothing.

**The ports.** `wanted_midi_ports` is what the desk wants for itself, and then
the devices that hold an assignment, or every device while a person is
assigning. A desk with no MIDI track wants whatever keyboard is open, so which
ports are open for the controllers only is remembered (`Lent`): removing the
last assignment closes the box of knobs and never the keyboard. A device that
is unplugged is closed, though a desk with no MIDI track otherwise never lets
go of one, because it has to be opened again when it returns. `-p NAME` still
overrides the lot: with it, only that one device is open.

**A device that is back before anybody saw it go.** The list is read every five
seconds, and a device that was pulled out and put back in between is in both
readings with a connection that is dead. Where that can be known
(`MidiPorts::replaced_ports`), it is closed and opened again at the next
reading, and its knobs have hold of nothing, as after any other absence. It is
known when the port with that name has another id: another address or a sound
card registered anew on Linux, mostly another socket on Windows, a program's
port made anew on macOS. On FreeBSD our own reader ends when the device goes.
A device put back into the same socket on Windows is not known to have been
away, and on macOS the system gives a device the id it had.

**A device's name** is what the system calls it, but on Linux without the
port's address at the end, which goes by the order things were plugged in
(`tangent-ui/src/midi_port_name.rs`). Only two ports that would be called the
same keep it. Names are compared with `same_port` and never with `==`: a name
that was kept without an address is any port's of that name. A knob's hold on
its control is one device's all the same: the same knob of the other one waits.

**The table is written when something it says has changed**: a list
(`TangentApp::adopt_controls`), or the slots, which are looked at once a frame
after the ports (`TangentApp::note_the_slots`), since a device has none until
it has been opened.

**The knobs walk** (`tangent/src/knob_walk.rs`). Pan, the sends, a route's
level and the master fader go to a new value in a straight line of 10 ms and
end exactly on it, on every pass that multiplies by one. A line and not the
faders' one-pole, which never quite arrives: at rest the engine multiplies by
the number it always did, and no pinned render moved. What is not walked: a
value a drawn curve drives, the master's mute, a route to the jacks, a pad's
own pan, and a strip that was silent the block before. A band of the EQ fades
from its old section to its new one over the same 10 ms (`units/eq.rs`).

**The lists have one owner**, the settings: that is what a file is read into,
what a document's desk lands on and what an undo puts back. `ControlMap` holds
a copy, and `TangentApp::adopt_controls` is the only road from the one to the
other. Change a list through `assign_control`, `unassign_control` or
`pick_control`, never in the map.

**While a person is assigning** the messages go to the brain's `learn` and move
nothing. `start_assigning`, `pick_control(target)` and `stop_assigning` are the
whole of it; `assigning()` says what is picked, what was turned and what was
made of it. A knob shows what it is as it is turned, so an assignment is made
at the first turn and made better by the next ones, and it is one undo step
when the next control is picked or the mode is left.

**The shared table** is atomics only, because the callback and the audio
thread both read it. A device is its slot there, which is good for one session
and never written down.

**The gate remembers two things** the table cannot say, a few bits for each
channel of each device, atomics as well:

- **A release goes where its start went.** A pad can be held down at the moment
  it is assigned, and withholding its release would leave the instrument
  sounding for ever. The release of a press that nobody played is withheld too:
  the same note may be held on another keyboard or by a clip, and it would be
  cut there.
- **What springs back is let go of first.** A wheel is bent when it is
  assigned, for that is how it is assigned. Before its messages stop, whoever
  heard it bent is told that it is in the middle. The same for modulation (to
  nothing), expression (to all of it) and portamento (off). A volume or a pan
  has no such place and stays where it was played last.

**Four functions per target**, in `control_doors.rs`:

    fn control_read(&self, c: &ControlName) -> Option<f32>     // 0..1, None: not there now
    fn control_set(&mut self, c: &ControlName, v: f32) -> bool // absolute, one control, no undo moment
    fn control_press(&mut self, c: &ControlName) -> bool       // a toggle or an action
    fn control_words(&self, c: &ControlName) -> String         // "Bass, volume"

- The desk: `apply_mixer_hit_one` for the levels. The switches are written
  where they are kept, because their doors toggle, read Alt and save at once.
  `strip_hit` is the one place that says which strip has which control, and a
  test holds it to what the desk draws.
- The drum bus and the effects return have settings and no strip anybody can
  see. Their names are read and answer that they are not there.
- The band: `apply_recorder_hit(hit.with_value(v))`, after `band_refuses`. The
  master goes by the desk's fader instead: it is the same number, and only
  the desk's road moves the master's base node with it.
- Units: `set_bay_param`, after `face_param_automated`. That one knows open
  windows only, so for a shut one the document's curves are asked. An open
  window follows.
- Plugins from others: `hosted_param_read` and `hosted_param_set`, below. How
  many steps a knob has is the plugin's own word, so a switch is pressed and
  followed there as well.
- Keys: by the sound in the name, which need not be the one the track plays.
  An open window follows.
- Pads: by track and pad, whatever the panel shows. An empty pad has no knobs
  there and none here.
- Presets: one step along the unit's list, the way the arrow in its window
  goes, with the window open or shut (`tie_presets`). The arrows of every
  effect's window and of the Keys' light up and are picked. A run of presses is
  one undo, and a preset stepped to while a knob is moving is a step of its own.
  A frozen track, an empty bay and a hosted plugin answer that nothing happened.
  So do Tangent FM and the drums, and their arrows do not light: a patch and a
  kit are stepped by what their own window has open, its bank and what is typed
  in its box.
- A frozen track refuses in silence for what is in its rack: that is in the
  file it plays. Its fader, pan and switches are live, as under a hand.
- An armed row is written while the transport rolls, also for a plugin's knob,
  and a row that is being written does not refuse its writer.
- `control_set` never saves at once and never commits. The caller owns the
  moment, and ends it with `settle_controls`: that writes down what the
  movement put off (the tempo's document, an armed row's points, the kits'
  file) and leaves one undo step.
- A press is a step of its own where it is pressed, and part of the movement
  when one is under way.
- `control_read` answers where the control came to stand, not what it was
  sent: the tempo stands on whole beats, the varispeed holds on to its centre
  and a stepped parameter to its steps. An endless encoder's steps are smaller
  than those: read back after each one, such a control would never leave its
  place. So the brain has to add them up itself while the encoder turns.

**What lights up and what a press picks**, in `control_tables.rs`:

    fn controls_on_screen(&self, ctx: &egui::Context, on: Shown) -> Vec<(Rect, ControlName)>

- One table a panel, with every `Hit` written out: a control added to a panel
  does not compile until it has a name or a reason to have none.
- The canvases answer from their own `targets()` when they are asked. A
  plugin's window is laid out as it is drawn, so its widgets say where they
  are as they go, and only between `watch_controls(ctx, true)` and `false`:
  the first answer is there a frame later.
- The rects are in the points of the window the surface is in.
- **Not named**: a route out by the interface's outputs, the grid, the
  count-in, an automation row's switches, the handles on the equaliser's curve
  (each is two numbers, and both have a row), and of two sends to one bus the
  one before the fader.
- **A bay is the bypass of a plugin from another maker**, on the desk and in the
  arrangement, because that plugin's own window has none that could be lit. One
  of our own units shows its bypass in its window, and its bay is a door.
- **Named and shown nowhere**: a route's level, since the desk has the ROUTING
  button and no rows of its own for it, and the routing window is not one of
  these surfaces; and the markers' and the transposing's actions, which are
  keys and rows of a menu, and are picked in the list.

## The mode on the screen

**The press is taken out of the input.** Half the app reads the pointer
straight off the input, so a layer over it would stop a widget and neither a
fader nor a pad. `Lights` is an egui plugin and is given each window's raw
input before the window's pass begins. A press on a lit control becomes "pick
this" and goes no further, and a press on anything else becomes "that takes no
controller". No surface has to know that a person is assigning, and one that is
added later cannot forget. A release goes the way its press went, also when the
mode ends between the two. The wheel is let through, to reach what is further
down.

**A window says each pass what a press on it means in the next one**: the parts
that are shut, with what is lit there, and the parts that go on working (its
bar, a menu, the small window, a question). A window that says nothing is free,
so a question that comes up works at once and nothing has to be opened again
when the mode ends. `shell::surface` says it for whatever is drawn in the
canvas. A plugin's window is lit where all of them are drawn
(`show_dialog_viewport`), and its widgets are asleep, not greyed. A panel in a
window of its own (the drum pads, the MIDI editor, Melody) keeps its strip, or
it could be neither moved out of the way nor closed; the tools on the strip are
dark.

**The key is heard in every window** (`hear_the_chord`), since the one that has
the keyboard keeps it from the others: by the bar that all of them have, and by
the panels' own. What was heard is one flag, taken once a frame. That a widget
has the focus is no reason to leave it, for with a screen reader one always
has; that a field is typed into is.

**What is lit is lit by being itself**: the rest of the window is under one
veil, and a control has a hair round it, a light line inside a dark one, so
that one of the two shows on any ground. Colours come from the theme. The veil is thinner on a pale theme than on a dark
one.

**The word of its knob** lies on nothing that is written, on nothing else that
is lit and on no button. The texts are read from what the window has drawn, for
no panel keeps a list of its labels. It stands on the control where that is
large enough, else beside it, else on the control without its "CC": "21" on a
knob of a track's header, "n40" for a note. When more than one knob is on it, a
plus follows.

**The small window** opens beside the main window where the screen has room for
it, and otherwise in its bottom right corner, from where its bar moves it. It
never takes the keyboard. A press on something dark is answered in it and takes
nothing out of it: what is picked is picked still. It says so when no knob can
be heard: nothing is plugged in, or a device would not open.

**What a click cannot do while assigning**: open anything. A plugin's window
has to be open before the mode begins, or is opened after it: a click on its
bay is a click on something that takes no controller, or picks its bypass, and
the small window says where its knobs are. The other button of the mouse brings
up the main menu, because the row that ends the mode is in it, in the main
window and in every other of ours. A press beside the menu puts it away and is
spent on that. The wheel does not turn the grid. The metronome's panel is put
away when the mode begins, and closes with its cross if a key brings it up.

**A plugin from another maker** draws its own window and cannot be lit. When
there is one on the desk the small window says to touch a knob in it.

**With a screen reader** every lit control is a stop of the Tab key, in place
of the panel's own: its name, and what it has. Enter and Space pick it, and
Space plays nothing. The controls of an open plugin's window are among them,
for that window is drawn in the canvas then. **Without one** the keyboard does
the mode itself (the key, Escape) and not the picking: the canvas has no
stops then, as it has none outside the mode.

**What it is not told**: the small window's words are read when they are
reached and not when they change. This crate cannot name what a live region
needs.

**Outside the mode** nothing of it is drawn or kept: until somebody assigns,
the egui plugin is not even in the context. The one thing drawn there is the
mark of a knob that waits for its control.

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
  processor has. A plugin that is bypassed is not run, nor is any on a track
  that has no clip and is not armed, so there the turn waits: it is heard when
  the plugin runs again, and a project saved before that does not have it.
  The plugin's own window has the same limit.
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
whose knob they took last in the plugin's window is picked, as if it had been
clicked (`TangentApp::take_touched_param`, in `move_controls`). A touch is the
plugin's own word that a hand has a knob (`beginEdit`), or a value from a
plugin that never says that. What it answers to a controller is none, nor is a
preset, which is more than eight different parameters between two looks.

**The host says where they stand** once a frame, before the messages are
heard, and only for the parameters that are assigned or just touched. So a
knob moved in the plugin's window while Tangent drew nothing is where it is,
and the controller waits to reach it.

**LV2** has one writer, the host, which keeps the record. A set goes into the
record, to the sound and to the window. The plugin's own window goes by the
same road, so the later of the two is what plays, and an instrument hears its
window as an effect does.

## What the rest has to do

- **Tangent FM and the drums**: a patch and a kit would need a list that is
  there with the window shut before a controller can step them.

## Tests

- **The whole road** (`tangent/src/midi_road_tests.rs`): bytes at the port, and
  one control of each kind moves, the engine is told in the same frame, no
  instrument and no record hears of it, one undo takes it back, and the
  project and the settings opened again do the same. The host's frame is run by
  the functions the window runs.
- **The mode, in the app's own windows** (`app_assign_tests.rs`): every place
  on the band and the desk pressed, and nothing asked of the host and no
  setting changed; a plugin's window; the two orders; every way in and out; a
  question that comes up; a knob taken elsewhere; the reasons an assignment
  rests; a reader's walk; the smallest window and a large one; and outside the
  mode every shape as before. The words, the hair and what is dimmed are
  measured on every theme, light and dark.
- **Pictures of all of it**: `app_assign_shots.rs`, for a person to look at.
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
