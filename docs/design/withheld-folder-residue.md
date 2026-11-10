# A withheld input under a folder rack: what the room plays, and what to do

Written 2026-11-09. A decision for the owner; nothing here is built.

## The fault, measured

An armed microphone on a track inside a folder, the folder's rack holding
the denoiser at its defaults (lookahead up: 3 ms of delay, nothing learned,
so the rack is a wire and a delay). This is the owner's own desk: SM7B in
MICS, whose rack is a de-esser and the denoiser.

With monitoring ON the room hears the microphone once, through the rack.
With monitoring OFF (the state at every launch, the state while the room is
held shut after an engine rebuild, and the state of anybody who monitors
through their interface) the room should hear none of it. It hears this,
in dB against the same room with monitoring on:

| Tone    | Folder rack looks ahead | No rack anywhere | The same rack on another lane |
|---------|-------------------------|------------------|-------------------------------|
| 167 Hz  | +6.0                    | silent           | silent                        |
| 330 Hz  | -24.0                   | silent           | silent                        |
| 500 Hz  | +6.0                    | silent           | silent                        |
| 1000 Hz | silent                  | silent           | silent                        |
| 2500 Hz | +6.0                    | silent           | silent                        |

That is a comb: the microphone against itself 3 ms late, up to 6 dB LOUDER
than if it had been let in, at full level between the notches. Beside the
interface's own direct monitoring it is a doubled microphone.

`instrument::tape_motor::what_the_room_plays_of_a_withheld_input_under_a_folder_rack_that_looks_ahead`
prints the table (`cargo test -p tangent --bin tangent -- --ignored --nocapture what_the_room_plays`).

## Why

The room is `mix - input_dry` (`Renderer::input_dry`). The subtrahend is the
dry input at this instant, through the folder's gains; the mix holds the
folder rack's output, which is late by the rack's latency. The subtraction
is exact only through gains, which the code says in three places. With a
rack that only removes a little (a denoiser, a de-esser) and does not look
ahead, the residue is the little it removed, as reported 2026-09-22. With a
rack that looks ahead it is the whole signal, combed. A delay elsewhere on
the desk does not reach it (the third column): only the latency of the
input's own folder chain.

## The choices

A. **Leave it.** The take is wet (the folder's rack is on the microphone in
   the take), and the room plays the comb.

B. **Subtract what the fold added, when the folder holds nothing else.**
   When everything in a folder's sum this chunk is withheld live input, the
   room's subtrahend for it is the folder's own output after its rack, which
   is exact whatever the rack does. The take stays wet. It does nothing for
   a folder that is also playing clips (an overdub against earlier takes in
   the same folder): there the rack ran on the sum and no arithmetic splits
   it.

C. **Send a withheld input round the folder's rack.** The room is exact
   always. The take gets the microphone without the folder's rack, which is
   the desk's rule for a lane's own rack ("not audible, not in the take")
   and is a real loss here: somebody monitoring through their interface
   records a take with no denoiser on it.

D. **A second instance of the folder's chain.** Exact always, take wet.
   Twice the plugins on every racked folder with an armed input, their
   states kept in step, third-party editors pointed at two instances.

E. **Delay the subtrahend by the chain's latency.** The dry input is taken
   off the mix late by the summed latency of the folder racks above it, so
   it meets the rack's output in time. Exact for a rack that only delays;
   for one that also changes the sound, the room is left with what it
   changed (the 2026-09-22 residue: quiet, where today it is the whole
   microphone). Works with clips in the folder. Costs a delay line for the
   subtrahend and no plugin.

## Recommended

**E, then B on top of it.** E takes the comb away in every case for the
price of a delay line, and leaves only what a rack actually removed. B
then makes the common case (a microphone alone in its folder while it is
tracked) exactly silent. D stays available if the residue of a heavy folder
rack under an overdub ever matters; C is the wrong trade.

## What a build has to prove

1. The table above reads silent in the second column's sense for a rack
   that only delays (E): each tone at least 80 dB under heard.
2. With a rack that changes the sound (the denoiser with a noise print
   learned) and a clip playing on a sibling track, the room's residue of the
   withheld input is at least 30 dB under heard (E), and the clip is heard
   at its own level to within 0.1 dB.
3. A microphone alone in a racked folder, any rack, is at least 80 dB under
   heard (B).
4. The take is bit-identical before and after, monitoring on and off: none
   of this may touch what is recorded.
5. Nested racked folders: the latencies add, and (1) holds through two.
6. The rebuild hold (`armed_racks_pending`) plays nothing of a held input
   through a folder rack that is already seated.
