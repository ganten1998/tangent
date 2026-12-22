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

| id | symbol | name | steps | a fresh amp | a bay saved before it |
|----|--------|------|-------|-------------|-----------------------|
| 9  | `reverb`   | Reverb   | 0 | 0.22 | 0.0 |
| 10 | `cab`      | Cabinet  | 3 | 1.0 (2x12) | 0.0 (off) |
| 11 | `mic_pos`  | Mic      | 0 | 0.35 | 0.35 |
| 12 | `mic_dist` | Distance | 0 | 0.15 | 0.15 |
| 13 | `output`   | Output   | 0 | 0.5 (0 dB) | 0.5 |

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
   owner's ruling).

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
