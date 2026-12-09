# The oracle: the real game, run headless

rustydawn's 1:1 baseline is checked against the real game. The Remastered
Collection ships its Tiberian Dawn logic as `TiberianDawn.dll`. That DLL is built
from the same GPLv3 source that rustydawn ports, and it exports a headless API
(`DLLInterface.cpp`). `driver.c` is a small 32-bit Windows program that loads
the DLL from your own install. It starts a campaign scenario, advances it tick by
tick and prints every object's state. It runs under Wine; Steam's Proton is
enough.

Nothing from the game is copied into the repository. The DLL and the MIX files
are read from your install at run time.

## Setup

1. Install the MinGW cross compiler: `sudo apt install gcc-mingw-w64-i686`.
2. Have Wine available. `run.sh` uses Steam's `Proton - Experimental` if it sits
   next to the game, otherwise `wine` on the PATH. Set `WINE=/path/to/wine` to
   choose another.
3. Set `RUSTYDAWN_TD_DATA` to `.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN`, as
   for the rest of rustydawn. The DLL and `CONQUER.INI` are taken from the install
   root, three folders up. Set `ORACLE_DLL` to use a different DLL.

`run.sh` builds the driver on first use, into `target/oracle/`. Its Wine prefix
and working folder go in `~/.cache/rustydawn/oracle`.

## Use

```sh
tools/oracle/run.sh SCG01EA 1500 --every 100     # a digest every 100 ticks
tools/oracle/run.sh SCG01EA 0 --objects          # every object at tick 0
tools/oracle/compare_tick0.sh                     # rustydawn vs the game, all campaign maps
```

Each object line has the same format as `td-headless map objects`, so the two
diff directly:

```
  UNIT BOAT id=1 owner=0 center=13696,15232 strength=700 shape=8
```

- `id`: the object's slot in its class's heap.
- `owner`: the HousesType: 0 GDI, 1 Nod, 2 Neutral, 3 Jurassic, 4+ multiplayer,
  -1 none.
- `center`: Center_Coord in leptons (256 per cell).
- `strength`: hit points.
- `shape`: the frame Draw_It picks for the body, which encodes facing and
  animation.

Objects are listed in display-layer order: the ground layer as sorted by
`Sort_Y`, then the air layers. Only objects on the map (down, not in limbo) are
listed. `tick N ... digest=` is FNV-1a over those fields, for cheap whole-run
comparisons.

## What the spike established (2026-12-08)

- **Deterministic.** Two runs of SCG01EA give identical digests for 1,500 ticks.
- **No clock dependence.** The digests are the same with the DLL's clock imports
  (`timeGetTime`, `QueryPerformanceCounter`) faked or real. The driver still fakes
  them, so wall-clock time can't leak in.
- **No observer effect.** Reading the state every tick or every 500 ticks gives
  the same digests, so `--every` is safe. The random number generators are only
  touched by the simulation: in single-player the DLL never seeds the C `rand()`,
  and the Sim_Random table index starts at 0.
- **Fast.** About 1.5 s per scenario run, most of it Wine startup.
- **Tick 0 already matches.** `compare_tick0.sh`: 56 of the 71 campaign scenarios
  are identical object for object. The other 15 differ only by the free aircraft
  that `BuildingClass::Grand_Opening` puts on helipads (26 Orcas, 7 Nod
  helicopters). In the Remaster, every computer-player building is `Revealed` as
  it is placed (`BuildingClass::Unlimbo`). That triggers `Grand_Opening`, which
  makes the aircraft. The player's own helipads get one only if their cell is
  already visible, so matching this needs aircraft and map visibility (Phase 2).
- **One wrinkle.** `CNC_Init` registers `CCLOCAL.MIX` and loads fonts before any
  content directory is set. The driver therefore registers the content folder as
  a mod path first, the only search path the DLL honours at that point.

## Limits, and where it goes next

- **What the digest sees.** It covers only what `CNC_Get_Game_State(LAYERS)`
  exposes: no missions, RNG index or credits. Other `GAME_STATE_*` requests and
  the player info can add more.
- **No player commands yet.** The DLL takes them through `CNC_Handle_Input` and
  the other `CNC_Handle_*` exports. A command log replayed through those is how a
  played mission will be compared.
- **Single-player campaign maps only**, started through
  `CNC_Start_Instance_Variation`.
- **One scenario per process.** The DLL keeps static state (e.g. the C `rand()`
  state and a first-update flag) that carries over to the next start in the
  same process.
- **Local only.** It needs the user's install and Wine, so it is not part of CI.

The Vanilla Conquer build originally planned for this was dropped in favour of
the DLL. Vanilla Conquer changes the gameplay code in places (for example,
`Random_Pick` there draws from a different generator), whereas the DLL *is* the
shipped game.
