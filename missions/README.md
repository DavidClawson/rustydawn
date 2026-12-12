# Missions

New missions for rustydawn, made with its map editor. They use the original's
terrain pieces by number and contain none of its art, so they need a copy of
the game like everything else.

| Mission | Play it | What |
|---|---|---|
| Night Watch | `td-game missions/NIGHTWATCH.INI` | GDI holds a village by a river at night, with a few soldiers, a Humvee and its flares. Nod comes over both fords. Two Abrams, with thermal sights, are on the way |

To see how one works, or change it, open it in the editor: `td-game --edit
missions/NIGHTWATCH.INI`.

`[Rustydawn] Rules=` in a map's INI names options it's always played with,
whatever the player has chosen: `night`, `night-vision`, `fog`,
`suppression`, `aircraft-sight`, `new-units`, `long-sight`, `long-guns`. The
editor's Mission page has buttons for the night and the new units. The original game passes over them.
