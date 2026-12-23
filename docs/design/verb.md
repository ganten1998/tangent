# Tangent Verb: seven kinds of space in one unit

Written 2026-12-22. The owner's ask: a new plugin, "as high quality as you can
make it despite how simple it is", in categories: "Springs, Halls, Gated Verbs,
Reverse Reverbs, Domes, Plates, Rooms". "It has to be flexible, powerful, but
classic and homely sounding." Many instances without a second thought, and "it
must start on a neutral preset like we have with the amp."

This was the contract it was built to, and it is kept as what the plugin is. What
was measured says so, and by what; **nobody has listened to it yet**, and every word
about how it sounds is a judgment until somebody has.

## What it is

Seven keys, and behind them one engine: Room, Hall, Dome, Plate, Spring, Gated,
Reverse. Sixteen settings, of which a panel shows eleven to thirteen, because a
dial that a category has no use for is not drawn. Every dial means one thing in
every category, its middle is that category's classic, and pressing another key
moves no dial. Turning anything leaves the reverb as loud as it was, so MIX is
set once. A fresh bay is a plain wooden room of seven tenths of a second, heard
a little: noticed when it is bypassed, not while it plays.

Underneath, everything that goes in is written to one stereo ring, read at a
list of places (the first bounces of a room, the returns of a dome, the whole
swell of a reverse), smeared by a diffuser with no feedback in it, and either
heard as it is or fed to a tank of sixteen lines whose losses are solved so
that the tail lasts what TIME says. Springs have a core of their own beside it.
The dry sound is never delayed, filtered or multiplied by anything but MIX. The
wet works at 44.1 or 48 kHz whatever the session, 32 frames at a time, does the
same work in every block, and once its tail is over it costs nothing.

## What is there

`units/plate.rs`, the one reverb with a bay of its own: a fixed plate of four
settings over `effects::Plate`, about 1,180 instructions a frame, and it never
rests. It stays exactly as it is, with its presets and its place on the amp's
board; old projects play on. `units/spring.rs` belongs to the amp. Nothing in
the suite is a room, a hall, a gate or a reverse.

## The settings

All are 0 to 1. Ids and symbols are for ever. `path` is `"@tangent-verb"`,
`class` is `"Tangent Verb"`. The next free id is 16.

| id | symbol | name | units | steps | a fresh bay | law and reading |
|---|---|---|---|---|---|---|
| 0 | `kind` | Category | | 7 | 0.0 (Room) | step i stands at i/6: Room, Hall, Dome, Plate, Spring, Gated, Reverse |
| 1 | `time` | Time | s | 0 | 0.50 | noon x 16^(v - 0.5), `fmt_ms` |
| 2 | `size` | Size | m | 0 | 0.50 | noon x 8^(v - 0.5), "7.0 m" under 10, "40 m" from 10; Spring "35 ms" |
| 3 | `predelay` | Pre-Delay | ms | 0 | 0.20 | 200 v^2 ms, `fmt_ms` |
| 4 | `tone` | Tone | Hz | 0 | 0.50 | under noon: noon x 16^(v - 0.5). Over it: noon x min(4, 20,000 / noon)^(2v - 1). `fmt_hz` |
| 5 | `bass` | Bass | x | 0 | 0.50 | 4^(v - 0.5), "1.00x". Gated and Reverse: 12 (v - 0.5) dB, `fmt_db` |
| 6 | `low_cut` | Low Cut | Hz | 0 | 0.40 | "off" at 0, else 20 x 40^v, `fmt_hz` |
| 7 | `distance` | Distance | % | 0 | 0.40 | `fmt_pct` |
| 8 | `echo` | Echo | % | 0 | 0.50 | `fmt_pct` |
| 9 | `chirp` | Chirp | % | 0 | 0.50 | `fmt_pct` |
| 10 | `shape` | Shape | dB | 0 | 0.50 | Gated: 48 (v - 0.5) dB. Every other category: 6 + 48 v dB. `fmt_db` |
| 11 | `edge` | Edge | ms | 0 | 0.40 | 2 x 250^v ms, `fmt_ms` |
| 12 | `drive` | Drive | % | 0 | 0.00 | `fmt_pct` |
| 13 | `motion` | Motion | % | 0 | 0.00 | `fmt_pct` |
| 14 | `width` | Width | % | 0 | 0.80 | `fmt_pct` |
| 15 | `mix` | Mix | % | 0 | 0.25 | wet w = min(1, 2v)^2, dry d = min(1, 2(1 - v))^2; reads w / (w + d), `fmt_pct` |

The readings depend on the category, so `describe` takes it from `siblings[0]`
(no sibling reads as Room). A bay that has never heard of a symbol reads it at
the table's value; nothing is older than this unit, so `absent_reads_as` gains
no row.

What the category sets. Noon is the bold column of each dial's travel:

| TIME | 0 | 0.25 | **noon** | 0.75 | 1 |
|---|---|---|---|---|---|
| Room | 175 ms | 350 ms | **700 ms** | 1.40 s | 2.80 s |
| Hall, Plate, Spring | 500 ms | 1.00 s | **2.00 s** | 4.00 s | 8.00 s |
| Dome | 1.25 s | 2.50 s | **5.00 s** | 10.00 s | 20.00 s |
| Gated | 62 ms | 125 ms | **250 ms** | 500 ms | 1.00 s |
| Reverse | 125 ms | 250 ms | **500 ms** | 1.00 s | 2.00 s |

| SIZE | 0 | 0.25 | **noon** | 0.75 | 1 |
|---|---|---|---|---|---|
| Room | 2.5 m | 4.2 m | **7.0 m** | 12 m | 20 m |
| Hall | 14 m | 24 m | **40 m** | 67 m | 113 m |
| Dome | 8.8 m | 15 m | **25 m** | 42 m | 71 m |
| Plate | 0.7 m | 1.2 m | **2.0 m** | 3.4 m | 5.7 m |
| Spring | 12 ms | 21 ms | **35 ms** | 59 ms | 99 ms |
| Gated | 3.5 m | 5.9 m | **10 m** | 17 m | 28 m |
| Reverse | 5.3 m | 8.9 m | **15 m** | 25 m | 42 m |

| TONE | 0 | 0.25 | **noon** | 0.75 | 1 |
|---|---|---|---|---|---|
| Room | 1.8 kHz | 3.5 kHz | **7.0 kHz** | 11.8 kHz | 20.0 kHz |
| Hall | 1.5 kHz | 3.0 kHz | **6.0 kHz** | 11.0 kHz | 20.0 kHz |
| Dome | 875 Hz | 1.8 kHz | **3.5 kHz** | 7.0 kHz | 14.0 kHz |
| Plate | 2.0 kHz | 4.0 kHz | **8.0 kHz** | 12.6 kHz | 20.0 kHz |
| Spring | 650 Hz | 1.3 kHz | **2.6 kHz** | 5.2 kHz | 10.4 kHz |
| Gated | 1.6 kHz | 3.2 kHz | **6.5 kHz** | 11.4 kHz | 20.0 kHz |
| Reverse | 1.2 kHz | 2.5 kHz | **5.0 kHz** | 10.0 kHz | 20.0 kHz |

What each dial does, category by category. "Not drawn" means the panel leaves
it out; its value stays, is saved, and is there when the key is pressed again.

| Dial | Room, Hall | Dome | Plate | Spring | Gated | Reverse |
|---|---|---|---|---|---|---|
| TIME | the tail's 60 dB at 700 Hz | the same | the same | the same | how long it stands open | how long the swell takes |
| SIZE | first bounces by the full law; lines and diffuser by 8^(0.45 (v - 0.5)) | the same, and the returns by the full law | clusters, lines and diffuser by the small law | one trip of the wire | the diffuser's smear, so the grain and the spread, by 8^(0.5 (v - 0.5)) | the same as Gated |
| PRE-DELAY | how far back everything reads the ring | same | same | same | same | same |
| TONE | where the tail lasts half as long | same | same | same | a gentle low-pass on what is heard, from TONE x 1.87 down to TONE as the gate runs | a low-pass that opens from half of TONE to 2.6 times it as the swell comes |
| BASS | how much longer the bottom lasts | same | same | same | shelf under 300 Hz, -6 to +6 dB | same as Gated |
| LOW CUT | 12 dB an octave on the way in | same | same | same | same | same |
| DISTANCE | power of the first bounces against the tail | that, and the space behind against the one in front | not drawn | not drawn | not drawn | not drawn |
| ECHO | not drawn | three returns, one per walk round the wall | not drawn | not drawn | not drawn | not drawn |
| CHIRP | not drawn | not drawn | highs first | lows first | not drawn | not drawn |
| SHAPE | not drawn | not drawn | not drawn | not drawn | slope while open | how far it rises |
| EDGE | not drawn | not drawn | not drawn | not drawn | how long the gate takes to shut | how long the break takes |
| DRIVE | a rounding on the way in, loudness held | same | same | same | same | same |
| MOTION | the 8 even lines drift | same | same | the coils drift | nothing: a finite tail has nothing to drift | nothing |
| WIDTH | the difference of the ears | same | same | same | same | same |
| MIX | wet share on the way in, dry share on the dry | same | same | same | same | same |

MOTION is drawn in all seven, like the other six small dials, so that nothing on
the panel moves when a key is pressed; in Gated and Reverse it is drawn dead
(`Dial::dead`).

**The wet half of MIX sits on the way in.** Pull it down after one word and that
word's tail rings out in full. That is how a throw is done, and it is why MIX is
worth automating.

**TIME, SIZE and TONE are read against the category.** One scale of seconds for
all seven would give dead travel (a gate of eight seconds) and make a hall of a
room. Against the place's own classic, "a bit shorter than usual" stays that
when the key changes, and the reading always shows real seconds, metres, hertz.

## The engine

The kernel is `units/verb.rs`, and the measures it was judged by are that file's
tests. The numbers below are the ones in it. Where the two differ, one of them has a
mistake: ask, do not pick. What was changed after the first kernel was measured,
and why, is in "What building it changed" near the end.

```
in -> MIX's wet share -> LOW CUT -> DRIVE -> CHIRP (Plate) -> SEND RING, stereo
SEND RING -> taps, up to 324 -> a pole on each of 8 channels -> DIFFUSER, 3 stages
   DIFFUSER -> after stage 1: the first bounces  -> ears
            -> after stage 3: the diffuse part   -> ears
            -> TANK, 16 lines (Room, Hall, Dome, Plate) -> ears
SEND RING -> SPRINGS, 3 coils (Spring) -> ears
ears -> sum and difference -> top, warmth, WIDTH -> + dry x MIX's dry share
```

**Frames and rates.** The chunk is C = 32 frames of the inner rate. The inner
rate is the session's at 44.1 and 48 kHz, half of it above 70 kHz and a quarter
above 150 kHz, through linear-phase half-band filters: 47 taps (Kaiser, beta 7)
between the lowest pair, 15 (beta 5) above it. The block's frames fill an input
chunk while the last chunk's wet is played, so the wet is one chunk late, 0.67 ms
at 48 kHz, whatever the buffer, and the dry is not late at all. `latency()`
answers 0. Every chunk does all of its work when its last frame arrives, and a
chunk is 32 frames of the session at 44.1 and 48 kHz, 64 at 88.2 and 96 and 128 at
176.4 and 192. A host buffer of that many frames or more therefore costs the same every
time; under it some blocks do a chunk's work and the others none (Room at 96 kHz in
blocks of 32: 9 instructions a frame and 590, taking turns; at 192, 9 and then 760 in one
block of four). No block does more than its chunks cost, and so many frames at such a
rate are as long as 32 at 48 kHz.

**Rings.** Each has 40 frames in front that mirror its end, so no read wraps, and
a length that is a whole number of chunks. A ring remembers whether it has been
round once and answers with silence for what is older than its start, so
emptying it is 40 zeros and not its length. The send ring holds 2.75 s: the
longest swell 2.0, the longest edge 0.5, the longest pre-delay 0.2, and room.

**The table of categories.**

| | Room | Hall | Dome | Plate | Spring | Gated | Reverse |
|---|---|---|---|---|---|---|---|
| TIME at noon, s | 0.7 | 2.0 | 5.0 | 2.0 | 2.0 | 0.25 | 0.5 |
| TONE at noon, Hz | 7,000 | 6,000 | 3,500 | 8,000 | 2,600 | 6,500 | 5,000 |
| bottom at BASS noon, x TIME | 1.00 | 1.12 | 0.92 | 1.25 | 1.00 | | |
| lines, shortest to longest, ms | 46.4 to 116.8 | 84 to 204 | 88 to 239 | 70 to 190 | | | |
| diffuser, longest wait of each stage, ms | 2.3, 6.7, 17 | 3.7, 12.7, 35 | 4.3, 15, 43 | 1.9, 6.7, 19 | 1.3, 4.1, 9.7 | from the smear | from the smear |
| join of the two halves, degrees | 45 | 45 | 14 | 45 | | | |
| wet top, Hz | 12,000 | 10,000 | 9,000 | 10,500 | 9,000 | 12,000 | 12,000 |
| shelf under 300 Hz, dB | 1.0 | 1.5 | 1.0 | 0.5 | 0.0 | 1.0 | 0.5 |
| deepest drift of a line, ms | 0.55 | 0.80 | 0.80 | 0.75 | 0.75 | | |
| seed of its tables | 142 | 188 | 292 | 256 | 1 | 1 | 1 |
| trim, dB | 1.1 | 1.6 | 2.2 | 0.6 | 3.8 | 0.4 | 0.6 |

The diffuser's stages may never wait longer than 11, 30 and 76 ms. `bright` below
is 16^(0.6 (TONE's v - 0.5)); the wet top is multiplied by it, held between
1,500 Hz and 0.42 of the inner rate.

**The way in.** Input times MIX's wet share. Anything that is not a number, or is
over 64 (36 dB over full scale), goes in as 0: it would go round for ever. LOW
CUT is a second order Butterworth high-pass (12 Hz when off: at 5 it rang on under
everything for longer than the unit waits before it rests). DRIVE is
u / sqrt(1 + u^2) with u = x (1 + 15 v^2), taken as its mean over each frame so
that it folds little, and multiplied back so that a level of 0.2 comes out as
0.2. At v = 0 the stage is not in circuit, and it comes in and goes out as a share of
what goes in, from 0 to 1: with a gain that slid to 0 instead, letting go of the dial left
a tick and 70 ms of hole.

**Taps.** Each is a side, a channel, a time and a gain, laid out by the category
and read in fours that share a channel. Channels 0 to 3 are left, 4 to 7 right.

- *Room, Hall, Dome:* the strongest reflections of a box by its mirror images,
  from two sources left and right of the middle to one listener, worked out when
  the unit is built and stretched by 8^(SIZE - 0.5). Dome's box is 25 x 25 x 31 m,
  Hall's 19 x 40 x 14, Room's 5.6 x 7.0 x 2.9. Late ms / gain / side, walls:
    - Room, left source: 3.05 / 0.587 / L1, 4.53 / 0.520 / L1, 7.46 / 0.421 / L1,
      11.15 / 0.334 / L1, 8.89 / 0.309 / L2, 12.92 / 0.302 / R1, 10.19 / 0.293 / L2,
      14.41 / 0.285 / L1, 12.38 / 0.254 / L2, 15.21 / 0.226 / L2, 16.70 / 0.215 /
      L2, 17.77 / 0.202 / L2
    - Room, right source: 2.91 / 0.601 / R1, 4.36 / 0.536 / R1, 7.59 / 0.422 / R1,
      10.78 / 0.348 / R1, 12.18 / 0.330 / L1, 9.26 / 0.312 / R2, 14.13 / 0.298 / R1,
      10.09 / 0.297 / R2, 13.48 / 0.256 / R2, 15.02 / 0.233 / R2, 16.49 / 0.225 /
      R2, 18.38 / 0.209 / R2
    - Hall, left source: 15.43 / 0.617 / L1, 17.13 / 0.492 / L2, 33.93 / 0.478 / L1,
      46.33 / 0.416 / L1, 36.91 / 0.381 / R2, 48.31 / 0.337 / L2, 54.29 / 0.312 /
      L2, 57.97 / 0.302 / R2, 65.46 / 0.287 / R2, 67.75 / 0.278 / L2, 92.46 / 0.278
      / L1, 69.46 / 0.277 / R2
    - Hall, right source: 16.69 / 0.611 / R1, 32.08 / 0.495 / L1, 45.22 / 0.422 /
      R1, 33.95 / 0.399 / L2, 47.09 / 0.342 / R2, 54.18 / 0.314 / R2, 56.06 / 0.313
      / L2, 58.78 / 0.302 / L2, 64.38 / 0.286 / L2, 92.34 / 0.283 / R1, 67.58 /
      0.283 / R2, 84.64 / 0.246 / R2
    - Dome, left source: 33.76 / 0.375 / L1, 41.92 / 0.334 / L1, 47.65 / 0.315 / L1,
      63.89 / 0.259 / R1, 82.56 / 0.173 / R2, 87.84 / 0.169 / R2, 107.10 / 0.142 /
      R2, 140.31 / 0.139 / L1
    - Dome, right source: 34.93 / 0.384 / R1, 41.02 / 0.355 / R1, 45.47 / 0.335 /
      R1, 58.38 / 0.290 / L1, 67.16 / 0.217 / R2, 77.88 / 0.191 / L2, 88.29 / 0.176
      / R2, 100.89 / 0.159 / L2
  Each source's gains are scaled to a power of 1. A bounce goes to its side's
  channel 0 or 1 if one wall made it, else 2 or 3, taking turns; its sign is
  plus when (7 count + 3 source + walls) mod 4 is under 2, counting from 1 a side.
- *Dome's returns:* round = pi x 25 m x 8^(SIZE - 0.5) / 343 m/s, 0.229 s at noon.
  For n = 1, 2, 3 with f = 1, 0.5, 0.22: gain 1.5 e^2 f into the last channel of
  the sound's own side at round n (1 + 0.011 n), and -1.1 e^2 f into the other
  side's at round n (1 + 0.029 n), with e the dial and f also times
  10^(-3 round n / TIME + 0.14). Those two channels are bright: high-passed as
  0.8 x - 0.6 lp(x) at 900 Hz.
- *Plate:* four clusters of eight, one tap a channel. They begin at 0, 20, 42 and 66
  ms, their channels stand 0.9, 1.7, 1.9 and 2.1 ms apart, the right side is 0.2, 0.6,
  0.7 and 0.5 ms later, and their gains are 1, 0.70, 0.40 and 0.25; all of it times the
  small law of SIZE, each also times 10^(-3 t / TIME) for its own t, and then scaled to a
  power of 1 a side. Which channel takes which tap is different in each (`PLATE_WAYS`).
  Without the later three the sheet has a hole before its lines have come round. The
  fourth costs nothing: every channel's four had an empty seat.
- *Spring:* the faint second family, the top that crosses about twice as fast as
  the coil can carry it: 8 passes of 3 coils at trip x coil x (0.47 (2n + 1) +
  0.013 n), dying in 0.42 of TIME, high-passed at 4,800 Hz, 21 dB under the coils.
- *Gated, Reverse:* N taps under an envelope: 160 while TIME and EDGE together are
  under 0.55 s, and as many more as they are longer, to 320 at 1.1 s. Tap i stands at
  x = (i + 0.5 + 0.85 (u - 0.5)) / N of the span, u and its sign from the
  generator seeded 0xA5A51234 + category, in channel (0 4 1 5 2 6 3 7)[5x + 4u'].
  With T = TIME and E = EDGE, smear = clamp(0.10 T, at most 3 E + 4 ms, at least
  1.8 (T + E) / N, at most 50 ms) x the SIZE law; the diffuser's stages are
  0.13, 0.31 and 0.56 of it. The envelope is straight in dB, SHAPE from one end to
  the other, and shuts by a squared cosine from T - 0.45 smear to
  T + E - 0.45 smear (never before half of T is over). One that rises has risen by T
  and only falls from there: going on through a long EDGE it came to its top a third of a
  second after the moment TIME reads. Gated gets four more taps
  in its first 2.6 ms that make its start flat. All of them together are scaled to a
  power of 1 a side. No first bounce is heard in these two that has to stay on its side,
  so behind the diffuser's first stage each channel of one side is turned by 45 degrees
  into one of the other's, in the other order: every tap is twice as many arrivals. With
  160 taps and no such turn a swell of 2 s had an echo density of 0.45 where noise has 1.

After the taps a one-pole low-pass on each channel: Room 9.5 and 6 kHz, Hall and
Dome 8 and 4.8 kHz (one wall, more walls), times `bright`; Gated from
TONE x 2^0.9 on the first channel to TONE on the last, Reverse from TONE / 2 to
TONE x 2^1.4. Plate has none.

**Diffuser.** Three stages of eight waits and a Hadamard of 8 scaled by
1 / sqrt(8); the first stage is two Hadamards of 4, so the sides stay apart until
the first bounces have been heard. It has no feedback and cannot ring. The ears
take the first bounces after stage 1, 0.95 of their own side and 0.31 of the
other, and the diffuse part after stage 3's waits: p + q left, p - q right.
Waits, as a share of the stage's longest, for channels 0 to 7:

| | stage 1 | stage 2 | stage 3 |
|---|---|---|---|
| Room | 0.962 0.622 0.152 0.315 0.813 0.498 0.423 0.000 | 0.306 0.147 0.838 0.993 0.418 0.531 0.000 0.641 | 0.151 0.857 0.721 0.932 0.000 0.456 0.323 0.538 |
| Hall | 0.956 0.218 0.123 0.000 0.591 0.710 0.862 0.358 | 0.565 0.913 0.823 0.261 0.000 0.165 0.684 0.379 | 0.715 0.000 0.521 0.772 0.281 0.456 0.918 0.152 |
| Dome | 0.304 0.994 0.705 0.155 0.791 0.000 0.436 0.497 | 0.559 0.782 0.706 0.105 0.000 0.298 0.932 0.457 | 0.000 0.549 0.144 0.403 0.292 0.634 0.838 0.912 |
| Plate | 0.164 0.000 0.323 0.858 0.713 0.996 0.368 0.524 | 0.818 0.225 0.935 0.578 0.000 0.685 0.401 0.124 | 0.222 0.541 0.779 0.713 0.000 0.357 0.097 0.900 |
| Spring | 0.697 0.981 0.151 0.000 0.588 0.408 0.248 0.779 | 0.445 0.784 0.273 0.509 0.129 0.000 0.971 0.694 | 0.805 0.948 0.704 0.565 0.000 0.359 0.307 0.096 |
| Gated | 0.939 0.552 0.000 0.264 0.445 0.658 0.857 0.176 | 0.528 0.324 0.000 0.971 0.831 0.623 0.188 0.422 | 0.947 0.412 0.707 0.000 0.820 0.156 0.225 0.541 |
| Reverse | 0.960 0.445 0.660 0.763 0.137 0.538 0.000 0.223 | 0.087 0.503 0.779 0.670 0.000 0.937 0.319 0.374 | 0.432 0.953 0.510 0.300 0.000 0.632 0.808 0.113 |

**Tank.** 16 lines. Line i waits shortest x (longest / shortest)^place, times the
small law of SIZE, a whole number of frames. In the Dome lines 0 to 7 run from
the shortest to 0.8 of the longest and are the space in front, 8 to 15 from 1.27
of the shortest to the longest and are the space behind.

| | place of lines 0 to 15, 0 the shortest and 1 the longest | where lines 1, 3, 5 ... 15 are heard | frames at noon, 48 kHz |
|---|---|---|---|
| Room | 0.1592 0.5794 0.7759 0.9537 0.4057 0.4610 0.5290 0.9204 0.0301 0.6523 0.2083 0.3440 0.7366 0.2682 0.1007 0.8370 | 0.2960 0.7335 0.5739 0.0800 0.7846 0.4254 0.4970 0.1995 | 2580 3802 4559 5372 3239 3409 3630 5209 2290 4067 2699 3060 4396 2853 2444 4823 |
| Hall | 0.5938 0.8563 0.3520 0.7372 0.2084 0.7805 0.1393 0.3944 0.5332 0.6419 0.4572 0.1051 0.2698 0.9853 0.9074 0.0472 | 0.7706 0.2868 0.3979 0.5039 0.2004 0.6178 0.1052 0.6667 | 6829 8619 5510 7755 4851 8059 4563 5721 6471 7127 6049 4426 5123 9665 9020 4204 |
| Dome | 0.0981 0.2004 0.2761 0.4008 0.5981 0.6839 0.7765 0.9235 0.0747 0.1476 0.2694 0.4224 0.5279 0.7202 0.7793 0.9728 | 0.4643 0.3057 0.0609 0.4019 0.5613 0.6915 0.7828 0.1932 | 4558 4935 5233 5765 6719 7181 7716 8648 5678 6002 6583 7395 8013 9274 9700 11238 |
| Plate | 0.2733 0.6618 0.2175 0.4739 0.9637 0.8417 0.5213 0.3875 0.7745 0.0733 0.3627 0.1736 0.9172 0.5865 0.0436 0.7238 | 0.3750 0.6210 0.1293 0.3305 0.8047 0.1696 0.4999 0.7175 | 4414 6506 4175 5393 8795 7786 5655 4947 7281 3615 4826 3996 8396 6035 3510 6922 |

What comes out of the lines goes through its losses, then each eight through a
Hadamard, then the two halves are turned into each other by the join: at 45
degrees that is one Hadamard of 16, at a few degrees two spaces with a door
between. In the Dome the angle is 14 x min(2, sqrt(5 G / TIME)) degrees, G being the
small law of SIZE and never under 1, so that the leak is so much a second and the bend
between its two slopes stays where it is; only the front half is fed. The
lines are written with the signs + - + + - + + + - + + - + + + -, the same for
every category, because a sign cannot slide.

*Losses.* A line that takes m seconds must lose 60 m / T(f) dB a pass, with T the
time asked for at that pitch. One pole for the top and one shelf at 160 Hz for
the bottom are solved so that this is exact at three places: TONE (half of TIME),
700 Hz (TIME), and the bottom (TIME x 4^(BASS - 0.5) x the category's). In the
Dome the front asks for 0.60 of TIME and the back for 1.05, and the back is given
back what leaks through the door. Where the longest line is over 0.15 of TIME there are
too few passes for that, and the front asks for 1.4 times what is over it more.

*Pickups.* The even lines are heard at their ends, the odd ones at the share of
their length in the table, less the loss up to there. The left ear hears all
sixteen, the right the same with lines 4 to 7 and 12 to 15 turned over: the two
are orthogonal, so the ears differ and the fold to mono loses 3 dB and no note.

*Loudness.* Never measured, always worked out. With G the power a line keeps a
pass at a pitch, it gives the ears G^heard / (1 - G); averaged over the lines and
over 250 Hz, 700 Hz and 2.2 kHz (weights 0.35, 0.35, 0.30) that is the tail's
power, and the gain that follows makes first bounces, diffuse part and tail one
unit of power together. With d = DISTANCE the first bounces take
0.62 (1 - d)^1.3 + 0.02 of it in Room and Hall, 0.40 (1 - d)^1.3 + 0.01 in the
Dome, none in the Plate. The diffuse part stands against the tail at 0.55
(1 - 0.6 d) in Room, 0.60 (1 - 0.5 d) in Hall, 0.75 (1 - 0.6 d) in the Dome, 1.10
in the Plate. In the Dome the front is heard at 1 - 0.5 d and the back at 0.9 + d.
The trims in the table are what pink noise still found between the seven.

*Where that gain sits.* On what the tank is fed, and the same for the coils; what is
heard of them is multiplied by nothing but DISTANCE's share in the Dome. A long tail is
a full tank and a small gain. With the gain behind the tank, TIME pulled down turned up
everything that was still in there, 3 to 5 dB for 50 ms; ahead of it, what is in there
rings out as loud as it was.

*MOTION.* The eight even lines drift on a sine each, 0.113, 0.171, 0.211, 0.137,
0.307, 0.479, 0.557 and 0.353 Hz, by the table's depth x v^2 x
min(1, sqrt(2 / TIME)), read by a six-point Lagrange. The chunk's start and its end each
have a window of their own, because MOTION thrown moves a place by up to four frames in
one chunk and weights for a place outside their nodes are huge. At 0 nothing is
interpolated and the lines are as still as a wall.

**Springs.** Three coils, the left one at 1.0 of the trip, the right one at 1.127 and the
one in the middle at 0.917, so that a spring speaks from where the sound is and opens to
the sides after it; at a fifth of the
inner rate (9.6 kHz at 48, 8.82 at 44.1), in and out through one 112-tap filter
at 4,250 Hz (Kaiser, beta 5.6). Each is a loop of two trips; a trip is a plain
wait and eight chains, each of 8 allpasses of the second order,
(d + c / z + 1 / z^2) / (1 + c / z + d / z^2), and one of the first with c / 2, all 48
chains side by side in registers. Up to noon c = 1.84 v and d = (0.92 v)^2, which is
seventeen of the first order in a row. Past it their poles, 0.46 + 0.12 (2v - 1) from the
middle, come down from the highest pitch as a pair, to 3.8 kHz at 1, by the angle
0.215 pi sqrt(2v - 1): further out on the one place they part only the last few hundred
hertz, and at the end of the dial 3 kHz came sooner than at its middle. How far behind
1 kHz they come now, at CHIRP 0.5, 0.65, 0.85 and 1: 3 kHz by 7.1, 8.6, 10.3 and 12.4 ms.
At 8.82 kHz c and d come from a table of 17 that parts every pitch by the same time
(`SLOW_WIRE`, by least squares), or a session at 44.1 kHz would have another wire: with
the one coefficient that agreed at 3 kHz, 4 kHz came 8 ms sooner. The wait
is what the trip still needs after the allpasses' own delay at 0 Hz, never less
than 1; where a trip is so short that they alone take longer, CHIRP is read as high as it
must be for them to fit, or SIZE would not be what it reads and the three coils would be
one that flutters. Low notes arrive first: at noon 1, 2, 2.7 and 3.3 kHz on the left at 35,
37, 41 and 46 ms. In: 0.80, 0.25, 0.54 of the left, 0.25, 0.80, 0.54 of the right. Out: 0.86,
0.28, 0.42 to the left, 0.28, 0.86, 0.42 to the right. MOTION moves the
allpasses' poles by at most 0.04, not the wait.

**Chirp of the Plate.** Sixteen first order allpasses a side with corners at 108,
178, 267, 379, 516, 681, 876, 1,106, 1,381, 1,700, 2,078, 2,528, 3,069, 3,724, 4,546
and 5,634 Hz, so that the wait goes as one over the root of the pitch, as a
bending wave's does. Below noon the corners are divided by 2v; past it a second
sixteen come down the same way with 2v - 1. A set that is not wanted is a wire and is
not run: as allpasses its poles would stand on the unit circle, and what rounding left in
them would go round for ever. What glides is each allpass's wait for the lowest notes and not
its coefficient, by at most 2.5 frames a chunk for all of them together: a wait that
shrinks is a pitch that rises, and CHIRP let go at once zipped upwards.

**The way out**, on the sum and the difference of the ears: the wet top, a second
order Butterworth low-pass; the shelf (300 Hz, one pole; in Gated and Reverse
BASS adds to it); and on the difference 0.6 of what lies under 180 Hz is taken
out, because low notes reach both ears alike. Then WIDTH times the difference.

**How things move.** A place cannot slide without bending the pitch, so every
place (taps, diffuser, lines, pickups, trips, pre-delay) is faded from the old
list to the new one over 48 chunks, 32 ms, and as long again goes by before the next.
Two places that hear unlike things are 3 dB down half way through a straight fade, in a
tank at every pass again, and two that hear the same thing are not; which it is depends on
the note. So each fade measures it (`Blend`): the power of the old and of the new over half
of every chunk and what they have in common, let go by a tenth a chunk, and the middle is
lifted by what the sum of the two would lack. A hand on SIZE took up to 5 dB off a ringing
tail before, and takes less than 2 now. TIME belongs to the places too: how loud a
line is on its way to the pickup, the Plate's clusters and the Dome's returns all follow
it. While a fade runs only the newest wish waits. Everything else glides a tenth of the
way a chunk (the lines' losses a twentieth), and is drawn as a straight line inside the
chunk, never a step at its edge; after 226 chunks every glide is set to its goal and the
drawing stops. The join's sine glides and its cosine is worked out from it, so the matrix
loses nothing on the way. A dial's move is taken up on every fourth chunk.

*A key pressed.* A tank or a set of coils that is being left is fed no more, keeps its
lines and its losses and rings out as it would have: untouched for 100 ms, then down by a
twentieth a chunk. Nothing is ever left to ring without its category's own loss, and what
was empty starts at the new place at once. The old place goes on being fed and heard
while the new one says nothing yet: into Spring for 1.1 trips + pre-delay + 12 ms, since
a coil is silent until the sound has crossed it; out of Gated and Reverse, which have
nothing that could ring out, for 60 ms. The Plate's chirp, which sits on the way in,
waits for that too.

**Rest.** When nothing over 1e-6 has gone in or come round for as long as the
longest way through (farthest tap + diffuser + longest line, or PRE-DELAY and two trips of
the coils, + 24 chunks), the unit
empties itself and dozes: input x dry share. The longest way of all the places there are
while it waits, the old, the new and the one that is wished for: a Reverse made longer
while it swelled was cut off at -13 dB before. It does not rest on a wish it has not taken
up. The check looks at one line a chunk and only while the input is quiet, so a tail costs
what the sound does.

It wakes at a sample that is over 1e-6 once MIX has let it in, so neither an amp's hiss
nor a bay with MIX at 0 keeps it up, and that sample is heard at full wet: nothing fades
in. Asleep it is not worked out again when a dial moves, only marked, and stands on its
dials when something wakes it: a curve over a bay that is switched off, or over a silent
track, costs as good as nothing (it was 25,000 to 47,000 instructions a block). MIX is the
one dial that matters to what goes by: it lands if nothing does, and if something does the
unit gets up and glides.

`rings_s` says how long it can be heard after the last sound: PRE-DELAY, 80 dB at TIME or
at the bottom's time if that is longer, and half a second to get through; for a gate and a
swell, TIME and EDGE.

**The generator** for places, waits, pickups and taps, all worked out in `new`:
state += 0x9E3779B97F4A7C15; z = state; z = (z ^ z >> 30) x 0xBF58476D1CE4E5B9;
z = (z ^ z >> 27) x 0x94D049BB133111EB; z ^ z >> 31; a unit number is its top 53
bits. A category's tables start from (seed x 0x51ED270B) ^ (category << 40). The
tables above are its output, rounded; `the_tables_are_pinned` holds them.

## The cost, and what holds it

Counted, not timed: instructions retired a stereo frame on a 64-bit ARM core, 128
frame blocks, pink noise in, everything else at rest.

| | Room | Hall | Dome | Plate | Spring | Gated | Reverse |
|---|---|---|---|---|---|---|---|
| measured, sound or tail | 470 | 469 | 490 | 543 | 731 | 485 | 476 |
| **the budget** | **520** | **520** | **540** | **620** | **920** | **540** | **520** |
| dearest settings, standing still | 634 | 626 | 642 | 806 | 792 | 717 | 711 |
| every dial moving at once | 1,067 | 1,065 | 1,392 | 1,547 | 1,133 | 1,477 | 1,442 |
| 100 ms after the dearest key, the mean | 1,164 | 1,152 | 1,187 | 1,355 | 1,353 | 1,093 | 1,066 |
| 96 kHz | 301 | 298 | 306 | 335 | 423 | 314 | 297 |
| 192 kHz | 175 | 176 | 179 | 195 | 237 | 178 | 172 |

- **Standing still, anything: 950. Every dial moving, or a key pressed: 1,600.
  Asleep: 25.** The plate the suite has today takes about 1,180 for ever; asleep this
  one took 5, and 16 to 21 with the copy in and out around it. The figure for a key is the
  mean of the 100 ms after it, and so is the limit. The one block in which the new place is
  worked out is dearer: 1,790 a frame in a block of 128, 2,360 in one of 32, both from
  Spring to Plate. That is once a key and not once a block.
- **Even.** At 48 kHz and 32 frame buffers 90 blocks in 100 were within 1 percent of the
  middle one, and within 9 in Spring, whose slower clock does not divide 32. A block that
  is shorter than a chunk cannot be even: see "Frames and rates".
- **Many.** Seventy bays of all seven kinds, all sounding, took 245 to 295 cycles
  a frame each, caches included: about a quarter of one core of 4 GHz at 48 kHz. That
  was the first kernel. The one that ships holds a fifth more in its lines and was not timed
  again, because the count of instructions is what the test holds.
- **A hundred, counted**: every place in turn, all sounding, at 48 kHz: 54,200 instructions
  a frame for all of them, 542 each, and 56,700 in the dearest block of 128. 234 MB.
- **Memory: 2,151,000 bytes an instance at 48 kHz, 2,155,608 at the most; the
  budget is 2,200,000.** Send ring 1.06 MB, lines 0.84, diffuser 0.20,
  springs 0.03. All of it is written once in `new`, on the thread that loads.
- **No heap, no lock, no free** in `process`, `set`, `land` or `clear`.

`the_verb_keeps_its_budget` (`units/verb.rs`, macOS, ignored, run alone in
release: it reads the process's own count of retired instructions,
`proc_pid_rusage` flavor 4, so nothing else may run in it) fails on any number
above, and on a 90th block of 32 frames over 1.1 times the middle one.
`the_verb_holds_two_megabytes` (always run) adds up its buffers and refuses more
than the budget, at 44.1, 48, 96 and 192 kHz.

    cargo test --release -p tangent --bin tangent -- the_verb_keeps_its_budget --ignored --nocapture --test-threads=1

## What must be true, each a test with the number in it

In `units/verb.rs` unless a file is named. "Measured" is the kernel that ships.
"Fails" is the change that turned the test red, once, before it was trusted (laws 3 to
17 and 19), or that must be seen to; if it stays green the test is too weak, and it is
the test that changes. Wet only means MIX 1, WIDTH 1, PRE-DELAY 0, LOW CUT off.

1. **The table is frozen** (`builtin_fx.rs`). Sixteen ids, symbols, steps and
   defaults, spelled out a second time in the test. Fails: renumber one.
2. **The start is one thing** (`units/verb_presets.rs`). `VERB_FACE_PARAMS`' defaults, `VerbParams::default()`
   and the preset "Sitting Room" are equal, all sixteen. Fails: move one default.
3. **TIME is the time it reads.** T60 of 500 to 1,000 Hz by backward integration, -5
   to -35 dB, at TIME 0.1, 0.5 and 0.7 against SIZE 0, 0.5 and 1: within 7 percent
   in Room, Hall, Dome, Plate; within 3 in Spring but for TIME 0.1 with SIZE 1,
   where a trip is a sixth of the whole and 25 is allowed, from -5 to -65 dB, because
   there 30 dB are two steps of a stair. Measured: 5.3, 1.9 and
   13. Fails: give every line the loss of the mean line (21).
4. **TONE and BASS are where they say.** At TONE 0.25, 0.5 and 0.75 the octave at TONE
   lasts 0.47 to 0.59 of TIME (in the Spring from noon up: under it the two octaves are
   nearly one) and the octave at 700 Hz lasts within 6 percent of TIME; the octave at 63
   Hz lasts within 22 percent of TIME x 4^(BASS - 0.5) x the category's at BASS 0 and 1,
   within 9 at noon. Measured 0.49 to 0.58; 3.9; +18 to -16; 6.5. Fails: solve the
   middle's gain as if the top's pole did nothing at 700 Hz (18 off the middle).
5. **It is as loud whatever is turned.** Pink noise 80 Hz to 10 kHz, wet only: all
   seven within 0.3 dB of their mean at noon; TIME, SIZE and, where there is a tail,
   BASS from end to end move none by more than 0.9 dB; DISTANCE 1.4; TONE 2.0. Measured:
   0.08, 0.43, 0.56, 0.52, 0.95, 1.45. Fails: take the tail's power for 1 (1.5 at noon).
   Taking it at one pitch instead of three moves nothing by more than 0.5 dB, so the
   three are worth little; they stay because they cost nothing.
6. **It has no colour of its own.** The spread of the tail's spectrum in dB, decay
   undone and tone taken out by third octaves, the mean of both ears and five octaves;
   noise reads 5.6. At noon Room under 6.6, Hall 7.0, Plate 7.3, Dome 8.4, Gated 6.3,
   Reverse 6.4; Room at TIME 0.8 under 7.6 and at 1 under 10.4, Hall and Plate at 0.75
   under 8.2 and 8.6. Measured 6.0, 6.4, 6.6, 7.8, 5.4, 5.9; 7.0, 9.7, 7.7, 8.0. Fails:
   the lines the first kernel had, or the two halves of the tank not joined. Putting the
   lines' places in order, or feeding only half of them, does not show here any more:
   the length of the lines is what counts.
7. **It is thick and does not flutter.** Echo density (25 ms window, 1 is noise), over
   20 ms, both ears and four SIZEs: 0.88 or more at 200 ms in all but Spring, 0.90 or more
   at 50 ms in Room, Plate and Gated, 0.88 over the middle of gates and swells of a
   second and two; no repeat in the envelope from 8 to 250 ms over
   0.25 in the four tanks. Measured 0.91, 0.91, 0.91, 0.17. The Dome is measured with ECHO
   at 0: its returns are single arrivals and meant to be. Fails: leave the third stage of the
   diffuser without its waits (Gated 0.23 at 50 ms); 160 taps whatever TIME is (0.65 in a
   Reverse of 2 s).
   *The Dome comes round:* at rest its first return stands 4 dB or more over the tail about
   it. Measured 5.0. Fails: ECHO at rest at 0.35 (1.7).
   *A spring speaks from the middle:* in its first 3 ms neither ear is a decibel ahead.
   Measured 0.1. Fails: the left coil the shortest (4 to 8). And its three coils are three,
   and SIZE their trip, with SIZE and CHIRP both at 0. Fails: let the allpasses be longer
   than the trip (15 ms for 12, and one flutter).
   *More CHIRP is later:* 2.7, 3, 3.4 and 4 kHz each come later at every step of the dial,
   and within 2 ms of it at 44.1 kHz. Measured 1.2. Fails: one pole pushed on past noon.
8. **The Plate has no hole.** In 10 ms steps, averaged over nine SIZEs round noon,
   no step of the first 200 ms rises more than 0.6 dB over the one before it after
   20 ms. Measured 0.04. Fails: the first cluster alone at the same power (1.9).
9. **A gate shuts and a reverse breaks.** At noon and at SHAPE 0.1 and 0.9, averaged
   over nine SIZEs: from a quarter to 0.85 of TIME the level moves by 0.6 of what
   SHAPE reads, within 1.7 dB in Gated and 3.2 in Reverse (whose top opens as it
   comes); 60 ms after TIME + EDGE it is 52 dB under its top in Gated and 43 in
   Reverse; 0.2 s later it is exact zeros. Measured 0.8 and 2.1; 60 and 54. Neither
   has a threshold: a hit 40 dB quieter gives the same tail 40 dB quieter, to 0.05 dB
   up to TIME + EDGE and to 0.5 in what is left after it. Fails: leave a tank fed in
   those two (36 dB under the top). And what rises comes to its top by 20 ms and a quarter
   of EDGE after TIME, on the glass too. Fails: carry the lean on through the edge (390 ms
   late).
10. **Still means still.** MOTION 0: a held 1 kHz comes out with less than 0.02
    cents of wobble. MOTION 0.25: under 0.3 rms; 0.5: under 1.5. Measured 0.00,
    0.10, 0.57. Fails: leave the sines a depth of 0.05 ms at 0 (0.10).
11. **The buffer cannot be heard.** Blocks of 1, 17, 64, 441 and 4,096 give the bits
    of 512 in all seven, with MOTION and DRIVE up; and 1, 64, 256, 512 and 4,096
    agree when the category, SIZE and MIX change together at frame 8,192. Fails:
    let the count of chunks move on with every call.
12. **Nor can the rate.** 44.1, 88.2, 96 and 192 against 48 kHz, octaves at 125,
    500, 2k, 4k and 8k: level within 0.6 dB, decay within 3 percent in the four tanks,
    8 in Spring, 10 in Gated and Reverse over the mean of eight SIZEs (one click into a tail
    with an end says little about a decay it has not got). Measured 0.26, 1.3, 4.2, 4.1.
    Fails: leave the half-band out.
13. **Nothing ticks, nothing drops out, nothing bursts.** Three held low notes; the
    loudest 5 ms over 5 kHz against the wet level, wet only. All 42 category changes
    under -64 dB, every dial thrown from 0.15 to 0.85 and to its very ends under -60, DRIVE
    as far as 0.5 (its own overtones). Measured -65 (Room to
    Plate) and -65 (TONE let go in the Spring), most -70 to -90. Under noise a key never
    leaves a dip deeper than 11 dB, nor one of 6 dB for more than 40 ms. Measured 6.5 and
    10. And under bright noise neither a key nor a dial thrown from end to end is louder
    than the louder of its two settings by more than 3.5 dB in any 50 ms over 30 Hz, or
    by a factor of 1.45 in its peak; TIME pulled down by no more than 1 dB. Measured 3.3
    (TIME up in the Hall), 1.44, 0.04. Fails: move the lines' lengths without the fade
    (-25); let the Plate's chirp in while the old place still sounds (-60); let the old place
    go at once on the way into Spring (a dip of 38); put the
    loudness gain behind the tank (3.0 dB for TIME pulled down); read a drifting line
    through one window (peaks 2.9 times as high).
    *A dial that lets go takes nothing with it:* a hit just after DRIVE is turned off has its
    reverb to 0.8 dB. Measured 0.3. Fails: slide its gain to 0 (15 under for 60 ms).
    *A moving dial does not turn it down:* under noise the level stays within 0.6 dB while
    SIZE, PRE-DELAY or a gate's TIME moves for two seconds, and a ringing tail is within 2 dB
    of one nobody touched. Measured 0.43 and 1.9. Fails: fade in straight lines (1.2 and 5.3).
    *A chirp let go does not zip:* the Plate's CHIRP thrown under two low notes leaves 40 dB
    less over them than they are. Measured 44. Fails: slide it like every other dial (-22).
    A dial turned while it sounds lands where a fresh unit with that setting stands: a
    click differs by less than -70 dB, for TIME, SIZE, TONE, PRE-DELAY, ECHO, CHIRP and
    SHAPE in all seven. Fails: leave TIME out of what moves the places (-13 dB).
14. **MIX cannot cut a tail, and the dry is the dry.** MIX from 0.5 to 0 after a
    sound: 0.1, 0.4 and 0.8 s later the tail is what it would have been, to 0.05 dB.
    At MIX 0 with the tail over, the bits of the input. Up to noon the dry is
    multiplied by exactly 1. Fails: put the wet share on the way out.
15. **It rests and it wakes.** After half a second of noise at noon the last sample
    that is not zero comes within 2.2 x TIME + 0.5 s (measured 1.4 Room, 3.9 Hall,
    9.5 Dome, 4.2 Plate, 4.2 Spring, 0.38 Gated, 0.64 Reverse) and not before 1.5 x TIME;
    then exact zeros; and a click into the sleeping unit gives the bits a fresh one
    gives, MOTION at 0. Fails: judge the end on the output instead of the lines, or do
    not wait for what is under way.
    *Never on a tail that is still coming:* over 44 turns of TIME and PRE-DELAY while a swell
    or a gate is on its way, nothing louder than -80 dBFS is left out. Measured -94. Fails:
    work the wait out from the places as they were (-20, and -13 at the worst).
    *Never round for nothing:* every category rests with the dials at their ends, the Plate at
    CHIRP 0 after very loud noise too, and a key leaves no tank and no coils running. Fails:
    run a wire as an allpass; leave a glide where 1e-5 of it is to go.
    *Asleep it is left alone:* no plan is made for a dial that moves, hiss at -130 dB and
    MIX at 0 wake nobody, and MIX turned up under a sound glides. Fails: each of the three.
    *It says how long it rings:* when `rings_s` is over nothing louder than -80 dBFS is left.
    Measured -99. Fails: leave out that the bottom outlasts TIME (-65).
16. **Nothing breaks it.** 280 random corners (every dial at 0 or 1) one after
    another under noise: finite, peaks under 3 times the input's (measured 1.6; 3.1 with
    another noise). Not a number, infinity and 1e30 in: every sample after the last of them
    is finite, and it is silent within 8 s. Fails: drop the guard.
17. **It folds and it is stereo.** Same sound in both ears: no third octave of the
    mono sum more than 5 dB under the sides' mean (measured 4.0, Plate at 2.5 kHz).
    A sound on the left alone comes out of the right within 4 dB, likeness under 0.6
    (Spring 8 dB and 0.93; measured 1.0 and 0.21, 4.8 and 0.82). A one-channel bay is
    processed, not passed: it gets half the sum. Fails: turn lines over in neither ear.
18. **No heap** (`rt_alloc.rs:326`, which walks the table and needs nothing new).
19. **The picture is the sound.** `picture`'s middle line falls to -60 dB below its
    start at PRE-DELAY + TIME within one column, in the five that decay; the corner
    of Gated and Reverse stands at PRE-DELAY + TIME; before PRE-DELAY there is nothing.
    In the Dome that takes a back that starts 10 - 10 DISTANCE dB under the front and falls
    so that the two together are 60 dB down at TIME: with 1.05 of TIME for the back alone
    they would be 64 down. Fails: draw TIME alone; draw the back by itself; let a short
    Reverse go on rising after it has broken, as the first kernel's picture did.
    Its other two lines fall as 4 kHz and 125 Hz do in the ear, to 0.35 of an octave of time,
    over 31 settings. Measured 0.26 and 0.28. Fails: draw the top as T / (1 + (4000 / TONE)^2),
    which is two octaves short in the Spring.
20. **The face draws the kernel's own maps**: `faces_verb`'s path, dials and category
    words are the unit's (`builtin_fx.rs`), its noons of TIME and its spans the kernel's
    (`units/verb_face.rs`).

**And as one plugin**, the app, the host's roads and the engine together
(`engine_bridge/tests/verb_whole.rs`; the picker in `tangent-ui/src/app_verb_tests.rs`):

21. **It goes in anywhere.** Its name typed into the picker puts it in the bay the picker
    was opened on, a track's first rack or its second, a folder's, a pad's, a return's, the
    master's; its window opens on that bay, and a key pressed there is asked of that bay
    and no other. Fails: leave it out of the picker's list.
22. **A fresh one is Sitting Room** in all six, by its numbers and by its name, and the
    glass has the kernel's own tail. A preset read off its file, a key and Init each land
    whole; taken out of its bay, one Cmd+Z brings it back on the dials it had. Fails: send
    the face no picture.
23. **It is heard, and the file hears what the desk does.** Every source ends at 1.0 s; from
    1.2 to 1.4 s the hall stands at -49 dB on a track, -49 on a folder, -51 on a pad, -52 on
    a return and -42 on the master, where the desk without it is at zero, and the export is
    the desk's own samples. Fails: make the unit a wire.
24. **A song is saved, opened and played the same**, to the bit: five of them in five
    places, a curve on a MIX, one out of circuit.
25. **An export at another rate is the same space.** The hall's tail at 44.1, 88.2, 96 and
    192 kHz against 48, tenth of a second by tenth of a second: 0.19 dB apart at the most.
    Fails: tell the kernel 48 kHz always (1.8 dB up at 44.1).
26. **Out of circuit it is a wire to the bit**, and it comes back with nothing old in it,
    whether a dial was turned meanwhile or not, and then sounds as one that never heard what
    came before. Fails: leave what rang in it (0.019 comes out into silence).
    **A long tail rings out on a stopped desk**, in each of the five places, until it is under
    -76 dB. Fails: stop the rack at eight seconds as ever (a Winter Cistern on a track ends
    dead at -70).
27. **A hundred in one song.** Four in a row on each of twenty-five tracks, all 33 places in
    turn: none is refused, every track rings on, and two renders are one file.

## The starting preset

**Sitting Room**: Room, 700 ms, 7.0 m, 8.0 ms before it, half as long at 7.0 kHz,
BASS 1.00x, the lows under 87 Hz kept out, DISTANCE 40%, no DRIVE, no MOTION, WIDTH
80%, MIX 20% (the wet 12 dB down, the dry untouched). It adds 0.1 dB to a mix. It is the
table of defaults, so a fresh bay, an Init and the preset are one sound, and a preset
that leaves a dial at rest writes it all the same.

## The factory presets

33, in `units/verb_presets.rs`, in this order. Every setting is written into every
file (`factory::Sound::values`), the ones at rest too. The names and lines are ours,
plain letters, none over 24 and 100 characters. The menu's seven groups are the panel's
seven keys: a preset's group is read off its own CATEGORY, so it cannot be filed under
one and sound like another.

Voiced by measurement, not by ear: each was rendered on a voice, a snare, chords and
low notes and held against its own line, and 18 were changed for it ("What building it
changed" says which). The ear has the last word on every number but the first row's.

**Room** (`kind` 0/6 = 0)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Sitting Room | 0.50 | 0.50 | 0.20 | 0.50 | 0.50 | 0.40 | 0.40 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.80 | 0.25 |
| Coat Cupboard | 0.12 | 0.05 | 0.00 | 0.20 | 0.35 | 0.50 | 0.10 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.40 | 0.30 |
| Boot Room | 0.38 | 0.22 | 0.10 | 0.85 | 0.30 | 0.60 | 0.30 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.80 | 0.33 |
| Back Stairwell | 0.83 | 0.38 | 0.35 | 0.68 | 0.40 | 0.68 | 0.75 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.60 | 0.30 |
| Long Barn | 0.70 | 0.85 | 0.25 | 0.55 | 0.62 | 0.30 | 0.55 | 0.50 | 0.50 | 0.50 | 0.40 | 0.35 | 0.00 | 1.00 | 0.32 |
| Attic in the Rain | 0.55 | 0.35 | 0.20 | 0.12 | 0.62 | 0.40 | 0.65 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.80 | 0.30 |

- **Sitting Room**: "one plain room at home, heard a little: for anything, and the place
  to start from". TIME 700 ms, SIZE 7.0 m, PRE-DELAY 8.0 ms, TONE 7.0 kHz, BASS 1.00x,
  LOW CUT 87 Hz, DISTANCE 40%, WIDTH 80%, MIX 20%.
- **Coat Cupboard**: "small, dead and close: for speech, or a guitar that went in too
  dry". TIME 244 ms, SIZE 2.7 m, PRE-DELAY 0.0 ms, TONE 3.0 kHz, BASS 0.81x, LOW CUT 126
  Hz, DISTANCE 10%, WIDTH 40%, MIX 26%.
- **Boot Room**: "tile and a low ceiling: for the crack on a snare or a hand clap". TIME
  502 ms, SIZE 3.9 m, PRE-DELAY 2.0 ms, TONE 14.6 kHz, BASS 0.76x, LOW CUT 183 Hz,
  DISTANCE 30%, WIDTH 80%, MIX 30%.
- **Back Stairwell**: "a loudspeaker three floors up and a microphone at the door: for a
  voice or a saxophone". TIME 1.75 s, SIZE 5.5 m, PRE-DELAY 24 ms, TONE 10.2 kHz, BASS
  0.87x, LOW CUT 246 Hz, DISTANCE 75%, WIDTH 60%, MIX 26%.
- **Long Barn**: "old boards, a high roof, pushed a little: for the whole drum kit at
  once". TIME 1.22 s, SIZE 14 m, PRE-DELAY 12 ms, TONE 7.8 kHz, BASS 1.18x, LOW CUT 60
  Hz, DISTANCE 55%, DRIVE 35%, WIDTH 100%, MIX 29%.
- **Attic in the Rain**: "low, soft and dark, blankets on everything: for nylon strings
  or a felt piano". TIME 804 ms, SIZE 5.1 m, PRE-DELAY 8.0 ms, TONE 2.4 kHz, BASS 1.18x,
  LOW CUT 87 Hz, DISTANCE 65%, WIDTH 80%, MIX 26%.

**Hall** (`kind` 1/6 = 0.166667)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Town Hall at Ten | 0.50 | 0.50 | 0.30 | 0.50 | 0.50 | 0.40 | 0.50 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.90 | 0.28 |
| Matinee Seats | 0.38 | 0.35 | 0.35 | 0.65 | 0.50 | 0.40 | 0.15 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.90 | 0.27 |
| House Lights Down | 0.66 | 0.60 | 0.42 | 0.38 | 0.70 | 0.40 | 0.60 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 1.00 | 0.30 |
| School Assembly | 0.30 | 0.18 | 0.15 | 0.60 | 0.35 | 0.62 | 0.35 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.60 | 0.30 |
| Snow on the Skylight | 0.82 | 0.80 | 0.50 | 0.12 | 0.60 | 0.40 | 0.90 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.35 | 1.00 | 0.36 |

- **Town Hall at Ten**: "the plain hall, two seconds: for strings, a choir, whatever
  should stand further back". TIME 2.00 s, SIZE 40 m, PRE-DELAY 18 ms, TONE 6.0 kHz,
  BASS 1.00x, LOW CUT 87 Hz, DISTANCE 50%, WIDTH 90%, MIX 24%.
- **Matinee Seats**: "near the front, the stage still in focus: for a piano or a small
  group". TIME 1.43 s, SIZE 29 m, PRE-DELAY 24 ms, TONE 8.6 kHz, BASS 1.00x, LOW CUT 87
  Hz, DISTANCE 15%, WIDTH 90%, MIX 23%.
- **House Lights Down**: "warm, wide and three seconds long: for a ballad once everybody
  has sat down". TIME 3.12 s, SIZE 49 m, PRE-DELAY 35 ms, TONE 4.3 kHz, BASS 1.32x, LOW
  CUT 87 Hz, DISTANCE 60%, WIDTH 100%, MIX 26%.
- **School Assembly**: "a boxy hall, a hard floor and a stage at one end: for brass,
  claps and a gang of voices". TIME 1.15 s, SIZE 21 m, PRE-DELAY 4.5 ms, TONE 7.6 kHz,
  BASS 0.81x, LOW CUT 197 Hz, DISTANCE 35%, WIDTH 60%, MIX 26%.
- **Snow on the Skylight**: "long, dark and nearly still: for pads and slow guitars that
  ought to blur". TIME 4.86 s, SIZE 75 m, PRE-DELAY 50 ms, TONE 2.1 kHz, BASS 1.15x, LOW
  CUT 87 Hz, DISTANCE 90%, MOTION 35%, WIDTH 100%, MIX 34%.

**Dome** (`kind` 2/6 = 0.333333)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Library Reading Room | 0.30 | 0.50 | 0.25 | 0.45 | 0.50 | 0.40 | 0.40 | 0.52 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.80 | 0.26 |
| Observatory Floor | 0.50 | 0.62 | 0.35 | 0.50 | 0.50 | 0.40 | 0.50 | 0.80 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 1.00 | 0.28 |
| Station Concourse | 0.42 | 0.80 | 0.40 | 0.75 | 0.35 | 0.62 | 0.65 | 0.88 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 1.00 | 0.33 |
| Winter Cistern | 0.85 | 0.45 | 0.50 | 0.20 | 0.72 | 0.25 | 0.85 | 0.60 | 0.50 | 0.50 | 0.40 | 0.00 | 0.50 | 1.00 | 0.36 |

- **Library Reading Room**: "a low dome over books, its echo only just there: for a
  voice or a piano". TIME 2.87 s, SIZE 25 m, PRE-DELAY 12 ms, TONE 3.0 kHz, BASS 1.00x, LOW
  CUT 87 Hz, DISTANCE 40%, ECHO 52%, WIDTH 80%, MIX 21%.
- **Observatory Floor**: "the sound goes round and comes back to you: for one flute, one
  voice, one note at a time". TIME 5.00 s, SIZE 32 m, PRE-DELAY 24 ms, TONE 3.5 kHz,
  BASS 1.00x, LOW CUT 87 Hz, DISTANCE 50%, ECHO 80%, WIDTH 100%, MIX 24%.
- **Station Concourse**: "tile, glass and a long way up: for announcements, or a snare
  that should turn heads". TIME 4.01 s, SIZE 47 m, PRE-DELAY 32 ms, TONE 7.0 kHz, BASS
  0.81x, LOW CUT 197 Hz, DISTANCE 65%, ECHO 88%, WIDTH 100%, MIX 30%.
- **Winter Cistern**: "brick, black water and thirteen seconds: for drones and single
  low notes". TIME 13.20 s, SIZE 23 m, PRE-DELAY 50 ms, TONE 1.5 kHz, BASS 1.36x, LOW
  CUT 50 Hz, DISTANCE 85%, ECHO 60%, MOTION 50%, WIDTH 100%, MIX 34%.

**Plate** (`kind` 3/6 = 0.500000)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Ten Past Nine | 0.48 | 0.50 | 0.40 | 0.60 | 0.50 | 0.62 | 0.40 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 1.00 | 0.28 |
| Shop Window | 0.25 | 0.40 | 0.00 | 0.90 | 0.30 | 0.68 | 0.40 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 0.80 | 0.33 |
| Twenty to One | 0.74 | 0.50 | 0.55 | 0.25 | 0.65 | 0.40 | 0.40 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.00 | 1.00 | 0.32 |
| Corrugated Shed | 0.35 | 0.08 | 0.12 | 0.95 | 0.10 | 0.78 | 0.40 | 0.50 | 0.85 | 0.50 | 0.40 | 0.00 | 0.00 | 0.50 | 0.38 |
| Canal at Dawn | 0.62 | 0.80 | 0.30 | 0.50 | 0.50 | 0.40 | 0.40 | 0.50 | 0.50 | 0.50 | 0.40 | 0.00 | 0.85 | 1.00 | 0.34 |

- **Ten Past Nine**: "the everyday plate, held back behind the words: for a lead voice".
  TIME 1.89 s, SIZE 2.0 m, PRE-DELAY 32 ms, TONE 9.6 kHz, BASS 1.00x, LOW CUT 197 Hz,
  CHIRP 50%, WIDTH 100%, MIX 24%.
- **Shop Window**: "one second, bright and all at the front: for a snare or a strummed
  acoustic". TIME 1.00 s, SIZE 1.6 m, PRE-DELAY 0.0 ms, TONE 16.7 kHz, BASS 0.76x, LOW
  CUT 246 Hz, CHIRP 50%, WIDTH 80%, MIX 30%.
- **Twenty to One**: "long, dark and late: for a ballad sung close to the microphone".
  TIME 3.89 s, SIZE 2.0 m, PRE-DELAY 61 ms, TONE 4.0 kHz, BASS 1.23x, LOW CUT 87 Hz,
  CHIRP 50%, WIDTH 100%, MIX 29%.
- **Corrugated Shed**: "a small thin sheet, all top and no body: for shakers, claps and
  a rhythm guitar". TIME 1.32 s, SIZE 0.8 m, PRE-DELAY 2.9 ms, TONE 18.2 kHz, BASS
  0.57x, LOW CUT 355 Hz, CHIRP 85%, WIDTH 50%, MIX 37%.
- **Canal at Dawn**: "wide and gently moving: for an electric piano or a held string
  chord". TIME 2.79 s, SIZE 3.7 m, PRE-DELAY 18 ms, TONE 8.0 kHz, BASS 1.00x, LOW CUT 87
  Hz, CHIRP 50%, MOTION 85%, WIDTH 100%, MIX 32%.

**Spring** (`kind` 4/6 = 0.666667)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Open Garage | 0.48 | 0.50 | 0.20 | 0.50 | 0.50 | 0.66 | 0.40 | 0.50 | 0.50 | 0.50 | 0.40 | 0.15 | 0.00 | 0.50 | 0.28 |
| Slack Water Pier | 0.60 | 0.62 | 0.00 | 0.72 | 0.50 | 0.74 | 0.40 | 0.50 | 0.85 | 0.50 | 0.40 | 0.65 | 0.00 | 0.60 | 0.36 |
| Beach Kiosk | 0.18 | 0.08 | 0.00 | 0.30 | 0.50 | 0.85 | 0.40 | 0.50 | 0.35 | 0.50 | 0.40 | 0.40 | 0.00 | 0.10 | 0.33 |
| Organ Loft | 0.68 | 0.75 | 0.15 | 0.35 | 0.50 | 0.50 | 0.40 | 0.50 | 0.25 | 0.50 | 0.40 | 0.00 | 0.30 | 0.80 | 0.32 |
| Power Cut | 0.75 | 0.90 | 0.00 | 0.60 | 0.50 | 0.85 | 0.40 | 0.50 | 0.65 | 0.50 | 0.40 | 0.40 | 0.00 | 0.90 | 0.47 |

- **Open Garage**: "the plain spring: for a clean guitar that was recorded without one".
  TIME 1.89 s, SIZE 35 ms, PRE-DELAY 8.0 ms, TONE 2.6 kHz, BASS 1.00x, LOW CUT 228 Hz,
  CHIRP 50%, DRIVE 15%, WIDTH 50%, MIX 24%.
- **Slack Water Pier**: "driven until it splashes: for low strings picked hard, loud and
  wet". TIME 2.64 s, SIZE 45 ms, PRE-DELAY 0.0 ms, TONE 4.8 kHz, BASS 1.00x, LOW CUT 307
  Hz, CHIRP 85%, DRIVE 65%, WIDTH 60%, MIX 34%.
- **Beach Kiosk**: "a very small spring in a very small box: for a voice or an organ on
  an old wireless". TIME 824 ms, SIZE 15 ms, PRE-DELAY 0.0 ms, TONE 1.5 kHz, BASS 1.00x,
  LOW CUT 460 Hz, CHIRP 35%, DRIVE 40%, WIDTH 10%, MIX 30%.
- **Organ Loft**: "long, soft and slow to speak: for an organ or a reed piano". TIME
  3.29 s, SIZE 59 ms, PRE-DELAY 4.5 ms, TONE 1.7 kHz, BASS 1.00x, LOW CUT 126 Hz, CHIRP
  25%, MOTION 30%, WIDTH 80%, MIX 29%.
- **Power Cut**: "no bottom, all splash, four seconds: for one drum hit thrown into the
  dark". TIME 4.00 s, SIZE 80 ms, PRE-DELAY 0.0 ms, TONE 3.4 kHz, BASS 1.00x, LOW CUT
  460 Hz, CHIRP 65%, DRIVE 40%, WIDTH 90%, MIX 47%.

**Gated** (`kind` 5/6 = 0.833333)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Lift Doors | 0.50 | 0.50 | 0.00 | 0.60 | 0.50 | 0.40 | 0.40 | 0.50 | 0.50 | 0.50 | 0.15 | 0.50 | 0.00 | 1.00 | 0.36 |
| Concrete Underpass | 0.70 | 0.80 | 0.10 | 0.42 | 0.70 | 0.40 | 0.40 | 0.50 | 0.50 | 0.62 | 0.30 | 0.60 | 0.00 | 1.00 | 0.32 |
| Shutter at Eight | 0.18 | 0.25 | 0.00 | 0.50 | 0.65 | 0.30 | 0.40 | 0.50 | 0.50 | 0.35 | 0.35 | 0.20 | 0.00 | 0.80 | 0.31 |
| Ferry Ramp | 0.75 | 0.60 | 0.30 | 0.40 | 0.50 | 0.40 | 0.40 | 0.50 | 0.50 | 0.20 | 0.85 | 0.00 | 0.00 | 1.00 | 0.30 |

- **Lift Doors**: "full, level, and then shut: for a snare or a tom". TIME 250 ms, SIZE
  10 m, PRE-DELAY 0.0 ms, TONE 8.1 kHz, BASS +0.0 dB, LOW CUT 87 Hz, SHAPE +0.0 dB, EDGE
  4.6 ms, DRIVE 50%, WIDTH 100%, MIX 34%.
- **Concrete Underpass**: "big, squashed and swelling until it stops: for toms and a
  slow backbeat". TIME 435 ms, SIZE 19 m, PRE-DELAY 2.0 ms, TONE 5.2 kHz, BASS +2.4 dB,
  LOW CUT 87 Hz, SHAPE +5.8 dB, EDGE 10 ms, DRIVE 60%, WIDTH 100%, MIX 29%.
- **Shutter at Eight**: "a tenth of a second, felt more than heard: for a thin kick, a
  bass or a rhythm part". TIME 103 ms, SIZE 5.9 m, PRE-DELAY 0.0 ms, TONE 6.5 kHz, BASS
  +1.8 dB, LOW CUT 60 Hz, SHAPE -7.2 dB, EDGE 14 ms, DRIVE 20%, WIDTH 80%, MIX 28%.
- **Ferry Ramp**: "slopes off and closes softly: for a voice that needs a room and no
  tail". TIME 500 ms, SIZE 12 m, PRE-DELAY 18 ms, TONE 4.9 kHz, BASS +0.0 dB, LOW CUT 87
  Hz, SHAPE -14.4 dB, EDGE 218 ms, WIDTH 100%, MIX 26%.

**Reverse** (`kind` 6/6 = 1.000000)

| Name | `time` | `size` | `predelay` | `tone` | `bass` | `low_cut` | `distance` | `echo` | `chirp` | `shape` | `edge` | `drive` | `motion` | `width` | `mix` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Tide up the Slipway | 0.67 | 0.50 | 0.00 | 0.60 | 0.50 | 0.60 | 0.40 | 0.50 | 0.50 | 0.50 | 0.30 | 0.00 | 0.00 | 1.00 | 0.40 |
| Fog off the Field | 0.95 | 0.70 | 0.10 | 0.20 | 0.50 | 0.40 | 0.40 | 0.50 | 0.50 | 0.30 | 0.80 | 0.00 | 0.00 | 1.00 | 0.70 |
| Swing Door | 0.27 | 0.30 | 0.00 | 0.70 | 0.50 | 0.66 | 0.40 | 0.50 | 0.50 | 0.75 | 0.10 | 0.30 | 0.00 | 0.80 | 0.38 |
| Lamps Coming On | 0.89 | 0.50 | 0.00 | 0.85 | 0.50 | 0.70 | 0.40 | 0.50 | 0.50 | 0.65 | 0.20 | 0.00 | 0.00 | 1.00 | 0.42 |

- **Tide up the Slipway**: "comes in behind a word and breaks: for the end of a line, or
  a copy moved early". TIME 801 ms, SIZE 15 m, PRE-DELAY 0.0 ms, TONE 6.6 kHz, BASS +0.0
  dB, LOW CUT 183 Hz, SHAPE +30.0 dB, EDGE 10 ms, WIDTH 100%, MIX 39%.
- **Fog off the Field**: "slow and dark, with no edge to it: for guitars and pads that
  never quite begin". TIME 1.74 s, SIZE 23 m, PRE-DELAY 2.0 ms, TONE 2.2 kHz, BASS +0.0
  dB, LOW CUT 87 Hz, SHAPE +20.4 dB, EDGE 166 ms, WIDTH 100%, MIX 74%.
- **Swing Door**: "a quarter of a second, all of it at the end: for a drum pulled
  backwards". TIME 264 ms, SIZE 9.9 m, PRE-DELAY 0.0 ms, TONE 8.7 kHz, BASS +0.0 dB, LOW
  CUT 228 Hz, SHAPE +42.0 dB, EDGE 3.5 ms, DRIVE 30%, WIDTH 80%, MIX 37%.
- **Lamps Coming On**: "a second and a half of rising light: for the bar that leads into
  a chorus". TIME 1.47 s, SIZE 15 m, PRE-DELAY 0.0 ms, TONE 13.2 kHz, BASS +0.0 dB, LOW
  CUT 265 Hz, SHAPE +37.2 dB, EDGE 6.0 ms, WIDTH 100%, MIX 41%.

On a return the reverb is wanted alone: MIX is turned to 100% by hand and saved with the
session. No preset knows where it stands and none behaves differently there.

## The face

`tangent-ui/src/faces_verb.rs`, drawn with `face.rs`'s kit and the skin's own
surface; no colour is written into it. At its floor, 480 by 440:

```
+- Tangent Verb ----------------------------------------------------- x --+
|                                                                         |
| a reverb: rooms, halls, domes, plates, springs, gated and reverse       |
|                                                                         |
|+-----------------------------------------------------------------------+|
||  [ROOM]  |  HALL   |  DOME   ||   PLATE  | SPRING  ||  GATED  | REVERSE||
|+-----------------------------------------------------------------------+|
|+-----------------------------------------------------------------------+|
||!                                                  700 ms after 8.0 ms ||
||!   ######====                                                         ||
||!   ##||#########========                                              ||
||!   ##|||||###########==========                                       ||
||    10ms    100ms   300ms      700ms         1.5s                      ||
|+-----------------------------------------------------------------------+|
|       TIME           TONE             MIX       | DISTANCE              |
|       .---.          .---.           .---.      |    .-.                |
|      /  |  \        /  |  \         / \   \     |   ( | )               |
|      \     /        \     /         \     /     |    `-'                |
|       `---'          `---'           `---'      |    40%                |
|      700 ms         7.0 kHz           20%       |                       |
|                                                 |                       |
|  PRE-DELAY  LOW CUT   DRIVE   |   SIZE     BASS     MOTION   |  WIDTH   |
|     .-.       .-.      .-.    |    .-.      .-.       .-.    |   .-.    |
|    (\  )     ( | )    (\  )   |   ( | )    ( | )     (\  )   |  (  /)   |
|     `-'       `-'      `-'    |    `-'      `-'       `-'    |   `-'    |
|   8.0 ms     87 Hz     0%     |   7.0 m    1.00x      0%     |   80%    |
|                                                                         |
| [BYPASS]                                                                |
| PRESET [load...                              v] [name  ] [Save] [Init]  |
+-------------------------------------------------------------------------+
```

As it opens on a 14 inch laptop, about 640 by 580, with "Slack Water Pier" in it:

```
+- Tangent Verb ------------------------------------------------------------------------------ x --+
|                                                                                                  |
| a reverb: rooms, halls, domes, plates, springs, gated and reverse                                |
|                                                                                                  |
|+------------------------------------------------------------------------------------------------+|
||      [ ]     |    [___]   |     (^)     ||    |##|    |    eeee     ||     ##|   |    _./|     ||
||     ROOM     |    HALL    |    DOME     ||    PLATE   |  [SPRING]   ||    GATED  |   REVERSE   ||
|+------------------------------------------------------------------------------------------------+|
|+------------------------------------------------------------------------------------------------+|
||!                                                                                        2.64 s ||
||!      |##===|=                                                                                 ||
||!      |#####|##|==|=|==|                                                                       ||
||!      |#####|##|##|=|==|======                                                                 ||
||!      |#####|##|##|#|##|============                                                           ||
||!      |#####|##|##|#|##|##===============                                                      ||
||!      |#####|##|##|#|##|####=================                                                  ||
||!      |#####|##|##|#|##|#######==================                                              ||
||     20ms     200ms            1s           2s                4s                       8s       ||
|+------------------------------------------------------------------------------------------------+|
|         TIME                  TONE                  MIX          |     CHIRP                     |
|        .-----.               .-----.              .-----.        |     .---.                     |
|       /   |   \             /    /  \            /   |   \       |    /   / \                    |
|       \       /             \       /            \       /       |    \     /                    |
|        `-----'               `-----'              `-----'        |     `---'                     |
|        2.64 s                4.8 kHz                39%          |      85%                      |
|                                                                  |                               |
|  GOING IN                                |THE TAIL                                | OUT          |
|    PRE-DELAY     LOW CUT       DRIVE     |    SIZE         BASS         MOTION    |    WIDTH     |
|       .-.          .-.          .-.      |     .-.          .-.           .-.     |     .-.      |
|      (\  )        (  /)        ( | )     |    ( | )        ( | )         (\  )    |    ( | )     |
|       `-'          `-'          `-'      |     `-'          `-'           `-'     |     `-'      |
|     0.0 ms       307 Hz         65%      |    45 ms        1.00x          0%      |     60%      |
|                                                                                                  |
| [BYPASS]                                                                                         |
| PRESET [load...                                                        v] [name  ] [Save] [Init] |
+--------------------------------------------------------------------------------------------------+
```

**Measures.** `FACE_SIZES`: share (0.423, 0.59), floor (480, 440), ceiling (768,
704). Let W be the width and B the height left for the body once
`bypass_foot_height` and `preset_foot_height` are taken off; B is about 313, 453
and 577 points at the floor, as it opens and at the ceiling.
u = clamp((B - 313) / 140, 0, 1), t = clamp((B - 453) / 124, 0, 1).

| Row, top to bottom | Height, points | At 440 / 580 / 704 |
|---|---|---|
| keys | 34 + 14 u | 34 / 48 / 48 |
| glass | what is left, never under 70 | 83 / 158 / 249 |
| large dials and the category's own | 96 + 19 u + 19 t | 96 / 115 / 134 |
| captions of the small row, from u = 0.5 on | 14 | none / 14 / 14 |
| small dials | 76 + 12 u + 14 t | 76 / 88 / 102 |
| gaps between them, three | 8, or 10 from u = 0.5 on | 8 / 10 / 10 |

- *Keys:* a rail in `well` with a 3 point margin, seven equal keys, 8 points more
  after DOME and after SPRING: places, metal, time. The chosen key is on `raised` in
  `ink`, the rest engraved in the quiet ink held to the rail they are on
  (`quiet_ink`), words at 11 points through `fitted_word`. From a height of 44 each has
  its drawing over its word, 22 by 14 points, one line of 1.2: ROOM a room seen from
  its door; HALL a hall cut down its length, the seats going up in steps; DOME a half
  circle on a line; PLATE a sheet hung by two hooks from its frame; SPRING five turns
  of a sine; GATED a block that drops; REVERSE x cubed up to a drop. (HALL was to be
  a box with a step in it and PLATE a sheet with two hooks alone: at 22 points those
  are a flag and a plug.) Gestures and names for a screen reader are
  `face::segments`', an alt-click home included; the arrows walk it as one stop
  (`focused_gesture`), the key that is down, and Home and End go to its ends.
- *Large row:* TIME, TONE, MIX in three equal cells over the first 0.66 of W, a groove
  at 0.68, the category's own dials in two cells of 0.15 W after it, the first always
  in the first place: DISTANCE; DISTANCE, ECHO in the Dome; CHIRP; SHAPE, EDGE. All
  through `face::dial`; the own dials with `share` 0.72, the others 0.92, the small
  row's 0.88, every one with `typed: true`. (0.56 and 0.74 were the plan, and left the
  dials floating between their words.)
- *Small row:* PRE-DELAY, LOW CUT, DRIVE | SIZE, BASS, MOTION | WIDTH, seven equal
  cells and two grooves of 12 points: the order the sound goes. Captions GOING IN, THE
  TAIL, OUT. In Gated and Reverse MOTION is a dead dial that reads "still", and says
  why to a hand and to a screen reader.
- No dial is ever dropped. What gives, in order: the glass down to 70, the drawings
  and the captions, the size of the dials.

Hover words (`Dial::tip`): TONE "how bright the tail is: above this pitch it dies away
more than twice as fast";
BASS "how much longer the low notes last"; LOW CUT "keeps low notes out of the
reverb"; DISTANCE "from beside the player to the far wall: fewer first echoes, more
tail"; ECHO "how plainly the sound comes round the wall again"; CHIRP "how far the
pitches come apart on their way"; SHAPE "which way it leans while it is open", in
Reverse "how far it rises"; EDGE "how long it takes to shut"; MOTION "a slow drift in
the tail, still at 0"; DRIVE "how hard the reverb is pushed: thicker and rougher, but no
louder"; and the
REVERSE key "the swell starts with the note: to lead into a word, put a copy of it
TIME earlier with MIX at 100%". Every other dial and key has a line of its own in the
same voice (`tip_of` and `PLACES` in `faces_verb.rs`), and one that means something
else in another category says so there.

**The glass** (`lcd_glass`) is the tail as the settings make it. Across, time on a
square root, fixed for each category so that TIME is seen to move it; up, from 60 dB
under the level the tail starts at to the dry sound at the top, or to 4 dB over a gate
that leans past it. The bottom follows the tail so that its foot stands at the seconds
TIME reads, whatever MIX is: over a fixed 60 dB a Room at rest ran into the floor at
0.52 s where PRE-DELAY and TIME come to 0.71. The host works it out with the kernel's
maps and pushes it in
`BuiltinFace::curve_db`, the road the EQ's curve has: `units::verb::picture(&VerbParams)`,
a list of 4 + 3 x 96 + 3 n numbers:

- `[0]` the span in seconds: Room 3, Hall, Plate and Spring 8.5, Dome 21, Gated 1.7,
  Reverse 2.7. `[1]` and `[2]` the wet's and the dry's level in dB from MIX, -60 at the
  least. `[3]` how long after PRE-DELAY the first of it is heard: the nearest wall's time in
  Room, Hall and Dome, one trip in the Spring, 0 in the rest.
- three lines of 96 columns, dB: the middle, 4 kHz, 125 Hz. Column i stands at
  span x ((i + 0.5) / 96)^2. Until the first of it is heard all are -60. With s the time
  since PRE-DELAY, T TIME, top = wet - 4:
  Room, Hall, Plate, Spring: top - 60 s / T; at 4 kHz the time that pitch has in a line of
  middling length, or in a coil whose trips are longer for high notes, with the one pole that
  makes TONE last half of T (`top_lasts`); at 125 Hz T x (0.35 + 0.65 x bottom) and lower
  at the start by 10 log10(1 + (LOW CUT / 125)^4). Dome: the sum of the powers of a slope
  of 0.60 T and one of 1.05 T that starts 10 - 10 DISTANCE dB lower. Gated: top + SHAPE x
  (s / T - 0.5); Reverse: top + SHAPE x (s / T - 1); what rises stays from s = T on where
  it was; both shut over EDGE by the squared cosine from s = T; their 4 kHz line lower by
  10 log10(1 + (4000 / TONE)^2), their 125 Hz line moved by BASS.
- then the strokes, three numbers each: time of the foot, level, time of the head.
  Room, Hall: the left source's 12 bounces, top + 20 log10 of the gain over the
  loudest's + 10 log10((1 - DISTANCE)^1.3 + 0.03); Dome its 8 and three returns, at
  round n and top + 40 log10(ECHO) + 20 log10 f; Spring the arrivals at trip x
  (2 n + 1) for n = 0 to 5, 3 dB over the middle, their heads as much later as 3 kHz are
  behind the lowest notes after so many trips;
  Plate one at PRE-DELAY with its foot 40 ms x CHIRP later than its head; Gated and
  Reverse none.

The list is not cut to the glass: a line that has died reads as low as -120 dB, a gate
that leans can stand over 0, and both are for the glass to cut.

The three parts are one hue at three strengths, so that they differ in lightness and not
in hue: 125 Hz, the middle and 4 kHz filled at 0.13, 0.27 and 0.49 of the way from the
glass to its `Primary` ink, which on every theme is a step of 1.12:1 or more from the
glass to the first, 1.15 to the second and 1.25 to the third, and round them the
middle's own line in `Primary` (3.9:1 against the glass at the least) and 125 Hz's in
`Label`, where it stands past the middle: under it, with BASS low, it was a curve inside the
tail that nobody could name. At 0.17, 0.38 and 0.66 the tail was a slab, and hid the
strokes. A hand resting on the glass is told which is which by strength, because the
strongest is the lightest on a dark glass and the darkest on a light one. The tail starts
where the first of it is heard; the dry is one stroke 8 points left of the first moment, so
that the ring that stands there at PRE-DELAY 0 is not on it. The strokes are 1.2
points, with half a point of glass either side; two that stand closer than 3 points are
drawn as the louder. What shuts is drawn as the line and the squared cosine it is, not
as its columns, which are two for an edge of 18 ms and make two bends; a test holds it to
within 0.5 dB of every column.

Over the plot, on a line of its own 18 points high, `lcd_text`: "700 ms after 8.0 ms",
or "700 ms" alone when nothing waits. Under it, 19 points for the seconds, in
`Secondary`: Room 10 ms 100 ms 300 ms 700 ms 1.5 s; Hall, Plate, Spring 20 ms 200 ms 1 s
2 s 4 s 8 s; Dome 100 ms 1 s 5 s 10 s 20 s; Gated 10 ms 50 ms 100 ms 250 ms 500 ms 1 s;
Reverse 10 ms 100 ms 250 ms 500 ms 1 s 2 s; one that would touch its neighbour is left
out. Both have their own room because the TIME ring stands on the bottom at the very
time that is printed under it in every category at rest, and a long gate at full MIX
runs towards the corner the reading is in (9 dB are kept free over a gate's own corner for
the ring that stands on it). A list of any other length draws the empty glass,
and so does MIX at 0, but for the dry stroke.

**What is live in it.** Two handles on the glass, 10 points about each: the start of the
tail drags PRE-DELAY, its foot (Gated and Reverse: its corner) drags TIME, through the
inverse of the two laws; past the end of the travel the ring stops and is met again
where it was left, shift is fine, and a double or an alt-click goes home. They are a
second way to turn two dials that are there already, so Tab passes them by. Everything
else is the dials. The picture follows a turned dial
one push later, and a curve on any of them while it plays (`live_face`). WIDTH, DRIVE
and MOTION are not drawn: a picture that pretended to show them would be wrong. It is
no meter and does not move by itself, so an open window asks for no frames, and a
test holds it to that as the amp's does.

On a pedalboard: hue `#7f9a1e`, a moss green (if `a_pedal_reads_on_every_theme` or
`every_unit_of_ours_has_its_own_hue` refuses it, `#5a34c8`), and in `marks_of` the
funnel `0.9 e^(-2.2 x)` and its mirror, 24 steps each. The board's default seven do not
change.

## Every place it is joined, at 44e42c2f

**The engine's crate, `tangent/src/`**

| File, line | What |
|---|---|
| `units/verb.rs` | new: the kernel, `VerbParams`, `Verb::{new, set, process, process_mono, land, clear}`, the maps (`kind_of`, `time_s`, `size_at`, `tone_hz`, `bass_at`, `bass_db`, `low_cut_hz`, `shape_db`, `edge_s`, `predelay_s`, `mix_gains`, `mix_share`), `KIND_LABELS`, `picture`, its tests |
| `units/verb_presets.rs` | new: `FACTORY`, 33 of `{ name, about, set: [f32; 16] }` |
| `units/mod.rs:44` | `pub mod verb;` between `valve` and `wah`, and `verb_presets` behind `feature = "recorder"` as `amp_presets` is at `:16` |
| `builtin_fx.rs:90` | `pub const VERB_PATH` after `BITCRUSH_PATH` |
| `:437` | `VERB_FACE_PARAMS`, the table above, literals |
| `:534` | `build_verb` |
| `:663`, after `:769` | a `UnitSpec` row, `voice: false`. `MAX_UNIT_PARAMS` (`:650`) stays 25 |
| `:859`, arm by `:1004` | `describe`: category from `siblings.first()`, readings as in the table |
| `:1203`, arm by `:1219` | `choices`: `(VERB_PATH, 0)` gives `KIND_LABELS`, in the order of the steps |
| `:1630`, after `Melody` | `Verb(VerbUnit)`, appended |
| `:1661` | `latency`: 0 |
| `:1744` | `set_param` |
| `:1869` | `apply_unheard`: `BuiltinUnit::Verb(u) => u.land()`. Without it the arm is `_ => {}` and a dial turned while bypassed glides, and an old tail with it, when the unit comes back |
| `:1890` | `process` |
| `:2006` | `keeps_its_delay_when_bypassed`: no change, it has none |
| `:2044` | `clear` |
| after `:3095` | `VerbUnit { kernel, params, moved }`: `set_param` writes the field through `washed` and sets `moved`; `process` hands the kernel all sixteen once, before the block, if `moved`. Two channels: the input is copied to `out` and worked there in place, as `BitcrushUnit` does (`:3053`). One in and two out: it goes to both. One out: `Verb::process_mono`, which gives both ears the input and hands back half their sum. Channels past the second are copied |
| `:4188` | the defaults test: a block for `VerbParams::default()`, sixteen fields |
| after the bitcrusher's tests | law 1, the readings, the seat on bays of one, two and three channels; and the seat's half of law 20, which needs the face's crate and goes in with it |
| `:5757`, `:6330`, `:6365` | tests of the readings, choices and typed values, and of the face's maps, after the bitcrusher's |
| `factory.rs:73` | a fourth `Table`: `VERB_PATH`, `before_the_stamp: &[]`, `start` Sitting Room, `categories` the kernel's `KIND_LABELS`, `verb_sounds` |
| `factory.rs:229` | `VERB` beside `ANALOG, AMP` in `a_fresh_folder_gets_every_preset_whole_and_once` |
| `desktop.rs:3157`, `:3361` | both `curve_db` arms call one new `face_curve(path, values, rate)`: the EQ's line or the Verb's picture |
| `desktop.rs`, `live_face` | sends, beside the automated dials, every one that reads otherwise because of them: with CATEGORY on a curve a TIME nobody moves is 700 ms and then five seconds |
| `instrument.rs:41326`, `:41330` | `cases: [_; 17]` and `(VERB_PATH, "Tangent Verb", 16)` |
| `rt_bench.rs:778` | a fourth shape, `("verb", ...)`, in `a_grain_that_is_not_a_whole_number_of_blocks_is_the_same_audio`; and beside the plate at `:1165` and `:1272` |
| nothing to do | `rt_alloc.rs:326`, `builtin_fx.rs:5253`, `:5290`, `desktop.rs:30054`: walks of the tables that take the new row by themselves |

**The face's crate, `tangent-ui/src/`**

| File, line | What |
|---|---|
| `faces_verb.rs` | new: `VERB_PATH`, `ID_CEILING` 16, `STEPPED` `&[0]`, the restated maps, `draw_verb`, its tests |
| `lib.rs:41` | `pub mod faces_verb;` |
| `faces.rs:29` | `SUITE_UNITS` to 17, the row after the Plate's (`:82`): "Tangent Verb", "a reverb: rooms, halls, domes, plates, springs, gated and reverse", which is what the picker's filter finds it by |
| `faces.rs:1052` | the arm in `draw` |
| `faces.rs:3192` | a row in `no_face_runs_off_the_right_of_the_rect_it_is_given`, 16 |
| `face.rs:2401` | a row in `FACES`: 16, `&[0]`, `false`, (480, 440), (768, 704) |
| `ports.rs:1364` | the note on `curve_db`: a unit's own picture, the EQ's or the Verb's |
| `dialogs.rs:6277` | a row in `FACE_SIZES` |
| `dialogs.rs:19912`, `:19939` | "Tangent Verb" after "Tangent Plate"; `shelf` is 22, and the count in the note |
| `dialogs.rs:21243`, `:22958` | a row in the sizes test and in the bypass test |
| `faces_amp.rs:371`, `:1145` | `hue_of` and `marks_of` |
| nothing to do | `app.rs:4282`, `:75493`, `dialogs.rs:4609`, `:16144`, `faces_amp.rs:2378`, `:2412`: read from `SUITE_UNITS` |

**The picker** (`dialogs.rs`, `plugin_matches`). The filter looked at names and makers, and
neither says "reverb". It looks at the line under a built-in's name too, word by word from
their beginnings, and what is typed by its name is still one Enter away.

**A number typed into a reading** (`builtin_fx.rs`, `value_for_reading`). "3" over "2.00 s"
was 3 ms. A bare number means thousands where the dial has no such number and has a
thousand times it; that is so for every built-in.

**A stopped desk** (`instrument.rs`, `rings_on`). Effects are stood down eight seconds after
a stop. A rack with a Verb in it that can be heard for longer (`rings_s`) goes on while it is
heard, and no longer than the Verb says, so an amp that hisses into one is still stood down.

**Words.** `CHANGELOG.md` under Unreleased, Added; `README.md:122`, "Verb (rooms, halls,
domes, plates, springs, gated and reverse)" after Imager; `docs/STORE-CONTENT.md:101`,
"reverb" to "a reverb with seven kinds of space". No product, brand or artist is named
in any of it, in a preset or in the code.

## How it was built

In three lanes, the kernel first and then the seat and the face beside it, and joined on
2026-12-22. The join met one conflict, two lines added at one place of `units/mod.rs`, and
the two lists that must be the same list (`the_suite_faces_and_the_suite_units_are_the_same_list`)
are. What is left is ears: the trims, the tones and the presets are tuned in one last change
to `verb.rs` and `verb_presets.rs`, with the laws still green.

## How it was chosen

Three kernels were designed apart and measured by one program on the same signals; no
figure of theirs is used that it did not find itself. Instructions a frame at 48 kHz,
colour in dB where noise reads 5.6:

| | A, sound first | B, cost first | C, the player first | **joined** |
|---|---|---|---|---|
| Room / Hall / Plate / Spring / Gated | 496 / 495 / 663 / 964 / 518 | 162 to 213 | 556 / 549 / 612 / 673 / 360 | **450 / 445 / 520 / 810 / 465** |
| asleep | 5 | 5 | 7 | **5** |
| memory, KB | 2,393 | 351 | 2,167 | **1,942** |
| colour, Room / Hall / Plate at noon | 6.3 / 6.6 / 7.4 | 6.8 / 8.4 / 11.3 | 6.4 / 8.3 / 8.5 | **6.3 / 6.6 / 7.8** |
| colour, Room at TIME 0.85 | 10.2 | 14.5 | 11.8 | **10.2** |
| 4 kHz against the middle, Hall | 0.67 | 0.51 | 0.55 | **0.67** |
| density of Gated at 100 ms | 0.90 | 1.02 | 0.65 | **0.91** |
| level over TIME, the worst category, dB | 1.3 | 3.0 | 2.8 | **0.9** |
| worst tick on a category change | -44 | -34 | -45 | **-62** |
| deepest dip on a change | 20 | the tail is dropped | 27 | **21** |
| every buffer size the same bits | yes | yes | yes | **yes** |
| 32 frame buffers | even | a block that does it all, then one that does little | one in ten a fifth dearer | **even** |

A is the base: the least colour, the truest decay, the steadiest level. From B came the
filters that run four lanes at once and coefficients drawn across the chunk, which is
most of what the joined one saves and why it ticks less. From C came the sixteen
settings and their laws, the wet share on the way in, the presets, the face, and a tail
that has no hole in it. New in the joining: the matrix drawn across the chunk, the
Plate's clusters, shorter springs with more bend, the swell of 0.5 s at noon and with it
a ring a third shorter, one wish taken every fourth chunk, and the guard.

Weighed and left out: eight lines (B's price is a third, and a long tail sings: 11 to 17
dB of colour where noise has 5.6); a seven-engine unit; lines laid in memory only as
long as each category needs (10 to 18 percent fewer cycles in a crowd, and one more
thing that moves); a feedback tank with a gate behind it (a threshold, and a tail that depends on
how loud the hit was); a reverse that plays before the note (it would cost latency); a
high cut (TONE does it), an output level (the level is held), freeze, ducking, shimmer
(effects of their own), and a quality switch (one of the two would be worse).

**TIME in notes** is not in this version. It needs the tempo handed to the built-ins,
which `Backend` has and drops. It would be id 16, `beat`, two steps, default 0, at the end
of the table, and nothing here has to change for it.

## What building it changed

The first kernel kept every law it came with. These are the places where a stricter
measure, or a second try at what was known to be weak, gave a different one. All of it
fits the budget; at rest it costs what the first did, within 4 percent.

**Long, bright tails rang.** What decides the colour of a tail is how many modes there
are to a hertz for how long they last: the length of all the lines together over TIME.
A hundred other draws of the lines' places moved the Room at TIME 0.85 from 10.2 to 9.9
dB at best; the same places a third longer gave 8.4. So the lines are longer, 50 to 60
percent in Room and Plate, 20 to 25 in Hall and Dome, and their tables start from the best
of 400 seeds at those lengths. A longer line comes round later, which the diffuse part
covers in all but the Plate: that got its fourth cluster.

| colour, dB, noise 5.6 | first kernel | now |
|---|---|---|
| Room, TIME 1.0 (2.8 s) | 14.3 | 9.7 |
| Room, TIME 0.8 (1.6 s) | 9.1 | 7.0 |
| Plate, TIME 0.75 (4 s) | 10.9 | 8.0 |
| Hall, TIME 0.75 (4 s) | 8.5 | 7.7 |
| Plate and Dome at noon | 7.7, 8.3 | 6.6, 7.9 |

Weighed and left out: a matrix that turns slowly (it breaks law 10), allpasses in the loop
(the same gain as longer lines, and they cost), lines that follow TIME (TIME would
have to fade its places from one end to the other), more pickups a line (more ripple), and
24 lines (outside the budget).

**The Spring.** Pressing its key left 17 to 21 dB of hole for up to 50 ms, because the
coils' first trip is silent. The old place is now kept until they speak, and rings out
beside them: 5.6 dB at the deepest, and none of it under 6. Its octave at 4 kHz lasted 12
percent longer at 44.1 kHz than at 48, since the same coefficient is a longer wire
there; bent to part the same pitches by the same time, it is 5 percent shorter.

**Faults of the first kernel**, all found by its own laws made stricter: TIME turned by
itself left the pickups' losses, the Plate's clusters and the Dome's returns where they
had been (16 dB off in the Room); TIME pulled down turned up what a long tail had left in
the tank (5 dB in the Room); MOTION thrown under a bright sound gave one spike of nearly
three times the peak; the Dome with TIME at 0.1 and SIZE at 1 lasted 8 percent short; a
short Reverse was drawn rising again after its break.

**The 33, held against their lines.** As first drawn they stood as far apart as they
should, and 18 did not do quite what they say. "Adds" is what a preset adds to the level
of the part, by the loudness meter's weighting; the target is 2 dB, and 3 is the test's
limit (`no_preset_is_a_jump_in_level_and_none_is_silent`).

| Preset | What was wrong | Now |
|---|---|---|
| Concrete Underpass | DRIVE holds a quiet sound up: it added 5.6 dB to chords and 3.4 to a snare | DRIVE and MIX down: 2.6 and 1.5 |
| Power Cut | added 2.9 dB to a voice, and what splashes was under its TONE | DRIVE halved, TONE up: 2.6, and 0.6 on the drum it is for |
| Slack Water Pier | added 2.3 dB to chords | 1.7 |
| Fog off the Field | the dry stood in front, so nothing "never quite begins" | MIX past noon: the dry is under the swell |
| Shutter at Eight | on a thin kick the return was 21 dB down: LOW CUT took what it is for | LOW CUT at 60 Hz, BASS up: 10 down |
| Winter Cistern | the same for single low notes, 8.8 dB down; it stood still | LOW CUT at 50 Hz: 5.6 down; MOTION at half |
| Observatory Floor, Station Concourse | the sound that "comes back to you" stood 1.6 and 2.6 dB over the tail | ECHO up: 4 to 5 dB |
| Library Reading Room | its echo was not "hardly there" but not there | ECHO at 52%: 3.7 dB over the tail, and "only just there" |
| Canal at Dawn | "gently moving" was not to be found in the level | MOTION at 85% |
| Boot Room, Shop Window, Corrugated Shed | 9 to 15 dB under the part they are for | MIX up |
| Twenty to One | called dark, with TONE at 4.6 kHz; a little MOTION nobody would find | TONE at 4.0 kHz, no MOTION |
| Attic in the Rain, House Lights Down | a little MOTION nobody would find, and it is paid for | none |
| Tide up the Slipway, Lamps Coming On | a shade over the others | MIX down |

Corrugated Shed's line changed too. "Sings when it is hit" is not what a plate this small
does here: every octave of a click is there within 11 ms of the first, and it has 6.8 dB
of colour where the other plates have 6 and noise 5.6. It says what it is now: all top
and no body.

No two in a category are closer than 2.3 dB rms over the octaves on any of the three
sources (Matinee Seats and School Assembly on a voice).

**What three reviewers found**, once it was whole, and what was done:

| What | Before | Now |
|---|---|---|
| DRIVE let go to 0 | a tick at -32 dB and a hole of 15 for 70 ms | -78 or less, and 0.3 dB |
| The Spring's CHIRP past its middle | ran backwards; 44.1 kHz was another wire | later at every step, and the same to 1.2 ms |
| A swell or a gate that leans up, with a long EDGE | loudest up to 390 ms after TIME | at TIME |
| The Dome's return, at rest and in two presets | 0.5 to 1.7 dB over the tail | 3.4 to 5 |
| SIZE, PRE-DELAY or a gate's TIME under a hand | 0.6 to 1.6 dB down, a ringing tail up to 5 | 0.4, and under 2 |
| Swells and gates of a second and more | density 0.45 to 0.7 | 0.91 |
| A sound in the middle through the Spring | 4 to 8 dB to the left for 3 ms | in the middle |
| SIZE and CHIRP both at 0 in the Spring | three coils as one, fluttering | three |
| The Plate's CHIRP let go at once | a zip at -7 dB | -44 |
| A dial turned while the last of it was on its way | cut off, at -13 dBFS at the worst | -94 |
| The Dome left for Spring, Gated or Reverse; the Plate at CHIRP 0 | ran on for ever | rests |
| A curve on a Verb that is switched off | 25,000 to 47,000 instructions a block | 870 |
| A hiss at -130 dB, or MIX at 0 | awake | asleep |

ECHO's rest moved from 0.35 to 0.50 for it, and with it every preset that had it there: it is
frozen from the first release on, and there has been none.

*Left as it is:* the Hall with SIZE at its end has a hole of 6 dB from 20 to 30 ms after the
first sound. That is the hall: the first walls of a box of 54 by 113 by 40 m are 45 ms away
and the next ones 92, and Snow on the Skylight, which stands near there, climbs for 190 ms
because of it. Filled in, it would be another hall at every SIZE.

## Not from a measurement but by judgment

Which seconds, metres and hertz are each category's classic; 0.7 s and 20 percent as the
start; how fast the first bounces give way to DISTANCE; the depth and rates of MOTION; the
taper of ECHO, and how far over the tail a dome's return should stand; that Reverse opens
its top as it comes; the 33 presets. These are what the listening is for.

What to listen for first: the Spring, whose colour is 21.7 dB because a spring is a
coloured thing, and whose loops can be told apart; the Room with TIME at its end, 9.7 dB; a
click into Reverse; and MOTION at its end, where a held 1 kHz wobbles by 2.6 cents rms in
the Hall and 4.2 in the Spring.

What is known to be less than perfect: out of Gated or Reverse into another place there is a
dip of 4 to 10 dB for up to 30 ms, because neither has anything that could ring out; TIME
thrown from nothing to full lifts the level by 3 dB for a tenth of a second, since what is
in the lines is suddenly kept; at TIME 0.1 with SIZE at 1 the Spring lasts a fifth
longer than it reads; SIZE or TIME turned while it sounds doubles the cost while it
moves, and automated does so for as long as it moves; LOW CUT let go from high to off
lets through a push under 30 Hz; low notes held in a ringing Hall still end up to 5 dB down
when SIZE is turned a long way (noise does not); in the Spring 4 kHz last half of TIME even
with TONE at its end, because the coils end at 4,250 Hz; and the instruction counts are of
a 64-bit ARM core, where a multiply and an add are one: an x86 build without fused
multiply-add will count more, and is not held to the table.

An export stops 2.0 s after its range (`desktop.rs:670`), which is not touched here. It
cuts the end of a Dome, as it cuts any long tail today.

A preset loaded, an Init and a dial are no step of undo, as they are not on any unit but the
amp; Cmd+Z takes back the unit's going in and out of a bay and its switch. And the effects
return that songs from before the returns had carries its own rack behind its own reverb,
delay and chorus: with those at zero nothing reaches a plugin there, this one like any
other. No strip shows that rack now.
