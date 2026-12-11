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

**Status:** GDI's first missions play from start to finish, with the 1995
sidebar, cursors, sounds, music and movies. A win leads to its movie, the score
screen, then the map of the world where you pick the next mission, then its
briefing. An oracle runs
the real game headless from your install (`tools/oracle`), so rustydawn can be
diffed against it tick by tick: every object, the random number generators and
every sound. The test maps match it throughout (one has a known limit), and the
campaign missions through their first thousand ticks, up to a few known
divergences.

## Latest from the dev log

**[2026-12-10: Music](docs/DEVLOG.md#2026-12-10-music)**: the soundtrack plays,
in the original's order, with the score screen's and the map's own tunes, and
each movie fading it out.

**[2026-12-10: The movies](docs/DEVLOG.md#2026-12-10-the-movies)**

[![The GDI general's briefing for the first mission, a map of the beach landing on the screen behind him](docs/devlog/2026-12-10-movies.png)](docs/DEVLOG.md#2026-12-10-the-movies)

The movies are in: the briefings, the action scenes before a mission, and the
victory and defeat movies after it, decoded from the game's own files and shown
the 1995 way, on every other line. Earlier the same day came Nod's score screen
and the map of the world. [More in the dev log.](docs/DEVLOG.md)

## Building

```bash
cargo test                    # the core crates; needs no game data
cargo run -p td-headless -- mix list path/to/CONQUER.MIX
```

To play a scenario (`--help` lists the controls):

```bash
export RUSTYDAWN_TD_DATA=/path/to/CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN
cargo run -p td-game -- SCG01EA
```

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
