# The preset menu

Written 2026-12-22. Every effect's window and the Keys window wear one strip at
the foot: the menu between two arrows, a name to save under, Save, and Init on
the effects. This page is the menu and the arrows, `tangent-ui/src/preset_menu.rs`.

## Who does what

`preset_menu` is handed rows, which of them the panel is on, and whether it may
step. It answers one thing a frame at most: one on or one back, load this file,
delete this file. It does not know the app, the unit, or what is in a file.
`faces::preset_bar_on` puts it on a row with the rest of the strip and turns the
answer into the strip's own action. A step leaves as a direction and nothing
more (`FaceAction::StepPreset`, `DialogAction::FaceStepPreset` and
`StepKeysPreset`): what comes next depends on a load still on its way and on the
ends of the list, and the app has those.

A panel with no strip takes the arrows alone (`arrows`, `arrow_at`, or
`paint_arrow` for one that paints itself) and says what they step: a patch, a
kit. The IR's strip does the same: its arrows step the impulses of the folder its
browser stands in.

## The closed menu

- `<`, the menu and `>` touch, in one outline. An arrow is 20 points wide.
- **The control is as wide as its share of the row whatever it says.** Steps are
  pressed one after another with the pointer resting on an arrow, so the arrow
  may not move when the name does.
- "Front Door" is never cut. A longer name is, and the whole of it is on hover
  and in what a screen reader is told.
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
- It opens over the strip, or under it where there is more room, and never covers
  it.
- **A slant from a category to a preset keeps the category.** While the pointer
  goes right, not mostly up or down, along a line that meets the presets' column,
  what it crosses does not light. Resting 120 ms does.
- What a preset is stands over the list, in one place for every row. Under the
  row it covered the next three.
- Delete, in the Keys window, is on the lit row alone, and asks first.

## The keyboard, and a screen reader

Shut, with the focus: left and right step, up or down opens. Open: up and down
walk every preset in order and round the ends, left and right change column,
Enter loads, Escape closes the list and leaves the window
(`shell::surface` gives an open list the key first).

A list opened with the pointer takes no focus, so Space is still the
transport's while presets are tried. The focus never leaves the closed menu, and
its value is what is lit, which is how a reader follows the keys down the list.
After a step the arrow and the menu both have the new name as their value.
