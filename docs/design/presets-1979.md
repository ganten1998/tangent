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

## The amp's (built: thirty-four)

Clean first, because the amp is. `tangent/src/units/amp_presets.rs`, the
first eighteen:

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

And sixteen more, asked for on 2026-12-22 with the six groups of the menu:
Clean 6, Driven 6, Warm/Classic 6, Ambient 6, Modulated 5, Experimental 5.
Each does something none of the eighteen did:

| Group | Preset | The board | What it is for |
|---|---|---|---|
| Clean | Rooftop Laundry | comp, plate | open chords, wide and all air, beside an acoustic |
| Driven | Storm Shutters | comp, drive | a lead as heavy as this amp goes |
| Driven | Machine Shed | drive, clipping unevenly | a riff on the low strings |
| Warm/Classic | Grange Hall | echo | one short echo and the spring, a bass string and a brush |
| Warm/Classic | Back Booth | comp | a slow blues, all middle, close |
| Warm/Classic | Noon Ferry | comp | chords on the offbeat, no bottom, a splash of spring |
| Ambient | Frozen Canal | comp, chorus, plate | the plate at its longest, a chord every other bar |
| Ambient | Far Platform | comp, echo | an echo of three quarters of a second that goes on for twelve |
| Ambient | Next Valley Over | comp, drive, echo, plate | a lead heard across distance |
| Modulated | Rope Bridge | nothing on | the amp's vibrato between two speakers |
| Modulated | Vacancy Sign | tremolo | one chord, flickering |
| Modulated | Spiral Ramp | chorus, tremolo | pitch and side going round together, for an organ's part |
| Experimental | Lobby Intercom | comp, wah | the wah held open by the compressor, so it is a filter that stands |
| Experimental | Culvert After Rain | comp, echo | an echo so short that it is a pipe |
| Experimental | Moving Walkway | tremolo, echo | cuts in eighths and an echo between them, at 100 beats a minute |
| Experimental | Lost Property Office | all seven | two notes, held, and whatever comes back |

**How heavy the heaviest is.** A held chord comes back from Storm Shutters
with other notes at 48 % of its own level, against 42 for Long Shadows and
18 for the amp alone with its volume all the way up. That is a combo with a
pedal in front turned up as far as it is any use: thick and sustained, and
not a modern high gain, which this amp has no stage for. With the top left on
it goes to 68 %, and then no Output sits it among the rest: a wave that
square is as loud on a verse as on the low strings.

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
  motion (Front Door and Saturday Market; of the later sixteen, Noon Ferry is
  the nearest to another, 3.1 from Dry Lake);
- the highest true peak is -3.5 dBFS, and -1.4 on the low guitar, which is
  hotter than a part should be;
- a hard chord comes back with 0.4 to 2.9 % of other notes in it from the
  clean ones, 4 % from Gravel Turnout, and 18 to 48 % from the seven that
  are pushed;
- Arcade Floor's filter follows the pick: 345 to 1301 Hz over its own part,
  and no further than 381 when the part is picked 9 dB softer. The wah's
  follower is full at about -15 dBFS, so the compressor in front of it holds
  the level down and the amp makes it up;
- Ceiling Fan's vibrato is slower than the amp's own speed (three times a
  second against four) and 7 dB deep, and Cabin Lights goes 7 dB from side to
  side. The tremolo's slowest is two and a half times a second, so nothing on
  the board crosses the speakers slowly;
- on a steady noise Rope Bridge goes 14 dB from one speaker to the other,
  Vacancy Sign 12 dB down and up in both at once nearly seven times a second,
  Spiral Ramp 11 dB across at the 3.2 turns a second its chorus makes, and
  Moving Walkway 7 dB across in eighths at 100 beats a minute;
- Lobby Intercom's filter stands at 1 kHz, within a semitone and a half,
  however hard the guitar in front of it is played;
- **an echo near its limit always ends.** The echo hands on 1.25 times its
  Feedback, so it runs away from 0.8 of the dial; Far Platform stands at 0.6.
  A chord struck once is 40 dB down after 12.5 seconds and 55 after nineteen.
  No other preset hangs for longer than 6;
- every knob of the amp and of every pedal is in the file, so none of them is
  read as an amp from before the spring and the cabinet.

The first eighteen have been played by the owner: the spirit is right. The
later sixteen have been heard by nobody and are not the last word. Of the 34,
21 have the compressor on and 22 the amp's own spring to be heard, and none a
phaser, so they are to be made again with more between them once there is a
phaser and a reverb with more than one kind of room.

Output is what levels them; Volume is tone. The echoes are in seconds, not
beats: Outer Loop's dotted eighth is one at 112 beats a minute, and its Time
is there to be turned. On the real guitar the first seventeen lay 2.7 dB apart
and under -1.5 dBFS; Front Door and the
later sixteen have not been played on it.

What still differs is the pickup. The same verse from the one by the bridge
lies 9.5 dB apart and a solo high on the neck 15, with Afternoon Shade
quietest and Dry Lake loudest on both: a preset with its top taken off has
little to say about a guitar that is all top. That is tone, and no Output
settles it.

**Voicing one** costs a render and not a build. The bench is an ignored test,
`tangent/src/units/amp_bench.rs`, whose head has the format of a candidate's
file and how it is run. It plays through the app's own units, so a board can
hold any of them in any order, a phaser, a Verb or a tape as well as the usual
seven, and it reads the candidates from a JSON file when it runs. For each it
says what the tests ask (loudness and true peak on the three parts, how much of
a chord breaks up, its neighbours and how far off they are) and what they do
not: its octaves, how bright it is and how far that travels under the hand,
what in it moves, how far and how many times a second, and how long it rings
and how bright what is left is. It finds the Output that would sit it best
among the rest if it is asked to, writes the sound out with its tail, and
prints the row the table would have.

    PATCHES=candidates.json <test binary> hear_the_patches --ignored --nocapture
    LISTEN=<dir> <test binary> write_the_listening_files --ignored

The second writes every preset as sound, a folder a group. Every other file in
the candidates' folder is read as a neighbour's, so several people can voice at
once and hear about one another. `tools/amprig`, which was first, knows the
usual seven pedals and no other.

A new preset goes at the end of the table: the menu sorts them, and the test
that goes down the table under a held chord loads each at a moment that must
not move.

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
