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

## The amp's (built: forty)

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

And twenty-two more, asked for on 2026-12-22, in place of sixteen that stood
here for a day and leaned on the comp and the amp's own spring: 21 of the 34
had the one and 22 the other, and none a phaser. The groups of the menu are
now Clean 7, Driven 7, Warm/Classic 6, Ambient 7, Modulated 7, Experimental 6.
The pedals are in the order the signal runs, which is not always the usual
one:

| Group | Preset | The board | Its space | What it is for |
|---|---|---|---|---|
| Clean | Drafting Room | comp, EQ | none | no speaker at all, straight into the desk, flat and quick: for sixteenths that have to be neat |
| Clean | Sunday Kitchen | imager, verb | room | one guitar that sits on both sides of you, in a small room: for open chords strummed under a voice |
| Driven | Quarry Gate | drive, verb | gated | a slab of stone behind every stroke, then nothing: for a riff on the low strings with gaps in it |
| Driven | Heat off the Road | drive, phaser | none | a thick pedal and a slow phaser after it, three notches that ring: for whole chords held down |
| Driven | Upstairs Window | EQ, drive | none | the middle pushed hard into the pedal, nasal and with no bottom to it: for a lead that cuts through |
| Warm/Classic | Airing Cupboard | tape | none | off a slow reel, soft at both ends and a little unsteady: for close chords in the evening |
| Warm/Classic | Motel Pool in October | verb, tremolo | spring | a long spring and then a tremolo, so that the splash throbs as well: for two strings and a slow song |
| Warm/Classic | Net Curtains | comp, phaser | none | round chords with two soft notches going by under them, once in a bar: for sevenths and a singer |
| Ambient | Lighthouse Road | phaser, verb | hall | a phaser, one side up as the other goes down, and four seconds of hall: for a chord every two bars |
| Ambient | Empty Planetarium | verb | dome | a dome ten seconds deep that hands the note back: turn the guitar's volume up behind each chord |
| Ambient | Slow Thaw | chorus, verb | reverse | each chord comes up out of nothing after the hand has gone, and shimmers: a pad with no pick in it |
| Ambient | Across the Reservoir | comp, drive, echo, verb | plate | a lead that has come a long way over water, dark, late and singing: for the end of the song |
| Modulated | Poplars in the Wind | phaser | none | a phaser too quick and too shallow to follow, all shimmer: for chords picked apart high on the neck |
| Modulated | Passing Carriages | echo, phaser | none | an echo into a phaser, so every repeat comes back another colour: for a muted line that drives |
| Modulated | Fairground in the Rain | drive, phaser, tremolo | none | a horn that turns six times a second, with some growl in it: for an organ's part on a guitar |
| Modulated | Houseboat Lounge | tape, verb | room | the pitch itself leans over and comes back, in a low wooden room: for chords broken slowly |
| Modulated | Rope Bridge | nothing on | none | the amp's vibrato thrown from one speaker to the other: for chords with nothing else on |
| Experimental | Storm Behind Glass | verb, drive, tape | reverse | a backwards swell driven until it is one wall, and its pitch leans: for slow chords, played loud |
| Experimental | Radio in the Shed | bitcrush, EQ, verb | spring | four bits, a cheap speaker and a spring in a small tin box: for a hook of four notes, or the intro |
| Experimental | Coin Down a Well | echo, wah | none | an echo into a filter that listens, so each repeat is darker than the last: for a stab, then wait |
| Experimental | Level Crossing | comp, verb, tremolo | hall | a hall with a tremolo behind it, so the room goes on and off in eighths at 100: hold one chord |
| Experimental | Boiler House | echo, verb | gated | an echo so short that it rings like a pipe, with a clap of bare wall behind it: for muted notes |

**What makes them twenty-two and not one** is counted
(`units::amp_variety`), and each count is seen to fail with the table changed:
no two have the same pedals on; twelve have the Verb and between them all seven
of its keys, none more than twice; the amp's own spring is in none of them and
the Plate in none; six have a phaser, and it is slow under a clean chord,
thick behind a drive, quick and shallow, and in stereo into a hall; four have
the comp; tape, EQ, imager and bitcrusher are each in one at least; every
cabinet and both ends of the microphone's reach are used; ten have no reverb,
and eight of those no echo either; five have their pedals in an order of their own, and in the usual order
each of those is 3 to 7 dB away from itself.

**And that each does what its line says** is held by the same file, beside the
same preset with the pedal or the dial undone that does it: Rope Bridge goes
11 dB from one speaker to the other; a turn of Net Curtains' phaser takes
three seconds; Houseboat Lounge leans by 39 cents and Storm Behind Glass by 56;
Slow Thaw is loudest a second after the hand has stopped, 10 dB over what it
was; Quarry Gate's slab is at -12 dB and a third of a second later at nothing;
Empty Planetarium is 10.8 s deep; the fourth repeat of Coin Down a Well has its
middle at 44 % of the first's.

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
  motion (Front Door and Saturday Market; of the later twenty-two, Rope Bridge
  is the nearest to another, 3.9 from Morning Downbeat);
- the highest true peak is -5.1 dBFS, and -1.4 on the low guitar, which is
  hotter than a part should be;
- a hard chord comes back with 0.2 to 3.1 % of other notes in it from the
  clean ones, 4 % from Gravel Turnout, and 18 to 64 % from the ten that
  are pushed;
- Arcade Floor's filter follows the pick: 345 to 1301 Hz over its own part,
  and no further than 381 when the part is picked 9 dB softer. The wah's
  follower is full at about -15 dBFS, so the compressor in front of it holds
  the level down and the amp makes it up;
- Ceiling Fan's vibrato is slower than the amp's own speed (three times a
  second against four) and 7 dB deep, and Cabin Lights goes 7 dB from side to
  side. The tremolo's slowest is two and a half times a second, so nothing on
  the board crosses the speakers slowly;
- **a long tail always ends.** Empty Planetarium is 40 dB down 6.5 seconds
  after a chord, Coin Down a Well after 3.9, and every other sooner. The echo
  hands on 1.25 times its Feedback, so it runs away from 0.8 of the dial; the
  highest here stands at 0.5 but for Boiler House, whose echo is a pipe;
- every knob of the amp and of every pedal is in the file, so none of them is
  read as an amp from before the spring and the cabinet.

The first eighteen have been played by the owner: the spirit is right. The
later twenty-two have been heard by nobody: every figure here is a measurement.

**The board ends in the Verb** (the owner, 2026-12-22). Thirty-six of the forty
have it, on or off, last but in three that want something after it; the Plate
stays, on, in Seventeenth Floor, Afternoon Shade, Cabin Lights and Long
Shadows, whose sound it is. The
fourteen of the first eighteen that had it there switched off sound the same to
the bit. A file of theirs in somebody's folder that is exactly as Tangent wrote
it is written again with the Verb; one that has been changed is left alone
(`factory/renew.rs`). A song keeps the board it was saved with.

Output is what levels them; Volume is tone. The echoes are in seconds, not
beats: Outer Loop's dotted eighth is one at 112 beats a minute, and its Time
is there to be turned. On the real guitar the first seventeen lay 2.7 dB apart
and under -1.5 dBFS; Front Door and the
later twenty-two have not been played on it.

What still differs is the pickup. The same verse from the one by the bridge
lies 9.5 dB apart and a solo high on the neck 15, with Afternoon Shade
quietest and Dry Lake loudest on both: a preset with its top taken off has
little to say about a guitar that is all top. That is tone, and no Output
settles it.

**On two parts nobody voiced them on** (octaves up the neck with a bend; a
broken bass under stabs a semitone apart), on another guitar than the bench's:
the stabs played hard lie 5.7 dB apart, the octaves 16, from Afternoon Shade to
Empty Planetarium. Picked 12 dB softer, the compressed and the driven ones stay
where they were and the clean ones do not, so there an arrow can be a step of
12 dB: Coin Down a Well to Level Crossing, Upstairs Window to Afternoon Shade.
All of them are within 0.4 dB of themselves at 44.1 and 96 kHz.

One costs between 240 and 890 million instructions for a second of sound. The
amp is 220 of that and 75 more with its spring up, a Drive 330, a Tape 255, the
Verb 80 to 110 and its spring 205; Storm Behind Glass has the most, a Verb, a
Drive and a Tape.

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
once and hear about one another. `tools/amprig`, which was first, knows seven
pedals, the Plate at the end, and passes over what has any other on.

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
