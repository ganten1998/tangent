# Factory presets for the amp and the keyboards

Written 2026-12-21. The owner asked for 10 to 18 presets for the amp and any
number for the keyboards, one theme over all of them: Japanese AOR and city
pop, MPB, and American AOR of the 1970s and 80s, the records made by session
players. Names stay off the nose: a place, an hour, a road, never an artist,
a song, a label or an instrument's maker.

## How they arrive

- A preset is an ordinary `.tangentpreset` file with a `factory` line and an
  `about` line, as the Analog's are. After it lands it is the user's.
- **Once each, by name.** `shipped.rs` already does this for the drum kits
  with a `.shipped` stamp in the folder: what has been handed over is written
  down, so a new preset in an update arrives in a folder that already exists,
  and a deleted one stays deleted. The Analog's rule (seed only when the
  folder is absent) cannot do that. Every unit moves to the stamp. A
  `Tangent Analog` folder with no stamp was seeded by the old rule: its
  original twenty-four are taken as handed over, so none comes back.
- A file of the user's own with the same name is never written over.
- The menu lists factory presets and the user's own in one list, as now. If
  the row can say what a preset is (its `about` line, on hover), it should.

## An amp preset carries its pedals (built, lane amp-presets)

A tone from these records is a compressor and a chorus as much as an amp. So
an amp preset remembers the board: for each of the seven places, what stands
there, whether it is on, and its knobs. In the file that is `state`, one
entry a place, `board:0` to `board:6` from the guitar's end:

    @tangent-comp
    on
    threshold=0.62
    ratio=0.463

The path, the switch, then a line per knob by its symbol. An empty text is an
empty place. A knob this build does not know is skipped, one the file does
not name stands at its default, so files go both ways between builds
(`tangent_ui::preset::BoardSeat`).

- **Loading one is one undo moment**, the amp and every pedal
  (`tangent-ui/src/app_board.rs`). A pedal that is standing in its place is
  turned where it is and keeps its tail; one that is not is seated on the
  preset's settings. Undo and redo carry every setting the load moved, as it
  stood when the key was pressed, so a knob turned after the load is still
  turned after an undo and a redo.
- **Nothing clicks.** The amp's own knobs always travelled; the seven pedals'
  now do too, over 480 frames. The switch of any of our units that answers
  its input at once takes 960: the unit is fed first and heard second, so an
  echo does not begin to record in the middle of a wave. A pedal that is swapped for another changes
  over as it does by hand.
- **A preset with no board** (saved before this) turns the amp and leaves the
  pedals alone.
- **A pedal this machine does not have** leaves its place empty and the load
  says which, once. A preset file can come from anybody, so a hosted plugin
  is only ever loaded from the list of plugins this machine has scanned.
- **A hosted plugin on the board is never thrown away without a way back**:
  undo brings it back with its settings, as after removing it by hand.
- **Saving writes the board as it stands.** A built-in with its knobs; a
  convolver with its impulse and a denoiser with what it learned; a hosted
  plugin by its path and its switch only, its settings staying its own. A
  sampler's file and an insert's jacks belong to a session and are not read
  back from a preset.

## The amp's (built: seventeen)

Clean first, because the amp is. `tangent/src/units/amp_presets.rs`:

| Preset | The board | What it is for |
|---|---|---|
| Room Twelve | nothing on | the plain amp, a touch of spring |
| Morning Downbeat | comp | direct session clean, close and dry, one twelve |
| Seventeenth Floor | comp, chorus, plate | wide arpeggios |
| Ticket Gate | comp | tight sixteenths: bright, short, one twelve |
| Parking Level Two | comp, echo | a muted line with one hard repeat |
| Saturday Market | nothing on | samba with the thumb: dry, middle up |
| Afternoon Shade | comp, plate | bossa chord melody, round and soft |
| Downstairs Bar | nothing on | a jazz box in a small combo, microphone at the edge |
| Ceiling Fan | nothing on | a ballad on the amp's own vibrato |
| Cabin Lights | chorus, tremolo, plate | chords that cross the speakers and hang |
| Outer Loop | comp, chorus, echo | night drive: clean and wide, a dotted eighth |
| Arcade Floor | comp, wah | auto-wah funk |
| Dry Lake | comp | slide and held pairs, the spring well up |
| Low Water Crossing | comp | rolling country rock, at the edge |
| Hillside Drive | drive, echo | a lead that sings: little drive, full amp |
| Long Shadows | comp, drive, plate | the smooth late solo, middle and sustain |
| Standing Room | comp as a clean push | the amp full up, whole chords |

They were voiced by measurement on a guitar the bench plays
(`audition::guitar`: a plucked string with a pickup near the neck or the
bridge, at the level a part is recorded at), each on its own part and all of
them on one verse. Held by the tests in the same file:

- on their own parts and on the verse they lie within 2.9 dB of each other,
  and no two are nearer than 3.0 dB in tone, ring and motion (Afternoon Shade
  and Downstairs Bar);
- the highest true peak is -5.1 dBFS;
- a hard chord comes back with 0.5 to 2.4 % of other notes in it from the
  clean ones, 4 % from Low Water Crossing, and 19 to 42 % from the three that
  are pushed;
- every knob of the amp and of every pedal is in the file, so none of them is
  read as an amp from before the spring and the cabinet.

Output is what levels them; Volume is tone. The echoes are in seconds, not
beats: Outer Loop's dotted eighth is one at 112 beats a minute, and its Time
is there to be turned. Each was then measured on a real guitar played
straight in, one tuned low with most of its power under 200 Hz. All stay under
full scale on it, but they lie 9 dB apart there, the bass-heavy ones loudest
and Arcade Floor, whose filter takes the low strings out, quietest.

## The keyboards'

Tangent Keys, across the ten sounds, about 24 to 30: the dyno-bright tine
piano with bell, the warm one with bark, the slow stereo suitcase, the glassy
80s one, the reed piano clean and through its amp, the clav tight and muted,
the clav with the filter, the electric grand of a stadium ballad, the pop
grand bright enough to cut, the soft one for bossa, the nylon guitar close
and roomy. Tangent Analog, about 10 to 14: the poly brass that opens a city
pop chorus, the soft brass under a verse, the string machine, the warm pad,
the glide lead of a synth solo, the round bass and the slapped-feeling one,
the bell and the pluck that double a guitar line. The DX7's shipped cartridge
has its tine pianos and jazz guitars already and stays as it is.

## What holds them

Each one is rendered on the bench with a phrase suited to it: not silent,
under the ceiling, and sitting within 3 dB of its neighbours in loudness, so
stepping down the menu is not a jump. Every symbol it names exists, every
value is in range, no two names collide, none is over 24 characters, and no
name or about line carries a maker's, artist's or song's name.
