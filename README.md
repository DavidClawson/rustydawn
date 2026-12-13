# rustydawn

A faithful, cross-platform port of Westwood's 1995 real-time strategy game
*Tiberian Dawn*, written in Rust from the source code EA released under the GPLv3.
The game logic is ported directly from that source and checked against the original. A modern front end is
built with [Bevy](https://bevyengine.org), and improvements are opt-in toggles
layered on top. See [`docs/PLAN.md`](docs/PLAN.md).

> **Unofficial fan project.** Not affiliated with, endorsed by, or sponsored by
> Electronic Arts. "Command & Conquer" and "Tiberian Dawn" are trademarks of
> Electronic Arts Inc. **No game files are included.** You need your own copy of
> the game (the Remastered Collection on Steam). The screenshots in the
> [dev log](docs/DEVLOG.md) show EA's original art, as rustydawn draws it, only to
> illustrate the project.

**Status:** The game starts as it did in 1995, with the logo, the title screen
and main menu, and the choice of side. GDI's first missions play from start to
finish, with the 1995
sidebar, cursors, sounds, music and movies. A win leads to its movie, the score
screen, then the map of the world where you pick the next mission, then its
briefing. Each campaign's last win leads to its ending. An oracle runs
the real game headless from your install (`tools/oracle`), so rustydawn can be
diffed against it tick by tick: every object, the random number generators and
every sound. The test maps match it throughout (one has a known limit), and the
campaign missions through their first thousand ticks, up to a few known
divergences.

## Latest from the dev log

**[2026-12-12: Brains, and going in formation](docs/DEVLOG.md#2026-12-12-brains-and-going-in-formation)**

[![The same attack twice, one above the other. Above, the Humvees and the troop carrier race ahead of the tanks and are shot up before the rest arrive. Below, tanks, Humvees and carrier drive up in one line with the soldiers behind, and lose one Humvee](docs/devlog/2026-12-12-formation.gif)](docs/DEVLOG.md#2026-12-12-brains-and-going-in-formation)

Two new orders, commanders for the computer, and a tournament to find out
which of them fights best.
The same day: [drones](docs/DEVLOG.md#2026-12-12-drones); [the Remastered
sidebar, and seven hours of
music](docs/DEVLOG.md#2026-12-12-the-remastered-sidebar-and-seven-hours-of-music);
[two armoured trucks, and mission
kills](docs/DEVLOG.md#2026-12-12-two-armoured-trucks-and-mission-kills); and
[Long Guns](docs/DEVLOG.md#2026-12-12-long-guns).
Before that: thermal sights, and Night Watch, a first mission of rustydawn's
own; the map editor; the Remastered art; nights, flares and fog of war; saving
and loading; and both campaigns, from the title screen to the endings.
[More in the dev log.](docs/DEVLOG.md)

## Building

```bash
cargo test                    # the core crates; needs no game data
cargo run -p td-headless -- mix list path/to/CONQUER.MIX
```

To play from the title screen, or a scenario straight away (`--help` lists the
controls):

```bash
export RUSTYDAWN_TD_DATA=/path/to/CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN
cargo run -p td-game
cargo run -p td-game -- SCG01EA
```

The window can be any size, and F11 makes it fullscreen. The mouse wheel
zooms the map from 0.5× to 4×, and the arrow keys, a right-button drag or the
screen's edge move around it. The first time, the window opens maximized;
after that it opens as you left it, at the zoom you left it.

A left click selects, moves and attacks, and a right click deselects. With
soldiers selected, a click on a transport sends them aboard; with only the
transport selected, a click on it lets them out. With nothing selected, a
click on an enemy shows its health.

Two orders the original didn't have: press `Q` and click, and the selected
soldiers and vehicles go there, fighting whoever they meet on the way; press
`E` and click, and they do so in formation, at the pace of the slowest, tanks
in front and artillery behind. Small squares show where each will stand. Both
work on the radar too.

`T` and a click has them patrol between here and there. `G` has them guard
where they are: if one of them is fired on, those near it deal with whoever
did it, and go back. `X` scatters them and `Z` stops them. With a factory or
barracks selected, `Q` and a click sets where its new units go (on the
building itself, nowhere).

`--video FILE.mp4` records a film of a game played from a command log
(`--commands`), 1920×1080 at 60 pictures a second with the game's sounds and no
music; `--video-path` moves the camera, zooms and cuts (`--help` says how). It
needs ffmpeg. The film shows EA's art, so their rules for videos of their
games apply to it.

Units glide between the game's steps; `--stepped` makes them step as they did
in 1995, and `--classic-drawing` draws the map exactly as the original did.
`--lighting night` (or `L` while playing) shows the map at night, lit by the
battle, and `--lighting night-vision` through night vision; Shift+`L` makes
the light blockier, like the art. At night, `F` with a Humvee, buggy or MRAP selected
sends up a flare where you click.
`--fog` plays with fog of war, which the original didn't have.
`--night` (or `--night-vision`) plays at night, with the fog, seeing less.
`--suppression` lets fire pin soldiers down: shots landing near them send
them flat, and they fire slower and wilder. Ctrl and a click fires at the
ground (or at anything), as in the original.
`--aircraft-sight` lets your aircraft see 3 cells around them as they fly;
in the original they see nothing.
`--long-sight` lets both sides see about three times as far. In fog or at
night it also gives the Abrams a thermal sight where its turret points, and the
computer fires only at what it can see.
`--long-guns` lets guns, missiles and artillery reach about twice as far, for
both sides. Guns miss more at a distance and do up to twice the damage close
up. A rocket soldier who stands still for three seconds lies down and sets up:
he reaches furthest of all, sees by thermal sight at night, and is the answer
to tanks, as long as nobody is shooting at him. At night he looks slowly all
round; select him, press `F` and click to have him watch one way instead.
Everyone also picks their targets better, by who does the most harm and how soon they can be stopped. A
rocket or shell that doesn't destroy a vehicle may still stop it: it stays
there smoking, its gun still working, and whoever it carried gets out, until an
engineer is sent to it. Selected, it has a red and white striped box. It brings the long sight with it.
`--side-armour` makes tanks weaker from the side, and weakest from behind, to
shells and rockets. A tank that stands and fights turns to face its enemy.
`--new-units` adds units the original never had, with art and sounds of their
own (in [`expansion/`](expansion/README.md)). GDI has the Abrams, from
mission 9, with a machine gun beside its main gun for soldiers; and, from
mission 7, two armoured trucks (MRAPs) that carry five soldiers, who get in
and out at the back, and fire flares. One has a .50 machine gun, for light
vehicles and soldiers; the other a grenade launcher, for soldiers close
together. Either side has, from mission 5, a drone team: two unarmed soldiers
with three kinds of small drone. Select them, press the key and click where it
should go. The recon drone (`F`) shows you the ground below it, by day or
night, up to 14 cells away. The attack drone (`R`) is for tanks: it flies into
what you click on, or waits there for the first vehicle to pass, and doesn't
come back. The bomber (`G`) is slow, drops four grenades, and comes home for
more. Once one is up, each click flies it, and a click on its team brings it
home. With a low battery it turns back by itself, the straight way unless you
fly it round. Walking brings it home too; rifles and machine guns can shoot it
down. The map editor has the new units too, and a map made with them has them
either way.
`td-headless bench` fights thousands of battles without graphics, the
computer against itself, and prints which units are worth their price (with
`--long-guns` or `--night` too, and `--help` for the rest).
`td-headless brains` does the same for the computer's commanders: each fights
every other, with the same forces, and it prints who wins. `td-game --battle
Armour --brains Together,Flank` shows such a battle, with lines to where each
commander sends its units (`B` hides them); with `--brains me,Flank` you lead
GDI's side. `--brains "me,Dug in"` has the enemy wait for you on guard, and
`td-headless brains --dug-in` prints who is best at attacking one that does.
[`missions/`](missions/README.md) has new missions: `td-game
missions/NIGHTWATCH.INI`, and `missions/PROVING.INI` to try things out on.
These and the night look can also be switched in the game: Options, then
Extras. The choices are kept for next time.
`--art remastered` draws the map in the Remastered Collection's HD art, read
from your install (so it needs the Remaster, not only its classic files), with
its sidebar too, the pictures in tabs; anything it has no HD art for yet is
drawn in the classic art.
`--music remastered` plays the Remaster's recordings and bonus tracks in random
order, and `--music all` Red Alert's as well, read from your install too. It's
also under Options, then Extras; the Sound Controls list them to pick from.
`--edit MYMAP.INI` opens the map editor instead. The panel's groups (click
the group's name for all of them) have terrain, trees, Tiberium and walls,
buildings, vehicles, soldiers and waypoints, and pages for the triggers, the
teams and the mission's own settings. The left button paints terrain,
Tiberium and walls, and puts the rest down one by one; pressed on a thing of
the group shown, it selects it, and drags it. The panel's buttons set whose
a thing is, the way it faces (`R` turns it), its health and its orders;
Delete takes it off. On the pages, click what's bright to change it: pick
from the list that opens, or type (Enter when done, Escape to leave it). With
a trigger open, click things on the map (or paint cells) to put it on them;
with a team open, click where it should go. The Mission page also says what's
still missing, such as a way to win. `E` erases, `I` picks up what's under the mouse (the
right button in the panel takes one cell of a terrain piece), `B` and a drag
sets the playable area, Ctrl+Z, Ctrl+Y and Ctrl+S undo, redo and save, and
Play tries the map out. A file that isn't there starts as a new map
(`--theater` TEMPERATE, WINTER or DESERT), or as a copy of a mission with
`--from SCG01EA`. Maps are saved in the original's format.
Games are saved from the Options menu into `rustydawn/saves` in your user data
folder; `--load 3` goes straight back into save number 3. The settings from
Game Controls are kept beside them, in `rustydawn/CONQUER.INI`.

If something looks wrong in a game, play it with `--record orders.cmd`. The file
holds every order you gave, tick by tick, so the game can be played again
without a window (`td-headless run SCG01EA TICKS --commands orders.cmd`) or
against the real game (`tools/oracle/compare.py --commands orders.cmd`). It
replays exactly for a first mission at the default `--seed`.

To also run the checks that need your copy of the game:

```bash
RUSTYDAWN_TD_DATA=/path/to/CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN cargo test
```

To compare against the real game (Linux, with Wine or Steam's Proton, and
`sudo apt install gcc-mingw-w64-i686`), see [tools/oracle](tools/oracle/README.md):

```bash
tools/oracle/compare.py --ticks 30 SCG01EA
```

On Linux, Bevy needs a few system libraries:

```bash
sudo apt install libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev
```

## Layout

| Crate | Role |
|---|---|
| `td-formats` | Parsers for the original file formats (MIX, SHP, PAL, ...) |
| `td-data` | Unit, building and weapon tables ported from the C++ |
| `td-sim` | The deterministic simulation: integers only, no engine code |
| `td-assets` | Finding files in your game data, loading scenario maps and art, a reference renderer |
| `td-headless` | Command-line tools: asset inspection, headless runs, determinism checks |
| `td-game` | The Bevy game |

## License

GPLv3 (see [`LICENSE`](LICENSE)) with Electronic Arts' additional terms under GPL section 7 (see [`LICENSE-EA-ADDITIONAL-TERMS.md`](LICENSE-EA-ADDITIONAL-TERMS.md)).
