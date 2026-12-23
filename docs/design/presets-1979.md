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
  echo does not begin to record in the middle of a wave. A pedal that is
  swapped for another changes over as it does by hand.
- **A pedal comes back empty.** One that is switched out is faded and then
  emptied, so an echo does not keep the last chord on its tape and play it
  when a later preset, or a foot, switches it in again.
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

## The one a fresh unit opens on (built, lane ampstart)

A unit can open on one of its presets, by name, at the top of its menu. The
amp does (Front Door), and nothing in this is the amp's own:

- **The preset is the unit's defaults**, and the table says which one it is
  (`factory::Table::start`). A bay opens on its defaults however it came to be
  there, so the unit is on the preset with nothing loaded, nothing for undo to
  hold and nothing to do at any of the places a unit can be put down. A test
  over every table holds a start to its unit's defaults, knob for knob, and to
  the first place in the table.
- **Moving a default is a promise to keep** to everything already saved: what
  a file leaves out goes on reading as it did (`builtin_fx::absent_reads_as`;
  the amp's is `amp_presets::AT_REST`, which its presets are written from too,
  so none of them follows the defaults). An automation row reads a default as
  well: its first node is written where the knob stands, off the panel
  (`TangentApp::auto_knob`), and not where the unit ships, or opening a row in
  an older song would move the knob.
- **The strip says which preset the panel is on**, on every unit's window,
  where the closed menu said "load...". It is worked out from where the panel
  stands (`TangentApp::preset_standing`): the preset that loading again would
  change nothing of. Turn a knob and the name goes; put it back, or undo, and
  it returns. Nothing is stored, so a copy, a reorder and an old project have
  it right. The sampler never says one, since its presets bring a file into
  the project each time, and the Keys window does not yet.
- **Init goes back to it**, as a load of it does: pedals and all, one step of
  undo. It is the build's own copy, so Init works when the file has been
  changed or deleted.
- Its file carries a `start` line, and that, not its name, puts it first in
  the menu. It arrives once in a folder that has the others, and not again if
  it is renamed or deleted.

## The amp's (built: eighteen)

Clean first, because the amp is. `tangent/src/units/amp_presets.rs`:

| Preset | The board | What it is for |
|---|---|---|
| Front Door | nothing on | what a fresh amp is: even, a little warm, a breath of spring |
| Room Twelve | nothing on | the plain amp, a touch of spring |
| Morning Downbeat | comp | direct session clean, close and dry, one twelve |
| Seventeenth Floor | comp, chorus, plate | wide arpeggios |
| Ticket Gate | comp | tight sixteenths: bright, short, one twelve |
| Parking Level Two | comp, echo | a muted line with one hard repeat |
| Saturday Market | nothing on | samba with the thumb: dry, middle up |
| Afternoon Shade | comp, plate | bossa chord melody, round and soft |
| Downstairs Bar | nothing on | a jazz box in a small combo, microphone at the edge |
| Ceiling Fan | nothing on | a ballad on the amp's own vibrato |
| Cabin Lights | chorus, tremolo, plate | chords that sway between the speakers and hang |
| Outer Loop | comp, chorus, echo | night drive: clean and wide, a dotted eighth |
| Arcade Floor | comp, wah | auto-wah funk: the filter opens as hard as you pick |
| Dry Lake | comp | slide and held pairs, the spring well up |
| Gravel Turnout | comp | rolling country rock, at the edge |
| Hillside Drive | drive, echo | a lead that sings: little drive, full amp |
| Long Shadows | comp, drive, plate | the smooth late solo, middle and sustain |
| Standing Room | comp as a clean push | the amp full up, whole chords |

They were voiced by measurement on a guitar the bench plays
(`audition::guitar`: a plucked string with a pickup near the neck or the
bridge, at the level a part is recorded at), each on its own part, all of them
on one verse, and all of them on `audition::low_guitar`: the same player tuned
down a fourth, on the low strings, 3.7 dB louder. That third one is there
because of a real guitar played straight in, with most of its power under
200 Hz. The first voicing was level on the other two and lay 9 dB apart on
that, the clean amps loudest: a clean amp hands on every decibel it is given
and more bass is more level, where a full amp or a compressor holds it down.
Output cannot settle that, since it moves all three alike, so the clean ones
gave up some bass, the pushed ones some treble and squeeze, and Arcade Floor
was voiced again. Held by the tests in the same file:

- on their own parts, on the verse and on the low guitar they lie within
  2.9 dB of each other, and no two are nearer than 2.6 dB in tone, ring and
  motion (Front Door and Saturday Market; of the others, Morning Downbeat and
  Ticket Gate at 3.2);
- the highest true peak is -5.3 dBFS, and -1.4 on the low guitar, which is
  hotter than a part should be;
- a hard chord comes back with 0.4 to 2.4 % of other notes in it from the
  clean ones, 4 % from Gravel Turnout, and 18 to 42 % from the three that
  are pushed;
- Arcade Floor's filter follows the pick: 345 to 1301 Hz over its own part,
  and no further than 381 when the part is picked 9 dB softer. The wah's
  follower is full at about -15 dBFS, so the compressor in front of it holds
  the level down and the amp makes it up;
- Ceiling Fan's vibrato is slower than the amp's own speed (three times a
  second against four) and 7 dB deep, and Cabin Lights goes 7 dB from side to
  side. The tremolo's slowest is two and a half times a second, so nothing on
  the board crosses the speakers slowly;
- every knob of the amp and of every pedal is in the file, so none of them is
  read as an amp from before the spring and the cabinet.

Output is what levels them; Volume is tone. The echoes are in seconds, not
beats: Outer Loop's dotted eighth is one at 112 beats a minute, and its Time
is there to be turned. On the real guitar the first seventeen lay 2.7 dB apart
and under -1.5 dBFS; Front Door has not been played on it.

What still differs is the pickup. The same verse from the one by the bridge
lies 9.5 dB apart and a solo high on the neck 15, with Afternoon Shade
quietest and Dry Lake loudest on both: a preset with its top taken off has
little to say about a guitar that is all top. That is tone, and no Output
settles it.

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
