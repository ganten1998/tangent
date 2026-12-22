# A withheld input under a folder rack: what the room plays, and what to do

Written 2026-11-09. **Choice E is built (2026-11-10) and merged
(2026-12-21).** It was held for six weeks while the owner watched for the
doubled microphone to come back by itself; the log named the condition at most
launches in that time, and the owner ended the watch. What E changed and what
it left is at the foot.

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

Written before E was built; kept as written, with what happened to each.

1. The table above reads silent in the second column's sense for a rack
   that only delays (E): each tone at least 80 dB under heard.
   **Met**: digital silence at all five tones
   (`a_kept_out_input_under_a_delaying_folder_rack_is_out_of_the_room`).
2. With a rack that changes the sound and a clip playing on a sibling
   track, the room's residue of the withheld input is at least 30 dB under
   heard (E), and the clip is heard at its own level to within 0.1 dB.
   **Met for a rack that only delays, beside a clip**: under -80 dB, the
   clip unchanged
   (`a_clip_beside_a_kept_out_input_is_heard_as_if_the_input_were_not_there`).
   A rack that changes the sound was not put in a test: what it leaves is
   what it changed, by construction, and no built-in changes a sine by a
   known small amount without being taught a noise print first.
3. A microphone alone in a racked folder, any rack, is at least 80 dB under
   heard (B). **Not built.** E leaves what the rack changed.
4. The take is bit-identical before and after, monitoring on and off.
   **Wrong as written.** The room's road takes the subtrahend out of the
   mix and puts the same buffer back, which is a rounding apart from never
   touching it, before E as after. What holds, and is pinned
   (`the_take_holds_a_kept_out_input_as_it_holds_a_heard_one`): with nothing
   on the master, the take with monitoring off is the take with it on to
   under -100 dB. With units on the master, a kept-out input reaches the
   take beside them and not through them, as it did (the owner's ruling of
   2026-10-20), now in time with its folder's rack where it was 3 ms early.
5. Nested racked folders: the latencies add. **Met** (the same test, a
   folder in a folder).
6. The rebuild hold plays nothing of a held input through a folder rack
   that is already seated. **Follows from E** for a rack that only delays
   (the hold is the same subtraction); not tested by itself.

## What E is, and what it leaves

`instrument::DryLine`: a ring the subtrahend is written into as many frames
ahead as the racks of the folders above the input are late
(`Renderer::folder_chain_latency`), taken out chunk by chunk as it comes
due, for the mix and for the share the folders send to the effects bus.
An input under no delaying folder is subtracted as it always was.

**Routes too, since 2026-12-21** (`instrument::Ways`). A route into a bus, or
into a plain track, whose rack delays was the same fault by another road: +3
to +6 dB of the monitored level at 250 Hz. A strip's ways out are now taken
one by one, its own, its folder's and each route's, each with the gains it
passes and the racks it pays, and each is subtracted at the moment it arrives.
A bus and a folder charge what they charge the desk's compensation
(`node_pay`); a plain track that is routed into, which is no part of that,
charges its own first rack and whatever it is routed into in turn
(`arrival_pay`).

Left as it was:

- **A way that splits further on**, in a bus with two ways out of its own of
  different length, is taken out at the longer one's time. A bus that sends to
  another holds the two together, so this wants a plain track with two routes.
- **A rack that changes the sound** leaves what it changed in the room
  (choice B would close it for a folder holding nothing else).
- **A folder's pedalboard** is not counted in the chain's latency; no pedal
  looks ahead today.
- **A chain later than 0.68 s at 48 kHz** is followed as far as the line
  reaches; the rest is said in the log, which is the only case the log
  line fires for once this is in.
- **Switching monitoring ON** drops what the line still owes (the room
  changes road), so the speakers get up to one rack-latency of the input
  from before the switch, 3 ms here, under the road's own crossfade.
