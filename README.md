# rustydawn

A faithful, cross-platform port of Westwood's 1995 real-time strategy game
*Tiberian Dawn*, written in Rust from the source code EA released under the GPLv3.
The game logic is ported directly from that source and checked against the original. A modern front end is
built with [Bevy](https://bevyengine.org), and improvements are opt-in toggles
layered on top. See [`docs/PLAN.md`](docs/PLAN.md).

> **Unofficial fan project.** Not affiliated with, endorsed by, or sponsored by
> Electronic Arts. "Command & Conquer" and "Tiberian Dawn" are trademarks of
> Electronic Arts Inc. **No game assets are included.** You need your own copy of
> the game (the Remastered Collection on Steam).

**Status:** early groundwork. The original file formats load, and each mission's
opening map (terrain, trees, Tiberium, walls, and every building, vehicle and
soldier in its side's colours) draws in a window you can pan and zoom. Nothing
moves and nothing is playable yet. An oracle runs the real game headless from
your install (`tools/oracle`), so rustydawn can be diffed against it tick by tick.
Every campaign map's opening state already matches it exactly: every object,
the random number generators and the player's shroud.

## Building

```bash
cargo test                    # the core crates; needs no game data
cargo run -p td-headless -- mix list path/to/CONQUER.MIX
```

To view a scenario's map (arrow keys, WASD or a right-button drag to pan; the mouse
wheel or `+`/`-` to zoom; `0` to reset the zoom):

```bash
export RUSTYDAWN_TD_DATA=/path/to/CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN
cargo run -p td-game -- SCG01EA
```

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
