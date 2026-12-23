# The preset menu

Written 2026-12-22. Every effect's window and the Keys window wear one strip at
the foot: the menu between two arrows, a name to save under, Save, and Init on
the effects. This page is the menu and the arrows
(`tangent-ui/src/preset_menu.rs`), what a step does
(`tangent-ui/src/app_presets.rs`), and what each plugin has to step.

## Who does what

`preset_menu` is handed rows, which of them the panel is on, and whether it may
step. It answers one thing a frame at most: one on or one back, load this file,
delete this file. It does not know the app, the unit, or what is in a file.
`faces::preset_bar_on` puts it on a row with the rest of the strip and turns the
answer into the strip's own action. A step leaves as a direction and nothing
more (`FaceAction::StepPreset`, `DialogAction::FaceStepPreset` and
`StepKeysPreset`): what comes next depends on a load still on its way and on the
ends of the list, and the app has those.

A panel with no strip takes the arrows alone (`arrow_at`, or `paint_arrow` for
one that paints itself) and says what they step: a patch, a kit.

## A step

- **One road**: `TangentApp::preset_step(bay, by)`, for the arrows, a key and a
  controller, with the window open or shut. A caller outside a frame asks for one.
- **From where?** The preset on its way to that bay; else the one the panel stands
  on, read off its knobs; else the last one loaded or stepped to there; else
  nowhere, from where the next is the first and the one before is the last. It
  walks the menu's order through every category and wraps.
- **Two presets can have the same settings**: a copy saved without turning a knob,
  a room learned on a shipped preset, a copy of Front Door. The panel is then on
  the one last put on there (loaded, stepped to, saved, or gone back to by Init),
  as long as that one stands; in a song just opened, on the one that says the most
  (a board, levels, a file); else on the first. Judged by the knobs alone, an arrow
  would land the second again at every press and never pass it.
- It takes the values from the list the app holds, not from the disk. It lands at
  the start of the next frame, once, however many steps were pressed.
- **A run is one undo moment**, from where it began to where it ended: every knob,
  a sampler's file, an impulse, a denoiser's levels, an amp's pedals. It ends at
  two seconds of rest, any other edit, or another bay. One that comes back to where
  it began leaves none.
- On the IR it is the impulse before or after the one that plays, in the folder its
  browser stands in (`impulse_step` in `app_step.rs`). Its saved presets are rows
  of its menu and never a step, so while the panel is on none of them the closed
  menu says the impulse. The patches of the FM instrument and the kits of the drum
  pad have runs of their own there: `docs/DRUMPAD.md` has the kits.

## How a step sounds

A step turns every knob at once, under whatever is playing. **None of the twelve
effects' steps ticks**: from any preset of a set to any other, and from a fresh
one, the sharpest corner in a held note stays under eight times the note's own
(`Law::steps_without_a_tick`). The pedals' knobs travel (`builtin_fx::Knobs`), the
Imager's dials do in the kernel, and the EQ fades from the one set of filters into
the other with both of them running.

The Denoise is the one whose presets differ in how late it is: 21 ms on the Studio,
3 on the Bank, none on While Recording. A step between two of those plays the
track's input for as long as the new engine has nothing to say, so the track itself
does not stop. **Every other track does, once, for up to 21 ms**: the desk lines the
song up anew, and its delay lines start empty (`DelayLine::run`).

**The amp's presets put other pedals on the board as well.** One of our own units in
another's place is a trade (`instrument::Trade`): the one there is crossed over to
what arrives, the other is fed, and is crossed over to when it can have answered,
which for a Tape on its Deep range is 26 ms later. The place says what it delays by
at the moment the two change, and not when the host sends the new one. Going down
all forty under a held chord, the sharpest corner is 3.8 times the chord's own. A
hosted plugin is still put in and taken out at once. **The other tracks skip once
here too**, for up to 26 ms, onto Airing Cupboard, Houseboat Lounge and Storm Behind
Glass and off them again: those three have a Tape on.

**A pedal that stays is turned where nobody hears it.** A preset throws switches and
turns knobs in one breath, and a switch takes twenty milliseconds. A pedal on its way
out keeps its knobs until it is out (`instrument::kept_turns`), and one on its way in
has them at once while it is still only being fed. An echo is why: its tape runs to a
new time like a motor, which was heard as a chirp when a preset left an echo behind
and as a first repeat an octave up when one brought it.

A sampler's or an IR's file builds the unit again. A preset that comes while one is
waiting for that goes in through the displaced shelf, and `board::bind_lines` puts
its file on top of what is there.

## A category

A line in the preset's file, `"category"`, never a folder. A shipped file that has
none takes it from the source (`factory::Table`), which holds each unit's
categories in their order; nobody's file is rewritten. Saving over a preset keeps
its category, and a new name has none, which is Yours.

## The closed menu

- `<`, the menu and `>` touch, in one outline. An arrow is 20 points wide.
- **The control is as wide as its share of the row whatever it says.** Steps are
  pressed one after another with the pointer resting on an arrow, so the arrow
  may not move when the name does.
- "Front Door" is never cut, and in a window at its smallest the field for a new
  name gives way until the longest name that ships is whole
  (`faces::LONGEST_SHIPPED`) or the field is down to six letters. At 400 points
  that is a name of fifteen, in the widest of the three fonts. A longer one is
  cut there, and whole on hover, in the list and in what a screen reader is told.
- One line at 376 points of content, which ten windows go down to, two in the
  Imager's 340.

## The open list

- Categories on the left, the lit one's presets on the right, about 110 and 190
  points. The preset a fresh unit opens on stands over both.
- **The order is the rows' order.** The host sorts them: the start preset, the
  unit's categories in the unit's order, others by name, and the ones with none
  last. The list only cuts them where the category changes, once, as it opens.
  The ones with none are **Yours**, under a rule.
- **One flat list** with eight presets or fewer, with no category that holds two,
  or with only one group to choose from.
- It opens on the category of the preset the panel is on, a tick at that preset
  and a dot at its category.
- **It is one size whichever category is lit**, as tall as the tallest up to 14
  rows, so nothing moves under the pointer. Never taller than the window less 24.
  The right column scrolls, the left does not; in a window too low for the
  categories it is flat.
- A wheel lights what it brings under a pointer that has not moved. What is lit
  is always what a click loads.
- It opens on the side of the strip with more room and never covers the strip:
  over one at the foot of its window, under one that has only a few knobs above it.
- **On the way to a preset nothing lights** (`preset_way`), from a category as from
  the closed menu. While the pointer goes right along a line that meets the presets'
  column, what it crosses does not light. Resting there 120 ms does. The way is
  read over the last row's height of it, because a pointer is told in whole points
  and a slow slant comes as down, down, right.
- What a preset is stands at the list's far end from the strip, in one place for
  every row. Under the row it covered the next three.
- Delete, in the Keys window, is on the lit row alone, and asks first. A finger held
  on a row for longer than a tap lights it without loading it, and its Delete can
  be tapped then.
- **It stands in the window's own colour** (`recorder_panel::panel_face`), not in the
  recorder band's, and a lit row or button is 1.14 from one at rest or more on
  every theme (`surface_of`).

## The keyboard, and a screen reader

Shut, with the focus: left and right step, up or down opens. Open: up and down
walk every preset in order and round the ends, left and right change column,
Enter loads, Delete or Backspace asks to delete the lit preset where the menu has a
Delete, Escape closes the list and leaves the window (`shell::surface` gives an
open list the key first).

A list opened with the pointer takes no focus, so Space is still the
transport's while presets are tried. The focus never leaves the closed menu, and
its value is what is lit, which is how a reader follows the keys down the list.
After a step the arrow and the menu both have the new name as their value.

## What each plugin has

`engine_bridge::tests::preset_walk` goes through all of it with the engine: back
from nowhere, one undo, a redo, then the whole list and round, every knob checked
at every stop. "Own" are presets somebody has saved.

| Plugin | Its arrows step | It ships | One undo brings the last one back |
|---|---|---|---|
| EQ, Imager, Tape, Comp | presets, on its strip | 6 each | yes |
| Denoise | presets | 5 | yes, and the levels it had learned |
| Amp | presets, each with its seven pedals | 40 in six categories | yes, pedals and all |
| Drive, Wah | presets | 5 each | yes |
| Trem, Chorus, Echo, Plate, Bitcrush | presets | 6 each | yes |
| Phaser | presets, and it opens on the first of them | 8 in four categories | yes |
| Verb | presets, and it opens on the first of them | 33 in seven categories, one for each key of its panel | yes |
| A pedal of the amp | that pedal's own presets, in its own window | as the plugin | yes |
| IR | impulses, on its strip | 3 impulses, no presets | yes |
| Insert, Sampler | own presets; the arrows are faint until there is one | none | yes, and the sampler's file |
| Analog | presets | 37 in seven categories | yes |
| Keys | the presets of the sound that is chosen | 30 over ten sounds | yes |
| FM instrument | patches the filter shows, in the picker and the editor | its bank | yes, and it is heard |
| Drum pad | the kits in its folder, beside LOAD | 2 kits | yes |
| Melody, Trim, the master's fixed chain | nothing, and there are no arrows | none | - |
