# Themes that used to ship

On 2026-12-21 sixteen of Tangent's thirty-two themes gave their places to
sixteen drawn from nature. The next day one of them, Centennial, was put back
in the menu, and Moorland, one of the new ones, left it. The sixteen that are
out are here as theme files, each exactly what Tangent writes for that theme:

Chartres, Confetti, Ditto, Lamplight, Lapis, Malachite, Moorland, Moss, Ochre,
Overprint, Paperback, Phosphor, Prism, Sodium, Toffee, Zinc.

## Getting one back in the menu

Copy the file into Tangent's `user themes` folder and open the right-click
menu again. The theme is under Themes, below the ones that ship, and `T`
reaches it.

| System | Folder |
|---|---|
| macOS, Linux, FreeBSD | `~/.config/tangent/user themes` |
| Windows | `%USERPROFILE%\.config\tangent\user themes` |

The folder is made the first time the menu opens. If `TANGENT_CONFIG_DIR` is
set, it is the `user themes` folder in there instead.

If you were wearing one of these when you updated, you do not need the file to
go on wearing it: Tangent still opens in it, and so do the projects that name
it, until you pick another theme. To keep it in the menu as well, choose Save
Theme As... while it is on screen.

## What a file does and does not bring back

Every colour the theme had: the keyboard, the words and lines, the recorder,
the strips, the neck, the velocity lane, in both light and dark mode.

**Not its track colours.** A theme file cannot hold those. It holds
`channel_palette`, the number of one of Tangent's own sets of track colours,
and that number now belongs to the theme that took the old one's place: Toffee
brings Lichen's. Tracks you gave a colour yourself keep it, whichever set it
came from. Another set can be chosen in the track menu, or by changing the
number in the file; `example.json` in the `user themes` folder lists them, but
it is written once, so delete an old one to get today's list.

| File | Its number | The set it now names |
|---|---|---|
| Ochre | 5 | Stillwater |
| Moorland | 5 | Stillwater |
| Zinc | 9 | Afterglow |
| Moss | 11 | Fern |
| Prism | 14 | Causeway |
| Phosphor | 17 | Pinewood |
| Paperback | 20 | Ember |
| Malachite | 21 | Salvia |
| Sodium | 22 | Nebula |
| Lapis | 24 | Daybreak |
| Chartres | 25 | Fittonia |
| Overprint | 26 | Squall |
| Toffee | 28 | Lichen |
| Confetti | 29 | Meltwater |
| Lamplight | 30 | Dune |
| Ditto | 31 | Orchid |

These files are also built into the app (`theme::retired`) and tested, so
change a copy and not the one here.
