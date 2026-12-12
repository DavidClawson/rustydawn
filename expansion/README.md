# New units

Art and sounds for units the original game never had, which rustydawn can add
as an option (`--new-units`, or New Units in the Extras menu). None of it is
Electronic Arts'. They're built into the program, so there's nothing to
install.

| Files | What |
|---|---|
| `UNITS/ABRAMS.ZIP` | The Abrams: 32 facings of its hull, then 32 of its turret, laid out as the Remastered Collection's art is (a `.tga` and a `.meta` for each frame). For the classic art they're made into 1995-style shapes when the game loads |
| `UNITS/MRAPMG.ZIP`, `UNITS/MRAPGL.ZIP` | Two armoured trucks, with a machine gun and with a grenade launcher: the same, then their back doors opening, three frames facing north-east and three north-west |
| `UNITS/UAVTEAM.ZIP` | The drone team, two soldiers in one picture: 208 frames of them standing, walking, throwing the drone, flying it, lying down, crawling, dying and getting up, in 8 directions |
| `UNITS/UAV.ZIP` | Their drone, in 32 directions; all three kinds are drawn with it for now. Its shadow is drawn by the game |
| `ICONS/*.png` | Their pictures on the sidebar; the `_HD` ones are for the Remastered sidebar |
| `SOUNDS/*.WAV` | Their guns, the grenades and the trucks' doors, made from public domain recordings: see [`SOUNDS/CREDITS.md`](SOUNDS/CREDITS.md), which also lists a few that aren't used |

The art was modelled in code and rendered in Blender, with the help of AI.
`tools/pack_drone.py` puts the drone team's and the drone's together from the
renders, and `tools/large_icon.py` the team's larger sidebar picture.

What the units can do is in `crates/td-data/src/expansion.rs`, and how the art
and sounds are read in `crates/td-assets/src/expansion.rs`.
