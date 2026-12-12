# Dev log clips

Command logs for the clips in the [dev log](../../docs/DEVLOG.md), so they
can be made again: a command log plays the same game tick for tick.

td-game's `--frames DIR --frames-from TICK --frames-to TICK` saves a
screenshot after each tick in the range (the game waits for each one), then
quits. `--frames-look X,Y` keeps the camera on a cell, and `--frames-switch
TICK` changes the lighting there, as `L` does. The frames are then cropped
and put together with ffmpeg.

| Clip | Command log | Recorded with |
| --- | --- | --- |
| [2026-12-11: A tank battle, made in the editor](../../docs/devlog/2026-12-11-tank-battle.gif) | [`EDITOR-TANKS.TXT`](EDITOR-TANKS.TXT), the editor's changes, then [`EDITOR-TANKS.CMD`](EDITOR-TANKS.CMD) | The map: `td-headless map edit TANKFIGHT.INI --script EDITOR-TANKS.TXT`. The editor: `td-game --edit CLIP.INI --edit-script EDITOR-TANKS.TXT --zoom 1 --frames DIR --frames-look 28,21`, cropped to 1152×720 at (128, 0), scaled to 640×400, 100 ms a frame, the last held a second. The battle: `td-game TANKFIGHT.INI --no-briefing --commands EDITOR-TANKS.CMD --zoom 2 --lighting night --speed 0 --frames DIR --frames-from 50 --frames-to 560 --frames-look 23,20`, every sixth tick from 110 to 524, cropped to 640×400 at (230, 200), 90 ms a frame. 64 colours for each half |
| [2026-12-11: A map editor](../../docs/devlog/2026-12-11-editor.gif) | [`EDITOR.TXT`](EDITOR.TXT), the editor's changes rather than a command log | `td-game --edit CLIP.INI --edit-script EDITOR.TXT --zoom 1 --frames DIR --frames-look 26,22` (a picture after each change; nothing is saved to `CLIP.INI`); cropped to 1120×720 at (160, 0), scaled to 840×540, the first 31 pictures shown once and the rest three times, the last held 2 seconds, 128 colours, 100 ms a frame |
| [2026-12-11: Soldiers climb aboard](../../docs/devlog/2026-12-11-boarding.gif) | [`BOARD-PIPS.CMD`](BOARD-PIPS.CMD) on [`../oracle/scenarios/BOARD.INI`](../oracle/scenarios/BOARD.INI) | `td-game ../oracle/scenarios/BOARD.INI --no-briefing --commands BOARD-PIPS.CMD --speed 0 --frames DIR --frames-from 30 --frames-to 520 --frames-look 26,26`; every other tick, ticks 30 to 334 cropped to 240×160 at (370, 200) and 336 to 520 at (370, 560), scaled 2× (nearest neighbour), 64 colours, 60 ms a frame |
| [2026-12-11: Orcas of your own](../../docs/devlog/2026-12-11-orcas.gif) | [`AIRORDER-PIPS.CMD`](AIRORDER-PIPS.CMD) on [`AIRORDER-CLIP.INI`](AIRORDER-CLIP.INI) (the test map `AIRORDER.INI` with a communications centre and a rifleman in the middle to uncover the route) | `td-game AIRORDER-CLIP.INI --no-briefing --zoom 0.75 --commands AIRORDER-PIPS.CMD --speed 0 --frames DIR --frames-from 590 --frames-to 1750 --frames-look 33,33`; every fourth tick, cropped to 620×540 at (220, 60), 64 colours, 50 ms a frame |
| [2026-12-11: Night](../../docs/devlog/2026-12-11-night.gif) | [`../oracle/playthroughs/SCG01EA.CMD`](../oracle/playthroughs/SCG01EA.CMD) | `td-game SCG01EA --no-briefing --commands ../oracle/playthroughs/SCG01EA.CMD --lighting night --frames DIR --frames-from 990 --frames-to 1064 --frames-look 47,56`, cropped to 800×400 at (260, 240) |
| [2026-12-11: Flares](../../docs/devlog/2026-12-11-flares.gif) | [`SCG01EA-FLARES.CMD`](SCG01EA-FLARES.CMD) | `td-game SCG01EA --no-briefing --commands SCG01EA-FLARES.CMD --speed 0 --lighting night --frames DIR --frames-from 1745 --frames-to 1860 --frames-look 50,44`, cropped to 640×560 at (360, 70), 64 colours |
| [2026-12-11: Suppression, force fire, and what glows](../../docs/devlog/2026-12-11-suppression.gif) | [`SCG01EA-NIGHT.CMD`](SCG01EA-NIGHT.CMD), with `--suppression` | `td-game SCG01EA --no-briefing --commands SCG01EA-NIGHT.CMD --suppression --speed 0 --frames DIR --frames-from 880 --frames-to 1000 --frames-look 46,54`, cropped to 373×267 at (370, 300), scaled 1.5× (nearest), 64 colours, 70 ms a frame |
| [2026-12-11: Extras in the Options menu](../../docs/devlog/2026-12-11-extras.gif) | [`SCG01EA.CMD`](../oracle/playthroughs/SCG01EA.CMD) | Put together, not recorded in one go: the map at tick 1400 from `td-game SCG01EA --no-briefing --commands SCG01EA.CMD --speed 0 --frames DIR --frames-from 1400 --frames-to 1400 --frames-look 50,52`, by day and again with `--night`, scaled to 640×360; the menu and dialog from `td-headless options SCG01EA --extras --saves DIR --at 20,60,100 --click 40:320,236 --click 80:320,200`, laid over them (their colour 0 see-through, as in the game) |
| [2026-12-11: Shadows from flares](../../docs/devlog/2026-12-11-flare-shadows.gif) | [`SCG01EA-FLARES.CMD`](SCG01EA-FLARES.CMD) | `td-game SCG01EA --no-briefing --commands SCG01EA-FLARES.CMD --speed 0 --lighting night --frames DIR --frames-from 1834 --frames-to 1913 --frames-look 49,46`, cropped to 400×320 at (400, 290), scaled 1.5× (nearest neighbour), 64 colours |
| [2026-12-11: Night rules](../../docs/devlog/2026-12-11-night-rules.gif) | [`SCG01EA-NIGHT.CMD`](SCG01EA-NIGHT.CMD) (its `rules night` line makes it night) | `td-game SCG01EA --no-briefing --commands SCG01EA-NIGHT.CMD --speed 0 --frames DIR --frames-from 895 --frames-to 989 --frames-look 46,54`, cropped to 560×400 at (290, 250), 64 colours |
| [2026-12-11: Fog of war](../../docs/devlog/2026-12-11-fog.gif) | [`SCG01EA-FOG.CMD`](SCG01EA-FOG.CMD) (its `rules fog` line turns the fog on) | `td-game SCG01EA --no-briefing --commands SCG01EA-FOG.CMD --speed 0 --lighting night --frames DIR --frames-from 1738 --frames-to 1801 --frames-look 49,46`, cropped to 560×480 at (370, 60), 64 colours. Since night rules, a flare shows only what units' daylight sight reaches, so a replay now shows less. |
| [2026-12-11: The Remastered art](../../docs/devlog/2026-12-11-remastered.gif) | [`SCG01EA.CMD`](../oracle/playthroughs/SCG01EA.CMD) | Recorded twice, `td-game SCG01EA --no-briefing --commands SCG01EA.CMD --speed 0 --frames DIR --frames-from 880 --frames-to 1000 --frames-look 46,54`, once as it is and once with `--art remastered`; the ticks both recorded (111), cropped to 760×330 at (250, 330), the Remastered frame pasted over the classic left of a divider that sweeps across from the 13th frame to the 72nd, one 256-colour palette, 70 ms a frame |

[`EDITOR-BASES.TXT`](EDITOR-BASES.TXT) is another script for the editor: two
bases and a village, which made the test map
[`../oracle/scenarios/EDITOR.INI`](../oracle/scenarios/EDITOR.INI).
[`EDITOR-MISSION.TXT`](EDITOR-MISSION.TXT) adds triggers and teams, and made
[`../oracle/scenarios/MISSION.INI`](../oracle/scenarios/MISSION.INI).

GIF holds 256 colours at most, so the smooth light is reduced to a palette
picked for each clip.
