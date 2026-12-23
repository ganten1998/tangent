# Tangent 5.4.0-beta.1

This is a beta. 5.3.0 stays the stable download, and every "latest" link still
gives it. New here: another amp, three effects (Tangent Verb, Phaser and
Melody), a MIDI controller on any control, presets nearly everywhere, and exports
that hold the whole reverb. Much of it was tested by programs, not by people.

## Before you install

**Copy your songs first**, the whole project folder of each. Songs from 5.3.0
open here, and songs from the beta open in 5.3.0, but not whole. And 5.3.0
writes plugin settings into a project when you close it, even if you never
press Save (only answering Don't Save prevents that). So open a copy there.

**If you go back to 5.3.0:**

- The amp plays there without its cabinet, spring, microphone and Output, and
  those settings are gone from the project once it has been closed.
- Verb, Phaser and Melody do not exist there. The track plays without them.
  But if another song was open just before, an effect of that song can go on
  playing in their place and overwrite their settings in the copy. So quit
  5.3.0 and start it again before you open the copy.
- The first Save there loses the MIDI assignments on tracks, sends and
  plugins, and puts a song that wears a new theme in the default one.
- The pitch wheel in a MIDI clip and the notes you moved in Melody are not
  heard there, and an audio file longer than 20 minutes is silent.
- **On a Mac, drag Tangent to the Trash before you run the 5.3.0 installer**,
  or it says it succeeded and leaves the beta in place. On FreeBSD run
  `pkg delete tangent` first. On Windows and Linux just run 5.3.0's installer.

**What sounds most different in a song you already have:**

- The amp has a new inside. It opens with the reverb and the cabinet off and
  is within a decibel of what it was on a clean guitar. Played hard at a high
  volume it breaks up earlier and is quieter.
- Bypassing the amp now takes its pedals out too, and an amp in a track's
  second row of plugins now plays its pedals.
- The first repeats of Tangent Echo come back at the pitch you played, and a
  loop recorded with the sustain pedal down is sustained on every pass.
- A MIDI clip on an audio track with Tangent FM or Tangent Keys, and a frozen
  track with a drum kit, are heard now. They were silent as the song played.
- In Tangent Keys, the sounds Reed 200 and Reed Amp, if you had turned the
  Reed knob. On both and on EP Mk.1 a hard strike on a soft note that still
  rings no longer jumps out.

## New

**The amp.** New gain, output and speaker stages, a spring reverb, a cabinet,
a microphone you drag across the cone, and an Output knob, on a panel with the
seven pedals on the floor in front. A new one opens on a clean tone, Front
Door, the first of forty presets that bring their pedals with them.

**Tangent Verb and Tangent Phaser.** Verb is rooms, halls, domes, plates,
springs, gated and reverse in one reverb, with 33 presets. Phaser is the one
built into the recorder band, now for any track and any of the amp's pedals.

**Tangent Melody.** Put it on a track with a voice and it finds the notes.
Drag one to another pitch or another beat, cut it, join it, hold it down to
hear it, or tune the whole track with PITCH, DRIFT and TIME. Bypass it and the
track plays as it was recorded.

**A MIDI controller on any control.** Choose Assign MIDI in the right-click
menu, or press Cmd+Shift+A (Ctrl+Shift+A elsewhere), click a control and turn
a knob. It goes for faders, sends, the transport, drum pads, Tangent's effects
and other makers' plugins. An assigned knob no longer reaches instruments.

**Presets.** Tangent Keys has thirty, the Analog thirteen more, and twelve other
effects five or six each. Arrows step through them, and one undo takes you back
to where you began.

**Exports.** A file goes on until its reverb is digital silence and stops
there, for the mix, the stems and a freeze. A dry song ends where it ends,
without two empty seconds. A part of a song ends with its own tail and none of
the next bar. What never gets quiet is faded out, and Tangent tells you.

**The look.** Fifteen themes drawn from nature take the place of fifteen old
ones. An old one you wear stays until you pick another, and Save Theme As...
keeps it for good. Tracks that took their colours from it change.

**Also.** Several of Tangent's own plugins can be open at once, and the MIDI
editor and the drumpad can have windows of their own (not on Wayland). MIDI
clips keep the pitch wheel. Audio files can be about three hours long. Tangent
DX7 is now Tangent FM.

## Fixed

The ones you are most likely to have met; `CHANGELOG.md` has them all.

- A click while a file panel was opening on macOS could close Tangent.
- On a Mac, files read in at the same moment could be mistaken for each
  other, so a clip was silent or played another file's audio.
- An effect put on a new track turned it into a MIDI track.
- A pasted track's plugins had the settings of the last save, not the ones
  you were hearing, and an insert you moved lost its bypass.
- Undo after a preset on one of our effects took back the step before it.
- A song that names a plugin you do not have played the last song's effect in
  its place, and saving wrote that effect's settings over the missing one's.
- On Linux a track lost its keyboard when the devices came up in another order.
- Other makers' instruments missed Play and tempo changes after a long silence.
- On a Mac, live monitoring through one interface was a buffer later than it
  had to be, and a sleeping Mac rebuilt the audio again and again.
- A song with no drum track made the window redraw at full speed.
- The metronome now reaches Send to Device and Stream to OBS.
- Under ASIO a guitar could stay late after a hiccup.

## What to try, and tell me about

Open an issue on this repository, or write to the address on the About card
(right-click, About), which also shows the version: the Finder calls the beta
just 5.4.0. If the sound drops out, send `.config/tangent/tangent.log` from
your home folder: its `audio dropouts:` lines say what was late.

- **Everywhere:** an old song with a loud amp; your guitar through Front Door;
  a real voice in Melody; a Verb on a mix; any controller you own, also
  pulled out and put back; and a song that uses a plugin you do not have,
  which should say so and leave that slot empty.
- **Windows:** run the installer while Tangent is open (it should ask you to
  close it). Go from WASAPI to ASIO and back in Setup, and see whether your
  input returns. Tell me about any sound that seems wrong: the tests that hold
  the exact sound run on an Apple silicon Mac only.
- **Linux:** assign a controller, plug the USB devices in another order, start
  Tangent again and see whether it still works. On Wayland, Melody, the MIDI
  editor, the drumpad and the plugin panels stay inside the main window,
  because a covered window there may stop the whole program from drawing. Tell
  me if anything still stands still, and on which desktop. With X11 at hand,
  `WAYLAND_DISPLAY= tangent` gives them windows of their own.
- **FreeBSD:** pull an assigned controller out and put it back. Open several
  plugin windows. Only one program at a time can use a MIDI device.

## Known

- Assign MIDI was not tried with a real controller before release. A
  controller cannot step the patches of Tangent FM or the drum kits yet.
- On Windows a controller put back into the same socket within five seconds
  stays silent. Leave it out a little longer.
- If the audio output will not open, the screen does not say why. The log does.
- I do not claim that audio dropouts are gone. Tangent uses less processor and
  a busy Mac has one way less to hold it up, but a few have no known cause.
- A realtime export started while a reverb still rings has that ring at its
  head. Let it die away first.
- The new presets were matched by measurement. Picked softly, some amp
  presets that stand side by side differ by up to about 12 dB.
- Melody misses syllables shorter than a tenth of a second and can hear a
  glide as several short notes.
- The MIDI editor does not draw the pitch wheel yet, and Tangent Keys does not
  answer it, on purpose.

## Downloads

| Platform | File |
|---|---|
| macOS 11+ (Apple Silicon and Intel) | `Tangent-5.4.0-beta.1-macos.pkg` (installer), `Tangent-5.4.0-beta.1-macos-universal.dmg` / `.zip` |
| Windows 10+ (x64) | `Tangent-5.4.0-beta.1-windows-setup.exe` (installer), `tangent-5.4.0-beta.1-windows-x86_64.zip` (portable) |
| Linux x86_64 / aarch64 (glibc 2.30+) | `tangent-5.4.0-beta.1-linux-x86_64.tar.gz`, `tangent-5.4.0-beta.1-linux-aarch64.tar.gz` |
| FreeBSD 15 amd64 | `tangent-5.4.0.b1-freebsd-FreeBSD-15-amd64.pkg`, plus `-desktop.tar.gz` and `-complete.tar.gz` offline bundles |

`SHA256SUMS-5.4.0-beta.1` covers every file in the table.

**macOS:** signed with a Developer ID and notarized by Apple.

**Windows:** every program in the download is signed under the author's name, so
Windows 11's Smart App Control lets it run. SmartScreen may still say "Windows
protected your PC" the first time: click **More info**, then **Run anyway**.

**Linux:** extract the tarball and run `./install.sh` (no root needed). It
prints your distribution's install command if a library is missing, and says
how to let Tangent use several cores.

**FreeBSD:** `pkg` spells this version 5.4.0.b1. With a network, run
`pkg install ./tangent-5.4.0.b1-freebsd-FreeBSD-15-amd64.pkg`. Without one,
run `sh install.sh` from a bundle (`desktop` if the machine already runs a
desktop, `complete` if it has only Xorg). Both go over an older Tangent, and
your settings stay. The bundles need FreeBSD 15.1. The packages Tangent
depends on are now built for it, and the FFmpeg among them does not start on
15.0, so on 15.0 update FreeBSD first.

**Licences:** Tangent is MIT. The Windows and Linux downloads carry a GPL
build of ffmpeg 8.1.4 as `tangent-ffmpeg` (on Linux one we build from pinned
sources, on Windows BtbN's). Its source is published here too, for
[Windows](https://github.com/ganten1998/tangent/releases/tag/third-party-src-ffmpeg-n8.1.4-43-btbn-2026-12-22) and for
[Linux](https://github.com/ganten1998/tangent/releases/tag/third-party-src-ffmpeg-8.1.4-tangent-linux). The macOS and FreeBSD builds
link LAME for MP3 export. Its LGPL texts come with them: on a Mac inside the
app, in `Contents/Resources/lame-licenses/`, on FreeBSD under
`/usr/local/share/licenses/tangent/`. ASIO is a trademark and software of
Steinberg Media Technologies GmbH.

Tangent works offline. It collects no data and has no account and no update
check, so look here for the next beta. Supporter keys work as before.
