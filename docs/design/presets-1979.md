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

## An amp preset carries its pedals

A tone from these records is a compressor and a chorus as much as an amp. So
an amp preset remembers the board: for each of the seven seats, what stands
there, whether it is on, and its knobs. In the file that is `state`, one
entry per seat (`board:0` to `board:6`), append-only like everything there.

- Loading one sets the amp and the board as one undo moment, and the knobs
  land as knobs do (on what is ringing, without a click).
- A preset with no board (saved before this, or by hand) leaves the pedals
  alone.
- **A hosted plugin on the board is never thrown away by a factory preset
  without a way back**: undo restores it with its settings, as removing it by
  hand does.
- Saving an amp preset writes the board as it stands. A seat holding a hosted
  plugin is written by its path only, and says so nowhere it would confuse.

## The amp's (12 to 16)

Clean first, because the amp is. By purpose, to be named by whoever voices
them:

1. the plain amp, a touch of spring
2. direct-to-desk session clean: compressor on, close and dry, no cabinet
   colour beyond the 1x12
3. wide chorus arpeggios
4. tight sixteenth-note rhythm: bright, short, compressed
5. lead that sings: drive low into a full amp, a little echo
6. the smooth overdriven solo of a late-70s session date: mid-forward, long
   sustain, plate
7. jazz box through a small combo: dark, no bright, mic at the edge
8. nylon-warm chord melody for bossa and samba
9. tremolo ballad
10. auto-wah funk
11. rolling country-rock rhythm at the edge of breaking up
12. night drive: clean, echo in dotted time, wide
13. slide or sustain with the spring up
14. pushed: the amp at full, no pedals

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
