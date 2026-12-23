# The amp, again: a clean tube combo with a speaker in it, and a face

Written 2026-12-21. The owner's ask: more realism, still centred on the
clean-but-tube American combo tone it has now, and an actual panel. "Nothing
fancy, just start with something YOU think fits Tangent. Pedals can be cool."

## What is there

`units/amp.rs`: an exact solve of the passive tone stack, the bright cap on
the volume pot, the opto tremolo, a tabulated power stage with feedback and a
first-order output transformer. What makes an amp an amp is missing: no
preamp tube, no speaker, no spring reverb, no supply that gives, and the
power stage folds its harmonics because nothing is oversampled. The face is
nine slider rows and seven chips.

## The parameters, which both halves are built to

Ids 0 to 8 stay exactly as they are. Appended, in this order:

| id | symbol | name | steps | the panel at rest | a fresh amp | a bay saved before it |
|----|--------|------|-------|-------------------|-------------|-----------------------|
| 9  | `reverb`   | Reverb   | 0 | 0.22 | 0.10 | 0.0 |
| 10 | `cab`      | Cabinet  | 3 | 1.0 (2x12) | 0.5 (1x12) | 0.0 (off) |
| 11 | `mic_pos`  | Mic      | 0 | 0.35 | 0.85 | 0.35 |
| 12 | `mic_dist` | Distance | 0 | 0.15 | 0.60 | 0.15 |
| 13 | `output`   | Output   | 0 | 0.5 (0 dB) | 0.625 (+3 dB) | 0.5 |

A fresh amp opened on the panel at rest until it was given a preset to open on
(below). That panel is still what this page measures as "the defaults", what
the kernel's own `AmpParams::default()` is, and what a knob nobody wrote down
reads as, in a bay or in a preset (`amp_presets::AT_REST`).

`cab` reads "off", "1x12", "2x12". `mic_pos` is 0 at the centre of the cone
and 1 at its edge. `mic_dist` is 0 at the cloth and 1 at 30 cm. `output` is
12 dB either way, after everything, so the volume can be turned for tone.
"Off" is for somebody whose impulse comes after the amp, which is what every
session saved until now may have: hence the last column
(`builtin_fx::absent_reads_as`).

## The sound (lane amp-dsp)

In circuit order, each stage from published circuit values and tube data:

1. **Input triode**, common cathode, its own load line: soft on one side,
   grid conduction on the other, the coupling cap that charges when it is hit
   hard and lets go slowly. Second harmonic first.
2. **Tone stack, bright cap, volume**, as now.
3. **Recovery triode**, then the **reverb** send and return around it: a
   spring tank, dispersive (the chirp), two or three springs, about 2 to 3 s,
   band-limited as a tank is, driven and recovered by tubes. Mono into it,
   gently wide out of it.
4. **Opto tremolo**, as now.
5. **Phase inverter and the push-pull pair**: the feedback loop round them,
   crossover handled as an amp biased properly has it (barely), odd harmonics
   late and gradual, and a **supply that sags** a little and recovers: the
   bloom under a hard chord, a few tenths of a dB when clean and up to about
   2 dB pushed.
6. **Output transformer into a speaker**, not into a resistor: with little
   feedback the speaker's impedance (its resonance near 100 Hz, its rise in
   the top) shows in the response.
7. **Cabinet and microphone**: an open-backed cabinet with one or two
   twelves, minimum phase and without delay: the resonance, the dip where the
   open back cancels, the cone's presence peak between 2 and 4 kHz, the fall
   above 5. Moving the mic to the edge takes the top off smoothly; backing it
   away takes proximity and adds the first reflection. 2x12 differs from 1x12
   by what two cones at one mic do, in stereo slightly wider.

What must be true, each a test with the number in it:

- Clean is clean: at the defaults a -18 dBFS sine has a second harmonic
  between 0.1 and 1 %, a third well under it, and total under 1.5 %. At full
  volume the same note breaks up musically: rising gradually, no fizz.
- Nothing folds: with a 5 kHz sine driven hard, every inharmonic product is
  at least 60 dB under the note, at 44.1, 48 and 96 kHz.
- The knobs do what they do on the drawing: the stack's response still equals
  the exact solve, and the new stages leave it that way when quiet.
- Dynamics: attack, sag and recovery follow the level in the time constants
  stated in the code; a blocked grid recovers and never sticks.
- A bay saved before this opens within 1 dB of its old loudness and within
  1.5 dB of its old tone from 80 Hz to 6 kHz on a clean signal.
- Any call size gives the same sound (the rack's own standard for the other
  units); knobs move without zipper; NaN and infinity in, silence out;
  silence in, exact silence out within a few seconds; no allocation, no lock.
- The latency it adds is reported exactly, and is as near none as the
  oversampling allows (a minimum-phase or short halfband pair): people play
  through this live.
- Cost is measured before and after with the units' bench, in release, and
  stays under 1 % of a 256-frame block at 48 kHz on the build machine.

### What was built, and what it measures

The sound is `units/amp.rs` with four files beside it: `valve.rs` (the
triodes, the inverter and output pair, the supply), `spring.rs` (the tank),
`cab.rs` (the speaker as a load, the cabinet and its microphone) and
`halfband.rs` (up and down in rate). Each file's header says where its
numbers come from. The scorecards print everything below:
`cargo test --release -p tangent --bin tangent -- --ignored --nocapture scorecard the_amp_costs`.

**Levels.** Digital full scale is 0.34 V at the jack, so a guitar recorded
straight in with its strums near -6 dBFS is a guitar of 170 mV. The output
pair gives out about 8 dB under full scale, and turning the volume up does not
move that. A quiet signal comes out as loud as it did from the old amp, so
full volume is about 6 dB over the default and no more.

| sine | defaults, line out | full volume |
|------|--------------------|-------------|
| -18 dBFS, 110 / 220 / 1000 Hz | 1.03 / 0.43 / 0.49 % | 2.5 / 1.0 / 0.9 % |
| -12 dBFS | 2.3 / 1.0 / 1.0 % | 17 / 3.2 / 2.7 % |
| -6 dBFS  | 16 / 3.1 / 2.7 % | 35 / 11 / 8.8 % |

At the defaults and -18 dBFS that is second harmonic (1.0 / 0.42 / 0.49 %)
with a third of 0.25 / 0.06 / 0.03 %. **A -18 dBFS sine does not break up at
full volume, it only warms**: the break-up starts near -12. Making it start
sooner would mean an old session coming back louder or dirtier.

**Nothing folds.** 5 kHz at full scale, volume and treble up: the worst
product is 60.6 dB under the note at 44.1 kHz, 62.0 at 48 and 63.8 at 96, all
with the spring and the cabinet in; line out, 64 and better. Three curves are
read by their means over each step rather than by their values to get there.

**In time.** The supply is 450 ohms into 75 uF, 34 ms either way. A held note
gives 0.2 dB when clean and 1.3 at the worst. After 30 dB too much, the grids
let a quiet note back to its own level in 0.35 s. The tank falls 60 dB in
2.2 s; its first arrival is 37 ms after the click at the bottom and 46 at
3.6 kHz.

**Latency** is 4 frames at 44.1, 48, 88.2 and 96 kHz and 2 at 192, whatever
the dials say, and a bypassed amp keeps it. The circuit runs at 176 to 192 kHz
with a recursive halfband pair each way, whose delay is not the same at every
frequency; the figure is the low end's, and 6 kHz is within a quarter of a
frame of it.

**Cost**, a 256-frame block at 48 kHz on the build machine: 47 us at the
defaults (0.89 %), against 2.5 for the old amp. It is 40 with the spring and
the cabinet out, 50 with the vibrato on, and 59 (1.1 %, over the bar) with
every dial moving at once. Those are with the machine nearly free; with a
compiler on every core its clock drops by a quarter and the defaults read 58.
Closing the bar's last corner means solving the tone stack less often than
every 32 frames while a tone knob moves.

**Not from a data sheet but by ear or by judgment**: what full scale is worth
at the jack and where the rail sits under it; 9.5 dB of feedback; the supply's
450 ohms and 75 uF; the pair's idle; the spring's three trip times, its decay
and where its driver gives out; how loud the Reverb dial's top is; the
cabinet's section frequencies and depths, and how far apart the two cones'
tolerances are.

## The panel (lane amp-face)

**An amp, drawn in Tangent's own hand**: flat, ink on the surface, the
theme's colours, the kit's captions and its round knobs (`faces_analog.rs`
has them). No brand's dress: no script, no plate, no borrowed knob. Three
things from the top down, in the order the hand meets them:

1. **The control panel**, one strip across the top: BRIGHT (a switch),
   VOLUME, TREBLE, MIDDLE, BASS, then REVERB, then VIBRATO (a switch), SPEED,
   INTENSITY, STEREO, then OUTPUT, and at the far right the pilot lamp: lit
   while the amp is in circuit, dark when bypassed, and pressing it is the
   bypass.
2. **The grille**, under it, the picture that makes it an amp: a quiet woven
   cloth with the speaker's circle, or both, showing faintly through it, and
   a microphone drawn on it. **Dragging the microphone is the mic control**:
   across the cone is `mic_pos`, away from the cloth is `mic_dist` (drawn as
   the mic growing smaller and casting its shadow further off), and it says
   what it is in one line of caption ("just off centre, 5 cm"). A chooser
   OFF / 1x12 / 2x12 sits in the corner; at OFF the circles go, the mic goes,
   and the cloth says "no cabinet: put an impulse after the amp".
3. **The floor**: the seven pedals as pedals, left to right in the order the
   signal runs, joined by a cable that comes in at the left and goes up to
   the amp at the right. A pedal is a small box in its own colour with its
   name, a lamp and a footswitch. **The footswitch turns it on and off, the
   lamp says which, the box opens it.** An empty seat is an outline with a
   plus. Alt empties and Shift bypasses, as on every bay. A bypassed pedal's
   lamp is out and its box is quieter; its name is never struck through (the
   owner's ruling). **The board goes out with the amp**: with every amp of a
   track bypassed its pedals are out of circuit on every road
   (`TangentApp::out_of_circuit`), no switch of theirs is moved, and the board
   is drawn quiet with an ember in the lamp of each pedal that comes back
   with the amp.

Colour: each of our own units has one fixed hue, taken through the theme so
it is legible on all of them; a hosted plugin's pedal is neutral. It has to
look right on every theme, light and dark, and in all of the app's fonts.

The window opens at a size that shows all three comfortably (about 760 by
560) and gives way in this order as it shrinks: the grille's height, then the
air, then the pedals down to the chips they are today. A knob never shrinks
below what a hand can use and nothing is ever cut off (`face::fit` holds
every face to that). Every control keeps its automation, reset, typing,
wheel and reader-mode manners from the kit.

As built (`tangent-ui/src/faces_amp.rs`, whose header is the long form): a
pedal can also be dragged along the board, by the trade a rack's bays make;
the seven seeded pedals wear a small mark of what they do to a wave; past an
empty seat the cable hangs on to the next pedal there is; and there is no
wheel manner to keep, because no dial in the kit answers the wheel.

## Presets, and the board in them (lane amp-presets)

The amp ships forty presets and its presets carry the seven pedals: what
stands in each place, its switch and its knobs. The format, what a load does
to the board and to undo, and the presets with their measurements are in
[presets-1979.md](presets-1979.md).

Three things a load asked of the pedals hold for a hand on them too. A
pedal's knob travels to where it is put over 480 frames instead of stepping
there at the next block. Its footswitch fades over 960 instead of cutting, and
once it is out the pedal is emptied, so it comes back without what was ringing
in it. And a knob turned on a pedal that is off, or on an amp that is bypassed,
is where it was left when it comes back on.

## What a fresh amp opens on

**Front Door**, the first of them: clean, a little warm, a breath of the
spring, the seven pedals there and off, comp, wah, drive, chorus, tremolo,
echo and the Verb. It is the panel's defaults
(`builtin_fx::AMP_FACE_PARAMS`) and not something loaded, so an amp is on it
from the picker, a drag or a new track, on a pad, a folder, a bus or the
master, and there is nothing for undo to know about. How a unit is given one
is in [presets-1979.md](presets-1979.md), and the next unit that wants one
does the same.

Voiced on the bench's guitar, against the guitar itself, on a picked line, on
chords strummed hard and on the verse:

| | a fresh amp before | Room Twelve | Front Door |
|---|---|---|---|
| Louder than the guitar, dB | -4.8, -5.5, -3.3 | -5.6, -6.5, -4.5 | -4.2, -4.8, -3.6 |
| Octaves 125 Hz to 4 kHz on the hard chords, dB | +3, -12, -19, -9, -1, +2 | +2, -13, -20, -10, -2, +1 | +2, -6, -7, -5, -2, -3 |
| Middle of the spectrum on the hard chords (guitar 1266 Hz) | 1874 Hz | 1882 Hz | 1293 Hz |
| 220 Hz sine at -18, -12 and -6 dBFS, harmonics | 0.25, 0.6, 2.0 % | 0.33, 1.0, 2.8 % | 0.15, 0.7, 2.3 % |
| A hard chord come back as other notes, and one 6 dB harder | 0.9, 4.2 % | 1.2, 7.3 % | 0.9, 2.8 % |
| The spring under the rest, dB | 8, 10, 14 | 6, 8, 12 | 18, 18, 21 |

Room Twelve is the plain amp already there and it is not this one: it keeps
the panel's own voice, which hands the middle of a guitar on 20 dB under its
top, with more spring than the panel at rest and the volume further up. That
is a good sound and not a neutral one. Front Door gets as even as this tone
stack goes, middle nearly up and the other two nearly down, one twelve with
the microphone to the side and back.

It is about 4 dB quieter than the guitar and could not be made louder where it
is: on the low guitar, where a clean amp is loudest, it is half a dB under it,
and the presets are held within 3 dB of each other there.
